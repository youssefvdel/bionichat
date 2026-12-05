//! The dead-secret counter: what the page shows, and the one row a minute the
//! window's poll writes.
//!
//! The flush is the window's job. A headless run has no poll, keeps the count in
//! memory and writes no row (REQ-07). These tests stand in for that poll.

use super::*;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::HeaderMap;
use serde_json::Value;

fn state_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join("bionichat-tests")
        .join(format!("counter-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("state dir");
    dir
}

/// Pretend the last row was written more than a minute ago. `since` is a
/// monotonic `Instant`, so this is the only way to reach the minute rule without
/// sleeping for it — and it is exactly the state a later poll sees.
fn age_the_row(hub: &Hub) {
    hub.wrong_secret
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .since = std::time::Instant::now() - std::time::Duration::from_secs(120);
}

fn rows(path: &Path) -> Vec<Value> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

#[tokio::test]
async fn both_routes_count_a_wrong_secret_and_one_row_a_minute_carries_the_delta() {
    let dir = state_dir("delta");
    let activity = dir.join("activity.jsonl");
    let hub = Hub::new(dir.join("registry.json"), 0, None);
    hub.attach_activity_store(activity.clone());
    let hub = hub.with_token("0".repeat(64));

    // The two handlers, not the counter: a bare `/mcp` while armed and a
    // guarded route with the wrong secret are the only things that count.
    for _ in 0..2 {
        let response =
            crate::hub::http::post_mcp_bare(State(hub.clone()), HeaderMap::new(), Bytes::new())
                .await;
        assert_eq!(response.status(), axum::http::StatusCode::NOT_FOUND);
    }
    let response = crate::hub::http::post_mcp_guarded(
        State(hub.clone()),
        axum::extract::Path("wrong".to_string()),
        HeaderMap::new(),
        Bytes::new(),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::NOT_FOUND);
    // A correct secret never counts, and is never refused.
    assert!(hub.token_matches(&"0".repeat(64)));

    assert_eq!(
        hub.wrong_secret_row().as_deref(),
        Some("3 wrong secret attempts"),
        "the page row counts every attempt"
    );

    age_the_row(&hub);
    hub.flush_wrong_secret();
    let written = rows(&activity);
    assert_eq!(written.len(), 1, "one row for three attempts: {written:?}");
    assert_eq!(written[0]["server"], "hub");
    assert_eq!(written[0]["tool"], "link");
    assert_eq!(written[0]["status"], "error");
    assert_eq!(written[0]["duration_ms"], 0);
    assert_eq!(written[0]["result"], "3 requests with a dead secret");
    assert_eq!(written[0]["arguments"], Value::Null);

    // A second poll inside the same minute writes nothing.
    hub.flush_wrong_secret();
    assert_eq!(rows(&activity).len(), 1, "one row a minute, not one a poll");
}

#[test]
fn a_write_that_fails_keeps_the_delta_for_the_next_tick() {
    let dir = state_dir("failed");
    let hub = Hub::new(dir.join("registry.json"), 0, None);
    // A parent that does not exist: the append cannot land.
    hub.attach_activity_store(dir.join("missing").join("activity.jsonl"));
    let hub = hub.with_token("0".repeat(64));
    hub.count_dead_secret();
    hub.count_dead_secret();

    age_the_row(&hub);
    hub.flush_wrong_secret();

    assert!(
        hub.activity().is_empty(),
        "a row that could not be written is not shown as written"
    );
    assert_eq!(
        hub.wrong_secret_row().as_deref(),
        Some("2 wrong secret attempts"),
        "the count is not reset by a failed write"
    );

    // The store comes back: the row carries everything counted so far, not only
    // what arrived after the failure.
    let activity = dir.join("activity.jsonl");
    hub.attach_activity_store(activity.clone());
    age_the_row(&hub);
    hub.flush_wrong_secret();

    let written = rows(&activity);
    assert_eq!(written.len(), 1, "{written:?}");
    assert_eq!(written[0]["result"], "2 requests with a dead secret");
}
