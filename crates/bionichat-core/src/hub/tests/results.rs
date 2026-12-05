//! Tests

use super::*;
use rmcp::{
    ErrorData as McpError, RoleServer, ServerHandler, ServiceExt,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, Implementation, ListToolsResult,
        PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
    },
    service::RequestContext,
};
use serde_json::{Value, json};

/// A probe server served in this process over an in-memory pipe: one tool that
/// fails without saying why (`isError: true`, no content at all). A child
/// process is not needed to prove what the hub keeps of that answer.
#[derive(Clone, Copy)]
struct EmptyError;

impl ServerHandler for EmptyError {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("empty-error", "0"))
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        Ok(ListToolsResult::with_all_items(vec![Tool::new(
            "empty_error",
            "Fails without saying why: no content at all.",
            serde_json::Map::new(),
        )]))
    }

    async fn call_tool(
        &self,
        _request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        Ok(CallToolResult::error(Vec::new()).into())
    }
}

/// The hub routes to the probe by its registry entry, and the session map
/// already holds the in-process connection, so no child is ever spawned.
async fn probe_hub(label: &str) -> (Arc<Hub>, crate::mcp::Client) {
    let hub = test_hub(label);
    {
        let mut registry = hub.registry();
        registry.servers.push(crate::registry::ServerSpec {
            name: "probe".into(),
            namespace: Some("probe".into()),
            builtin: false,
            autorestart: false,
            transport: crate::registry::Transport::Stdio {
                command: "empty-error-probe".into(),
                args: Vec::new(),
                env: Default::default(),
            },
        });
        registry.set_policy("probe", "empty_error", crate::Decision::Allow);
        crate::registry::save(&hub.registry_path, &registry).expect("write test registry");
    }
    let (server_io, client_io) = tokio::io::duplex(4096);
    tokio::spawn(async move {
        if let Ok(served) = EmptyError.serve(server_io).await {
            let _ = served.waiting().await;
        }
    });
    let client = ().serve(client_io).await.expect("connect the probe");
    (hub, client)
}

#[tokio::test]
async fn an_error_answer_with_no_content_records_no_text() {
    let (hub, client) = probe_hub("empty-error").await;
    hub.sessions().insert("probe".into(), Arc::new(client));

    // Real clients list first: that is what puts `empty_error` in the route map.
    let (_, warm) = hub
        .handle_rpc(json!({"jsonrpc":"2.0","id":0,"method":"tools/list"}))
        .await;
    assert!(
        warm.expect("warm list").get("error").is_none(),
        "the probe must be reachable"
    );
    let (_, body) = hub
        .handle_rpc(json!({
            "jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":"probe_empty_error","arguments":{}}
        }))
        .await;
    let body = body.expect("call body");
    assert!(
        body.get("error").is_none(),
        "a tool-level failure is a result, not a transport error: {body}"
    );
    assert_eq!(
        body.pointer("/result/isError"),
        Some(&json!(true)),
        "the tool answered with an error: {body}"
    );
    // The wire still carries the hub's clock, so a remote agent knows when it
    // observed the answer; the history is where that clock must not become the
    // tool's reason.
    let text = body
        .pointer("/result/content/0/text")
        .and_then(Value::as_str)
        .expect("the stamp rides on the wire");
    assert!(
        text.starts_with("[server time "),
        "an empty answer is stamped, not left bare: {text:?}"
    );
    let entry = hub.activity().into_iter().next().expect("a recorded call");
    assert_eq!(
        entry.status, "error",
        "an isError answer is recorded as one: {entry:?}"
    );
    assert_eq!(
        entry.result, None,
        "an answer with no content keeps no text: the stamp is the hub's, not the tool's"
    );
}

#[tokio::test]
async fn every_result_carries_server_time() {
    let hub = test_hub("time");
    hub.registry_mut_allow("core", "bash");
    let (_, list) = hub
        .handle_rpc(json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}))
        .await;
    assert!(list.expect("list body").get("error").is_none());
    let (_, body) = hub
        .handle_rpc(json!({
            "jsonrpc":"2.0","id":2,"method":"tools/call",
            "params":{"name":"core_bash","arguments":{"command":"echo timed"}}
        }))
        .await;
    let body = body.expect("call body");
    assert!(body.get("error").is_none(), "unexpected error: {body}");
    let texts: Vec<&str> = body
        .pointer("/result/content")
        .and_then(serde_json::Value::as_array)
        .expect("content array")
        .iter()
        .filter_map(|block| block.get("text").and_then(serde_json::Value::as_str))
        .collect();
    assert_eq!(
        texts.len(),
        1,
        "the stamp rides inside the payload block, so clients that render one block still see the output: {body}"
    );
    let stamp = texts.last().expect("payload block");
    let tail = stamp
        .rsplit_once("\n\n")
        .map(|(_, tail)| tail)
        .expect("payload and stamp are separated by a blank line");
    assert!(
        tail.starts_with("[server time ") && tail.contains(" (local) = ") && tail.ends_with(']'),
        "block must end with the server-time stamp, got: {tail}"
    );
}

