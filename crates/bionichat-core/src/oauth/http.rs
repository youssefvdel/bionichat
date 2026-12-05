//! The authorization server's HTTP edge: metadata, registration, consent,
//! token exchange and revocation.
//!
//! Every response that can carry a secret is `no-store`. The consent page is
//! the only HTML this crate serves; Settings stays Rune.

use std::sync::Arc;

use axum::{
    Form, Json,
    extract::{Query, State},
    http::{
        HeaderMap, StatusCode,
        header::{self, HeaderValue},
    },
    response::{Html, IntoResponse, Redirect, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    CODE_TTL, Code, Hub, Issued, Scope, now, parse_scopes, pkce_ok, safe_redirect,
};

/// RFC 9728 protected-resource metadata.
pub(crate) async fn protected_resource(State(hub): State<Arc<Hub>>) -> Json<Value> {
    Json(hub.protected_resource())
}

/// RFC 8414 authorization-server metadata.
pub(crate) async fn authorization_server(State(hub): State<Arc<Hub>>) -> Json<Value> {
    Json(hub.authorization_server())
}

#[derive(Debug, Deserialize)]
pub(crate) struct RegisterRequest {
    #[serde(default)]
    client_name: String,
    #[serde(default)]
    redirect_uris: Vec<String>,
    #[serde(default)]
    token_endpoint_auth_method: String,
}

/// RFC 7591 dynamic registration. Public clients only: PKCE is the proof.
pub(crate) async fn register(
    State(hub): State<Arc<Hub>>,
    Json(request): Json<RegisterRequest>,
) -> Response {
    if request.redirect_uris.is_empty() {
        return registration_error("at least one redirect_uri is required");
    }
    if !request.token_endpoint_auth_method.is_empty()
        && request.token_endpoint_auth_method != "none"
    {
        return registration_error("only public clients (token_endpoint_auth_method=none)");
    }
    if let Some(bad) = request.redirect_uris.iter().find(|uri| !safe_redirect(uri)) {
        return registration_error(&format!("redirect_uri is not usable: {bad}"));
    }
    let client = hub
        .oauth
        .register_client(request.client_name, request.redirect_uris);
    (
        StatusCode::CREATED,
        Json(json!({
            "client_id": client.client_id,
            "client_name": client.name,
            "redirect_uris": client.redirect_uris,
            "token_endpoint_auth_method": "none",
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
        })),
    )
        .into_response()
}

fn registration_error(description: &str) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({ "error": "invalid_client_metadata", "error_description": description })),
    )
        .into_response()
}

/// The authorization request, from the query string or the consent form's
/// hidden fields. Both are re-validated the same way.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct AuthorizeQuery {
    #[serde(default)]
    response_type: String,
    #[serde(default)]
    client_id: String,
    #[serde(default)]
    redirect_uri: String,
    #[serde(default)]
    code_challenge: String,
    #[serde(default)]
    code_challenge_method: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    scope: String,
}

/// A request that passed validation: safe to redirect to and to show.
pub(crate) struct Requested {
    pub(crate) client_id: String,
    pub(crate) client_name: String,
    pub(crate) redirect_uri: String,
    pub(crate) challenge: String,
    pub(crate) scopes: Vec<Scope>,
    pub(crate) state: String,
}

fn validate(hub: &Hub, query: &AuthorizeQuery) -> Result<Requested, String> {
    if query.response_type != "code" {
        return Err("response_type must be `code`".to_string());
    }
    let client = hub
        .oauth
        .client(&query.client_id)
        .ok_or("unknown client_id; register first")?;
    if !client
        .redirect_uris
        .iter()
        .any(|uri| uri == &query.redirect_uri)
    {
        return Err("redirect_uri is not registered for this client".to_string());
    }
    if !safe_redirect(&query.redirect_uri) {
        return Err("redirect_uri must be https or loopback http".to_string());
    }
    if query.code_challenge.is_empty() {
        return Err("PKCE code_challenge is required".to_string());
    }
    if query.code_challenge_method != "S256" {
        return Err("code_challenge_method must be S256; `plain` is not accepted".to_string());
    }
    let scopes = parse_scopes(&query.scope)?;
    Ok(Requested {
        client_id: client.client_id,
        client_name: if client.name.is_empty() {
            "MCP client".to_string()
        } else {
            client.name
        },
        redirect_uri: query.redirect_uri.clone(),
        challenge: query.code_challenge.clone(),
        scopes,
        state: query.state.clone(),
    })
}

