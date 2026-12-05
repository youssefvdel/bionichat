//! Tests

use super::*;
use crate::{Decision, registry};
use axum::http::StatusCode;
use serde_json::json;
use std::time::Duration;

#[tokio::test]
async fn public_handshake_leads_with_machine_context() {
    let hub = Hub::new(std::env::temp_dir().join("bionichat-context-empty.json"), 0, None);
    let (_, body) = hub.handle_rpc(json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize"
    })).await;
    let body = body.expect("handshake");
    let instructions = body["result"]["instructions"].as_str().expect("instructions");
    let prefix: String = instructions.chars().take(512).collect();
    assert!(prefix.contains(std::env::consts::OS), "{prefix}");
    assert!(prefix.contains(std::env::consts::ARCH), "{prefix}");
    assert!(prefix.contains(if cfg!(windows) { "cmd.exe /C" } else { "sh -c" }), "{prefix}");
}

#[tokio::test]
async fn denied_prompt_returns_32001() {
    let hub = test_hub("prompt-deny").with_timeout(Duration::from_secs(5));

    // Real clients list before calling: that warms the hub's name map.
    let (_, warm) = hub
        .handle_rpc(json!({"jsonrpc":"2.0","id":0,"method":"tools/list"}))
        .await;
    assert!(warm.expect("warm list").get("error").is_none());
    let mut registry = hub.registry();
    registry.set_policy("core", "write", Decision::Ask);
    registry::save(&hub.registry_path, &registry).unwrap();

    let task = {
        let hub = hub.clone();
        tokio::spawn(async move {
            hub.handle_rpc(json!({
                "jsonrpc":"2.0","id":6,"method":"tools/call",
                "params":{"name":"core_write","arguments":{"path":"deny-me.txt","content":"x"}}
            }))
            .await
        })
    };

    let id = loop {
        if let Some(view) = hub.pending().first() {
            break view.id;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert!(hub.resolve(id, false));

    let (_, body) = task.await.expect("task");
    assert_eq!(
        body.expect("body").pointer("/error/code"),
        Some(&json!(-32001))
    );
}

#[tokio::test]
async fn unknown_method_returns_32601() {
    let hub = test_hub("unknown");

    // Real clients list before calling: that warms the hub's name map.
    let (_, warm) = hub
        .handle_rpc(json!({"jsonrpc":"2.0","id":0,"method":"tools/list"}))
        .await;
    assert!(warm.expect("warm list").get("error").is_none());
    let (_, body) = hub
        .handle_rpc(json!({"jsonrpc":"2.0","id":7,"method":"resources/list"}))
        .await;
    assert_eq!(
        body.expect("body").pointer("/error/code"),
        Some(&json!(-32601))
    );
}

#[tokio::test]
async fn notifications_are_accepted_without_a_body() {
    let hub = test_hub("notify");

    // Real clients list before calling: that warms the hub's name map.
    let (_, warm) = hub
        .handle_rpc(json!({"jsonrpc":"2.0","id":0,"method":"tools/list"}))
        .await;
    assert!(warm.expect("warm list").get("error").is_none());
    let (status, body) = hub
        .handle_rpc(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert!(body.is_none());
}

#[tokio::test]
async fn unknown_tool_name_returns_32602() {
    let hub = test_hub("badtool");

    // Real clients list before calling: that warms the hub's name map.
    let (_, warm) = hub
        .handle_rpc(json!({"jsonrpc":"2.0","id":0,"method":"tools/list"}))
        .await;
    assert!(warm.expect("warm list").get("error").is_none());
    let (_, body) = hub
        .handle_rpc(json!({
            "jsonrpc":"2.0","id":8,"method":"tools/call",
            "params":{"name":"nope__missing","arguments":{}}
        }))
        .await;
    assert_eq!(
        body.expect("body").pointer("/error/code"),
        Some(&json!(-32602))
    );
}
