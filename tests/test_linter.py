import asyncio
import json
import subprocess
import sys
from pathlib import Path
from types import SimpleNamespace

import pytest

from xian_linter import (
    XIAN_VM_V1_MODE,
    LintErrorModel,
    LintResponse,
    PositionModel,
    lint_code_inline,
    lint_code_sync,
)
from xian_linter.linter import lint_code

COMPILER_FIXTURE_DIR = (
    Path(__file__).resolve().parents[2]
    / "xian-contracting"
    / "packages"
    / "xian-compiler-core"
    / "tests"
    / "fixtures"
)


def _valid_vm_source() -> str:
    return """
@export
def f() -> int:
    return 1
"""


def test_inline_contracting_error_is_structured():
    errors = lint_code_inline(
        """
class Bad:
    pass
"""
    )
    assert errors
    assert any(error.code == "xian.syntax.unsupported_statement.class_def" for error in errors)
    assert any(error.position is not None for error in errors)


def test_pyflakes_warning_survives_merge():
    errors = lint_code_inline(
        """
@export
def f(x: int):
    return missing_name
"""
    )
    assert any(error.code == "W001" for error in errors)


@pytest.mark.parametrize("newline", ["\n", "\r\n", "\r"])
def test_pyflakes_columns_count_characters_like_compiler_diagnostics(newline):
    line = "    return ('雪', missing_name)"
    source = newline.join(("@export", "def f():", line))

    (warning,) = lint_code_sync(source)

    assert warning.code == "W001"
    col = line.index("missing_name")
    assert warning.position == PositionModel(line=3, col=col, end_line=3, end_col=col)


def test_pyflakes_syntax_warning_is_suppressed_by_structured_error():
    errors = lint_code_inline(
        """
def change it(test: str):
    return "TEST"
"""
    )

    assert any(error.code == "xian.syntax.parse_error" for error in errors)
    assert not any(error.code == "W001" for error in errors)


def test_async_linter_suppresses_pyflakes_syntax_warning():
    errors = asyncio.run(
        lint_code(
            """
def change it(test: str):
    return "TEST"
"""
        )
    )

    assert any(error.code == "xian.syntax.parse_error" for error in errors)
    assert not any(error.code == "W001" for error in errors)


def test_runtime_zk_name_is_whitelisted():
    errors = lint_code_inline(
        """
@export
def verify(vk_id: str, proof_hex: str, public_inputs: list):
    return zk.verify_groth16(vk_id, proof_hex, public_inputs)
"""
    )
    assert not any(error.code == "W001" for error in errors)


def test_log_event_indexed_name_is_whitelisted():
    errors = lint_code_inline(
        """
TransferEvent = LogEvent('Transfer', {'from': indexed(str), 'to': indexed(str), 'amount': (int, float, decimal)})
"""
    )

    assert not any(error.code == "W001" and "indexed" in error.message for error in errors)


def test_whitelist_does_not_suppress_lookalike_undefined_names():
    errors = lint_code_inline(
        """
@export
def f():
    return randomized + HashEvil
"""
    )

    warnings = [error.message for error in errors if error.code == "W001"]
    assert "undefined name 'randomized'" in warnings
    assert "undefined name 'HashEvil'" in warnings


def test_explicit_empty_whitelist_does_not_use_defaults():
    source = _valid_vm_source()

    assert lint_code_inline(source) == []

    for errors in (
        lint_code_inline(source, whitelist_patterns=[]),
        lint_code_sync(source, whitelist=frozenset()),
        asyncio.run(lint_code(source, whitelist=frozenset())),
    ):
        assert [(error.code, error.message) for error in errors] == [
            ("W001", "undefined name 'export'")
        ]


def test_sync_helper_is_public_and_returns_structured_errors():
    errors = lint_code_sync(
        """
@export
def f(x: int):
    return missing_name
"""
    )
    assert errors
    assert all(isinstance(error, LintErrorModel) for error in errors)
    assert any(error.code == "W001" for error in errors)


def test_public_models_are_available_from_package_root():
    response = LintResponse(
        success=False,
        errors=[
            LintErrorModel(
                code="E999",
                message="example",
                position=PositionModel(
                    line=1,
                    col=0,
                    end_line=1,
                    end_col=7,
                ),
            )
        ],
    )

    assert response.errors[0].code == "E999"


