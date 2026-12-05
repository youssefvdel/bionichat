//! The HTTP edge: four small asset routes, and the one MCP route that answers
//! a JSON-RPC request.
//!
//! This is the only place a request's identity is read. A request that echoes
//! a session id runs scoped to that chat; a tombstoned id answers 404 before
//! any scoped work starts.
//!
//! With OAuth enforcement on, `/mcp` reads `Authorization: Bearer` first: a
//! bad token is a 401 before any JSON is parsed, and a token without the scope
//! a method needs is a 403. The legacy `/s/<secret>/mcp` route is untouched:
//! the secret in its path is its own credential.

use std::sync::Arc;

use axum::{
    Json,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use super::{CHAT, FAVICON, Hub, LOGO_PNG, LOGO_PNG_512, LOGO_SVG};
use crate::hub::request_log::{redact_path, redact_secret};
use crate::oauth::{Grant, Scope};

pub(super) async fn get_file(
    State(hub): State<Arc<Hub>>,
    axum::extract::Path((token, _name)): axum::extract::Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    use base64::Engine as _;
    if hub.require_auth() {
        match bearer_grant(&hub, &headers) {
            Ok(Some(grant)) if grant.allows(Scope::Read) => {}
            Ok(Some(_)) => return insufficient_scope(&hub, Scope::Read),
            Ok(None) => return unauthorized(&hub, None, "a bearer token is required"),
            Err(()) => {
                return unauthorized(
                    &hub,
                    Some("invalid_token"),
                    "the bearer token is invalid, expired or revoked",
                );
            }
        }
    }
    let Some((mime, data)) = hub.published_image(&token) else {
        return (StatusCode::NOT_FOUND, "no such image\n").into_response();
    };
    match base64::engine::general_purpose::STANDARD.decode(data) {
        Ok(bytes) => (
            StatusCode::OK,
            [(axum::http::header::CONTENT_TYPE, mime)],
            bytes,
        )
            .into_response(),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "image is not valid base64\n",
        )
            .into_response(),
    }
}

pub(super) async fn post_mcp_guarded(
    State(hub): State<Arc<Hub>>,
    axum::extract::Path(token): axum::extract::Path<String>,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if !hub.token_matches(&token) {
        hub.count_dead_secret();
        return not_found().await;
    }
    post_mcp_with(State(hub), headers, body, None).await
}

/// The bare `/mcp` route, decided per request.
///
/// While a secret or a public URL exists it is a live hole: a pasted tunnel URL
/// is `bash` on this machine. Only the unarmed, unpublished hub serves it, which
/// is the case a test build and a local-only run are. Once OAuth is required,
/// the bearer is the way in and the legacy rules stop applying.
pub(super) async fn post_mcp_bare(
    State(hub): State<Arc<Hub>>,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    match bearer_grant(&hub, &headers) {
        Ok(Some(grant)) => post_mcp_with(State(hub), headers, body, Some(grant)).await,
        Ok(None) => {
            if hub.require_auth() {
                return unauthorized(&hub, None, "a bearer token is required");
            }
            if hub.token().is_some() || hub.public_url().is_some() {
                hub.count_dead_secret();
                return not_found().await;
            }
            post_mcp_with(State(hub), headers, body, None).await
        }
        Err(()) => unauthorized(
            &hub,
            Some("invalid_token"),
            "the bearer token is invalid, expired or revoked",
        ),
    }
}

/// What the tunnel's readiness probe asks for. A GET, answered locally: it says
/// the process is up, nothing about the path secret, so it can be published.
pub(super) async fn health() -> &'static str {
    "ok"
}

pub(super) async fn not_found() -> Response {
    StatusCode::NOT_FOUND.into_response()
}

pub(super) async fn serve_logo_png() -> Response {
    (
        StatusCode::OK,
        [(axum::http::header::CONTENT_TYPE, "image/png")],
        LOGO_PNG,
    )
        .into_response()
}

