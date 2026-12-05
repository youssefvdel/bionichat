//! Tests

use super::*;
use serde_json::json;

#[tokio::test]
async fn write_read_roundtrip() {
    let hub = test_hub("write");

    // Real clients list before calling: that warms the hub's name map.
    let (_, warm) = hub
        .handle_rpc(json!({"jsonrpc":"2.0","id":0,"method":"tools/list"}))
        .await;
    assert!(warm.expect("warm list").get("error").is_none());
    hub.registry_mut_allow("core", "write");
    hub.registry_mut_allow("core", "read");
    let (_, body) = hub
        .handle_rpc(json!({
            "jsonrpc":"2.0","id":2,"method":"tools/call",
            "params":{"name":"core_write","arguments":{"path":"note.txt","content":"hi p4"}}
        }))
        .await;
    let body = body.expect("body");
    assert!(body.get("error").is_none(), "unexpected error: {body}");
    let (_, read) = hub
        .handle_rpc(json!({
            "jsonrpc":"2.0","id":3,"method":"tools/call",
            "params":{"name":"core_read","arguments":{"path":"note.txt"}}
        }))
        .await;
    let read = read.expect("read body");
    assert!(
        read.pointer("/result/content/0/text")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|text| text.contains("1: hi p4")),
        "written file must read back numbered: {read}"
    );
}
