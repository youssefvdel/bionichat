//! The token store: what a grant is made of and what reaches the disk.
//!
//! Every value a client holds is stored as SHA-256 of itself, so this file's
//! contents cannot be replayed. The file itself is written through
//! [`crate::write_atomic_private`], which gives it mode 0600.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Mutex, MutexGuard},
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{
    ACCESS_TTL, Grant, GrantView, REFRESH_TTL, SMALL_BYTES, Scope, TOKEN_BYTES, now, random_hex,
    scope_string,
};

mod prune;
use prune::prune;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum TokenKind {
    Access,
    Refresh,
}

/// One stored token. `hash` is SHA-256 of the value the client holds, so the
/// value itself is unrecoverable from this file.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Token {
    hash: String,
    kind: TokenKind,
    /// Every token in one authorization-code exchange shares a family; revoke
    /// one and the whole chain dies.
    family: String,
    client_id: String,
    #[serde(default)]
    client_name: String,
    scopes: Vec<Scope>,
    issued: i64,
    expires: i64,
    /// Last accepted use for an access token; rotation time for a refresh
    /// token, which is what makes reuse detectable.
    #[serde(default)]
    used: Option<i64>,
}

/// A dynamically registered public client. No secret: PKCE is the proof.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Client {
    pub(crate) client_id: String,
    #[serde(default)]
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) redirect_uris: Vec<String>,
}

/// A one-time authorization code. Lives in memory only: a restart mid-flow
/// costs one more consent, and no code ever reaches the disk.
#[derive(Debug, Clone)]
pub(crate) struct Code {
    pub(crate) family: String,
    pub(crate) client_id: String,
    pub(crate) client_name: String,
    pub(crate) redirect_uri: String,
    pub(crate) challenge: String,
    pub(crate) scopes: Vec<Scope>,
    pub(crate) expires: i64,
}

#[derive(Debug, Serialize, Deserialize)]
struct Store {
    #[serde(default = "version_one")]
    version: u32,
    /// Whether `/mcp` demands a bearer. Off until the user turns it on.
    #[serde(default)]
    require_auth: bool,
    #[serde(default)]
    clients: Vec<Client>,
    #[serde(default)]
    tokens: Vec<Token>,
    #[serde(skip)]
    codes: HashMap<String, Code>,
}

fn version_one() -> u32 {
    1
}

/// Fresh material for one token pair. Deliberately not `Debug`: this struct
/// holds the two values a client must keep secret.
pub(crate) struct Issued {
    pub(crate) access: String,
    pub(crate) refresh: String,
    scope: String,
    expires_in: i64,
}

impl Issued {
    pub(crate) fn json(&self) -> Value {
        json!({
            "access_token": self.access,
            "token_type": "Bearer",
            "expires_in": self.expires_in,
            "refresh_token": self.refresh,
            "scope": self.scope,
        })
    }
}

/// The token store, its file, and the codes in flight.
#[derive(Default)]
pub struct Vault {
    store: Mutex<Store>,
    path: Mutex<Option<PathBuf>>,
}

