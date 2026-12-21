"""Python compatibility for applications embedding the native linter."""

import asyncio
from collections.abc import Iterable

from pydantic import BaseModel, TypeAdapter

from . import _native

DEFAULT_LINT_MODE: str = _native.DEFAULT_LINT_MODE
XIAN_VM_V1_MODE: str = _native.XIAN_VM_V1_MODE
XIAN_VM_V2_MODE: str = _native.XIAN_VM_V2_MODE
SUPPORTED_LINT_MODES = frozenset(_native.SUPPORTED_LINT_MODES)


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


_DIAGNOSTICS = TypeAdapter(list[LintErrorModel])


def lint_code_sync(
    code: str,
    whitelist: frozenset[str] | None = None,
    *,
    mode: str | None = DEFAULT_LINT_MODE,
    contract_name: str | None = None,
) -> list[LintErrorModel]:
    """Lint ``code``; a ``contract_name`` also reports an import of the contract itself."""
    names = None if whitelist is None else list(whitelist)
    return _DIAGNOSTICS.validate_json(_native.lint_json(code, names, mode, contract_name))


def lint_code_inline(
    code: str,
    whitelist_patterns: Iterable[str] | None = None,
    *,
    mode: str | None = DEFAULT_LINT_MODE,
    contract_name: str | None = None,
) -> list[LintErrorModel]:
    names = None if whitelist_patterns is None else frozenset(whitelist_patterns)
    return lint_code_sync(code, names, mode=mode, contract_name=contract_name)


async def lint_code(
    code: str,
    whitelist: frozenset[str] | None = None,
    *,
    mode: str | None = DEFAULT_LINT_MODE,
    contract_name: str | None = None,
) -> list[LintErrorModel]:
    return await asyncio.to_thread(
        lint_code_sync, code, whitelist, mode=mode, contract_name=contract_name
    )
