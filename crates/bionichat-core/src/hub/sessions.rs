//! Visits: the session id a client echoes, what it has done, and the one way
//! a visit is hidden or deleted for good.
//!
//! Every write here lands on disk before it is considered done: a hidden visit
//! survives a restart, and a delete leaves a tombstone that a later load or
//! handshake cannot undo.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{Hub, activity::ActivityEntry};
// One atomic write for every store: it lives in the crate root with the other
// helpers, and is re-exported here for the modules that already import it.
pub(super) use crate::write_atomic_private;

/// One client handshake. A new `Mcp-Session-Id` is a new session: Gemini
/// re-initializes on every page load, so this is a visit, not a permanent chat.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatSession {
    pub sid: String,
    pub client: String,
    /// Seconds since the epoch, so the list sorts numerically.
    pub opened: i64,
    pub calls: u64,
    /// `None` is the default: the home directory, no project.
    pub project: Option<String>,
    /// The first command/path the visit asked for, used as its row name.
    #[serde(default)]
    pub title: Option<String>,
    /// Hidden from the sidebar by the user. Every visit is still listed, so a
    /// hidden one can be restored from Settings.
    #[serde(default)]
    pub hidden: bool,
    /// The OAuth client that opened this visit, by registered client id.
    ///
    /// A rename changes the client's name, not this id, so "which client did
    /// this" keeps answering after the user renames it. Absent for a loopback
    /// or path-secret visit, and for every row written before this field.
    #[serde(default)]
    pub grant_client: Option<String>,
}

/// The delete ledger: ids that must never come back, and the replacement a
/// stable external id was given after its own id was deleted.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Tombstones {
    #[serde(default)]
    deleted: Vec<String>,
    #[serde(default)]
    replaced: HashMap<String, String>,
}

pub(super) struct ActiveCall {
    active: Arc<Mutex<HashMap<String, u32>>>,
    sid: String,
}

impl ActiveCall {
    pub(super) fn begin(active: Arc<Mutex<HashMap<String, u32>>>, sid: String) -> Self {
        *active
            .lock()
            .expect("active lock")
            .entry(sid.clone())
            .or_default() += 1;
        Self { active, sid }
    }
}

impl Drop for ActiveCall {
    fn drop(&mut self) {
        let mut active = self.active.lock().expect("active lock");
        if let Some(count) = active.get_mut(&self.sid) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                active.remove(&self.sid);
            }
        }
    }
}

impl Hub {
    /// Mint an id for a chat and remember who asked. The MCP client echoes it
    /// on later requests, which is the only per-chat identity we get.
    pub fn open_client_session(&self, client: String) -> String {
        self.ensure_client_session(crate::app::mint(), client)
    }

    /// Remember a client-supplied chat id. ChatGPT sends `x-openai-session`
    /// without an MCP session, so that header is the only stable chat key.
    ///
    /// A tombstoned id is never recreated: the caller gets the replacement
    /// minted for it instead, so history cannot come back from a header echo.
    pub fn ensure_client_session(&self, sid: String, client: String) -> String {
        let sid = self.replacement_or_mint(sid);
        let mut clients = self.clients.lock().expect("clients lock");
        clients.entry(sid.clone()).or_insert_with(|| ChatSession {
            sid: sid.clone(),
            client,
            opened: chrono::Local::now().timestamp(),
            calls: 0,
            project: None,
            title: None,
            hidden: false,
            grant_client: None,
        });
        drop(clients);
        self.save_sessions();
        sid
    }

    /// Record which OAuth client opened a visit.
    ///
    /// Written once per visit: a second bearer on the same session (a refresh,
    /// a renamed client) must not rewrite the row, or the log would say the
    /// session came from whoever called last.
    pub fn tag_session_grant(&self, sid: &str, client_id: &str) {
        let mut clients = self.clients.lock().expect("clients lock");
        let Some(visit) = clients.get_mut(sid) else {
            return;
        };
        if visit.grant_client.is_some() {
            return;
        }
        visit.grant_client = Some(client_id.to_string());
        drop(clients);
        self.save_sessions();
    }

