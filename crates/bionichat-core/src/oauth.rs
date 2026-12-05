//! OAuth 2.1 for the public MCP link: an authorization server and the token
//! store the resource server reads.
//!
//! The hub is both halves in one process. It mints opaque bearer tokens at
//! `/token` and checks them at `/mcp`; nothing is a JWT, so a revoke is one
//! store delete and the next request sees it. Only hashes reach the disk:
//! `oauth.json` is written through [`crate::write_atomic_private`] at 0600 and
//! never holds a token, an authorization code or a code verifier.
//!
//! Enforcement is off until the user turns it on in Settings, so an install
//! that has never opened that page keeps its working path-secret link. Once it
//! is on, `/mcp` requires a bearer; the legacy `/s/<secret>/mcp` route keeps
//! answering, because it carries its own credential.

pub(crate) mod consent;
pub(crate) mod http;
mod store;

use std::path::PathBuf;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::hub::Hub;

pub(crate) use store::{Code, Issued, Vault};

/// Bytes behind an access or refresh token. 32 bytes is 256 bits; 64 hex
/// characters is what the wire carries.
const TOKEN_BYTES: usize = 32;
/// Bytes behind a client id, an authorization code and a grant family id.
const SMALL_BYTES: usize = 16;
/// Access tokens are short lived: a revoke is immediate, but a leaked token
/// should still stop working on its own.
const ACCESS_TTL: i64 = 15 * 60;
/// Refresh tokens rotate for a month of ordinary use.
const REFRESH_TTL: i64 = 30 * 24 * 60 * 60;
/// A code has to survive one redirect and one token call, nothing more.
const CODE_TTL: i64 = 5 * 60;
/// RFC 7636 §4.1: verifier length bounds.
const MIN_VERIFIER: usize = 43;
const MAX_VERIFIER: usize = 128;

pub(crate) fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// `TOKEN_BYTES` of OS entropy as lowercase hex.
pub(crate) fn random_hex(bytes: usize) -> String {
    let mut buffer = vec![0u8; bytes];
    getrandom::getrandom(&mut buffer).expect("cannot mint OAuth material");
    buffer.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// RFC 7636 S256: `BASE64URL-NOPAD(SHA256(verifier))`.
pub(crate) fn pkce_challenge(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest)
}

/// Whether `verifier` hashes to `challenge`. The challenge is public, so a
/// plain comparison leaks nothing worth timing.
pub(crate) fn pkce_ok(verifier: &str, challenge: &str) -> bool {
    let length = verifier.len();
    if !(MIN_VERIFIER..=MAX_VERIFIER).contains(&length) {
        return false;
    }
    if !verifier
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~'))
    {
        return false;
    }
    pkce_challenge(verifier) == challenge
}

/// One permission. The declaration order is the privilege order, so `Ord` is
/// the ladder a token has to climb: a write token may also read and list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Scope {
    #[serde(rename = "mcp:list")]
    List,
    #[serde(rename = "mcp:call:read")]
    Read,
    #[serde(rename = "mcp:call:write")]
    Write,
}

pub const ALL_SCOPES: [Scope; 3] = [Scope::List, Scope::Read, Scope::Write];

impl Scope {
    pub fn as_str(self) -> &'static str {
        match self {
            Scope::List => "mcp:list",
            Scope::Read => "mcp:call:read",
            Scope::Write => "mcp:call:write",
        }
    }

    pub fn parse(word: &str) -> Option<Scope> {
        ALL_SCOPES.into_iter().find(|scope| scope.as_str() == word)
    }
}

/// The scopes a request asks for, canonical and deduplicated. An empty request
/// means all three: the consent page lets the user narrow it.
pub(crate) fn parse_scopes(raw: &str) -> Result<Vec<Scope>, String> {
    if raw.trim().is_empty() {
        return Ok(ALL_SCOPES.to_vec());
    }
    let mut scopes = Vec::new();
    for word in raw.split_whitespace() {
        let scope = Scope::parse(word).ok_or_else(|| format!("unknown scope `{word}`"))?;
        if !scopes.contains(&scope) {
            scopes.push(scope);
        }
    }
    scopes.sort();
    Ok(scopes)
}