/// The browser lands here from the client. Shows what is being granted and
/// nothing else.
pub(crate) async fn authorize_get(
    State(hub): State<Arc<Hub>>,
    Query(query): Query<AuthorizeQuery>,
) -> Response {
    match validate(&hub, &query) {
        Ok(requested) => Html(consent_page(&requested, &query.scope)).into_response(),
        Err(description) => (
            StatusCode::BAD_REQUEST,
            format!("Authorization request refused: {description}\n"),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct AuthorizeForm {
    #[serde(default)]
    response_type: String,
    #[serde(default)]
    decision: String,
    #[serde(default)]
    client_id: String,
    #[serde(default)]
    redirect_uri: String,
    #[serde(default)]
    code_challenge: String,
    #[serde(default)]
    code_challenge_method: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    scope: String,
    #[serde(default)]
    scope_list: String,
    #[serde(default)]
    scope_read: String,
    #[serde(default)]
    scope_write: String,
}

impl AuthorizeForm {
    fn query(&self) -> AuthorizeQuery {
        AuthorizeQuery {
            response_type: self.response_type.clone(),
            client_id: self.client_id.clone(),
            redirect_uri: self.redirect_uri.clone(),
            code_challenge: self.code_challenge.clone(),
            code_challenge_method: self.code_challenge_method.clone(),
            state: self.state.clone(),
            scope: self.scope.clone(),
        }
    }
}

/// The consent form's answer. Re-validates every hidden field: a form is just
/// another untrusted request.
pub(crate) async fn authorize_post(
    State(hub): State<Arc<Hub>>,
    headers: HeaderMap,
    Form(form): Form<AuthorizeForm>,
) -> Response {
    if !origin_ok(&hub, &headers) {
        return (StatusCode::FORBIDDEN, "cross-origin consent is refused\n").into_response();
    }
    let Ok(requested) = validate(&hub, &form.query()) else {
        return (
            StatusCode::BAD_REQUEST,
            "Authorization request refused: the hidden fields changed\n",
        )
            .into_response();
    };
    let granted = granted_scopes(&requested.scopes, &form);
    if form.decision != "allow" || granted.is_empty() {
        return redirect_with(
            &requested.redirect_uri,
            &[("error", "access_denied"), ("state", &requested.state)],
        );
    }
    let code = hub.oauth.mint_code(Code {
        family: super::random_hex(super::SMALL_BYTES),
        client_id: requested.client_id,
        client_name: requested.client_name,
        redirect_uri: requested.redirect_uri.clone(),
        challenge: requested.challenge,
        scopes: granted,
        expires: now() + CODE_TTL,
    });
    redirect_with(
        &requested.redirect_uri,
        &[("code", code.as_str()), ("state", &requested.state)],
    )
}

/// A consent POST from another site is refused. Browsers send `Origin` on a
/// form POST; curl does not, and a request with no browser behind it is not a
/// cross-site consent. Loopback origins are allowed because the user may open
/// the consent page locally instead of through the tunnel.
fn origin_ok(hub: &Hub, headers: &HeaderMap) -> bool {
    let Some(origin) = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
    else {
        return true;
    };
    if origin == hub.base_url() {
        return true;
    }
    let host = origin
        .split_once("://")
        .map(|(_, rest)| rest.split(['/', '?']).next().unwrap_or_default())
        .unwrap_or_default();
    let without_port = host
        .strip_prefix('[')
        .and_then(|rest| rest.split(']').next())
        .unwrap_or_else(|| host.rsplit_once(':').map_or(host, |(host, _)| host));
    matches!(without_port, "127.0.0.1" | "localhost" | "::1")
}

/// Only scopes that were both requested and left ticked.
fn granted_scopes(requested: &[Scope], form: &AuthorizeForm) -> Vec<Scope> {
    let ticked = [
        (Scope::List, !form.scope_list.is_empty()),
        (Scope::Read, !form.scope_read.is_empty()),
        (Scope::Write, !form.scope_write.is_empty()),
    ];
    requested
        .iter()
        .copied()
        .filter(|scope| {
            ticked
                .iter()
                .any(|(candidate, on)| candidate == scope && *on)
        })
        .collect()
}

fn redirect_with(base: &str, pairs: &[(&str, &str)]) -> Response {
    let mut url = String::from(base);
    let mut separator = if base.contains('?') { '&' } else { '?' };
    for (key, value) in pairs {
        if value.is_empty() {
            continue;
        }
        url.push(separator);
        separator = '&';
        url.push_str(key);
        url.push('=');
        url.push_str(value);
    }
    Redirect::to(&url).into_response()
}

fn consent_page(requested: &Requested, requested_scope: &str) -> String {
    super::consent::page(requested, requested_scope)
}

#[derive(Debug, Deserialize)]
pub(crate) struct TokenForm {
    #[serde(default)]
    grant_type: String,
    #[serde(default)]
    code: String,
    #[serde(default)]
    redirect_uri: String,
    #[serde(default)]
    client_id: String,
    #[serde(default)]
    code_verifier: String,
    #[serde(default)]
    refresh_token: String,
}

struct OAuthError {
    status: StatusCode,
    error: &'static str,
    description: String,
}

impl OAuthError {
    fn new(status: StatusCode, error: &'static str, description: impl Into<String>) -> Self {
        Self {
            status,
            error,
            description: description.into(),
        }
    }

    fn invalid_request(description: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "invalid_request", description)
    }

    fn invalid_grant(description: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "invalid_grant", description)
    }

    fn response(self) -> Response {
        let mut response = (
            self.status,
            Json(json!({ "error": self.error, "error_description": self.description })),
        )
            .into_response();
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        response
    }
}

/// RFC 6749 §3.2: one endpoint, two grants, PKCE always.
pub(crate) async fn token(State(hub): State<Arc<Hub>>, Form(form): Form<TokenForm>) -> Response {
    let result = match form.grant_type.as_str() {
        "authorization_code" => exchange_code(&hub, &form),
        "refresh_token" => refresh(&hub, &form),
        _ => Err(OAuthError::new(
            StatusCode::BAD_REQUEST,
            "unsupported_grant_type",
            "grant_type must be authorization_code or refresh_token",
        )),
    };
    match result {
        Ok(issued) => token_response(issued),
        Err(error) => error.response(),
    }
}

fn exchange_code(hub: &Hub, form: &TokenForm) -> Result<Issued, OAuthError> {
    if form.code.is_empty() {
        return Err(OAuthError::invalid_request("code is required"));
    }
    if form.code_verifier.is_empty() {
        return Err(OAuthError::invalid_grant("code_verifier is required"));
    }
    let code = hub
        .oauth
        .take_code(&form.code)
        .ok_or_else(|| OAuthError::invalid_grant("unknown, used or expired code"))?;
    if code.client_id != form.client_id {
        return Err(OAuthError::invalid_grant("client_id does not match"));
    }
    if code.redirect_uri != form.redirect_uri {
        return Err(OAuthError::invalid_grant("redirect_uri does not match"));
    }
    if !pkce_ok(&form.code_verifier, &code.challenge) {
        return Err(OAuthError::invalid_grant("PKCE verification failed"));
    }
    Ok(hub.oauth.issue(
        &code.client_id,
        &code.client_name,
        &code.scopes,
        code.family,
    ))
}

fn refresh(hub: &Hub, form: &TokenForm) -> Result<Issued, OAuthError> {
    if form.refresh_token.is_empty() {
        return Err(OAuthError::invalid_request("refresh_token is required"));
    }
    hub.oauth
        .refresh(&form.refresh_token, &form.client_id)
        .ok_or_else(|| {
            OAuthError::invalid_grant("refresh token is invalid, expired or already used")
        })
}

fn token_response(issued: Issued) -> Response {
    let mut response = Json(issued.json()).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
        .headers_mut()
        .insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
    response
}

#[derive(Debug, Deserialize)]
pub(crate) struct RevokeForm {
    #[serde(default)]
    token: String,
}

/// RFC 7009. Unknown values answer 200 too, so the endpoint cannot be used to
/// probe which tokens exist.
pub(crate) async fn revoke(State(hub): State<Arc<Hub>>, Form(form): Form<RevokeForm>) -> Response {
    if !form.token.is_empty() {
        hub.oauth.revoke_raw(&form.token);
    }
    StatusCode::OK.into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_requested_and_ticked_scopes_are_granted() {
        let form = AuthorizeForm {
            response_type: "code".into(),
            decision: "allow".into(),
            client_id: "c".into(),
            redirect_uri: "https://example.test/cb".into(),
            code_challenge: "x".repeat(43),
            code_challenge_method: "S256".into(),
            state: String::new(),
            scope: "mcp:list mcp:call:read".into(),
            scope_list: String::new(),
            scope_read: "on".into(),
            scope_write: "on".into(),
        };
        let requested = vec![Scope::List, Scope::Read];
        assert_eq!(granted_scopes(&requested, &form), vec![Scope::Read]);
        assert_eq!(
            super::super::scope_string(&requested),
            "mcp:list mcp:call:read"
        );
    }
}