    /// `sid` unless the user deleted it. A deleted stable id keeps one
    /// replacement for the rest of that chat's life, and the mapping outlives
    /// a restart, so a header echo cannot fork a new session per request.
    fn replacement_or_mint(&self, sid: String) -> String {
        if !self.is_deleted(&sid) {
            return sid;
        }
        if let Some(replacement) = self
            .replaced
            .lock()
            .expect("replaced lock")
            .get(&sid)
            .cloned()
            && !self.is_deleted(&replacement)
        {
            return replacement;
        }
        let fresh = crate::app::mint();
        self.replaced
            .lock()
            .expect("replaced lock")
            .insert(sid, fresh.clone());
        if let Err(error) = self.save_deleted() {
            eprintln!("hub: cannot save the delete ledger: {error}");
        }
        fresh
    }

    /// Whether the user deleted this visit. The ledger is the guard every
    /// load and handshake consults.
    pub fn is_deleted(&self, sid: &str) -> bool {
        self.deleted
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .contains(sid)
    }

    /// The client behind a request, if it echoed a session id we minted.
    pub fn client_session(&self, sid: &str) -> Option<String> {
        self.clients
            .lock()
            .expect("clients lock")
            .get(sid)
            .map(|visit| visit.client.clone())
    }

    /// Every visit, newest first, for the sidebar.
    pub fn visits(&self) -> Vec<ChatSession> {
        let mut list: Vec<ChatSession> = self
            .clients
            .lock()
            .expect("clients lock")
            .values()
            .cloned()
            .collect();
        list.sort_by_key(|a| std::cmp::Reverse(a.opened));
        list
    }

    /// Count one finished call against the visit that asked for it.
    /// A session gets one stable human name: its first useful command/path.
    pub(super) fn call_title(tool: &str, arguments: &Option<Map<String, Value>>) -> Option<String> {
        let args = arguments.as_ref()?;
        let preferred = match tool {
            "bash" => args.get("command"),
            "read" | "write" | "edit" => args.get("path"),
            _ => args.values().find(|value| value.as_str().is_some()),
        }?;
        let text = preferred.as_str()?.lines().next()?.trim();
        if text.is_empty() {
            return None;
        }
        Some(text.chars().take(60).collect())
    }

    pub(super) fn count_call(&self, sid: &str, title: Option<String>) {
        let mut clients = self.clients.lock().expect("clients lock");
        if let Some(visit) = clients.get_mut(sid) {
            visit.calls += 1;
            if let Some(title) = title.filter(|title| !title.is_empty()) {
                visit.title.get_or_insert(title);
            }
        }
        drop(clients);
        self.save_sessions();
    }

    /// Move a visit into a project, or back to the home directory with `None`.
    ///
    /// Only a folder the user added is a project: the menu can only offer
    /// those, and a target that is not in the list is refused here too, so a
    /// stale menu cannot point a session at a folder nobody chose.
    pub fn set_session_project(&self, sid: &str, project: Option<String>) -> bool {
        if let Some(path) = &project
            && !self
                .projects
                .lock()
                .expect("projects lock")
                .iter()
                .any(|known| known == path)
        {
            return false;
        }
        let mut clients = self.clients.lock().expect("clients lock");
        let Some(visit) = clients.get_mut(sid) else {
            return false;
        };
        visit.project = project;
        drop(clients);
        self.save_sessions();
        true
    }

    /// Hide a visit from the sidebar, or bring it back. Hidden visits stay in
    /// `visits()`, so Settings can restore one; nothing about the chat changes.
    pub fn set_session_hidden(&self, sid: &str, hidden: bool) -> bool {
        let mut clients = self.clients.lock().expect("clients lock");
        let Some(visit) = clients.get_mut(sid) else {
            return false;
        };
        visit.hidden = hidden;
        drop(clients);
        self.save_sessions();
        true
    }