pub(crate) fn scope_string(scopes: &[Scope]) -> String {
    scopes
        .iter()
        .map(|scope| scope.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

/// What a validated bearer carries into a request.
#[derive(Debug, Clone)]
pub struct Grant {
    pub family: String,
    /// The registered client id: what a rename keys on, and what a session
    /// records so "which client did this" survives a rename.
    pub client_id: String,
    pub client: String,
    pub scopes: Vec<Scope>,
}

impl Grant {
    /// A higher scope satisfies a lower one: write implies read implies list.
    pub fn allows(&self, needed: Scope) -> bool {
        self.scopes.iter().any(|scope| *scope >= needed)
    }
}

/// One grant as Settings draws it. Never carries a token or a hash.
#[derive(Debug, Clone)]
pub struct GrantView {
    pub family: String,
    /// The registered client id behind this grant. Settings renames by it.
    pub client_id: String,
    pub client: String,
    pub scopes: Vec<Scope>,
    /// Unix seconds.
    pub issued: i64,
    /// Unix seconds of the last accepted request, when there has been one.
    pub last_used: Option<i64>,
}

impl GrantView {
    /// What the grant can do, in words a person can act on. The three scope
    /// strings are the RFC's vocabulary, not the reader's: `mcp:call:read` and
    /// `mcp:call:write` differ by one word and by everything.
    pub fn scope_label(&self) -> String {
        let all = self.scopes.iter().any(|scope| *scope >= Scope::Write);
        if all {
            return "Full access".to_string();
        }
        if self.scopes.iter().any(|scope| *scope >= Scope::Read) {
            return "Read + list".to_string();
        }
        "List only".to_string()
    }

    /// The grant time as a person reads it. Local time, for the file, never a
    /// decision.
    pub fn issued_label(&self) -> String {
        local_stamp(self.issued)
    }

    pub fn last_used_label(&self) -> String {
        self.last_used
            .map_or_else(|| "never".to_string(), local_stamp)
    }
}

fn local_stamp(seconds: i64) -> String {
    // A date, not a time: the row answers "when", and the minute a grant was
    // issued never decided anything.
    chrono::DateTime::from_timestamp(seconds, 0)
        .map(|time| time.with_timezone(&chrono::Local).format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

/// A redirect URI we are willing to send a code to: https anywhere, http only
/// on loopback (RFC 8252 §7.3). Anything else could hand the code to a
/// plaintext network.
pub(crate) fn safe_redirect(uri: &str) -> bool {
    let Some((scheme, rest)) = uri.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if scheme.eq_ignore_ascii_case("https") {
        return !authority.is_empty();
    }
    if scheme.eq_ignore_ascii_case("http") {
        let host = authority
            .rsplit_once(':')
            .map_or(authority, |(host, _)| host);
        let host = host.trim_start_matches('[').trim_end_matches(']');
        return matches!(host, "127.0.0.1" | "localhost" | "::1");
    }
    false
}

impl Hub {
    pub fn attach_oauth_store(self: &std::sync::Arc<Self>, path: PathBuf) {
        self.oauth.attach(path);
    }

    /// The origin clients reach this hub on, without a trailing slash. The
    /// tunnel URL once it is up, the loopback address before that.
    pub fn base_url(&self) -> String {
        self.public_url()
            .map(|url| url.trim_end_matches('/').to_string())
            .unwrap_or_else(|| format!("http://127.0.0.1:{}", self.port()))
    }

    pub fn require_auth(&self) -> bool {
        self.oauth.require_auth()
    }

    pub fn set_require_auth(&self, on: bool) -> Result<(), String> {
        self.oauth.set_require_auth(on)
    }

    pub fn revoke_all_grants(&self) -> Result<(), String> {
        self.oauth.revoke_all()
    }

    pub fn oauth_grants(&self) -> Vec<GrantView> {
        self.oauth.grants()
    }

    /// Rename the client behind a grant.
    ///
    /// Two connectors both call themselves "ChatGPT"; the user's own name for
    /// each ("work", "laptop") has to outlive a re-authorization, so it is
    /// written on the registration and copied onto every token of that client.
    /// Hashes, families, scopes and expiries are untouched: a rename must never
    /// cost a live grant.
    pub fn rename_oauth_client(&self, client_id: &str, name: &str) -> Result<(), String> {
        self.oauth.rename_client(client_id, name)
    }

    pub fn revoke_grant(&self, family: &str) -> Result<(), String> {
        if self.oauth.revoke_family(family) {
            Ok(())
        } else {
            Err("that grant is already gone".to_string())
        }
    }

    /// RFC 9728: what this resource is and who authorizes it.
    pub fn protected_resource(&self) -> Value {
        let base = self.base_url();
        json!({
            "resource": format!("{base}/mcp"),
            "authorization_servers": [base],
            "bearer_methods_supported": ["header"],
            "resource_name": "Bionichat MCP",
            "scopes_supported": ALL_SCOPES.iter().map(|scope| scope.as_str()).collect::<Vec<_>>(),
        })
    }

    /// RFC 8414: where a client registers, authorizes, exchanges and revokes.
    pub fn authorization_server(&self) -> Value {
        let base = self.base_url();
        json!({
            "issuer": base,
            "authorization_endpoint": format!("{base}/authorize"),
            "token_endpoint": format!("{base}/token"),
            "registration_endpoint": format!("{base}/register"),
            "revocation_endpoint": format!("{base}/revoke"),
            "response_types_supported": ["code"],
            "grant_types_supported": ["authorization_code", "refresh_token"],
            "code_challenge_methods_supported": ["S256"],
            "token_endpoint_auth_methods_supported": ["none"],
            "scopes_supported": ALL_SCOPES.iter().map(|scope| scope.as_str()).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The worked example from RFC 7636 Appendix B.
    #[test]
    fn pkce_matches_the_rfc_vector() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let expected = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
        assert_eq!(pkce_challenge(verifier), expected);
        assert!(pkce_ok(verifier, expected));
    }

    #[test]
    fn pkce_rejects_a_wrong_short_or_illegal_verifier() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let challenge = pkce_challenge(verifier);
        assert!(!pkce_ok("x", &challenge), "too short");
        assert!(
            !pkce_ok(&format!("{verifier}!"), &challenge),
            "illegal byte"
        );
        assert!(
            !pkce_ok("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", &challenge),
            "right shape, wrong value"
        );
        assert!(!pkce_ok(verifier, ""), "no challenge");
    }

    #[test]
    fn a_refresh_reuse_kills_the_chain() {
        let vault = Vault::default();
        let first = vault.issue("client", "ChatGPT", &ALL_SCOPES, "family".into());
        let rotated = vault
            .refresh(&first.refresh, "client")
            .expect("first rotation works");
        assert!(vault.refresh(&first.refresh, "client").is_none(), "reuse");
        assert!(vault.verify_bearer(&rotated.access).is_none(), "chain dead");
    }

    #[test]
    fn the_store_is_private_and_holds_no_raw_token() {
        let dir = std::env::temp_dir().join(format!("bionichat-oauth-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("oauth.json");

        let vault = Vault::default();
        vault.attach(path.clone());
        let issued = vault.issue("client", "ChatGPT", &ALL_SCOPES, "family".into());
        drop(vault);

        let text = std::fs::read_to_string(&path).expect("the store was written");
        assert!(!text.contains(&issued.access), "no raw access token");
        assert!(!text.contains(&issued.refresh), "no raw refresh token");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&path).expect("stat").permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "the token store is private");
        }

        let reopened = Vault::default();
        reopened.attach(path);
        let grant = reopened
            .verify_bearer(&issued.access)
            .expect("a token survives a restart");
        assert_eq!(grant.scopes, ALL_SCOPES.to_vec());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scopes_are_ranked_and_unknown_ones_are_refused() {
        assert!(parse_scopes("").unwrap().len() == 3);
        assert_eq!(parse_scopes("mcp:call:write").unwrap(), vec![Scope::Write]);
        assert!(parse_scopes("mcp:admin").is_err());
        let write = Grant {
            client_id: "c1".into(),
            family: String::new(),
            client: String::new(),
            scopes: vec![Scope::Write],
        };
        assert!(write.allows(Scope::Read));
        assert!(
            !Grant {
                client_id: "c1".into(),
                family: String::new(),
                client: String::new(),
                scopes: vec![Scope::List],
            }
            .allows(Scope::Read)
        );
    }

    #[test]
    fn redirect_uris_are_https_or_loopback_http() {
        for good in [
            "https://chatgpt.com/connector_platform_oauth_redirect",
            "http://127.0.0.1:33418/callback",
            "http://localhost:8080/cb",
            "http://[::1]:9000/cb",
        ] {
            assert!(safe_redirect(good), "{good}");
        }
        for bad in [
            "http://example.com/cb",
            "javascript:alert(1)",
            "https://",
            "not a url",
        ] {
            assert!(!safe_redirect(bad), "{bad}");
        }
    }
}
