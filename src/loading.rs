//! Load a contract as its deployment does. A network refuses a contract whose
//! code outside its functions fails.
use serde_json::Value;
use std::collections::BTreeSet;
use xian_vm_core::{
    ModuleIr, VmContractCall, VmDateTime, VmExecutionContext, VmExecutionError, VmHost, VmInstance,
    VmValue,
};

/// Raw chi one load may use, 10,000 chi: tens of milliseconds of work.
const LOAD_BUDGET: u64 = 10_000_000;

/// Names whose values differ from one deployment to the next.
const DEPLOYMENT_VALUES: [&str; 5] = ["ctx", "now", "block_num", "block_hash", "chain_id"];

/// A chain of which nothing is known.
#[derive(Default)]
struct UnknownChain {
    spent: u64,
    /// The contract needs something only a real chain or a larger budget
    /// can answer, so a failure proves nothing.
    undecided: bool,
}

impl UnknownChain {
    fn ask<T>(&mut self) -> Result<T, VmExecutionError> {
        self.undecided = true;
        Err(VmExecutionError::new("only a chain can answer this"))
    }
}

impl VmHost for UnknownChain {
    fn charge_execution_cost(&mut self, cost: u64) -> Result<(), VmExecutionError> {
        self.spent = self.spent.saturating_add(cost);
        if self.spent > LOAD_BUDGET {
            return self.ask();
        }
        Ok(())
    }

    fn read_variable(
        &mut self,
        _contract: &str,
        _binding: &str,
    ) -> Result<Option<VmValue>, VmExecutionError> {
        self.ask()
    }

    fn read_hash(
        &mut self,
        _contract: &str,
        _binding: &str,
        _key: &VmValue,
    ) -> Result<Option<VmValue>, VmExecutionError> {
        self.ask()
    }

    fn scan_hash_entries(
        &mut self,
        _contract: &str,
        _binding: &str,
        _prefix: &str,
    ) -> Result<Vec<(String, VmValue)>, VmExecutionError> {
        self.ask()
    }

    fn call_contract(&mut self, _call: VmContractCall) -> Result<VmValue, VmExecutionError> {
        self.ask()
    }

    fn interface_member(
        &mut self,
        _contract: &str,
        _name: &str,
        _context: VmExecutionContext,
    ) -> Result<xian_vm_core::VmInterfaceMember, VmExecutionError> {
        self.ask()
    }

    fn handle_syscall(
        &mut self,
        _syscall_id: &str,
        _args: Vec<VmValue>,
        _kwargs: Vec<(String, VmValue)>,
    ) -> Result<VmValue, VmExecutionError> {
        self.ask()
    }
}

/// Plausible values for what every deployment has.
fn deployment_context(module: &ModuleIr) -> VmExecutionContext {
    let account = Some("0".repeat(64));
    let name = module.module_name.clone();
    VmExecutionContext {
        this: Some(name.clone()),
        caller: account.clone(),
        signer: account,
        entry: Some(("submission".to_owned(), "submit_contract".to_owned())),
        submission_name: Some(name),
        now: VmDateTime::new(2026, 1, 1, 0, 0, 0, 0).map_or(VmValue::None, VmValue::DateTime),
        block_num: VmValue::Int(1.into()),
        block_hash: VmValue::String("0".repeat(64)),
        chain_id: VmValue::String("xian-local".to_owned()),
        ..VmExecutionContext::default()
    }
}

/// Add the names that `node` mentions.
fn collect_names(node: &Value, names: &mut BTreeSet<String>) {
    match node {
        Value::Array(items) => items.iter().for_each(|item| collect_names(item, names)),
        Value::Object(fields) => {
            if let Some(Value::String(id)) = fields.get("id") {
                names.insert(id.clone());
            }
            fields
                .values()
                .for_each(|field| collect_names(field, names));
        }
        _ => {}
    }
}

/// Whether the code that a load can run mentions a value of the deployment.
fn uses_deployment_values(module: &ModuleIr) -> bool {
    let mut names = BTreeSet::new();
    for node in module.global_declarations.iter().chain(&module.module_body) {
        collect_names(node, &mut names);
    }
    let mut unread: Vec<_> = module.functions.iter().collect();
    while let Some(called) = unread.iter().position(|item| names.contains(&item.name)) {
        for node in &unread.swap_remove(called).body {
            collect_names(node, &mut names);
        }
    }
    DEPLOYMENT_VALUES.iter().any(|name| names.contains(*name))
}

/// Why no network can load `module`, if that is certain.
pub(crate) fn load_failure(module: ModuleIr) -> Option<String> {
    let context = deployment_context(&module);
    let mut chain = UnknownChain {
        undecided: uses_deployment_values(&module),
        ..UnknownChain::default()
    };
    let error = VmInstance::new_with_host(module, context, &mut chain).err()?;
    (!chain.undecided).then(|| error.to_string())
}