#[tokio::test]
async fn a_tool_that_answers_with_an_error_is_recorded_as_one() {
    let hub = test_hub("result-error");

    let (_, warm) = hub
        .handle_rpc(json!({"jsonrpc":"2.0","id":0,"method":"tools/list"}))
        .await;
    assert!(warm.expect("warm list").get("error").is_none());
    hub.registry_mut_allow("core", "write");
    hub.registry_mut_allow("core", "edit");
    // A real tool-level failure: `fs` `edit` refuses an edit that replaces a
    // string with itself, and says why. The request was valid; the work was not
    // done, and the answer's `isError` is the only thing that says so.
    let (_, body) = hub
        .handle_rpc(json!({
            "jsonrpc":"2.0","id":2,"method":"tools/call",
            "params":{"name":"core_edit","arguments":{
                "path":"untouched.txt","oldString":"const ROW: f32 = 28.0;","newString":"const ROW: f32 = 28.0;"
            }}
        }))
        .await;
    let body = body.expect("body");
    assert_eq!(
        body.pointer("/result/isError"),
        Some(&json!(true)),
        "the tool answered with an error: {body}"
    );
    let entry = hub.activity().into_iter().next().expect("a recorded call");
    assert_eq!(
        entry.status, "error",
        "a failed tool call is recorded as one, not as a success: {entry:?}"
    );
    let kept = entry.result.expect("the text is kept, not dropped");
    assert!(
        kept.contains("identical"),
        "the reason the call failed reaches the row: {kept:?}"
    );

    // The other direction, so a hub that recorded everything `error` could not
    // pass: a call that worked is still `ok`.
    let (_, written) = hub
        .handle_rpc(json!({
            "jsonrpc":"2.0","id":3,"method":"tools/call",
            "params":{"name":"core_write","arguments":{"path":"ok.txt","content":"done"}}
        }))
        .await;
    let written = written.expect("write body");
    assert_eq!(written.pointer("/result/isError"), Some(&json!(false)));
    let entry = hub
        .activity()
        .into_iter()
        .next()
        .expect("the write's record");
    assert_eq!(
        entry.status, "ok",
        "a write that happened is `ok`: {entry:?}"
    );
}

#[tokio::test]
async fn initialize_says_it_connects_the_user_pc() {
    let hub = test_hub("serverinfo");
    let (_, body) = hub
        .handle_rpc(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"t","version":"0"}}}))
        .await;
    let body = body.expect("init body");
    let info = body.pointer("/result/serverInfo").expect("serverInfo");
    let description = info
        .pointer("/description")
        .and_then(Value::as_str)
        .expect("server description");
    assert!(
        description.contains("user's own computer"),
        "description must name the user's PC: {description}"
    );
    assert!(
        info.pointer("/title").and_then(Value::as_str).is_some(),
        "server title"
    );
}

#[tokio::test]
async fn image_results_publish_a_fetchable_link() {
    let hub = test_hub("image-link");
    hub.set_public_url(Some("https://example.test".to_string()));
    // 1x1 transparent PNG.
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
    let path = std::env::temp_dir().join("bionichat-tests").join("dot.png");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    {
        use base64::Engine as _;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(png)
            .unwrap();
        std::fs::write(&path, bytes).unwrap();
    }
    let (_, body) = hub
        .handle_rpc(json!({
            "jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":"core_read","arguments":{"path": path.to_string_lossy()}}
        }))
        .await;
    let body = body.expect("read body");
    let content = body.pointer("/result/content").expect("content");
    assert_eq!(
        content.pointer("/0/type").and_then(Value::as_str),
        Some("image"),
        "image must stay first: {content}"
    );
    let text = content
        .pointer("/1/text")
        .and_then(Value::as_str)
        .expect("text block after the image");
    let link = text
        .lines()
        .find(|line| line.starts_with("Image URL: "))
        .expect("image URL line");
    let url = link.trim_start_matches("Image URL: ");
    assert!(url.starts_with("https://example.test/files/"), "{url}");
    let token = url
        .trim_start_matches("https://example.test/files/")
        .split('/')
        .next()
        .expect("token");
    let (mime, data) = hub.published_image(token).expect("published image");
    assert_eq!(mime, "image/png");
    assert_eq!(data, png);
}
