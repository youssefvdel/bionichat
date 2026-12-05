//! The secret never reaches a file the app writes about the link: not the
//! request log, not the arguments, not the session title taken from them.
//!
//! A shape rule alone is not enough. A JSON-escaped body writes the slashes as
//! `\/` and a percent-encoded referer writes them as `%2F`, and the hex secret
//! survives both verbatim — so both rules run at every sink, and these tests
//! send the encoded forms on purpose.

use super::*;
use crate::hub::{CHAT, activity::CallRecord};
use axum::http::{HeaderMap, HeaderValue};
use serde_json::json;

/// 64 hex characters, never a real credential.
const SECRET: &str = "0000000000000000000000000000000000000000000000000000000000000000";

fn state_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join("bionichat-tests")
        .join(format!("redaction-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("state dir");
    dir
}

fn header(name: &str, value: &str) -> (String, HeaderValue) {
    (
        name.to_string(),
        HeaderValue::from_str(value).expect("header value"),
    )
}

#[test]
fn a_secret_in_the_path_headers_or_body_never_reaches_the_log() {
    let dir = state_dir("request");
    let hub = Hub::new(dir.join("registry.json"), 0, None);
    hub.attach_request_log(dir.join("requests.jsonl"));
    let hub = hub.with_token(SECRET.to_string());

    let mut headers = HeaderMap::new();
    for (name, value) in [
        // A browser sends the whole link back in both of these.
        header("referer", &format!("https://host/s%2F{SECRET}%2Fmcp")),
        header("origin", &format!("https://host/s/{SECRET}/mcp")),
        // Any other header can carry it in a query.
        header("x-request-id", &format!("https://host/mcp?token={SECRET}")),
    ] {
        headers.insert(
            axum::http::HeaderName::from_bytes(name.as_bytes()).expect("name"),
            value,
        );
    }
    // Two encodings of the same leak: plain, and the JSON behind `\/`.
    let body = format!(
        "{{\"url\":\"https://host/s/{SECRET}/mcp\",\"escaped\":\"https:\\/\\/host\\/s\\/{SECRET}\\/mcp\"}}"
    );

    hub.log_http(
        "POST",
        &format!("/s/{SECRET}/mcp"),
        200,
        &headers,
        body.as_bytes(),
    );

    let raw = std::fs::read_to_string(dir.join("requests.jsonl")).expect("log written");
    assert!(
        !raw.contains(SECRET),
        "the secret must not reach the request log: {raw}"
    );
    // Both rules fired, and the shape is still readable.
    let record: serde_json::Value =
        serde_json::from_str(raw.lines().next_back().expect("one line")).expect("json");
    assert_eq!(record["path"], "/s/«redacted»/mcp");
    assert!(
        record["headers"]["referer"]
            .as_str()
            .expect("referer")
            .starts_with("«redacted:"),
        "a referer is a credential header now: {}",
        record["headers"]["referer"]
    );
    assert!(
        record["headers"]["origin"]
            .as_str()
            .expect("origin")
            .starts_with("«redacted:"),
        "an origin is a credential header now: {}",
        record["headers"]["origin"]
    );
    assert!(
        record["body"]
            .as_str()
            .expect("body")
            .contains("«redacted»"),
        "the body was scrubbed, not dropped: {}",
        record["body"]
    );
}

#[tokio::test]
async fn a_command_and_the_title_taken_from_it_are_stored_redacted() {
    let dir = state_dir("activity");
    let activity = dir.join("activity.jsonl");
    let hub = Hub::new(dir.join("registry.json"), 0, None);
    hub.attach_store(dir.join("sessions.json"));
    hub.attach_activity_store(activity.clone());
    let hub = hub.with_token(SECRET.to_string());
    let sid = hub.open_client_session("t".into());
    let command = format!("curl https://host/s/{SECRET}/mcp");

    CHAT.scope(sid.clone(), async {
        hub.note(CallRecord {
            server: "core",
            tool: "bash",
            arguments: &Some(
                json!({
                    "command": command.clone(),
                    "workdir": format!("/tmp/{SECRET}"),
                })
                .as_object()
                .cloned()
                .expect("object"),
            ),
            started: std::time::Instant::now(),
            status: "ok",
            running: None,
            // The stated limit: a tool's own output is stored as it came, so a
            // client that ran `cat access.json` keeps what it printed.
            result: Some(format!("printed {SECRET} and nothing else")),
        })
        .unwrap();
    })
    .await;

    let entry = hub.activity()[0].clone();
    let arguments = serde_json::to_string(&entry.arguments).expect("arguments");
    assert!(
        !arguments.contains(SECRET),
        "the arguments carry it: {arguments}"
    );
    assert!(
        arguments.contains("«redacted»"),
        "the arguments were scrubbed, not dropped: {arguments}"
    );
    let title = hub
        .visits()
        .into_iter()
        .find(|visit| visit.sid == sid)
        .and_then(|visit| visit.title)
        .expect("a title from the command");
    assert!(!title.contains(SECRET), "the title carries it: {title}");
    // The entry on disk is the entry in memory: the same redacted arguments and
    // title, and the result exactly as the tool sent it.
    let stored = std::fs::read_to_string(&activity).expect("activity file");
    let line = stored.lines().next_back().expect("one line");
    let saved: crate::hub::ActivityEntry = serde_json::from_str(line).expect("json");
    assert_eq!(saved.arguments, entry.arguments);
    assert!(
        !serde_json::to_string(&saved.arguments)
            .expect("arguments")
            .contains(SECRET)
    );
    assert!(
        saved.result.as_deref().unwrap_or_default().contains(SECRET),
        "results stay verbatim: that is REQ-06's stated limit, not a leak"
    );
}
