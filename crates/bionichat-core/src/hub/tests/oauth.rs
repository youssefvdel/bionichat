//! OAuth 2.1 over a real socket: the discovery documents, the code + PKCE
//! flow, and the bearer gate on `/mcp`.
//!
//! These drive `router()` behind a listener rather than calling handlers, so a
//! test that claims "unauthenticated /mcp is a 401" proves the route a client
//! actually reaches, header and all. Requests are hand-built because this
//! crate's reqwest has no `json`/`form`/`query` features; nothing here needs
//! percent-encoding, since no value carries `&` or `=`.

use super::*;
use serde_json::{Value, json};

/// The secret the legacy route is armed with.
const SECRET: &str = "1111111111111111111111111111111111111111111111111111111111111111";
/// The RFC 7636 Appendix B verifier and its challenge.
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
const REDIRECT: &str = "https://client.example.test/callback";

fn state_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join("bionichat-tests")
        .join(format!("oauth-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("state dir");
    dir
}

/// A hub with a token store and a public URL, as a tunnelled install has.
fn oauth_hub(label: &str) -> Arc<Hub> {
    let dir = state_dir(label);
    let hub = Hub::new(dir.join("registry.json"), 0, None);
    hub.attach_oauth_store(dir.join("oauth.json"));
    hub.set_public_url(Some("https://example.test".to_string()));
    hub
}

fn ping_body() -> &'static str {
    r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#
}

/// `k=v&k=v`, as a form body or a query string.
fn pairs(values: &[(&str, &str)]) -> String {
    values
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("&")
}

fn post_form(url: &str, values: &[(&str, &str)]) -> reqwest::RequestBuilder {
    client()
        .post(url)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(pairs(values))
}

async fn json_of(response: reqwest::Response) -> Value {
    let text = response.text().await.expect("body");
    serde_json::from_str(&text).expect("json")
}

async fn register(base: &str) -> String {
    let body = json!({
        "client_name": "Test Client",
        "redirect_uris": [REDIRECT],
        "token_endpoint_auth_method": "none"
    })
    .to_string();
    let response = client()
        .post(format!("{base}/register"))
        .header("content-type", "application/json")
        .body(body)
        .send()
        .await
        .expect("register");
    assert_eq!(response.status(), 201, "dynamic registration");
    let body = json_of(response).await;
    body["client_id"].as_str().expect("client_id").to_string()
}

/// The whole browser half: the consent page renders, the approve POST redirects
/// with a code, and the code comes back.
async fn authorize(base: &str, client_id: &str, scope: &str) -> String {
    let requested = [
        ("response_type", "code"),
        ("client_id", client_id),
        ("redirect_uri", REDIRECT),
        ("code_challenge", CHALLENGE),
        ("code_challenge_method", "S256"),
        ("scope", scope),
        ("state", "state-1"),
    ];
    let page = client()
        .get(format!("{base}/authorize?{}", pairs(&requested)))
        .send()
        .await
        .expect("consent page");
    assert_eq!(page.status(), 200, "the consent page renders");
    let html = page.text().await.expect("html");
    assert!(
        html.contains("value=\"allow\""),
        "there is an approve control"
    );

    let approved = [
        ("response_type", "code"),
        ("decision", "allow"),
        ("client_id", client_id),
        ("redirect_uri", REDIRECT),
        ("code_challenge", CHALLENGE),
        ("code_challenge_method", "S256"),
        ("state", "state-1"),
        ("scope", scope),
        ("scope_list", "on"),
        ("scope_read", "on"),
        ("scope_write", "on"),
    ];
    let response = post_form(&format!("{base}/authorize"), &approved)
        .send()
        .await
        .expect("approve");
    assert_eq!(response.status(), 303, "approval redirects");
    let location = response
        .headers()
        .get("location")
        .expect("redirect")
        .to_str()
        .expect("ascii")
        .to_string();
    assert!(location.starts_with(REDIRECT), "{location}");
    assert!(location.contains("state=state-1"), "{location}");
    location
        .split("code=")
        .nth(1)
        .expect("a code in the redirect")
        .split('&')
        .next()
        .expect("one value")
        .to_string()
}

async fn exchange(base: &str, client_id: &str, code: &str, verifier: &str) -> reqwest::Response {
    post_form(
        &format!("{base}/token"),
        &[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("client_id", client_id),
            ("redirect_uri", REDIRECT),
            ("code_verifier", verifier),
        ],
    )
    .send()
    .await
    .expect("token")
}