def test_xian_vm_v1_mode_accepts_vm_lowerable_contract():
    errors = lint_code_inline(_valid_vm_source(), mode=XIAN_VM_V1_MODE)

    assert not errors


def test_xian_vm_v1_mode_reports_authoritative_compiler_errors():
    errors = lint_code_inline(
        """
value = 1

@export
def f() -> int:
    global value
    value = 2
    return value
""",
        mode=XIAN_VM_V1_MODE,
    )

    assert any(error.code == "xian.syntax.unsupported_statement.global" for error in errors)


def test_xian_vm_v1_mode_uses_native_validator_when_available(monkeypatch):
    calls: list[str] = []
    monkeypatch.setitem(
        sys.modules,
        "xian_vm_core",
        SimpleNamespace(validate_module_ir_json=lambda payload: calls.append(payload)),
    )

    errors = lint_code_inline(_valid_vm_source(), mode=XIAN_VM_V1_MODE)

    assert not errors
    assert calls


def test_xian_vm_v1_mode_reports_native_validation_errors(monkeypatch):
    def fail_validation(_: str) -> None:
        raise RuntimeError("bad ir")

    monkeypatch.setitem(
        sys.modules,
        "xian_vm_core",
        SimpleNamespace(validate_module_ir_json=fail_validation),
    )

    errors = lint_code_inline(_valid_vm_source(), mode=XIAN_VM_V1_MODE)

    assert any(error.code == "XVM002" and "bad ir" in error.message for error in errors)


def test_unsupported_lint_mode_is_rejected():
    with pytest.raises(ValueError, match="Unsupported lint mode"):
        lint_code_inline(_valid_vm_source(), mode="unknown")


def compiler_fixture_modes():
    for path in sorted(COMPILER_FIXTURE_DIR.glob("*.json")):
        profile = json.loads(path.read_text(encoding="utf-8"))["vm_profile"]
        modes = ("python", profile) if profile == XIAN_VM_V1_MODE else (profile,)
        for mode in modes:
            yield pytest.param(mode, path, id=f"{mode}-{path.stem}")


@pytest.mark.parametrize(("mode", "fixture_path"), list(compiler_fixture_modes()))
def test_linter_modes_match_shared_compiler_fixtures(
    mode: str,
    fixture_path: Path,
) -> None:
    fixture = json.loads(fixture_path.read_text(encoding="utf-8"))
    errors = lint_code_sync(fixture["input_source"], mode=mode)
    compiler_errors = [error for error in errors if error.code.startswith("xian.")]

    expected = []
    for diagnostic in fixture["diagnostics"]:
        source_range = diagnostic.get("range")
        expected.append(
            {
                "code": diagnostic["code"],
                "message": diagnostic["message"],
                "severity": diagnostic["severity"],
                "position": (
                    {
                        "line": source_range["start_line"],
                        "col": source_range["start_column"],
                        "end_line": source_range["end_line"],
                        "end_col": source_range["end_column"],
                    }
                    if source_range is not None
                    else None
                ),
            }
        )

    assert [error.model_dump() for error in compiler_errors] == expected


def _compiler_limits() -> dict[str, int]:
    import xian_compiler_core

    return xian_compiler_core.compiler_version()["limits"]