    /// Delete a visit, its call history and its ids, for good.
    ///
    /// The tombstone is written before anything is removed: a crash after it
    /// must leave the session deleted rather than resurrect it on the next
    /// start. The activity file is rewritten without that chat's lines, so the
    /// deletion survives a restart too.
    pub fn delete_session(&self, sid: &str) -> Result<(), String> {
        self.deleted
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(sid.to_string());
        if let Err(error) = self.save_deleted() {
            self.deleted
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .remove(sid);
            return Err(error);
        }
        self.clients.lock().expect("clients lock").remove(sid);
        self.active.lock().expect("active lock").remove(sid);
        let gone = |entry: &ActivityEntry| entry.chat.as_deref() == Some(sid);
        self.activity
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .retain(|entry| !gone(entry));
        self.save_sessions();
        self.save_activity()
    }

    /// Visits with at least one tool call in flight, for the sidebar spinner.
    pub fn busy_sessions(&self) -> Vec<String> {
        let mut sessions: Vec<String> = self
            .active
            .lock()
            .expect("active lock")
            .iter()
            .filter(|(_, count)| **count > 0)
            .map(|(sid, _)| sid.clone())
            .collect();
        sessions.sort();
        sessions
    }

    /// Point the visit list at a file and read what is already there. A visit
    /// the user deleted is filtered out here: the ledger loads first.
    pub fn attach_store(self: &Arc<Self>, path: PathBuf) {
        *self.store.lock().expect("store lock") = Some(path.clone());
        let Ok(text) = std::fs::read_to_string(&path) else {
            return;
        };
        let Ok(saved) = serde_json::from_str::<Vec<ChatSession>>(&text) else {
            return;
        };
        let mut clients = self.clients.lock().expect("clients lock");
        for mut visit in saved {
            if self.is_deleted(&visit.sid) {
                continue;
            }
            // A project saved by an older build carries Windows' verbatim
            // prefix; the list beside it does not, and the two must compare
            // equal or the chat looks unattached.
            if let Some(project) = &visit.project {
                visit.project = Some(
                    crate::paths::plain(std::path::PathBuf::from(project))
                        .to_string_lossy()
                        .into_owned(),
                );
            }
            clients.insert(visit.sid.clone(), visit);
        }
    }

    pub(super) fn save_sessions(&self) {
        let Some(path) = self.store.lock().expect("store lock").clone() else {
            return;
        };
        let list = self.visits();
        if let Ok(text) = serde_json::to_string_pretty(&list) {
            let _ = write_atomic_private(&path, &text);
        }
    }

    /// Point the delete ledger at a file and read it. Called before
    /// [`Self::attach_store`], so a deleted session never loads.
    pub fn attach_deleted_store(self: &Arc<Self>, path: PathBuf) {
        *self.deleted_store.lock().expect("deleted store lock") = Some(path.clone());
        let Ok(text) = std::fs::read_to_string(&path) else {
            return;
        };
        let Ok(saved) = serde_json::from_str::<Tombstones>(&text) else {
            return;
        };
        self.deleted
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .extend(saved.deleted);
        self.replaced
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .extend(saved.replaced);
    }

    fn save_deleted(&self) -> Result<(), String> {
        let Some(path) = self
            .deleted_store
            .lock()
            .expect("deleted store lock")
            .clone()
        else {
            return Ok(());
        };
        let ledger = Tombstones {
            deleted: self
                .deleted
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .iter()
                .cloned()
                .collect(),
            replaced: self
                .replaced
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone(),
        };
        let text = serde_json::to_string_pretty(&ledger)
            .map_err(|e| format!("cannot encode the delete ledger: {e}"))?;
        write_atomic_private(&path, &text)
            .map_err(|e| format!("cannot write {}: {e}", path.display()))
    }
}
