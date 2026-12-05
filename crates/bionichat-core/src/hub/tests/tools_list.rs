//! Tests

use super::*;
use axum::http::StatusCode;
use serde_json::{Value, json};

#[tokio::test]
async fn tools_list_is_the_union_of_both_servers() {
    let hub = test_hub("union");
    let (status, body) = hub
        .handle_rpc(json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}))
        .await;
    assert_eq!(status, StatusCode::OK);
    let tools = body
        .expect("body")
        .pointer("/result/tools")
        .and_then(Value::as_array)
        .expect("tools array")
        .clone();
    let names: Vec<String> = tools
        .iter()
        .filter_map(|tool| tool.get("name").and_then(Value::as_str).map(str::to_string))
        .collect();
    // Built-ins keep their short names; only an added server is prefixed.
    assert_eq!(
        names,
        vec!["read", "write", "edit", "bash", "skill", "system_info"]
    );
    // The hub forwards the real schemas, so web clients know the params.
    let write_tool = tools
        .iter()
        .find(|tool| tool.get("name").and_then(Value::as_str) == Some("write"))
        .expect("write in union");
    assert_eq!(
        write_tool.pointer("/inputSchema/required"),
        Some(&json!(["path", "content"])),
        "write's required params must reach the client: {write_tool}"
    );
    let edit_tool = tools
        .iter()
        .find(|tool| tool.get("name").and_then(Value::as_str) == Some("edit"))
        .expect("edit in union");
    assert_eq!(
        edit_tool.pointer("/inputSchema/required"),
        Some(&json!(["path", "oldString", "newString"])),
        "edit's required params must reach the client: {edit_tool}"
    );
    assert!(
        write_tool.pointer("/annotations/readOnlyHint") == Some(&json!(false)),
        "write must be marked mutating: {write_tool}"
    );
    assert_eq!(
        write_tool.pointer("/policy"),
        Some(&json!("allow")),
        "write must default to allow: {write_tool}"
    );
    let bash_tool = tools
        .iter()
        .find(|tool| tool.get("name").and_then(Value::as_str) == Some("bash"))
        .expect("bash in union");
    // `command` is optional because a call may instead read or kill a job.
    assert!(
        bash_tool
            .pointer("/inputSchema/properties/command")
            .is_some()
            && bash_tool.pointer("/inputSchema/properties/job").is_some(),
        "bash must offer command and job: {bash_tool}"
    );
}

#[tokio::test]
async fn legacy_bare_names_still_resolve() {
    let hub = test_hub("alias");
    // A client connected before the prefix change keeps calling `read`.
    let (status, body) = hub
        .handle_rpc(json!({
            "jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":"read","arguments":{"path":"Cargo.toml","limit":1}}
        }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let body = body.expect("body");
    assert!(body.get("error").is_none(), "bare name must still resolve: {body}");
    // The prefixed form a client may have learned stays valid, and read-only
    // resolution knows both spellings.
    assert!(hub.tool_is_read_only("core_read"), "core_read must be read-only");
    // `system_info` only reports; a read-scope grant must be able to call it
    // and the Tools page must not ask for a decision.
    assert!(
        hub.tool_is_read_only("core_system_info"),
        "system_info must be read-only"
    );
    assert!(
        hub.tool_is_read_only("system_info"),
        "the bare name must score the same"
    );
    assert!(hub.tool_is_read_only("read"), "read must be read-only");
    assert!(!hub.tool_is_read_only("core_write"), "core_write must not be");
}

#[tokio::test]
async fn every_tool_is_known_after_one_listing() {
    // Settings › Tools draws the hub's cache. Before any client asks, the cache
    // is empty and the page shows only the policies already written — three of
    // the five built-ins. One `tools/list` fills it for the page.
    let hub = test_hub("known");
    assert!(hub.tools_of("core").is_empty(), "nothing is known before a listing");
    let _ = hub.tools_union().await;
    let mut names = hub.tools_of("core");
    names.sort();
    assert_eq!(
        names,
        vec!["bash", "edit", "read", "skill", "system_info", "write"]
    );
}
