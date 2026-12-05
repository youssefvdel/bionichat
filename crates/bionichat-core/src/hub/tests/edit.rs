//! Tests

use super::*;
use serde_json::json;

#[tokio::test]
async fn edit_roundtrip() {
    let hub = test_hub("edit");

    // Real clients list before calling: that warms the hub's name map.
    let (_, warm) = hub
        .handle_rpc(json!({"jsonrpc":"2.0","id":0,"method":"tools/list"}))
        .await;
    assert!(warm.expect("warm list").get("error").is_none());
    hub.registry_mut_allow("core", "write");
    hub.registry_mut_allow("core", "edit");
    hub.registry_mut_allow("core", "read");
    let (_, wrote) = hub
        .handle_rpc(json!({
            "jsonrpc":"2.0","id":2,"method":"tools/call",
            "params":{"name":"core_write","arguments":{"path":"edit-me.txt","content":"line one\nline two\n"}}
        }))
        .await;
    assert!(wrote.expect("write body").get("error").is_none());
    // ambiguous without replaceAll
    let (_, vague) = hub
        .handle_rpc(json!({
            "jsonrpc":"2.0","id":3,"method":"tools/call",
            "params":{"name":"core_edit","arguments":{"path":"edit-me.txt","oldString":"line","newString":"row"}}
        }))
        .await;
    let vague = vague.expect("vague body");
    assert!(
        vague
            .pointer("/result/content/0/text")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|text| text.contains("matches 2 times")),
        "ambiguous edit must refuse: {vague}"
    );
    // exact single match works
    let (_, edited) = hub
        .handle_rpc(json!({
            "jsonrpc":"2.0","id":4,"method":"tools/call",
            "params":{"name":"core_edit","arguments":{"path":"edit-me.txt","oldString":"line two","newString":"row two"}}
        }))
        .await;
    let edited = edited.expect("edited body");
    assert!(
        edited
            .pointer("/result/content/0/text")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|text| text.contains("replaced 1 occurrence")),
        "exact edit must succeed: {edited}"
    );
    let (_, read) = hub
        .handle_rpc(json!({
            "jsonrpc":"2.0","id":5,"method":"tools/call",
            "params":{"name":"core_read","arguments":{"path":"edit-me.txt"}}
        }))
        .await;
    let read = read.expect("read body");
    assert!(
        read.pointer("/result/content/0/text")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|text| text.contains("2: row two")),
        "edit must persist numbered: {read}"
    );
}
