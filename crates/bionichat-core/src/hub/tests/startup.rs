//! Tests

use super::*;
use crate::{Decision, registry};
use serde_json::{Value, json};

#[tokio::test]
async fn initialize_briefs_the_agent() {
    let hub = test_hub("brief");
    let (_, body) = hub
        .handle_rpc(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"t","version":"0"}}}))
        .await;
    let body = body.expect("init body");
    let instructions = body
        .pointer("/result/instructions")
        .and_then(serde_json::Value::as_str)
        .expect("instructions string");
    for phrase in [
        "bionichat",
        "full permission",
        "server time",
        "read",
        "bash",
    ] {
        assert!(
            instructions.contains(phrase),
            "briefing must say `{phrase}`: {instructions}"
        );
    }
}

#[tokio::test]
async fn bash_defaults_to_home_directory() {
    let hub = test_hub("home");
    hub.registry_mut_allow("core", "bash");
    let (_, list) = hub
        .handle_rpc(json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}))
        .await;
    assert!(list.expect("list body").get("error").is_none());
    // `pwd` is a Unix program; cmd prints the working directory with `cd`.
    let command = if cfg!(windows) { "cd" } else { "pwd" };
    let (_, body) = hub
        .handle_rpc(json!({
            "jsonrpc":"2.0","id":2,"method":"tools/call",
            "params":{"name":"core_bash","arguments":{"command":command}}
        }))
        .await;
    let body = body.expect("call body");
    assert!(body.get("error").is_none(), "unexpected error: {body}");
    // The base every tool shares, which is what `test_hub` hands the server —
    // not the account's home, which is a different directory on purpose.
    let base = std::env::temp_dir().join("bionichat-tests");
    // The report is JSON inside a JSON string, so a Windows path reaches the
    // text with its separators escaped.
    let encoded = base.display().to_string().replace('\\', "\\\\");
    assert!(
        body.pointer("/result/content/0/text")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|report| report.contains(encoded.as_str())),
        "bash must run in the shared base without a workdir: {body}"
    );
}

#[tokio::test]
async fn the_handshake_carries_the_project_rules() {
    // A client reads `initialize`, not the tool server's own handshake: the
    // rules have to be in the text the hub sends.
    let dir = std::env::temp_dir().join(format!("bionichat-agents-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("base dir");
    std::fs::write(
        dir.join("AGENTS.md"),
        "# Rules\n\nAlways write the plan first.",
    )
    .expect("rules file");

    let hub = test_hub_at("agents", dir.clone());
    let (_, body) = hub
        .handle_rpc(json!({
            "jsonrpc":"2.0","id":1,"method":"initialize",
            "params":{"clientInfo":{"name":"t","version":"1"}}
        }))
        .await;
    let text = body
        .and_then(|body| {
            body.pointer("/result/instructions")
                .and_then(serde_json::Value::as_str)
                .map(str::to_string)
        })
        .expect("instructions");
    assert!(text.contains("Always write the plan first."), "{text}");
    assert!(text.contains("AGENTS.md"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn skill_list_and_read() {
    let hub = test_hub("skill");
    let (_, list) = hub
        .handle_rpc(json!({"jsonrpc":"2.0","id":0,"method":"tools/list"}))
        .await;
    assert!(list.expect("warm list").get("error").is_none());
    let (_, listed) = hub
        .handle_rpc(json!({
            "jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":"core_skill","arguments":{"action":"list"}}
        }))
        .await;
    let text = listed
        .expect("list body")
        .pointer("/result/content/0/text")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    assert!(text.contains("bionichat"), "builtin always listed: {text}");
    assert!(text.contains("demo"), "folder skill listed: {text}");
    let (_, read) = hub
        .handle_rpc(json!({
            "jsonrpc":"2.0","id":2,"method":"tools/call",
            "params":{"name":"core_skill","arguments":{"action":"read","name":"bionichat"}}
        }))
        .await;
    let playbook = read
        .expect("read body")
        .pointer("/result/content/0/text")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    assert!(
        playbook.contains("bionichat"),
        "builtin playbook loads: {playbook}"
    );
    let (_, missing) = hub
        .handle_rpc(json!({
            "jsonrpc":"2.0","id":3,"method":"tools/call",
            "params":{"name":"core_skill","arguments":{"action":"read","name":"nope"}}
        }))
        .await;
    assert!(
        missing
            .expect("missing body")
            .pointer("/result/content/0/text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .contains("no skill named")
    );
}

#[tokio::test]
async fn activity_feed_records_calls() {
    let hub = test_hub("activity");
    let (_, list) = hub
        .handle_rpc(json!({"jsonrpc":"2.0","id":0,"method":"tools/list"}))
        .await;
    assert!(list.expect("warm list").get("error").is_none());
    let (_, body) = hub
        .handle_rpc(json!({
            "jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":"core_read","arguments":{"path":"seed.txt"}}
        }))
        .await;
    assert!(body.expect("call body").get("error").is_none());
    let feed = hub.activity();
    assert_eq!(feed.len(), 1, "one call recorded: {feed:?}");
    let entry = &feed[0];
    assert_eq!(entry.server, "core");
    assert_eq!(entry.tool, "read");
    assert_eq!(entry.status, "ok");
    assert!(!entry.time.is_empty(), "stamped with wall time");

    // A denied call lands in the feed too.
    let mut registry = hub.registry();
    registry.set_policy("core", "bash", Decision::Deny);
    registry::save(&hub.registry_path, &registry).unwrap();
    let (_, denied) = hub
        .handle_rpc(json!({
            "jsonrpc":"2.0","id":2,"method":"tools/call",
            "params":{"name":"core_bash","arguments":{"command":"nope"}}
        }))
        .await;
    assert_eq!(
        denied.expect("deny body").pointer("/error/code"),
        Some(&serde_json::json!(-32001))
    );
    let feed = hub.activity();
    assert_eq!(feed.len(), 2, "denial recorded too: {feed:?}");
    assert_eq!(feed[0].status, "denied");
    assert_eq!(feed[0].tool, "bash");
}
