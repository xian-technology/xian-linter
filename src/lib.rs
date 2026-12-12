//! Standalone Xian contract linting with the same compiler and IR validator as the VM.

use std::{fmt, str::FromStr};

use serde::Serialize;
use xian_compiler_core::{
    CompileOptions, CompilerDiagnostic, DiagnosticSeverity, XIAN_VM_V1_PROFILE, XIAN_VM_V2_PROFILE,
    compile_contract_artifact,
};

#[cfg(feature = "python")]
mod python;
pub mod server;
mod warnings;

/// Report the compiler's byte limit before decoding source from a transport.
pub fn source_size_diagnostic(byte_count: usize) -> Option<Diagnostic> {
    let limit = xian_compiler_core::MAX_SOURCE_BYTES;
    (byte_count > limit).then(|| {
        CompilerDiagnostic::error(
            "xian.limit.source_bytes",
            format!("contract source exceeds the maximum of {limit} UTF-8 bytes"),
        )
        .into()
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LintMode {
    Python,
    V1,
    #[default]
    V2,
}

impl LintMode {
    pub const ALL: [Self; 3] = [Self::Python, Self::V1, Self::V2];

    pub fn name(self) -> &'static str {
        match self {
            Self::Python => "python",
            Self::V1 => XIAN_VM_V1_PROFILE,
            Self::V2 => XIAN_VM_V2_PROFILE,
        }
    }
}

#[derive(Debug)]
pub struct InvalidMode(String);

impl fmt::Display for InvalidMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names = LintMode::ALL.map(LintMode::name).join(", ");
        write!(
            f,
            "Unsupported lint mode '{}'. Supported modes: {names}",
            self.0
        )
    }
}

impl std::error::Error for InvalidMode {}

impl FromStr for LintMode {
    type Err = InvalidMode;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value.is_empty() {
            return Ok(Self::default());
        }
        Self::ALL
            .into_iter()
            .find(|mode| mode.name() == value)
            .ok_or_else(|| InvalidMode(value.to_owned()))
    }
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Position {
    pub line: u32,
    pub col: u32,
    pub end_line: u32,
    pub end_col: u32,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    pub code: String,
    pub message: String,
    pub severity: DiagnosticSeverity,
    pub position: Option<Position>,
}

impl From<CompilerDiagnostic> for Diagnostic {
    fn from(value: CompilerDiagnostic) -> Self {
        Self {
            code: value.code,
            message: value.message,
            severity: value.severity,
            position: value.range.map(|range| Position {
                line: range.start_line,
                col: range.start_column,
                end_line: range.end_line,
                end_col: range.end_column,
            }),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct LintResponse {
    pub success: bool,
    pub errors: Vec<Diagnostic>,
}

impl From<Vec<Diagnostic>> for LintResponse {
    fn from(errors: Vec<Diagnostic>) -> Self {
        Self {
            success: errors.is_empty(),
            errors,
        }
    }
}

fn contract_diagnostics(source: &str, mode: LintMode) -> Vec<Diagnostic> {
    let profile = if mode == LintMode::Python {
        XIAN_VM_V1_PROFILE
    } else {
        mode.name()
    };
    let options = CompileOptions {
        vm_profile: profile.to_owned(),
    };
    let artifact = match compile_contract_artifact("__main__", source, &options) {
        Ok(artifact) => artifact,
        Err(errors) => return errors.into_iter().map(Diagnostic::from).collect(),
    };
    if mode == LintMode::Python {
        return Vec::new();
    }
    match xian_vm_core::parse_module_ir(&artifact.vm_ir_json) {
        Ok(_) => Vec::new(),
        Err(error) => vec![
            CompilerDiagnostic::error(
                "XVM002",
                format!("Xian VM native IR validation failed: {error}"),
            )
            .into(),
        ],
    }
}

/// Lint a contract. A supplied whitelist replaces the profile's default built-ins.
pub fn lint(source: &str, mode: LintMode, whitelist: Option<&[&str]>) -> Vec<Diagnostic> {
    let mut errors = contract_diagnostics(source, mode);
    if !errors.iter().any(|error| {
        error.code.starts_with("xian.syntax.") || error.code.starts_with("xian.limit.")
    }) {
        errors.extend(warnings::check(source, mode, whitelist));
    }
    errors.sort_by_key(|error| error.position.as_ref().map(|pos| (pos.line, pos.col)));
    errors
}
