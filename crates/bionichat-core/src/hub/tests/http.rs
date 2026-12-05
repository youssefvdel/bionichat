//! The MCP edge: which session an `initialize` lands in.
//!
//! Gemini re-initializes on every call and sends no session id, so the edge,
//! not the client, decides whether a request opens a visit or reuses one.

use super::*;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::Response;
use serde_json::{Value, json};

/// A hub with no servers and no store: nothing here touches disk but the
/// missing registry file, which loads as the default.
fn wire_hub(label: &str) -> Arc<Hub> {
    let dir = std::env::temp_dir()
        .join("bionichat-tests")
        .join(format!("http-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("http test dir");
    Hub::new(dir.join("registry.json"), 0, None)
}

fn initialize(client: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18",
            "clientInfo": {"name": client, "version": "1.0.0"}
        }
    })
}

async fn post(hub: &Arc<Hub>, headers: &[(&str, &str)], body: Value) -> Response {
    let mut map = HeaderMap::new();
    for (name, value) in headers {
        map.insert(
            HeaderName::from_bytes(name.as_bytes()).expect("header name"),
            HeaderValue::from_str(value).expect("header value"),
        );
    }
    crate::hub::http::post_mcp(State(hub.clone()), map, Bytes::from(body.to_string())).await
}

fn session_id_of(response: &Response) -> Option<String> {
    response
        .headers()
        .get("mcp-session-id")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}

#[tokio::test]
async fn stateless_initialize_keeps_one_session_per_identity() {
    let hub = wire_hub("stateless");
    let google = [
        ("user-agent", "Google"),
        ("content-type", "application/json"),
    ];

    // The two names Gemini's SDK has sent: both are the same client.
    let first = post(&hub, &google, initialize("mcp")).await;
    let second = post(&hub, &google, initialize("Gemini")).await;

    let one = session_id_of(&first).expect("first initialize carries a session id");
    let two = session_id_of(&second).expect("second initialize carries a session id");
    assert_eq!(
        one, two,
        "a stateless client keeps one session, not one per call"
    );

    let visits = hub.visits();
    assert_eq!(
        visits.len(),
        1,
        "one visit, not one per initialize: {visits:?}"
    );
    assert_eq!(
        visits[0].client, "Gemini",
        "the display name drives the logo"
    );
}

#[tokio::test]
async fn claude_opens_a_fresh_session_per_initialize() {
    let hub = wire_hub("claude-chats");
    let claude = [
        ("user-agent", "Claude-User"),
        ("content-type", "application/json"),
    ];

    let first = post(&hub, &claude, initialize("claude-ai")).await;
    let second = post(&hub, &claude, initialize("claude-ai")).await;

    let one = session_id_of(&first).expect("first initialize carries a session id");
    let two = session_id_of(&second).expect("second initialize carries a session id");
    assert_ne!(
        one, two,
        "each Claude chat mints its own id, not one shared id"
    );

    let visits = hub.visits();
    assert_eq!(visits.len(), 2, "two chats, two rows: {visits:?}");
    for sid in [&one, &two] {
        let visit = visits
            .iter()
            .find(|visit| &visit.sid == sid)
            .expect("the minted visit is listed");
        assert_eq!(visit.client, "Claude", "the display name drives the logo");
    }
}

#[tokio::test]
async fn gemini_reinitializing_keeps_one_session() {
    let hub = wire_hub("gemini-reinit");
    let google = [
        ("user-agent", "Google"),
        ("content-type", "application/json"),
    ];

    // Gemini sends `initialize` before every call; each one must land in the
    // same visit, not open a new one.
    let first = post(&hub, &google, initialize("Gemini")).await;
    let second = post(&hub, &google, initialize("Gemini")).await;

    let one = session_id_of(&first).expect("first initialize carries a session id");
    let two = session_id_of(&second).expect("second initialize carries a session id");
    assert_eq!(
        one, two,
        "Gemini keeps one identity id across re-initializes"
    );
    assert_eq!(hub.visits().len(), 1, "one visit, not one per call");
}