/// The only form a token is ever stored in.
fn hash(raw: &str) -> String {
    let digest = Sha256::digest(raw.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl Vault {
    fn lock(&self) -> MutexGuard<'_, Store> {
        self.store
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Read `path` into memory and remember it for later writes. A missing or
    /// unreadable file is the normal first run: the store starts empty.
    pub(crate) fn attach(&self, path: PathBuf) {
        *self
            .path
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(path.clone());
        let Ok(text) = std::fs::read_to_string(&path) else {
            return;
        };
        match serde_json::from_str::<Store>(&text) {
            Ok(mut store) => {
                store.codes.clear();
                prune(&mut store);
                *self.lock() = store;
                self.save_quietly();
            }
            Err(error) => eprintln!(
                "bionichat: cannot read {} ({error}); starting with no OAuth grants",
                path.display()
            ),
        }
    }

    pub(crate) fn save(&self) -> Result<(), String> {
        let Some(path) = self
            .path
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
        else {
            return Ok(());
        };
        let text = {
            let store = self.lock();
            serde_json::to_string_pretty(&*store)
                .map_err(|error| format!("cannot encode OAuth grants: {error}"))?
        };
        crate::write_atomic_private(&path, &text)
            .map_err(|error| format!("cannot write {}: {error}", path.display()))
    }

    fn save_quietly(&self) {
        if let Err(error) = self.save() {
            eprintln!("bionichat: {error}");
        }
    }

    pub(crate) fn require_auth(&self) -> bool {
        self.lock().require_auth
    }

    /// Turn enforcement on or off. Either transition wipes every grant: an
    /// off store cannot be trusted to hold tokens, and an on store starts from
    /// a clean consent.
    pub(crate) fn set_require_auth(&self, on: bool) -> Result<(), String> {
        {
            let mut store = self.lock();
            store.require_auth = on;
            store.tokens.clear();
            store.codes.clear();
        }
        self.save()
    }

    pub(crate) fn revoke_all(&self) -> Result<(), String> {
        {
            let mut store = self.lock();
            store.tokens.clear();
            store.codes.clear();
        }
        self.save()
    }

    /// Drop one grant chain. `true` when something was there to drop.
    pub(crate) fn revoke_family(&self, family: &str) -> bool {
        let changed = {
            let mut store = self.lock();
            let before = store.tokens.len();
            store.tokens.retain(|token| token.family != family);
            before != store.tokens.len()
        };
        if changed {
            self.save_quietly();
        }
        changed
    }

    /// RFC 7009: revoke whatever the presented value names, access or refresh.
    pub(crate) fn revoke_raw(&self, raw: &str) -> bool {
        let hash = hash(raw);
        let family = self
            .lock()
            .tokens
            .iter()
            .find(|token| token.hash == hash)
            .map(|token| token.family.clone());
        family.is_some_and(|family| self.revoke_family(&family))
    }

    /// The live grant behind a bearer, marking it used. `None` for a value
    /// that was never minted, expired or revoked.
    pub(crate) fn verify_bearer(&self, raw: &str) -> Option<Grant> {
        let hash = hash(raw);
        let now = now();
        let mut store = self.lock();
        let index = store
            .tokens
            .iter()
            .position(|token| token.kind == TokenKind::Access && token.hash == hash)?;
        if store.tokens[index].expires <= now {
            store.tokens.remove(index);
            drop(store);
            self.save_quietly();
            return None;
        }
        store.tokens[index].used = Some(now);
        let token = &store.tokens[index];
        let grant = Grant {
            family: token.family.clone(),
            client_id: token.client_id.clone(),
            client: client_label(&token.client_name, &token.client_id),
            scopes: token.scopes.clone(),
        };
        drop(store);
        self.save_quietly();
        Some(grant)
    }

    pub(crate) fn grants(&self) -> Vec<GrantView> {
        let store = self.lock();
        let mut by_family: HashMap<String, GrantView> = HashMap::new();
        for token in &store.tokens {
            let view = by_family
                .entry(token.family.clone())
                .or_insert_with(|| GrantView {
                    family: token.family.clone(),
                    client_id: token.client_id.clone(),
                    client: client_label(&token.client_name, &token.client_id),
                    scopes: token.scopes.clone(),
                    issued: token.issued,
                    last_used: None,
                });
            view.issued = view.issued.min(token.issued);
            if let Some(used) = token.used {
                view.last_used = Some(view.last_used.map_or(used, |seen| seen.max(used)));
            }
        }
        let mut list: Vec<GrantView> = by_family.into_values().collect();
        list.sort_by_key(|grant| std::cmp::Reverse(grant.issued));
        list
    }

    /// Rename a client and every token it holds. See `Hub::rename_oauth_client`.
    pub(crate) fn rename_client(&self, client_id: &str, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("a client name cannot be empty".to_string());
        }
        let name: String = name.chars().take(64).collect();
        {
            let mut store = self.lock();
            let Some(client) = store
                .clients
                .iter_mut()
                .find(|client| client.client_id == client_id)
            else {
                return Err("that client is not registered".to_string());
            };
            client.name = name.clone();
            for token in store.tokens.iter_mut() {
                if token.client_id == client_id {
                    token.client_name = name.clone();
                }
            }
        }
        self.save()
    }

    pub(crate) fn client(&self, id: &str) -> Option<Client> {
        self.lock()
            .clients
            .iter()
            .find(|client| client.client_id == id)
            .cloned()
    }

    pub(crate) fn register_client(&self, name: String, redirect_uris: Vec<String>) -> Client {
        let client = Client {
            client_id: random_hex(SMALL_BYTES),
            name: clean_name(&name),
            redirect_uris,
        };
        self.lock().clients.push(client.clone());
        self.save_quietly();
        client
    }

    /// Mint a one-time code and keep only its hash. The raw value goes to the
    /// redirect and nowhere else.
    pub(crate) fn mint_code(&self, code: Code) -> String {
        let raw = random_hex(SMALL_BYTES);
        self.lock().codes.insert(hash(&raw), code);
        raw
    }

    /// Take a code, so a second exchange of the same value fails.
    pub(crate) fn take_code(&self, raw: &str) -> Option<Code> {
        let now = now();
        let mut store = self.lock();
        store.codes.retain(|_, code| code.expires > now);
        store.codes.remove(&hash(raw))
    }

    /// Issue an access/refresh pair into `family`, storing only their hashes.
    pub(crate) fn issue(
        &self,
        client_id: &str,
        client_name: &str,
        scopes: &[Scope],
        family: String,
    ) -> Issued {
        let access = random_hex(TOKEN_BYTES);
        let refresh = random_hex(TOKEN_BYTES);
        let now = now();
        {
            let mut store = self.lock();
            store.tokens.push(Token {
                hash: hash(&access),
                kind: TokenKind::Access,
                family: family.clone(),
                client_id: client_id.to_string(),
                client_name: client_name.to_string(),
                scopes: scopes.to_vec(),
                issued: now,
                expires: now + ACCESS_TTL,
                used: None,
            });
            store.tokens.push(Token {
                hash: hash(&refresh),
                kind: TokenKind::Refresh,
                family,
                client_id: client_id.to_string(),
                client_name: client_name.to_string(),
                scopes: scopes.to_vec(),
                issued: now,
                expires: now + REFRESH_TTL,
                used: None,
            });
        }
        prune(&mut self.lock());
        self.save_quietly();
        Issued {
            access,
            refresh,
            scope: scope_string(scopes),
            expires_in: ACCESS_TTL,
        }
    }

    /// Rotate a refresh token. Presenting one twice is treated as compromise:
    /// the whole chain dies, including the replacement the thief could not
    /// have used yet.
    pub(crate) fn refresh(&self, raw: &str, client_id: &str) -> Option<Issued> {
        let hash = hash(raw);
        let now = now();
        let token = {
            let mut store = self.lock();
            let index = store
                .tokens
                .iter()
                .position(|token| token.kind == TokenKind::Refresh && token.hash == hash)?;
            let token = store.tokens[index].clone();
            if token.client_id != client_id {
                return None;
            }
            if token.used.is_some() {
                store.tokens.retain(|other| other.family != token.family);
                drop(store);
                self.save_quietly();
                return None;
            }
            if token.expires <= now {
                return None;
            }
            store.tokens[index].used = Some(now);
            token
        };
        self.save_quietly();
        Some(self.issue(
            &token.client_id,
            &token.client_name,
            &token.scopes,
            token.family,
        ))
    }
}

/// A display name for a grant row, never empty.
fn client_label(name: &str, id: &str) -> String {
    if name.is_empty() {
        format!("client {}", &id[..id.len().min(8)])
    } else {
        name.to_string()
    }
}

/// A client name as the consent page shows it: trimmed, bounded, never empty.
fn clean_name(name: &str) -> String {
    let trimmed: String = name.trim().chars().take(64).collect();
    if trimmed.is_empty() {
        "MCP client".to_string()
    } else {
        trimmed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rename_survives_a_restart_and_keeps_every_token() {
        let dir = std::env::temp_dir().join(format!("bionichat-rename-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("oauth.json");
        let vault = Vault::default();
        vault.attach(path.clone());
        vault.lock().clients.push(Client {
            client_id: "c1".into(),
            name: "ChatGPT".into(),
            redirect_uris: vec!["https://example.com/cb".into()],
        });
        let first = vault.issue("c1", "ChatGPT", &super::super::ALL_SCOPES, "f1".into());
        let second = vault.issue("c1", "ChatGPT", &super::super::ALL_SCOPES, "f2".into());
        let hashes_before = vault.lock().tokens.len();

        vault
            .rename_client("c1", "Work — \"main\" \\ é")
            .expect("rename");

        // The file is the fact: a fresh vault reading it must agree.
        let reopened = Vault::default();
        reopened.attach(path.clone());
        assert_eq!(reopened.grants().len(), 2);
        for grant in reopened.grants() {
            assert_eq!(grant.client, "Work — \"main\" \\ é");
        }
        assert_eq!(reopened.lock().tokens.len(), hashes_before);
        // No token was lost: both pairs still verify.
        assert!(reopened.verify_bearer(&first.access).is_some());
        assert!(reopened.verify_bearer(&second.access).is_some());
        let text = std::fs::read_to_string(&path).expect("file");
        let _: serde_json::Value = serde_json::from_str(&text).expect("json");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tokens_are_stored_as_hashes_only() {
        let vault = Vault::default();
        let issued = vault.issue(
            "client",
            "ChatGPT",
            &super::super::ALL_SCOPES,
            "family".into(),
        );
        let access = issued.access.clone();
        let refresh = issued.refresh.clone();
        let store = vault.lock();
        assert_eq!(store.tokens.len(), 2);
        for token in &store.tokens {
            assert_ne!(token.hash, access);
            assert_ne!(token.hash, refresh);
            assert_eq!(token.hash.len(), 64);
        }
        assert!(!serde_json::to_string(&*store).unwrap().contains(&access));
    }
}
