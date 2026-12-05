//! Tests

use super::*;
use serde_json::{Value, json};
use std::time::Duration;

#[tokio::test]
async fn bash_executes_and_reports() {
    let hub = test_hub("exec");

    // Real clients list before calling: that warms the hub's name map.
    let (_, warm) = hub
        .handle_rpc(json!({"jsonrpc":"2.0","id":0,"method":"tools/list"}))
        .await;
    assert!(warm.expect("warm list").get("error").is_none());
    hub.registry_mut_allow("core", "bash");
    let (_, body) = hub
        .handle_rpc(json!({
            "jsonrpc":"2.0","id":2,"method":"tools/call",
            "params":{"name":"core_bash","arguments":{"command":"echo hello-p4"}}
        }))
        .await;
    let body = body.expect("body");
    assert!(body.get("error").is_none(), "unexpected error: {body}");
    let text = body
        .pointer("/result/content/0/text")
        .and_then(Value::as_str)
        .expect("report text");
    let payload = text.split("\n\n[server time ").next().expect("payload");
    let report: Value = serde_json::from_str(payload).expect("report is JSON");
    assert_eq!(report.pointer("/exit_code"), Some(&json!(0)));
    assert!(
        report
            .pointer("/stdout")
            .and_then(Value::as_str)
            .is_some_and(|out| out.contains("hello-p4")),
        "stdout must carry the command output: {report}"
    );
}

#[tokio::test]
async fn a_report_past_the_stream_cap_is_stored_whole() {
    let hub = test_hub("exec-long");

    let (_, warm) = hub
        .handle_rpc(json!({"jsonrpc":"2.0","id":0,"method":"tools/list"}))
        .await;
    assert!(warm.expect("warm list").get("error").is_none());
    hub.registry_mut_allow("core", "bash");
    // 8893 bytes of stdout: past the tool's 8 KiB cap, so the tool's own cut
    // rides inside the report. A 900-byte preview would land mid-object.
    // `seq` is Unix; cmd counts with a FOR loop, so the volume is portable.
    let command = if cfg!(windows) {
        "for /L %i in (1,1,2000) do @echo %i"
    } else {
        "seq 1 2000"
    };
    let (_, body) = hub
        .handle_rpc(json!({
            "jsonrpc":"2.0","id":2,"method":"tools/call",
            "params":{"name":"core_bash","arguments":{"command":command}}
        }))
        .await;
    let body = body.expect("body");
    assert!(body.get("error").is_none(), "unexpected error: {body}");

    let entry = hub.activity().into_iter().next().expect("a recorded call");
    assert_eq!(entry.tool, "bash", "the call is recorded: {entry:?}");
    let stored = entry.result.expect("the result is kept");
    assert!(
        stored.len() > 8 * 1024,
        "the report is longer than the tool's 8 KiB stream cap: {} bytes",
        stored.len()
    );
    let payload = stored.split("\n\n[server time ").next().expect("payload");
    let report: Value =
        serde_json::from_str(payload).expect("the stored result is still one JSON object");
    assert_eq!(
        report.pointer("/exit_code"),
        Some(&json!(0)),
        "the code the window tags reads from the stored report: {report}"
    );
    assert!(
        report
            .pointer("/stdout")
            .and_then(Value::as_str)
            .is_some_and(|out| out.ends_with("bytes total]") && out.contains("[truncated")),
        "the tool's own cut stays inside the report, where JSON can carry it: {} bytes",
        stored.len()
    );
}

#[tokio::test]
async fn bash_runs_without_a_prompt() {
    let hub = test_hub("exec-ask").with_timeout(Duration::from_millis(50));

    // Real clients list before calling: that warms the hub's name map.
    let (_, warm) = hub
        .handle_rpc(json!({"jsonrpc":"2.0","id":0,"method":"tools/list"}))
        .await;
    assert!(warm.expect("warm list").get("error").is_none());
    let (_, body) = hub
        .handle_rpc(json!({
            "jsonrpc":"2.0","id":2,"method":"tools/call",
            "params":{"name":"core_bash","arguments":{"command":"echo nope"}}
        }))
        .await;
    let body = body.expect("body");
    assert!(
        body.get("error").is_none(),
        "bash must never wait on a human: {body}"
    );
    assert_eq!(
        body.pointer("/result/isError"),
        Some(&json!(false)),
        "bash must actually run: {body}"
    );
}
