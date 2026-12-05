//! The public surface over a real socket: the armed route answers, the bare one
//! does not, and a rotation closes the old path and every image link with it.
//!
//! These go through `router()` and a listener rather than calling the handlers,
//! because the question is which route a request lands on and what that route
//! decides per request — neither is visible from a direct call.

use super::*;
use serde_json::json;

/// The secret a test arms. Never a real one: 64 hex characters, all zero.
const SECRET: &str = "0000000000000000000000000000000000000000000000000000000000000000";

fn state_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join("bionichat-tests")
        .join(format!("access-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("state dir");
    dir
}

/// A hub with a credential store attached but nothing listening yet.
fn armed_hub(label: &str) -> Arc<Hub> {
    let dir = state_dir(label);
    let hub = Hub::new(dir.join("registry.json"), 0, None);
    hub.attach_access_store(dir.join("access.json"));
    hub.with_token(SECRET.to_string())
}

async fn ping(url: String) -> u16 {
    client()
        .post(url)
        .header("content-type", "application/json")
        .body(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#)
        .send()
        .await
        .expect("send")
        .status()
        .as_u16()
}

async fn get(url: String) -> u16 {
    client()
        .get(url)
        .send()
        .await
        .expect("send")
        .status()
        .as_u16()
}

#[tokio::test]
async fn the_armed_route_is_the_only_way_in() {
    let hub = armed_hub("armed");
    let base = listen(&hub).await;

    assert_eq!(
        ping(format!("{base}/s/{SECRET}/mcp")).await,
        200,
        "the armed URL works"
    );
    assert_eq!(
        ping(format!("{base}/s/wrong/mcp")).await,
        404,
        "a wrong secret"
    );
    assert_eq!(
        ping(format!("{base}/mcp")).await,
        404,
        "the bare route is closed"
    );
    assert_eq!(ping(format!("{base}/s//mcp")).await, 404, "no empty secret");
    assert_eq!(
        get(format!("{base}/healthz")).await,
        200,
        "the readiness route"
    );
}

#[tokio::test]
async fn a_published_hub_with_no_secret_refuses_every_route_that_carries_one() {
    // The dangerous pair: no secret, but a public URL exists. The old
    // `token_matches` answered `true` here, which published both the bare route
    // and any `/s/<anything>/mcp` path.
    let dir = state_dir("published");
    let hub = Hub::new(dir.join("registry.json"), 0, None);
    hub.set_public_url(Some("https://example.test".to_string()));
    let base = listen(&hub).await;

    assert_eq!(ping(format!("{base}/mcp")).await, 404);
    assert_eq!(
        ping(format!("{base}/s/{SECRET}/mcp")).await,
        404,
        "a published hub with no secret must arm nothing, not everything"
    );
}

#[tokio::test]
async fn a_local_unpublished_hub_still_serves_the_bare_route() {
    // The one case the bare route is for: nothing armed, nothing public.
    let dir = state_dir("local");
    let hub = Hub::new(dir.join("registry.json"), 0, None);
    let base = listen(&hub).await;

    assert_eq!(ping(format!("{base}/mcp")).await, 200);
}

#[tokio::test]
async fn rotation_kills_the_old_path_and_every_image_link() {
    let hub = armed_hub("rotate");
    let base = listen(&hub).await;
    // One published image, kept the way a tool result keeps it.
    let mut result = json!({
        "content": [{"type": "image", "data": "aGVsbG8=", "mimeType": "image/png"}]
    });
    hub.publish_images(&mut result, "read");
    let image = published_path(&result);
    assert_eq!(
        get(format!("{base}{image}")).await,
        200,
        "the image answers"
    );

    let new = hub.rotate_secret().expect("rotation saves");

    assert_ne!(new, SECRET, "a rotation mints a new value");
    assert_eq!(
        ping(format!("{base}/s/{SECRET}/mcp")).await,
        404,
        "old path is dead"
    );
    assert_eq!(
        ping(format!("{base}/s/{new}/mcp")).await,
        200,
        "new path answers"
    );
    assert_eq!(
        get(format!("{base}{image}")).await,
        404,
        "the image token died with it"
    );
}

#[test]
fn a_rotation_whose_store_refuses_the_write_leaves_the_old_secret_live() {
    let dir = state_dir("refuse");
    let hub = Hub::new(dir.join("registry.json"), 0, None);
    // A parent that does not exist: the temp file cannot be created there.
    hub.attach_access_store(dir.join("missing").join("access.json"));
    let hub = hub.with_token(SECRET.to_string());

    let error = hub.rotate_secret().expect_err("the store refuses");

    assert!(error.contains("access.json"), "{error}");
    assert_eq!(
        hub.token().as_deref(),
        Some(SECRET),
        "the old secret is still live"
    );
}