pub(super) async fn serve_logo_png_512() -> Response {
    (
        StatusCode::OK,
        [(axum::http::header::CONTENT_TYPE, "image/png")],
        LOGO_PNG_512,
    )
        .into_response()
}

pub(super) async fn serve_favicon() -> Response {
    (
        StatusCode::OK,
        [(axum::http::header::CONTENT_TYPE, "image/x-icon")],
        FAVICON,
    )
        .into_response()
}

pub(super) async fn serve_logo() -> Response {
    (
        StatusCode::OK,
        [(axum::http::header::CONTENT_TYPE, "image/svg+xml")],
        LOGO_SVG,
    )
        .into_response()
}

/// The unauthenticated entry point the hub tests drive directly; the routes
/// pick a grant first and call [`post_mcp_with`].
#[cfg(test)]
pub(super) async fn post_mcp(
    State(hub): State<Arc<Hub>>,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    post_mcp_with(State(hub), headers, body, None).await
}

async fn post_mcp_with(
    State(hub): State<Arc<Hub>>,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
    grant: Option<Grant>,
) -> Response {
    let parsed = serde_json::from_slice::<Value>(&body);
    if let Ok(peek) = &parsed {
        // Client identity, for one purpose: telling a Gemini call from a curl
        // call in the log. We store nothing from it.
        let h = |name: &str| {
            headers
                .get(name)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("-")
                .to_string()
        };
        eprintln!(
            "mcp <- {} ({} bytes) sid={} ua={}",
            peek.get("method").and_then(Value::as_str).unwrap_or("-"),
            body.len(),
            h("mcp-session-id"),
            h("user-agent")
        );
        // Header names only, plus the three values that might name a chat
        // later. Never a value for `authorization`, `cookie` or `x-goog-api-key`.
        // A referer can carry the whole link, so it is scrubbed like the log.
        if peek.get("method").and_then(Value::as_str) == Some("initialize") {
            let secret = hub.token().unwrap_or_default();
            let names: Vec<&str> = headers.keys().map(|name| name.as_str()).collect();
            let mut line = format!("mcp headers: {}", names.join(","));
            for name in ["referer", "origin", "x-request-id"] {
                if let Some(value) = headers.get(name).and_then(|v| v.to_str().ok()) {
                    line.push_str(&format!(
                        " {name}={}",
                        redact_secret(&redact_path(value), &secret)
                    ));
                }
            }
            eprintln!("{line}");
        }
    }
    let Ok(payload) = parsed else {
        let body = json!({
            "jsonrpc": "2.0",
            "id": Value::Null,
            "error": { "code": -32700, "message": "Parse error" }
        });
        return (StatusCode::BAD_REQUEST, Json(body)).into_response();
    };
    if let Some(grant) = &grant {
        let needed = needed_scope(&hub, &payload);
        if !grant.allows(needed) {
            return insufficient_scope(&hub, needed);
        }
    }

    // A tombstoned id answers 404 here, before any scoped work: the delete is
    // final, and a client holding the old id must handshake again.
    if let Some(sid) = headers.get("mcp-session-id").and_then(|v| v.to_str().ok())
        && hub.is_deleted(sid)
    {
        return not_found().await;
    }
    let (sid, issued) = resolve_session(&hub, &headers, &payload, grant.as_ref());
    let (status, body) = match sid {
        Some(sid) => CHAT.scope(sid, hub.handle_rpc(payload)).await,
        None => hub.handle_rpc(payload).await,
    };
    let mut response = match body {
        Some(body) => (status, Json(body)).into_response(),
        None => status.into_response(),
    };
    if let Some(sid) = issued
        && let Ok(value) = axum::http::HeaderValue::from_str(&sid)
    {
        response.headers_mut().insert(
            axum::http::header::HeaderName::from_static("mcp-session-id"),
            value,
        );
    }
    response
}

