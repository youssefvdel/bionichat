//! The full call history: one JSON object per line, loaded at start and
//! appended as each call finishes.
//!
//! Nothing is truncated: a restarted hub replays the file, sorts it newest
//! first, and seeds its next id from the highest `seq` it saw, so ids stay
//! unique across runs. A delete rewrites the file without that chat's lines.

use std::{
    io::Write as _,
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::request_log::redact_secret;
use super::{CHAT, Hub, sessions::write_atomic_private};

/// At most one wrong-secret row this often. A scan hammering `/mcp` writes one
/// line a minute, not one line a request.
const WRONG_SECRET_INTERVAL: Duration = Duration::from_secs(60);

/// What one finished call reports. A struct rather than six arguments: every
/// call site differs only in how the call ended.
pub(super) struct CallRecord<'a> {
    pub server: &'a str,
    pub tool: &'a str,
    pub arguments: &'a Option<Map<String, Value>>,
    pub started: std::time::Instant,
    pub status: &'a str,
    pub result: Option<String>,
    /// The `running` row this call put in the feed, removed as the real one
    /// replaces it. `None` for a call refused before it was announced.
    pub running: Option<u64>,
}

/// One finished (or refused) tool call, for the live activity feed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityEntry {
    /// Monotonic, so a UI can tell a new call from a re-render of an old one.
    pub seq: u64,
    pub time: String,
    pub server: String,
    pub tool: String,
    pub arguments: Option<Map<String, Value>>,
    pub status: String,
    pub result: Option<String>,
    pub duration_ms: u64,
    /// Short session id, so a feed row can be traced to the chat that asked.
    pub chat: Option<String>,
    /// The OAuth client name behind that session, when the call arrived with a
    /// bearer. Snapshotted at write time: the log answers "what did this client
    /// do" even after the client is renamed or revoked.
    #[serde(default)]
    pub client: Option<String>,
}

impl Hub {
    /// Point the full call history at a file and read it back: one JSON object
    /// per line, in the order it was written. `seq` decides the newest-first
    /// order, and the highest one seen seeds the next id, so a restarted hub
    /// never reuses one.
    pub fn attach_activity_store(self: &Arc<Self>, path: PathBuf) {
        *self.activity_store.lock().expect("activity store lock") = Some(path.clone());
        let Ok(text) = std::fs::read_to_string(&path) else {
            return;
        };
        let loaded: Vec<ActivityEntry> = text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect();
        if let Some(highest) = loaded.iter().map(|entry| entry.seq).max() {
            self.next_id.fetch_max(highest + 1, Ordering::SeqCst);
        }
        let mut feed = self
            .activity
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut all: Vec<ActivityEntry> = feed.drain(..).chain(loaded).collect();
        all.sort_by_key(|a| std::cmp::Reverse(a.seq));
        feed.extend(all);
    }

    /// Rewrite the whole history, oldest first. Used after a delete, which has
    /// to take that chat's lines out of the file as well as out of memory.
    pub(super) fn save_activity(&self) -> Result<(), String> {
        let Some(path) = self
            .activity_store
            .lock()
            .expect("activity store lock")
            .clone()
        else {
            return Ok(());
        };
        let mut lines = String::new();
        let feed = self
            .activity
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        for entry in feed.iter().rev() {
            // A running row exists only in memory: writing it would replay a
            // call that stopped running when the process did.
            if entry.status == "running" {
                continue;
            }
            let line =
                serde_json::to_string(entry).map_err(|e| format!("cannot encode activity: {e}"))?;
            lines.push_str(&line);
            lines.push('\n');
        }
        write_atomic_private(&path, &lines)
            .map_err(|e| format!("cannot write {}: {e}", path.display()))
    }

    /// Announce a call the moment it starts: a row in the feed with
    /// `status: "running"` and no result. Memory only — the window polls the
    /// feed every 400 ms, so the row is on screen while the tool works, and a
    /// restart cannot replay a call that no longer runs.
    ///
    /// Returns its `seq`, so the finished record replaces it instead of
    /// drawing a second row.
    pub(super) fn begin(
        &self,
        server: &str,
        tool: &str,
        arguments: &Option<Map<String, Value>>,
    ) -> u64 {
        let secret = self.token();
        let entry = ActivityEntry {
            seq: self.next_id.fetch_add(1, Ordering::Relaxed),
            time: chrono::Local::now().format("%H:%M:%S").to_string(),
            server: server.to_string(),
            tool: tool.to_string(),
            arguments: redact_arguments(arguments, secret.as_deref()),
            status: "running".to_string(),
            result: None,
            duration_ms: 0,
            chat: CHAT.try_with(|id| Some(id.clone())).unwrap_or(None),
            client: None,
        };
        let seq = entry.seq;
        self.activity
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push_front(entry);
        seq
    }

