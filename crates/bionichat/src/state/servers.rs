//! The registry as the Servers page reads it.
//!
//! The page needs three things per server that no single hub call returns: the
//! spec, the tools it can be asked for, and the decision in force for each of
//! them. Resolving them here, once per poll, keeps the page a pure function of
//! the state and keeps `registry.json` the only source.

use std::collections::BTreeMap;

use bionichat_core::Decision;

/// One registry server as the Servers page draws it.
pub(crate) struct ServerInfo {
    pub(crate) spec: bionichat_core::ServerSpec,
    pub(crate) tools: Vec<(String, Decision)>,
    /// Why the last tool listing failed. `None` means it worked.
    pub(crate) error: Option<String>,
}

impl ServerInfo {
    /// Every registered server, read through the hub's own API.
    ///
    /// A tool is known two ways: the registry already holds a decision for it
    /// (`prepare` seeds `core__bash`, `core__write` and `core__edit`, Settings
    /// writes the rest), or the hub learned it from a `tools/list` this run.
    /// Both are listed, so the page has policy rows before a client asks.
    pub(crate) fn all(hub: &bionichat_core::Hub) -> Vec<ServerInfo> {
        let registry = hub.registry();
        registry
            .servers
            .iter()
            .map(|spec| ServerInfo {
                spec: spec.clone(),
                tools: known_tools(&registry.policies, &spec.name, hub.tools_of(&spec.name)),
                error: hub.tools_error(&spec.name),
            })
            .collect()
    }

    /// A stamp that changes when anything the page draws changes, so the poll
    /// repaints after a policy write or a server's first listing.
    pub(crate) fn stamp(&self) -> String {
        format!("{:?}{:?}", self.spec, self.tools)
    }
}

/// The tools one server is known to have, sorted by name.
///
/// The registry's `policies` keys are `server__tool` and are the durable list:
/// a server name never contains `__` (the hub splits there), so the first
/// `__` alone separates owner from tool. A tool the hub learned at runtime
/// joins that list; if it has no stored decision it takes the policy engine's
/// default, because that is what a call to it would be judged by.
fn known_tools(
    policies: &BTreeMap<String, Decision>,
    server: &str,
    listed: Vec<String>,
) -> Vec<(String, Decision)> {
    let mut tools: BTreeMap<String, Decision> = policies
        .iter()
        .filter_map(|(key, decision)| {
            let (owner, tool) = key.split_once("__")?;
            if owner != server {
                return None;
            }
            Some((tool.to_string(), *decision))
        })
        .collect();
    for tool in listed {
        let decision = policies
            .get(&bionichat_core::policy::key(server, &tool))
            .copied()
            .unwrap_or(Decision::Allow);
        tools.insert(tool, decision);
    }
    tools.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_policies_name_the_tools_before_a_client_asks() {
        let mut policies = BTreeMap::new();
        policies.insert("core__bash".into(), Decision::Deny);
        policies.insert("core__write".into(), Decision::Allow);
        policies.insert("notes__search".into(), Decision::Allow);
        assert_eq!(
            known_tools(&policies, "core", Vec::new()),
            vec![
                ("bash".to_string(), Decision::Deny),
                ("write".to_string(), Decision::Allow),
            ]
        );
    }

    #[test]
    fn runtime_tools_join_the_registry_list_without_duplicates() {
        let mut policies = BTreeMap::new();
        policies.insert("core__bash".into(), Decision::Deny);
        assert_eq!(
            known_tools(&policies, "core", vec!["read".into(), "bash".into()]),
            vec![
                ("bash".to_string(), Decision::Deny),
                ("read".to_string(), Decision::Allow),
            ]
        );
    }
}