/// The scope a JSON-RPC payload needs. `tools/call` is the only method that
/// can change the machine; everything else only reads or pings.
fn needed_scope(hub: &Hub, payload: &Value) -> Scope {
    let method = payload.get("method").and_then(Value::as_str);
    if method != Some("tools/call") {
        return Scope::List;
    }
    let name = payload
        .pointer("/params/name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if hub.tool_is_read_only(name) {
        Scope::Read
    } else {
        Scope::Write
    }
}

/// The bearer value, when the header names the Bearer scheme (case-insensitive).
fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    scheme
        .eq_ignore_ascii_case("bearer")
        .then(|| token.trim())
        .filter(|token| !token.is_empty())
}

/// `Ok(None)` when no bearer was presented; `Err` when one was and it is dead.
fn bearer_grant(hub: &Hub, headers: &HeaderMap) -> Result<Option<Grant>, ()> {
    match bearer_token(headers) {
        None => Ok(None),
        Some(raw) => hub.oauth.verify_bearer(raw).map(Some).ok_or(()),
    }
}

/// RFC 6750 §3: the challenge that sends a client to the metadata document.
fn challenge(hub: &Hub, extra: &str) -> HeaderValue {
    let value = format!(
        "Bearer realm=\"bionichat\", resource_metadata=\"{}/.well-known/oauth-protected-resource\"{extra}",
        hub.base_url()
    );
    HeaderValue::from_str(&value)
        .unwrap_or_else(|_| HeaderValue::from_static("Bearer realm=\"bionichat\""))
}

fn unauthorized(hub: &Hub, error: Option<&str>, description: &str) -> Response {
    let extra = error
        .map(|error| format!(", error=\"{error}\", error_description=\"{description}\""))
        .unwrap_or_default();
    (
        StatusCode::UNAUTHORIZED,
        [(header::WWW_AUTHENTICATE, challenge(hub, &extra))],
        "unauthorized\n",
    )
        .into_response()
}

fn insufficient_scope(hub: &Hub, needed: Scope) -> Response {
    let extra = format!(
        ", error=\"insufficient_scope\", error_description=\"this call needs the {} scope\", scope=\"{}\"",
        needed.as_str(),
        needed.as_str()
    );
    (
        StatusCode::FORBIDDEN,
        [(header::WWW_AUTHENTICATE, challenge(hub, &extra))],
        Json(json!({
            "error": "insufficient_scope",
            "error_description": format!("this call needs the {} scope", needed.as_str()),
        })),
    )
        .into_response()
}