    /// Record one finished call in the full history and push it to the
    /// dashboard if one is attached. Every call is appended to the history file
    /// as it happens, one JSON object per line, so nothing is lost on restart.
    ///
    /// The secret is cut out of the arguments and of the title derived from them
    /// **before** the entry exists, so the append, the in-memory feed and every
    /// later rewrite of the file all carry the redacted value. A tool *result*
    /// is stored verbatim: it is the client's own output, and redacting it is a
    /// separate decision (REQ-06 says so).
    ///
    /// Returns the write's outcome: a store that refuses the line is reported
    /// here, and the entry is still in memory.
    pub(super) fn note(&self, call: CallRecord<'_>) -> Result<(), String> {
        // The finished row takes the running row's id: the window draws a call
        // under `call-{seq}`, and a new id would make it a different card.
        let seq = match call.running {
            Some(seq) => {
                let mut feed = self
                    .activity
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                feed.retain(|entry| entry.seq != seq);
                seq
            }
            None => self.next_id.fetch_add(1, Ordering::Relaxed),
        };
        let secret = self.token();
        let arguments = redact_arguments(call.arguments, secret.as_deref());
        let mut entry = ActivityEntry {
            seq,
            time: chrono::Local::now().format("%H:%M:%S").to_string(),
            server: call.server.to_string(),
            tool: call.tool.to_string(),
            arguments: arguments.clone(),
            status: call.status.to_string(),
            result: call.result,
            duration_ms: call.started.elapsed().as_millis() as u64,
            chat: CHAT.try_with(|id| Some(id.clone())).unwrap_or(None),
            client: None,
        };
        // The client behind the session, resolved once, at write time.
        if let Some(sid) = entry.chat.as_deref()
            && let Some(visit) = self.visits().into_iter().find(|visit| visit.sid == sid)
            && let Some(client_id) = visit.grant_client
        {
            entry.client = self
                .oauth_grants()
                .into_iter()
                .find(|grant| grant.client_id == client_id)
                .map(|grant| grant.client);
        }
        if let Some(sid) = entry.chat.clone() {
            self.count_call(&sid, Self::call_title(call.tool, &arguments));
        }
        let written = self.append_activity(&entry);
        self.publish(entry);
        written
    }

    /// One line per call. A failure is reported, never swallowed: the entry is
    /// still in memory, and an empty history file is worth a loud log line.
    fn append_activity(&self, entry: &ActivityEntry) -> Result<(), String> {
        let Some(path) = self
            .activity_store
            .lock()
            .expect("activity store lock")
            .clone()
        else {
            return Ok(());
        };
        let written = serde_json::to_string(entry)
            .map_err(|e| format!("cannot encode activity: {e}"))
            .and_then(|line| {
                crate::open_append_private(&path)
                    .and_then(|mut file| file.write_all(format!("{line}\n").as_bytes()))
                    .map_err(|e| format!("cannot append {}: {e}", path.display()))
            });
        if let Err(error) = &written {
            eprintln!("hub: {error}");
        }
        written
    }

    /// Put one entry in the live feed and tell the dashboard. Separate from the
    /// store write, so a call whose line could not be saved is still visible.
    fn publish(&self, entry: ActivityEntry) {
        self.activity
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push_front(entry.clone());
        if let Some(sink) = &self.sink {
            sink.emit(
                "tool-activity",
                serde_json::to_value(&entry).unwrap_or(serde_json::Value::Null),
            );
        }
    }

    /// Write at most one `hub/link` row a minute for the wrong-secret count.
    ///
    /// The window's poll owns this: a headless run has no poll, keeps the count
    /// in memory, and writes no row (REQ-07 says so). The watermark only moves
    /// when the line reached the file, so a failed write rides to the next tick
    /// instead of losing the count.
    pub fn flush_wrong_secret(&self) {
        let (count, reported) = {
            let guard = self
                .wrong_secret
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if guard.count == guard.reported || guard.since.elapsed() < WRONG_SECRET_INTERVAL {
                return;
            }
            (guard.count, guard.reported)
        };
        let delta = count - reported;
        let entry = ActivityEntry {
            seq: self.next_id.fetch_add(1, Ordering::Relaxed),
            time: chrono::Local::now().format("%H:%M:%S").to_string(),
            server: "hub".to_string(),
            tool: "link".to_string(),
            arguments: None,
            status: "error".to_string(),
            result: Some(format!("{delta} requests with a dead secret")),
            duration_ms: 0,
            chat: None,
            client: None,
        };
        if self.append_activity(&entry).is_err() {
            return;
        }
        self.publish(entry);
        let mut guard = self
            .wrong_secret
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.reported = count;
        guard.since = std::time::Instant::now();
    }

    /// Recent activity, newest first, for the dashboard's first paint.
    pub fn activity(&self) -> Vec<ActivityEntry> {
        self.activity
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .cloned()
            .collect()
    }
}

/// The same map with the live secret cut out of every string in it, at any
/// depth: a command, a URL or a path a client sent can carry the link it is
/// talking to, and the title is taken from these values.
fn redact_arguments(
    arguments: &Option<Map<String, Value>>,
    secret: Option<&str>,
) -> Option<Map<String, Value>> {
    let arguments = arguments.as_ref()?;
    let Some(secret) = secret.filter(|secret| !secret.is_empty()) else {
        return Some(arguments.clone());
    };
    Some(
        arguments
            .iter()
            .map(|(key, value)| (key.clone(), redact_value(value, secret)))
            .collect(),
    )
}

/// One argument value with the secret cut out of its strings. Keys are left
/// alone: they are the tool's own parameter names.
fn redact_value(value: &Value, secret: &str) -> Value {
    match value {
        Value::String(text) => Value::String(redact_secret(text, secret)),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| redact_value(item, secret))
                .collect(),
        ),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, value)| (key.clone(), redact_value(value, secret)))
                .collect(),
        ),
        other => other.clone(),
    }
}
