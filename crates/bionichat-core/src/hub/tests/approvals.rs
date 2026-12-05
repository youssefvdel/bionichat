//! Tests

use super::*;
use crate::{Decision, registry};
use serde_json::{Value, json};
use std::time::Duration;

#[tokio::test]
async fn ask_without_an_answer_times_out_with_32002() {
    let hub = test_hub("ask").with_timeout(Duration::from_millis(150));

    // Real clients list before calling: that warms the hub's name map.
    let (_, warm) = hub
        .handle_rpc(json!({"jsonrpc":"2.0","id":0,"method":"tools/list"}))
        .await;
    assert!(warm.expect("warm list").get("error").is_none());
    let mut registry = hub.registry();
    registry.set_policy("core", "write", Decision::Ask);
    registry::save(&hub.registry_path, &registry).unwrap();

    let (_, body) = hub
        .handle_rpc(json!({
            "jsonrpc":"2.0","id":4,"method":"tools/call",
            "params":{"name":"core_write","arguments":{"path":"deny-me.txt","content":"x"}}
        }))
        .await;
    assert_eq!(
        body.expect("body").pointer("/error/code"),
        Some(&json!(-32002))
    );
}

#[tokio::test]
async fn session_grant_skips_later_prompts() {
    let hub = test_hub("session").with_timeout(Duration::from_secs(5));
    let (_, warm) = hub
        .handle_rpc(json!({"jsonrpc":"2.0","id":0,"method":"tools/list"}))
        .await;
    assert!(warm.expect("warm list").get("error").is_none());
    let mut registry = hub.registry();
    registry.set_policy("core", "write", Decision::Ask);
    registry::save(&hub.registry_path, &registry).unwrap();
    let call = || {
        let hub = hub.clone();
        async move {
            hub.handle_rpc(json!({
                "jsonrpc":"2.0","id":7,"method":"tools/call",
                "params":{"name":"core_write","arguments":{"path":"session.txt","content":"x"}}
            }))
            .await
        }
    };

    // First call prompts; the dashboard grants it until restart.
    let task = tokio::spawn(call());
    let id = loop {
        if let Some(view) = hub.pending().first() {
            break view.id;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert!(hub.resolve_session(id));
    let (_, first) = task.await.expect("task");
    assert!(first.expect("body").get("error").is_none());

    // Second call sails through with no new prompt.
    let (_, second) = call().await;
    let second = second.expect("second body");
    assert!(
        second.get("error").is_none(),
        "session grant must hold: {second}"
    );
    assert!(hub.pending().is_empty(), "no second prompt allowed");
}

#[tokio::test]
async fn answered_prompt_runs_the_tool() {
    let hub = test_hub("approve").with_timeout(Duration::from_secs(5));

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
                "jsonrpc":"2.0","id":5,"method":"tools/call",
                "params":{"name":"core_write","arguments":{"path":"deny-me.txt","content":"x"}}
            }))
            .await
        })
    };

    // wait for the prompt to register, then approve it
    let id = loop {
        if let Some(view) = hub.pending().first() {
            break view.id;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert!(hub.resolve(id, true));

    let (_, body) = task.await.expect("task");
    let body = body.expect("body");
    assert!(body.get("error").is_none(), "unexpected error: {body}");
    assert!(
        body.pointer("/result/content/0/text")
            .and_then(Value::as_str)
            .is_some_and(|text| text.contains("wrote 1 bytes")),
        "approved write must succeed: {body}"
    );
}