/// The chat a request belongs to, and the id to echo back on `initialize`.
///
/// A session id must be known before `initialize` is answered, so the response
/// can carry it. The client echoes it back on every later request; that echo is
/// the only thing that tells one Gemini chat from another. A tombstoned id
/// never reaches here: the caller answers 404 first.
fn resolve_session(
    hub: &Hub,
    headers: &axum::http::HeaderMap,
    payload: &Value,
    grant: Option<&Grant>,
) -> (Option<String>, Option<String>) {
    let user_agent = headers.get("user-agent").and_then(|v| v.to_str().ok());
    let incoming = headers
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let openai_sid = headers
        .get("x-openai-session")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let client_name = payload
        .get("params")
        .and_then(|p| p.get("clientInfo"))
        .and_then(|c| c.get("name"))
        .and_then(Value::as_str);
    let is_initialize = payload.get("method").and_then(Value::as_str) == Some("initialize");
    // An id the hub never minted names no visit: create it here, so a call is
    // never counted against a ghost row the sidebar cannot show.
    if let Some(sid) = &incoming
        && hub.client_session(sid).is_none()
    {
        let display = if is_initialize {
            stateless_identity(client_name, user_agent).1
        } else {
            ua_display(user_agent).to_string()
        };
        hub.ensure_client_session(sid.clone(), display);
    }
    let mut minted = false;
    let issued = is_initialize.then(|| {
        // A live id already names the chat: reuse it, never mint a second
        // session for the same conversation.
        if let Some(sid) = &incoming
            && hub.client_session(sid).is_some()
        {
            return sid.clone();
        }
        minted = true;
        match &openai_sid {
            Some(sid) => hub
                .ensure_client_session(sid.clone(), stateless_identity(client_name, user_agent).1),
            // A client that keeps the id it is given keeps its chats apart, so
            // each `initialize` mints a fresh id and two chats never merge. A
            // client that re-initializes on every call (Gemini) must share one
            // identity id, or every call becomes a session.
            None => {
                let (key, display) = stateless_identity(client_name, user_agent);
                if matches!(key.as_str(), "gemini" | "anonymous") {
                    hub.ensure_client_session(format!("client/{key}"), display)
                } else {
                    hub.open_client_session(display)
                }
            }
        }
    });
    if minted && let Some(sid) = &issued {
        eprintln!("mcp session minted: {sid}");
    }
    let sid = incoming.or_else(|| {
        let sid = openai_sid?;
        if hub.client_session(&sid).is_some() {
            Some(sid)
        } else {
            // A deleted id gets the replacement minted for it, never a
            // resurrected session under the old id.
            Some(hub.ensure_client_session(sid, stateless_identity(client_name, user_agent).1))
        }
    });
    // Which client opened this visit. The id, not the name: a rename must not
    // rewrite history, and the row resolves the name when it is drawn.
    if let (Some(sid), Some(grant)) = (sid.as_ref(), grant) {
        hub.tag_session_grant(sid, &grant.client_id);
    }
    (sid, issued)
}

/// A stateless client's identity, as `(key, display name)`.
///
/// A stateless client sends no session id, so it cannot tell one chat from
/// another: every call lands in the one session named by this key.
///
/// The table below is the whole list of clients we know. Anything else is
/// `Anonymous` by design, until it is added here — a client name we do not
/// recognise must not become a session of its own, or every odd name would
/// open a logoless row.
///
/// Gemini re-initializes on every call, and its SDK reports `clientInfo.name`
/// as `"mcp"` or `"Gemini"`; a generic name over a Google user agent is that
/// same client, so it resolves to the one `gemini` key.
pub(super) fn stateless_identity(name: Option<&str>, user_agent: Option<&str>) -> (String, String) {
    let name = name.unwrap_or("").trim().to_ascii_lowercase();
    let ua = user_agent.unwrap_or("").to_ascii_lowercase();
    let known = if name.contains("claude") || name.starts_with("anthropic") {
        Some(("claude", "Claude"))
    } else if name.contains("gemini") {
        Some(("gemini", "Gemini"))
    } else if name.contains("chatgpt") || name.contains("openai") || name.contains("gpt") {
        Some(("chatgpt", "ChatGPT"))
    } else if name.contains("opencode") {
        Some(("opencode", "OpenCode"))
    } else if matches!(name.as_str(), "" | "mcp" | "unknown" | "none") && ua.contains("google") {
        Some(("gemini", "Gemini"))
    } else {
        None
    };
    match known {
        Some((key, display)) => (key.to_string(), display.to_string()),
        None => ("anonymous".to_string(), "Anonymous".to_string()),
    }
}

/// The display name a user agent alone earns, for a call with no `clientInfo`.
fn ua_display(user_agent: Option<&str>) -> &'static str {
    let ua = user_agent.unwrap_or("").to_ascii_lowercase();
    if ua.contains("claude") || ua.contains("anthropic") {
        "Claude"
    } else if ua.contains("google") {
        "Gemini"
    } else if ua.contains("openai") || ua.contains("gpt") || ua.contains("chatgpt") {
        "ChatGPT"
    } else if ua.contains("opencode") {
        "OpenCode"
    } else {
        "Anonymous"
    }
}
