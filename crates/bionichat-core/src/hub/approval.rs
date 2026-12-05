//! Approvals: a prompt the policy raises, held until the dashboard answers it
//! or its timeout runs out.
//!
//! A reply arrives once, through a oneshot, so a double click cannot approve
//! two calls. Session grants die with the process by design.

use std::sync::atomic::Ordering;

use serde::Serialize;
use serde_json::{Map, Value, json};

use super::Hub;

pub(super) struct Pending {
    server: String,
    tool: String,
    arguments: Option<Map<String, Value>>,
    reply: tokio::sync::oneshot::Sender<bool>,
}

/// What the dashboard shows for an open approval prompt.
#[derive(Debug, Clone, Serialize)]
pub struct PendingView {
    pub id: u64,
    pub server: String,
    pub tool: String,
    pub arguments: Option<Map<String, Value>>,
}

impl Hub {
    /// Open approval prompts, for the dashboard banner.
    pub fn pending(&self) -> Vec<PendingView> {
        let mut pending = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut views: Vec<PendingView> = pending
            .iter()
            .map(|(id, entry)| PendingView {
                id: *id,
                server: entry.server.clone(),
                tool: entry.tool.clone(),
                arguments: entry.arguments.clone(),
            })
            .collect();
        views.sort_by_key(|view| view.id);
        pending.retain(|_, _| true);
        views
    }

    /// Answer a prompt once. Returns false when the id is unknown.
    pub fn resolve(&self, id: u64, approve: bool) -> bool {
        self.resolve_inner(id, approve, false)
    }

    /// Approve a prompt and remember it until the app quits: later calls to
    /// the same tool skip the prompt. Deny still wins over this later.
    pub fn resolve_session(&self, id: u64) -> bool {
        self.resolve_inner(id, true, true)
    }

    fn resolve_inner(&self, id: u64, approve: bool, remember: bool) -> bool {
        let entry = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&id);
        match entry {
            Some(pending) => {
                if remember && approve {
                    self.session_allows
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .insert((pending.server.clone(), pending.tool.clone()));
                }
                pending.reply.send(approve).is_ok()
            }
            None => false,
        }
    }

    pub(super) fn session_allowed(&self, server: &str, tool: &str) -> bool {
        self.session_allows
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .contains(&(server.to_string(), tool.to_string()))
    }

    pub(super) async fn ask(
        &self,
        server: &str,
        tool: &str,
        arguments: &Option<Map<String, Value>>,
    ) -> Result<bool, (i64, String)> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (reply, answer) = tokio::sync::oneshot::channel();
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(
                id,
                Pending {
                    server: server.to_string(),
                    tool: tool.to_string(),
                    arguments: arguments.clone(),
                    reply,
                },
            );

        if let Some(sink) = &self.sink {
            sink.emit(
                "approval-requested",
                json!({
                    "id": id,
                    "server": server,
                    "tool": tool,
                    "arguments": arguments,
                }),
            );
        }

        match tokio::time::timeout(self.ask_timeout, answer).await {
            Ok(Ok(true)) => Ok(true),
            Ok(Ok(false)) => Ok(false),
            Ok(Err(_)) => Err((-32002, "approval channel closed".to_string())),
            Err(_) => {
                self.pending
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .remove(&id);
                Err((
                    -32002,
                    format!(
                        "approval timed out after {}s",
                        self.ask_timeout.as_secs().max(1)
                    ),
                ))
            }
        }
    }
}
