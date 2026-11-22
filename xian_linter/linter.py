"""Xian smart-contract linter.

This package stays thin on purpose: the authoritative contract rules come from
the Rust compiler core (``xian-tech-compiler-core``), the compiled IR is checked
by the VM's own validator (``xian-tech-vm-core``), and both are merged with
PyFlakes warnings into a single structured result list.
"""

from __future__ import annotations

import asyncio
import re
from collections.abc import Iterable
from functools import lru_cache
from io import StringIO

from pydantic import BaseModel
from pyflakes.api import check as pyflakes_check
from pyflakes.reporter import Reporter
from xian_compiler_core import (
    XIAN_VM_V1_PROFILE,
    XIAN_VM_V2_PROFILE,
    compile_contract_source,
    diagnose_contract,
)

MAX_CODE_SIZE = 1_000_000
LEGACY_PYTHON_MODE = "python"
XIAN_VM_V1_MODE = XIAN_VM_V1_PROFILE
XIAN_VM_V2_MODE = XIAN_VM_V2_PROFILE
DEFAULT_LINT_MODE = XIAN_VM_V2_MODE
SUPPORTED_LINT_MODES = frozenset({LEGACY_PYTHON_MODE, XIAN_VM_V1_MODE, XIAN_VM_V2_MODE})
XIAN_VM_LOWERING_ERROR_CODE = "XVM001"
XIAN_VM_NATIVE_VALIDATION_ERROR_CODE = "XVM002"

DEFAULT_WHITELIST = frozenset(
    {
        "Any",
        "ForeignHash",
        "ForeignVariable",
        "Hash",
        "LogEvent",
        "Variable",
        "block_hash",
        "block_num",
        "chain_id",
        "construct",
        "crypto",
        "ctx",
        "datetime",
        "decimal",
        "export",
        "hashlib",
        "indexed",
        "importlib",
        "now",
        "random",
        "zk",
    }
)


V2_WHITELIST = DEFAULT_WHITELIST | {"sqrt", "quantize", "mul_div_floor", "mul_div_ceil"}


class PositionModel(BaseModel):
    line: int
    col: int
    end_line: int
    end_col: int


class LintErrorModel(BaseModel):
    code: str
    message: str
    severity: str = "error"
    position: PositionModel | None = None


class LintResponse(BaseModel):
    success: bool
    errors: list[LintErrorModel]


def normalize_lint_mode(mode: str | None = None) -> str:
    selected = mode or DEFAULT_LINT_MODE
    if selected not in SUPPORTED_LINT_MODES:
        supported = ", ".join(sorted(SUPPORTED_LINT_MODES))
        raise ValueError(f"Unsupported lint mode '{selected}'. Supported modes: {supported}")
    return selected


def _compiler_to_model(diagnostic: dict[str, object]) -> LintErrorModel:
    raw_range = diagnostic.get("range")
    position = None
    if isinstance(raw_range, dict):
        position = PositionModel(
            line=int(raw_range["start_line"]),
            col=int(raw_range["start_column"]),
            end_line=int(raw_range["end_line"]),
            end_col=int(raw_range["end_column"]),
        )
    return LintErrorModel(
        code=str(diagnostic["code"]),
        message=str(diagnostic["message"]),
        severity=str(diagnostic.get("severity", "error")),
        position=position,
    )


_PYFLAKES_PATTERN = re.compile(r"<string>:(\d+):(\d+):\s*(.+)")
_PYFLAKES_UNDEFINED_NAME_PATTERN = re.compile(r"undefined name '([^']+)'")


def _parse_pyflakes(
    output: str, whitelist: frozenset[str], *, source_lines: list[bytes] | None = None
) -> list[LintErrorModel]:
    errors: list[LintErrorModel] = []
    for line in output.splitlines():
        line = line.strip()
        if not line:
            continue
        match = _PYFLAKES_PATTERN.match(line)
        if not match:
            continue
        lineno, col, message = (
            int(match.group(1)),
            int(match.group(2)) - 1,
            match.group(3),
        )
        undefined_name = _PYFLAKES_UNDEFINED_NAME_PATTERN.fullmatch(message)
        if undefined_name is not None and undefined_name.group(1) in whitelist:
            continue
        if source_lines is not None:
            # PyFlakes uses Python AST byte offsets. Compiler columns count
            # Unicode characters in the source line.
            col = len(source_lines[lineno - 1][:col].decode("utf-8", errors="ignore"))
        errors.append(
            LintErrorModel(
                code="W001",
                message=message,
                severity="warning",
                position=PositionModel(
                    line=lineno,
                    col=col,
                    end_line=lineno,
                    end_col=col,
                ),
            )
        )
    return errors


def _run_compiler(code: str, profile: str) -> list[LintErrorModel]:
    diagnostics = diagnose_contract("__main__", code, vm_profile=profile)
    return [_compiler_to_model(diagnostic) for diagnostic in diagnostics]