/// Register, consent and exchange, returning the access token.
async fn access_token(base: &str, scope: &str) -> String {
    let client_id = register(base).await;
    let code = authorize(base, &client_id, scope).await;
    let response = exchange(base, &client_id, &code, VERIFIER).await;
    assert_eq!(response.status(), 200, "the exchange succeeds");
    json_of(response).await["access_token"]
        .as_str()
        .expect("access token")
        .to_string()
}

async fn mcp(base: &str, bearer: Option<&str>) -> reqwest::Response {
    let mut request = client()
        .post(format!("{base}/mcp"))
        .header("content-type", "application/json")
        .body(ping_body());
    if let Some(token) = bearer {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    request.send().await.expect("mcp")
}

fn challenge_header(response: &reqwest::Response) -> String {
    response
        .headers()
        .get("www-authenticate")
        .expect("WWW-Authenticate is present")
        .to_str()
        .expect("ascii")
        .to_string()
}

#[tokio::test]
async fn unauthenticated_mcp_answers_401_with_the_metadata_challenge() {
    let hub = oauth_hub("unauth");
    hub.set_require_auth(true).expect("enforcement persists");
    let base = listen(&hub).await;

    let response = mcp(&base, None).await;

    assert_eq!(response.status(), 401, "no bearer, no call");
    let header = challenge_header(&response);
    assert!(header.starts_with("Bearer realm=\"bionichat\""), "{header}");
    assert!(
        header.contains(
            "resource_metadata=\"https://example.test/.well-known/oauth-protected-resource\""
        ),
        "{header}"
    );
}

#[tokio::test]
async fn a_valid_bearer_reaches_the_hub() {
    let hub = oauth_hub("valid");
    hub.set_require_auth(true).expect("enforcement persists");
    let base = listen(&hub).await;
    let token = access_token(&base, "mcp:list").await;

    let response = mcp(&base, Some(&token)).await;

    assert_eq!(response.status(), 200, "the token opens the route");
    let body = json_of(response).await;
    assert_eq!(body["result"], json!({}), "a real ping answer");
}

#[tokio::test]
async fn a_revoked_token_is_rejected_on_the_next_call() {
    let hub = oauth_hub("revoked");
    hub.set_require_auth(true).expect("enforcement persists");
    let base = listen(&hub).await;
    let token = access_token(&base, "mcp:list").await;
    assert_eq!(mcp(&base, Some(&token)).await.status(), 200);

    let revoke = post_form(&format!("{base}/revoke"), &[("token", token.as_str())])
        .send()
        .await
        .expect("revoke");
    assert_eq!(revoke.status(), 200, "RFC 7009 answers 200");

    let after = mcp(&base, Some(&token)).await;
    assert_eq!(after.status(), 401, "revoke is immediate");
    assert!(
        challenge_header(&after).contains("error=\"invalid_token\""),
        "the challenge names the failure"
    );
}

#[tokio::test]
async fn a_wrong_code_verifier_fails_the_exchange() {
    let hub = oauth_hub("pkce");
    let base = listen(&hub).await;
    let client_id = register(&base).await;
    let code = authorize(&base, &client_id, "mcp:list").await;

    let wrong = exchange(
        &base,
        &client_id,
        &code,
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    )
    .await;
    assert_eq!(wrong.status(), 400, "S256 mismatch is refused");
    let body = json_of(wrong).await;
    assert_eq!(body["error"], "invalid_grant");
}

#[tokio::test]
async fn a_missing_verifier_fails_the_exchange() {
    let hub = oauth_hub("no-verifier");
    let base = listen(&hub).await;
    let client_id = register(&base).await;
    let code = authorize(&base, &client_id, "mcp:list").await;

    let response = post_form(
        &format!("{base}/token"),
        &[
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("client_id", client_id.as_str()),
            ("redirect_uri", REDIRECT),
        ],
    )
    .send()
    .await
    .expect("token");
    assert_eq!(response.status(), 400, "no verifier, no token");
}

#[tokio::test]
async fn plain_pkce_is_refused_at_the_authorization_endpoint() {
    let hub = oauth_hub("plain");
    let base = listen(&hub).await;
    let client_id = register(&base).await;

    let query = pairs(&[
        ("response_type", "code"),
        ("client_id", client_id.as_str()),
        ("redirect_uri", REDIRECT),
        ("code_challenge", VERIFIER),
        ("code_challenge_method", "plain"),
    ]);
    let response = client()
        .get(format!("{base}/authorize?{query}"))
        .send()
        .await
        .expect("authorize");
    assert_eq!(response.status(), 400);
    let text = response.text().await.expect("body");
    assert!(text.contains("S256"), "{text}");
}

#[tokio::test]
async fn a_token_without_the_call_scope_is_a_403() {
    let hub = oauth_hub("scope");
    hub.set_require_auth(true).expect("enforcement persists");
    let base = listen(&hub).await;
    let token = access_token(&base, "mcp:list").await;

    let response = client()
        .post(format!("{base}/mcp"))
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"core_bash","arguments":{"command":"true"}}}"#,
        )
        .send()
        .await
        .expect("call");
    assert_eq!(response.status(), 403, "list scope cannot call a tool");
    let header = challenge_header(&response);
    assert!(header.contains("insufficient_scope"), "{header}");
    assert!(header.contains("mcp:call:write"), "{header}");
}

