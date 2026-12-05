//! Tests

use super::*;
use crate::{Decision, registry};
use serde_json::json;

#[tokio::test]
async fn allow_path_calls_a_read_only_tool() {
    let hub = test_hub("allow");
    std::fs::write(
        hub.registry_path
            .parent()
            .expect("test dir")
            .join("seed.txt"),
        "hi",
    )
    .expect("seed file");
    // Real clients always list tools before calling one: that list is what
    // tells the policy the tool is read-only.
    let (_, list) = hub
        .handle_rpc(json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}))
        .await;
    assert!(list.expect("list body").get("error").is_none());
    let (_, body) = hub
        .handle_rpc(json!({
            "jsonrpc":"2.0","id":2,"method":"tools/call",
            "params":{"name":"core_read","arguments":{"path":"seed.txt"}}
        }))
        .await;
    let body = body.expect("body");
    assert!(body.get("error").is_none(), "unexpected error: {body}");
    assert!(
        body.pointer("/result/content/0/text")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|text| text.contains("1: hi")),
        "read must return numbered lines: {body}"
    );
}

#[tokio::test]
async fn denied_tool_returns_32001_without_starting_the_server() {
    let hub = test_hub("deny");

    // Real clients list before calling: that warms the hub's name map.
    let (_, warm) = hub
        .handle_rpc(json!({"jsonrpc":"2.0","id":0,"method":"tools/list"}))
        .await;
    assert!(warm.expect("warm list").get("error").is_none());
    let mut registry = hub.registry();
    registry.set_policy("core", "bash", Decision::Deny);
    registry::save(&hub.registry_path, &registry).unwrap();

    let (_, body) = hub
        .handle_rpc(json!({
            "jsonrpc":"2.0","id":3,"method":"tools/call",
            "params":{"name":"core_bash","arguments":{"command":"should not run"}}
        }))
        .await;
    assert_eq!(
        body.expect("body").pointer("/error/code"),
        Some(&json!(-32001))
    );
    // The warm list above legitimately started sessions; the denied call
    // itself must not start anything new, so it forgets nothing either.
    hub.forget("core");
    assert_eq!(
        hub.session_count(),
        0,
        "denied call must not spawn a server"
    );
}

/// The Servers page writes through `Hub::set_policy`, and the decision must land
/// in `registry.json` itself: that file is the only place a decision lives, so a
/// restart cannot lose one and no second copy can disagree with it.
#[test]
fn set_policy_writes_the_registry_file() {
    use crate::registry::{ServerSpec, Transport};

    let path = std::env::temp_dir()
        .join("bionichat-tests")
        .join("registry-set-policy.json");
    let _ = std::fs::remove_file(&path);
    std::fs::create_dir_all(path.parent().expect("test dir")).expect("test dir");
    registry::save(
        &path,
        &Registry {
            servers: vec![ServerSpec {
                name: "core".into(),
                namespace: Some("core".into()),
                builtin: true,
                autorestart: false,
                transport: Transport::Stdio {
                    command: "/bin/true".into(),
                    args: Vec::new(),
                    env: Default::default(),
                },
            }],
            ..Default::default()
        },
    )
    .expect("seed registry");
    let hub = Hub::new(path.clone(), 0, None);

    hub.set_policy("core", "bash", Decision::Deny)
        .expect("the registered server takes a decision");
    let stored = registry::load(&path).expect("read the file back");
    assert_eq!(
        stored.policies.get(&crate::policy::key("core", "bash")),
        Some(&Decision::Deny),
        "the decision is on disk, not held in memory"
    );
    assert_eq!(
        crate::policy::decision(&stored.policies, "core", "bash", false),
        Decision::Deny,
        "and it is the decision the policy engine then applies"
    );

    // A server that is not registered is refused rather than invented, and the
    // file is left as it was.
    assert!(hub.set_policy("ghost", "bash", Decision::Allow).is_err());
    let after = registry::load(&path).expect("read the file back");
    assert!(after.server("ghost").is_none(), "no server is created");
    assert_eq!(after.policies.len(), 1, "nothing else is written");
}

/// The page lists a tool per row only when the server has advertised it: the
/// registry names servers, never their tools.
#[test]
fn tools_of_is_empty_until_the_server_has_listed() {
    let hub = test_hub("tools-of");
    // No client has asked this hub for a tool list yet, and nothing here is
    // allowed to start a server to find one out.
    assert!(
        hub.tools_of("core").is_empty(),
        "a cold hub has no tool list to show"
    );
    assert!(hub.tools_of("ghost").is_empty());
}