#[tokio::test]
async fn initialize_with_a_live_session_id_is_reused() {
    let hub = wire_hub("reuse");
    let live = hub.open_client_session("Gemini".into());

    let response = post(
        &hub,
        &[("mcp-session-id", live.as_str()), ("user-agent", "Google")],
        initialize("Gemini"),
    )
    .await;

    assert_eq!(
        session_id_of(&response).as_deref(),
        Some(live.as_str()),
        "the same id comes back, not a new one"
    );
    assert_eq!(hub.visits().len(), 1, "no second visit was minted");
}

#[tokio::test]
async fn unknown_session_id_opens_the_visit_it_names() {
    let hub = test_hub("ghost");
    hub.registry_mut_allow("core", "bash");
    let (_, list) = hub
        .handle_rpc(json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}))
        .await;
    assert!(list.expect("list body").get("error").is_none());

    let response = post(
        &hub,
        &[
            ("mcp-session-id", "client/anthropic/claudeai"),
            ("user-agent", "Claude-User"),
        ],
        json!({
            "jsonrpc":"2.0","id":2,"method":"tools/call",
            "params":{"name":"core_bash","arguments":{"command":"true"}}
        }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let visits = hub.visits();
    assert_eq!(visits.len(), 1, "one visit for the echoed id: {visits:?}");
    assert_eq!(visits[0].sid, "client/anthropic/claudeai");
    assert_eq!(
        visits[0].client, "Claude",
        "the user agent names the client"
    );
    assert_eq!(visits[0].calls, 1, "the call is counted, not dropped");
}

#[tokio::test]
async fn chatgpt_keeps_one_name_across_client_info_values() {
    let hub = wire_hub("chatgpt-names");
    for name in ["openai-mcp", "ChatGPT"] {
        let sid = format!("v1/{name}");
        let response = post(
            &hub,
            &[("x-openai-session", sid.as_str()), ("user-agent", "OpenAI")],
            initialize(name),
        )
        .await;
        assert_eq!(
            session_id_of(&response).as_deref(),
            Some(sid.as_str()),
            "the openai session id is echoed back"
        );
    }

    let visits = hub.visits();
    assert_eq!(visits.len(), 2, "two chats, two rows: {visits:?}");
    for visit in &visits {
        assert_eq!(
            visit.client, "ChatGPT",
            "both clientInfo names normalize to one name: {visit:?}"
        );
    }
}

#[tokio::test]
async fn tombstoned_id_still_answers_404() {
    let hub = wire_hub("tombstone");
    let gone = hub.open_client_session("Gemini".into());
    hub.delete_session(&gone).expect("delete");

    let response = post(
        &hub,
        &[("mcp-session-id", gone.as_str())],
        initialize("Gemini"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert!(hub.visits().is_empty(), "a deleted id is never resurrected");
}

#[test]
fn stateless_identity_names_known_clients_and_anonymous_for_the_rest() {
    let cases = [
        (("Anthropic/Toolbox", "Claude-User"), ("claude", "Claude")),
        (("Anthropic", "Claude-User"), ("claude", "Claude")),
        (("Gemini", "Google"), ("gemini", "Gemini")),
        (("mcp", "Google"), ("gemini", "Gemini")),
        (("ChatGPT", "OpenAI"), ("chatgpt", "ChatGPT")),
        (("OpenCode", "opencode/1.0"), ("opencode", "OpenCode")),
        (("cursor", "cursor/1.0"), ("anonymous", "Anonymous")),
        (("", "curl/8"), ("anonymous", "Anonymous")),
    ];
    for ((name, ua), (key, display)) in cases {
        assert_eq!(
            crate::hub::http::stateless_identity(Some(name), Some(ua)),
            (key.to_string(), display.to_string()),
            "client {name:?} over {ua:?}"
        );
    }
}