#[tokio::test]
async fn the_legacy_path_secret_route_still_works() {
    let hub = oauth_hub("legacy");
    hub.set_require_auth(true).expect("enforcement persists");
    let hub = hub.with_token(SECRET.to_string());
    let base = listen(&hub).await;

    let good = client()
        .post(format!("{base}/s/{SECRET}/mcp"))
        .header("content-type", "application/json")
        .body(ping_body())
        .send()
        .await
        .expect("legacy");
    assert_eq!(good.status(), 200, "the old link is its own credential");

    let wrong = client()
        .post(format!("{base}/s/wrong/mcp"))
        .header("content-type", "application/json")
        .body(ping_body())
        .send()
        .await
        .expect("legacy");
    assert_eq!(wrong.status(), 404);
}

#[tokio::test]
async fn the_metadata_documents_name_the_endpoints() {
    let hub = oauth_hub("metadata");
    let base = listen(&hub).await;

    let resource = json_of(
        client()
            .get(format!("{base}/.well-known/oauth-protected-resource"))
            .send()
            .await
            .expect("resource metadata"),
    )
    .await;
    assert_eq!(resource["resource"], "https://example.test/mcp");
    assert_eq!(resource["authorization_servers"][0], "https://example.test");
    assert_eq!(resource["scopes_supported"][2], "mcp:call:write");

    let server = json_of(
        client()
            .get(format!("{base}/.well-known/oauth-authorization-server"))
            .send()
            .await
            .expect("as metadata"),
    )
    .await;
    assert_eq!(server["issuer"], "https://example.test");
    assert_eq!(server["token_endpoint"], "https://example.test/token");
    assert_eq!(server["revocation_endpoint"], "https://example.test/revoke");
    assert_eq!(
        server["registration_endpoint"],
        "https://example.test/register"
    );
    assert_eq!(server["code_challenge_methods_supported"], json!(["S256"]));
}

#[tokio::test]
async fn a_published_image_needs_a_read_token_when_auth_is_on() {
    let hub = oauth_hub("files");
    hub.set_require_auth(true).expect("enforcement persists");
    let base = listen(&hub).await;
    let token = access_token(&base, "mcp:call:read").await;
    let mut result = json!({
        "content": [{"type": "image", "data": "aGVsbG8=", "mimeType": "image/png"}]
    });
    hub.publish_images(&mut result, "read");
    let path = published_path(&result);

    let anonymous = client()
        .get(format!("{base}{path}"))
        .send()
        .await
        .expect("image");
    assert_eq!(anonymous.status(), 401, "an image is a resource too");

    let allowed = client()
        .get(format!("{base}{path}"))
        .header("authorization", format!("Bearer {token}"))
        .send()
        .await
        .expect("image");
    assert_eq!(allowed.status(), 200, "read scope fetches the image");
}

#[tokio::test]
async fn a_refresh_token_rotates_and_the_old_one_dies() {
    let hub = oauth_hub("refresh");
    let base = listen(&hub).await;
    let client_id = register(&base).await;
    let code = authorize(&base, &client_id, "mcp:list").await;
    let body = json_of(exchange(&base, &client_id, &code, VERIFIER).await).await;
    let refresh = body["refresh_token"].as_str().expect("refresh").to_string();

    let rotated = post_form(
        &format!("{base}/token"),
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh.as_str()),
            ("client_id", client_id.as_str()),
        ],
    )
    .send()
    .await
    .expect("refresh");
    assert_eq!(rotated.status(), 200, "the first rotation works");

    let reused = post_form(
        &format!("{base}/token"),
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh.as_str()),
            ("client_id", client_id.as_str()),
        ],
    )
    .send()
    .await
    .expect("reuse");
    assert_eq!(reused.status(), 400, "reuse is refused");
}
