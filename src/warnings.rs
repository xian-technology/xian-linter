use std::{collections::HashSet, path::Path, sync::LazyLock};

use ruff_linter::{
    Locator, RuleSelector,
    linter::{ParseSource, lint_only},
    settings::{LinterSettings, flags::Noqa},
    source_kind::SourceKind,
};
use ruff_python_ast::{PySourceType, PythonVersion};
use ruff_source_file::PositionEncoding;
use xian_compiler_core::{DiagnosticSeverity, HOST_BINDINGS};

use crate::{Diagnostic, LintMode, Position};

const V2_BUILTINS: &[&str] = &["sqrt", "quantize", "mul_div_floor", "mul_div_ceil"];

static XIAN_BUILTINS: LazyLock<HashSet<&str>> = LazyLock::new(|| {
    HOST_BINDINGS
        .iter()
        .map(|host| {
            host.binding
                .split_once('.')
                .map_or(host.binding, |(root, _)| root)
        })
        .filter(|root| !root.starts_with('_'))
        .chain(["construct", "export"])
        .collect()
});

static SETTINGS: LazyLock<LinterSettings> = LazyLock::new(|| {
    let selector: RuleSelector = "F".parse().expect("Ruff's PyFlakes rule selector");
    LinterSettings::for_rules(selector.rules(&Default::default()))
        .with_target_version(PythonVersion::PY314)
});

fn default_builtin(mode: LintMode, name: &str) -> bool {
    XIAN_BUILTINS.contains(name) || (mode == LintMode::V2 && V2_BUILTINS.contains(&name))
}

fn warning_message(code: &str, message: &str, name: &str) -> String {
    match code {
        "F821" => format!("undefined name '{name}'"),
        "F401" => message.replace('`', "'"),
        "F841" => format!("local variable '{name}' is assigned to but never used"),
        _ => message.to_owned(),
    }
}

pub(crate) fn check(source: &str, mode: LintMode, whitelist: Option<&[&str]>) -> Vec<Diagnostic> {
    let source_kind = SourceKind::Python {
        code: source.to_owned(),
        is_stub: false,
    };
    let result = lint_only(
        Path::new("contract.py"),
        None,
        &SETTINGS,
        Noqa::Disabled,
        &source_kind,
        PySourceType::Python,
        ParseSource::None,
    );
    let locator = Locator::new(source);
    let locations = locator.to_source_code();
    result
        .diagnostics
        .iter()
        .filter_map(|warning| {
            let code = warning.secondary_code_or_id();
            let range = warning.range()?;
            if !code.starts_with('F') {
                return None;
            }
            let name = &source[range];
            let suppressed = |name| {
                whitelist.map_or_else(
                    || default_builtin(mode, name),
                    |names| names.contains(&name),
                )
            };
            if code == "F821" && suppressed(name) {
                return None;
            }
            let location = locations.source_location(range.start(), PositionEncoding::Utf32);
            let line = location.line.get() as u32;
            let col = location.character_offset.to_zero_indexed() as u32;
            Some(Diagnostic {
                code: "W001".to_owned(),
                message: warning_message(code, warning.headline_message(), name),
                severity: DiagnosticSeverity::Warning,
                position: Some(Position {
                    line,
                    col,
                    end_line: line,
                    end_col: col,
                }),
            })
        })
        .collect()
}