def _vm_error(code: str, message: str) -> LintErrorModel:
    return LintErrorModel(code=code, message=message)


def _run_native_vm_ir_validation(vm_ir_json: str) -> list[LintErrorModel]:
    try:
        from xian_vm_core import validate_module_ir_json
    except ImportError as exc:
        return [
            _vm_error(
                XIAN_VM_NATIVE_VALIDATION_ERROR_CODE,
                f"Xian VM native validator could not be loaded: {exc}",
            )
        ]

    try:
        validate_module_ir_json(vm_ir_json)
    except Exception as exc:
        return [
            _vm_error(
                XIAN_VM_NATIVE_VALIDATION_ERROR_CODE,
                f"Xian VM native IR validation failed: {exc}",
            )
        ]
    return []


def _run_contract_rules(code: str, mode: str) -> list[LintErrorModel]:
    profile = XIAN_VM_V1_MODE if mode == LEGACY_PYTHON_MODE else mode
    compiler_errors = _run_compiler(code, profile)
    if compiler_errors or mode == LEGACY_PYTHON_MODE:
        return compiler_errors

    try:
        vm_ir_json = compile_contract_source("__main__", code, vm_profile=profile)["vm_ir_json"]
    except Exception as exc:
        return [
            _vm_error(
                XIAN_VM_LOWERING_ERROR_CODE,
                f"Xian VM IR lowering failed: {exc}",
            )
        ]

    return _run_native_vm_ir_validation(vm_ir_json)


def _run_pyflakes(code: str, whitelist: frozenset[str]) -> list[LintErrorModel]:
    stdout = StringIO()
    stderr = StringIO()
    reporter = Reporter(stdout, stderr)
    pyflakes_check(code, "<string>", reporter)
    source_lines = re.split(rb"\r\n?|\n", code.encode("utf-8"))
    return _parse_pyflakes(
        stdout.getvalue(), whitelist, source_lines=source_lines
    ) + _parse_pyflakes(stderr.getvalue(), whitelist)


def _sort_errors(errors: list[LintErrorModel]) -> list[LintErrorModel]:
    errors.sort(
        key=lambda error: (
            error.position.line if error.position else 0,
            error.position.col if error.position else 0,
        )
    )
    return errors


def _has_structured_syntax_error(errors: list[LintErrorModel]) -> bool:
    return any(
        error.code.startswith("xian.syntax.") or error.code.startswith("xian.limit.")
        for error in errors
    )


def _merge_errors(
    contract_rule_errors: list[LintErrorModel],
    pyflakes_errors: list[LintErrorModel],
) -> list[LintErrorModel]:
    if _has_structured_syntax_error(contract_rule_errors):
        return _sort_errors(contract_rule_errors)
    return _sort_errors(contract_rule_errors + pyflakes_errors)


async def lint_code(
    code: str,
    whitelist: frozenset[str] | None = None,
    *,
    mode: str | None = DEFAULT_LINT_MODE,
) -> list[LintErrorModel]:
    selected_mode = normalize_lint_mode(mode)
    if whitelist is None:
        whitelist = get_whitelist_patterns(mode=selected_mode)
    loop = asyncio.get_running_loop()
    contract_rule_errors = await loop.run_in_executor(
        None,
        _run_contract_rules,
        code,
        selected_mode,
    )
    if _has_structured_syntax_error(contract_rule_errors):
        return _sort_errors(contract_rule_errors)
    pyflakes_errors = await loop.run_in_executor(None, _run_pyflakes, code, whitelist)
    return _merge_errors(contract_rule_errors, pyflakes_errors)


def lint_code_sync(
    code: str,
    whitelist: frozenset[str] | None = None,
    *,
    mode: str | None = DEFAULT_LINT_MODE,
) -> list[LintErrorModel]:
    selected_mode = normalize_lint_mode(mode)
    if whitelist is None:
        whitelist = get_whitelist_patterns(mode=selected_mode)
    contract_rule_errors = _run_contract_rules(code, selected_mode)
    if _has_structured_syntax_error(contract_rule_errors):
        return _sort_errors(contract_rule_errors)
    return _merge_errors(
        contract_rule_errors,
        _run_pyflakes(code, whitelist),
    )


def lint_code_inline(
    code: str,
    whitelist_patterns: Iterable[str] | None = None,
    *,
    mode: str | None = DEFAULT_LINT_MODE,
) -> list[LintErrorModel]:
    whitelist = frozenset(whitelist_patterns) if whitelist_patterns is not None else None
    return lint_code_sync(code, whitelist, mode=mode)


@lru_cache(maxsize=100)
def get_whitelist_patterns(
    patterns_str: str | None = None, *, mode: str = DEFAULT_LINT_MODE
) -> frozenset[str]:
    if not patterns_str:
        return V2_WHITELIST if mode == XIAN_VM_V2_MODE else DEFAULT_WHITELIST
    return frozenset(patterns_str.split(","))