def _limit_sources() -> list[tuple[str, str]]:
    limits = _compiler_limits()
    return [
        (
            "xian.limit.source_bytes",
            "a" * (limits["max_source_bytes"] + 1),
        ),
        (
            "xian.limit.tokens",
            "a=0\n" * ((limits["max_tokens"] // 4) + 1),
        ),
        (
            "xian.limit.logical_line_tokens",
            f"value = {'not ' * limits['max_logical_line_tokens']}True\n",
        ),
        (
            "xian.limit.syntax_nodes",
            "a=0\n" * ((limits["max_syntax_nodes"] // 3) + 1),
        ),
        (
            "xian.limit.syntax_depth",
            "@export\ndef value():\n    return " + ("not " * limits["max_syntax_depth"]) + "True\n",
        ),
    ]


@pytest.mark.parametrize("mode", [None, "python", XIAN_VM_V1_MODE])
@pytest.mark.parametrize(("expected_code", "source"), _limit_sources())
def test_linter_modes_enforce_compiler_admission_limits(
    mode: str | None,
    expected_code: str,
    source: str,
) -> None:
    errors = lint_code_sync(source, mode=mode)
    assert [error.code for error in errors] == [expected_code]


@pytest.mark.parametrize(
    ("source", "expected_code"),
    [
        (
            "@export\ndef f(amount: int) -> int:\n    \uff41mount = 0\n    return amount\n",
            "xian.syntax.unsupported_identifier.non_ascii",
        ),
        (
            "v = Variable(**{'default_value': 0})\n\n@export\ndef f() -> int:\n    return 1\n",
            "xian.lint.E023",
        ),
        (
            "@export\ndef f() -> int:\n    v = Variable()\n    return 1\n",
            "xian.lint.E022",
        ),
        (
            # Admission revision 3: a key that could not fit LMDB's 511 bytes.
            f"{'h' * 446} = Hash()\n\n@export\ndef f() -> int:\n    return 1\n",
            "xian.lint.E024",
        ),
    ],
)
def test_default_mode_matches_v2_source_admission(source: str, expected_code: str) -> None:
    errors = lint_code_sync(source)
    assert expected_code in [error.code for error in errors]


def test_default_mode_accepts_parenthesized_comprehension_operands() -> None:
    source = (
        "@export\ndef f(a: list, b: bool, c: list) -> list:\n"
        "    return [x for x in (a if b else c)]\n"
    )
    assert lint_code_sync(source) == []


def test_numeric_profile_validates_decimal_abi_and_helpers():
    source = """@export
def quote(amount: decimal, n: int):
    return [quantize(amount, 2, 'floor'), sqrt(4), mul_div_floor(n, 2, 3), mul_div_ceil(n, 2, 3)]
"""
    assert lint_code_inline(source) == []
    assert lint_code_sync(source) == []
    assert asyncio.run(lint_code(source)) == []
    assert lint_code_inline(source, mode="xian_vm_v2") == []
    assert asyncio.run(lint_code(source, mode="xian_vm_v2")) == []
    assert any(
        error.code.startswith("xian.") for error in lint_code_sync(source, mode="xian_vm_v1")
    )
    old_source = "@export\ndef legacy(amount: float):\n    return amount"
    assert any(error.code.startswith("xian.") for error in lint_code_inline(old_source))
    assert lint_code_inline(old_source, mode="python") == []
    assert lint_code_inline(old_source, mode="xian_vm_v1") == []
    assert any(
        error.code.startswith("xian.") for error in lint_code_sync(old_source, mode="xian_vm_v2")
    )


def test_v2_admits_round_and_reports_float():
    rounded = "@export\ndef f(amount: decimal) -> list:\n    return [round(amount), round(amount, 2), round(125, -1)]\n"
    assert lint_code_sync(rounded) == []
    assert lint_code_inline(rounded, mode="xian_vm_v2") == []
    floated = "@export\ndef f(amount: decimal):\n    return float(amount)\n"
    errors = lint_code_inline(floated, mode="xian_vm_v2")
    assert [(error.code, error.message) for error in errors if "E014" in error.code] == [
        ("xian.lint.E014", "'float' is unavailable in xian_vm_v2")
    ]


def test_default_reports_unavailable_native_validator(monkeypatch):
    monkeypatch.setitem(sys.modules, "xian_vm_core", None)
    assert [error.code for error in lint_code_inline(_valid_vm_source())] == ["XVM002"]


def test_linter_runs_on_the_compiler_packages_alone():
    # The linter needs xian-tech-compiler-core and xian-tech-vm-core, not xian-tech-contracting.
    script = (
        "import sys\n"
        "sys.modules['contracting'] = None\n"
        "from xian_linter import lint_code_sync\n"
        f"assert lint_code_sync({_valid_vm_source()!r}) == []\n"
        "assert [e.code for e in lint_code_sync('class Bad:\\n    pass\\n')] == "
        "['xian.syntax.unsupported_statement.class_def']\n"
    )
    subprocess.run([sys.executable, "-c", script], check=True)
