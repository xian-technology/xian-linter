use pyo3::{
    exceptions::{PyRuntimeError, PyValueError},
    prelude::*,
};

use crate::{ContractName, LintMode, lint, server};

#[pyfunction]
#[pyo3(signature = (source, whitelist=None, mode=None, contract_name=None))]
fn lint_json(
    py: Python<'_>,
    source: &str,
    whitelist: Option<Vec<String>>,
    mode: Option<&str>,
    contract_name: Option<&str>,
) -> PyResult<String> {
    let invalid = |error: &dyn std::error::Error| PyValueError::new_err(error.to_string());
    let mode = mode
        .unwrap_or_default()
        .parse::<LintMode>()
        .map_err(|error| invalid(&error))?;
    let contract = contract_name
        .map(str::parse::<ContractName>)
        .transpose()
        .map_err(|error| invalid(&error))?;
    py.detach(|| {
        let names = whitelist
            .as_ref()
            .map(|names| names.iter().map(String::as_str).collect::<Vec<_>>());
        serde_json::to_string(&lint(source, mode, names.as_deref(), contract.as_ref()))
            .map_err(|error| PyRuntimeError::new_err(error.to_string()))
    })
}

#[pyfunction]
fn run_server(py: Python<'_>) -> PyResult<()> {
    py.detach(server::run)
        .map_err(|error| PyRuntimeError::new_err(error.to_string()))
}

#[pymodule]
fn _native(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add("DEFAULT_LINT_MODE", LintMode::default().name())?;
    module.add("XIAN_VM_V1_MODE", LintMode::V1.name())?;
    module.add("XIAN_VM_V2_MODE", LintMode::V2.name())?;
    module.add(
        "SUPPORTED_LINT_MODES",
        LintMode::ALL.map(LintMode::name).to_vec(),
    )?;
    module.add_function(wrap_pyfunction!(lint_json, module)?)?;
    module.add_function(wrap_pyfunction!(run_server, module)?)?;
    Ok(())
}
