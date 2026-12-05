//! Routing: the advertised tool list, the name map that resolves a call back
//! to its server, and the one place a call runs.
//!
//! A name only needs a server prefix when two servers claim it. A visit's
//! project scopes the arguments before the call leaves, so a relative path or
//! a `bash` command lands in that folder without the model knowing the layout.

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
};

use rmcp::model::{CallToolResult, ContentBlock};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::{
    mcp::{self, Client, ToolInfo},
    policy,
    registry::{Decision, Registry, ServerSpec},
};

use super::{
    CHAT, Hub, LIVENESS_TIMEOUT, activity::CallRecord, decision_name, sessions::ActiveCall,
};

/// A call that has started, so the dashboard can light its path up live.
#[derive(Debug, Clone, Serialize)]
pub struct CallStart {
    pub server: String,
    pub tool: String,
    pub arguments: Option<Map<String, Value>>,
    pub at_ms: u64,
}

/// Shorten long text for the activity feed.
fn preview_of(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_string();
    }
    format!("{}…", text.chars().take(limit).collect::<String>())
}

/// The most one result may keep in the history.
///
/// Above it a text is cut by [`preview_of`], so the ceiling is set past the
/// largest report a tool can build: the bash tool caps each of its two streams
/// at 8 KiB, and a JSON string spends six bytes on one escaped control
/// character, so its report tops out near 96 KiB. Nothing a reader parses is
/// ever cut. What does reach the ceiling — a 10,000-line `read` — is prose the
/// window never opens.
const RESULT_LIMIT: usize = 256 * 1024;

/// What the history keeps of a tool's result.
///
/// Whole, not a preview. The window parses a shell's report to find what the
/// command printed and the code it exited with, and a preview cut mid-object is
/// not JSON: the console then printed the raw object and the exit tag was lost,
/// so a failing build showed `{ "exit_code": 1, …` and no tag at all. A cut
/// belongs to the view, which shows what it can and scrolls the rest.
fn stored_result(text: &str) -> String {
    preview_of(text, RESULT_LIMIT)
}

impl Hub {
    pub(super) fn sessions(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<Client>>> {
        self.sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn cached(&self, name: &str) -> Option<Arc<Client>> {
        self.sessions().get(name).cloned()
    }

    pub fn forget(&self, name: &str) {
        self.sessions().remove(name);
        // Name ownership may have changed hands: the next list rebuilds it.
        self.aliases
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .retain(|_, owner| owner.0 != name);
        self.catalog
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(name);
    }

    /// `None` when no session exists; `Some(closed)` for a live one.
    ///
    /// `RunningService::is_closed()` only reflects an explicit cancel, so a
    /// child that dies under us still reports open. Ask the peer instead.
    pub async fn session_closed(&self, name: &str) -> Option<bool> {
        let client = self.cached(name)?;
        if client.is_closed() {
            return Some(true);
        }
        let answered = tokio::time::timeout(LIVENESS_TIMEOUT, client.list_all_tools()).await;
        Some(answered.is_err() || answered.is_ok_and(|result| result.is_err()))
    }

    /// Reuse the live session for `spec`, connecting on first use. A server
    /// quarantined by the supervisor refuses to start until someone releases it.
    pub async fn session_for(&self, spec: &ServerSpec) -> Result<Arc<Client>, String> {
        if self.is_quarantined(&spec.name) {
            return Err(format!(
                "`{}` crashed; press Restart or enable auto-restart",
                spec.name
            ));
        }
        if let Some(client) = self.cached(&spec.name) {
            return Ok(client);
        }
        let client = Arc::new(mcp::connect(spec).await?);
        self.sessions().insert(spec.name.clone(), client.clone());
        Ok(client)
    }

    fn quarantine(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
        self.quarantine
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn is_quarantined(&self, name: &str) -> bool {
        self.quarantine().contains(name)
    }

    pub fn hold(&self, name: &str) {
        self.quarantine().insert(name.to_string());
    }

    pub fn release(&self, name: &str) {
        self.quarantine().remove(name);
    }

    /// Tool list for one server, reconnecting once if the cached child died.
    /// Every success also refreshes the read-only catalog the policy reads.
    pub async fn tools_for(&self, spec: &ServerSpec) -> Result<Vec<ToolInfo>, String> {
        let client = self.session_for(spec).await?;
        match mcp::list_tools(&client).await {
            Ok(tools) => {
                self.remember(&spec.name, &tools);
                Ok(tools)
            }
            Err(first) => {
                self.forget(&spec.name);
                let fresh = self.session_for(spec).await?;
                let tools = mcp::list_tools(&fresh)
                    .await
                    .map_err(|second| format!("{first}; after reconnect: {second}"))?;
                self.remember(&spec.name, &tools);
                Ok(tools)
            }
        }
    }

    fn remember(&self, server: &str, tools: &[ToolInfo]) {
        self.set_tools_error(server, None);
        self.listed
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(server.to_string(), tools.to_vec());
        let hints = tools
            .iter()
            .map(|tool| (tool.name.clone(), tool.read_only))
            .collect();
        self.catalog
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(server.to_string(), hints);
    }

    /// Unknown tools are treated as mutating, so a cold call asks instead of
    /// silently skipping the gate.
    fn read_only_cached(&self, server: &str, tool: &str) -> bool {
        self.catalog
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(server)
            .and_then(|hints| hints.get(tool).copied())
            .unwrap_or(false)
    }

    /// Whether a bare or `server__tool` name is read-only, from the last known
    /// catalog. The scope gate asks before routing, when the call has not
    /// resolved a server yet. Unknown names count as mutating.
    pub(crate) fn tool_is_read_only(&self, name: &str) -> bool {
        let catalog = self
            .catalog
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((server, tool)) = name.split_once("__") {
            return catalog
                .get(server)
                .and_then(|tools| tools.get(tool))
                .copied()
                .unwrap_or(false);
        }
        // `<namespace>_<tool>`, the advertised form: resolve it back to the
        // server first, or a write tool would be scored as read and a read
        // token would be refused its own call.
        let registry = self.registry();
        for spec in &registry.servers {
            let prefix = format!("{}_", spec.namespace());
            if let Some(tool) = name.strip_prefix(&prefix)
                && let Some(read_only) = catalog
                    .get(&spec.name)
                    .and_then(|tools| tools.get(tool))
            {
                return *read_only;
            }
        }
        catalog
            .values()
            .any(|tools| tools.get(name).copied().unwrap_or(false))
    }

    /// Namespaced union across every registered server, with the effective
    /// policy attached so the dashboard can render the dropdown.
    pub async fn tools_union(&self) -> Vec<Value> {
        let registry = self.registry();
        let mut listed: Vec<(ServerSpec, ToolInfo)> = Vec::new();
        for spec in &registry.servers {
            let cached = self
                .listed
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .get(&spec.name)
                .cloned();
            match cached {
                Some(tools) => {
                    self.set_tools_error(&spec.name, None);
                    listed.extend(tools.into_iter().map(|tool| (spec.clone(), tool)));
                }
                None => match self.tools_for(spec).await {
                    Ok(tools) => {
                        self.set_tools_error(&spec.name, None);
                        listed.extend(tools.into_iter().map(|tool| (spec.clone(), tool)));
                    }
                    Err(error) => {
                        eprintln!("hub: server `{}` unavailable: {error}", spec.name);
                        self.set_tools_error(&spec.name, Some(error));
                    }
                },
            }
        }
        // A name only needs a server prefix when two servers claim it. One
        // server means the client sees `read`, not `core_read`: the prefix is
        // routing, and routing the client can see is noise in the model's
        // context and in every UI that lists tools.
        let mut raw: HashMap<&str, usize> = HashMap::new();
        for (_, tool) in &listed {
            *raw.entry(tool.name.as_str()).or_default() += 1;
        }
        let mut routes = self
            .aliases
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        routes.clear();
        let mut seen: HashMap<String, &str> = HashMap::new();
        let mut out = Vec::with_capacity(listed.len());
        for (spec, tool) in &listed {
            // Built-ins keep their short names (`read`, `bash`): they are the
            // tool set every client already knows. Any other server's tools are
            // `<name>_<tool>`, so two servers can both offer `read` without one
            // silently winning. Both forms stay resolvable below.
            let name = if spec.builtin {
                tool.name.clone()
            } else {
                spec.advertised(&tool.name)
            };
            if let Some(owner) = seen.insert(name.clone(), &spec.name) {
                eprintln!(
                    "hub: `{name}` is advertised by both `{owner}` and `{}`",
                    spec.name
                );
            }
            routes.insert(name.clone(), (spec.name.clone(), tool.name.clone()));
            // Aliases, both directions: a bare name while exactly one server
            // provides it (an added server's tools still answer to `read`), and
            // the `<namespace>_<tool>` form for a built-in (a client that
            // learned `core_read` while the prefix was universal).
            if raw.get(tool.name.as_str()).copied().unwrap_or(0) == 1
                && !routes.contains_key(tool.name.as_str())
            {
                routes.insert(tool.name.clone(), (spec.name.clone(), tool.name.clone()));
            }
            if spec.builtin
                && !routes.contains_key(&spec.advertised(&tool.name))
            {
                routes.insert(
                    spec.advertised(&tool.name),
                    (spec.name.clone(), tool.name.clone()),
                );
            }
            let decision =
                policy::decision(&registry.policies, &spec.name, &tool.name, tool.read_only);
            out.push(json!({
                "name": name,
                "description": match &tool.description {
                    Some(description) if name == tool.name => description.clone(),
                    Some(description) => format!("[{}] {description}", spec.namespace()),
                    None => format!("[{}]", spec.namespace()),
                },
                "inputSchema": tool.input_schema,
                "annotations": { "readOnlyHint": tool.read_only },
                "policy": decision_name(decision),
            }));
        }
        out
    }

    /// Map an advertised tool name to its server and real tool name.
    fn resolve_tool(&self, name: &str) -> Option<(String, String)> {
        if let Some(found) = self
            .aliases
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(name)
            .cloned()
        {
            return Some(found);
        }

        let registry = self.registry();
        let mut candidates: Vec<(String, String)> = Vec::new();
        for spec in &registry.servers {
            let prefix = format!("{}_", spec.namespace());
            if let Some(tool) = name.strip_prefix(&prefix)
                && !tool.is_empty()
            {
                candidates.push((spec.name.clone(), tool.to_string()));
            }
        }
        match candidates.len() {
            1 => candidates.pop(),
            0 => None,
            _ => {
                // One namespace, several servers (the built-ins share `core`):
                // pick the server that was last seen providing that tool.
                let catalog = self
                    .catalog
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let tool = name
                    .split_once('_')
                    .map(|(_, rest)| rest.to_string())
                    .unwrap_or_default();
                let hit = candidates
                    .iter()
                    .find(|(server, _)| {
                        catalog
                            .get(server)
                            .is_some_and(|hints| hints.contains_key(&tool))
                    })
                    .cloned();
                hit.or_else(|| candidates.into_iter().next())
            }
        }
    }

    /// A visit moved into a project must act inside that folder: `bash` runs
    /// there and relative file paths resolve there, without the model having
    /// to know the layout. `No project` changes nothing.
    pub(crate) fn scope_arguments(
        &self,
        tool: &str,
        arguments: Option<Map<String, Value>>,
    ) -> Option<Map<String, Value>> {
        let Ok(sid) = CHAT.try_with(|id| id.clone()) else {
            return arguments;
        };
        let project = match self
            .clients
            .lock()
            .expect("clients lock")
            .get(&sid)
            .and_then(|visit| visit.project.clone())
        {
            Some(project) => project,
            // `No project`: hand the arguments through untouched.
            None => return arguments,
        };
        // The project is stored as the absolute folder the user added, so the
        // scope is that exact path: no `~/Projects` join, no guessing.
        let root = PathBuf::from(project);
        let mut args = arguments.unwrap_or_default();
        match tool {
            "bash" => {
                args.entry("workdir")
                    .or_insert_with(|| Value::String(root.display().to_string()));
            }
            "read" | "write" | "edit" => {
                if let Some(Value::String(path)) = args.get_mut("path")
                    && std::path::Path::new(path.as_str()).is_relative()
                {
                    *path = root.join(path.as_str()).display().to_string();
                }
            }
            _ => {}
        }
        Some(args)
    }

    /// Resolve a name, building the catalogue once if the route map is cold:
    /// a bare name is only in the map after a `tools/list`, and a caller with
    /// a tool in front of it must not be told the tool is missing.
    async fn resolve_live(&self, name: &str) -> Result<(String, String), (i64, String)> {
        if let Some(found) = self.resolve_tool(name) {
            return Ok(found);
        }
        self.tools_union().await;
        self.resolve_tool(name).ok_or_else(|| {
            (
                -32602,
                format!(
                    "unknown tool `{name}` (tools are named as their server lists them, e.g. `bash`; `core_bash` also works)"
                ),
            )
        })
    }

    /// Tell a dashboard that a call started.
    fn announce(&self, server: &str, tool: &str, arguments: &Option<Map<String, Value>>) {
        if let Some(sink) = &self.sink {
            sink.emit(
                "tool-start",
                serde_json::to_value(CallStart {
                    server: server.to_string(),
                    tool: tool.to_string(),
                    arguments: arguments.clone(),
                    at_ms: std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis() as u64)
                        .unwrap_or_default(),
                })
                .unwrap_or(serde_json::Value::Null),
            );
        }
    }

    /// The policy gate. Deny always wins, even over a session grant; an Ask
    /// without a grant waits for the dashboard. A refusal is already noted.
    async fn gate(
        &self,
        registry: &Registry,
        server: &str,
        tool: &str,
        arguments: &Option<Map<String, Value>>,
        started: std::time::Instant,
    ) -> Result<(), (i64, String)> {
        let read_only = self.read_only_cached(server, tool);
        let refused = |status: &'static str, error: (i64, String)| {
            let _ = self.note(CallRecord {
                server,
                tool,
                arguments,
                started,
                status,
                result: None,
            });
            error
        };
        match policy::decision(&registry.policies, server, tool, read_only) {
            Decision::Deny => Err(refused("denied", (-32001, "denied by policy".to_string()))),
            Decision::Ask if !self.session_allowed(server, tool) => {
                match self.ask(server, tool, arguments).await {
                    Ok(true) => Ok(()),
                    Ok(false) => Err(refused(
                        "denied",
                        (-32001, "denied in the dashboard".to_string()),
                    )),
                    Err(failure) => Err(refused("timeout", failure)),
                }
            }
            Decision::Ask | Decision::Allow => Ok(()),
        }
    }

    /// Time-awareness: every result carries the server clock, so a remote
    /// agent always knows *when* it observed something. The stamp rides inside
    /// the payload's own text block: clients that render only one block were
    /// dropping the actual output otherwise.
    fn stamp(result: &mut CallToolResult) {
        let stamp = format!(
            "[server time {} (local) = {}]",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S %:z"),
            chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ"),
        );
        match result
            .content
            .iter_mut()
            .rev()
            .find_map(|block| match block {
                ContentBlock::Text(text) => Some(text),
                _ => None,
            }) {
            Some(text) => {
                text.text.push_str("\n\n");
                text.text.push_str(&stamp);
            }
            None => result.content.push(ContentBlock::text(stamp)),
        }
    }

    pub(super) async fn route_call(
        &self,
        name: &str,
        arguments: Option<Map<String, Value>>,
    ) -> Result<Value, (i64, String)> {
        let arguments = self.scope_arguments(name, arguments);
        let (server, tool) = self.resolve_live(name).await?;
        let started = std::time::Instant::now();
        let _active = CHAT
            .try_with(|id| Some(id.clone()))
            .unwrap_or(None)
            .map(|sid| ActiveCall::begin(self.active.clone(), sid));
        self.announce(&server, &tool, &arguments);
        let registry = self.registry();
        let spec = registry.server(&server).cloned().ok_or_else(|| {
            let _ = self.note(CallRecord {
                server: &server,
                tool: &tool,
                arguments: &arguments,
                started,
                status: "error",
                result: Some("no registered server".into()),
            });
            (-32602, format!("no registered server `{server}`"))
        })?;
        // Policy first: a denied call must not start a server or touch the disk.
        self.gate(&registry, &server, &tool, &arguments, started)
            .await?;
        let client = self.session_for(&spec).await.map_err(|error| {
            let _ = self.note(CallRecord {
                server: &server,
                tool: &tool,
                arguments: &arguments,
                started,
                status: "error",
                result: Some(preview_of(&error, 220)),
            });
            (-32603, error)
        })?;
        let mut result = mcp::call_tool(&client, &tool, arguments.clone())
            .await
            .map_err(|error| {
                self.forget(&spec.name);
                let _ = self.note(CallRecord {
                    server: &server,
                    tool: &tool,
                    arguments: &arguments,
                    started,
                    status: "error",
                    result: Some(preview_of(&error, 220)),
                });
                // A tool the server does not have is a bad request, not an
                // internal failure; agents retry differently on -32602.
                let code = if error.contains("unknown tool") {
                    -32602
                } else {
                    -32603
                };
                (code, error)
            })?;
        // Read the tool's own answer before the stamp is added: an empty result
        // gets a block holding only the hub's clock, and that clock is not the
        // tool's text. An error card would print it as the reason the call
        // failed.
        let answered = !result.content.is_empty();
        Self::stamp(&mut result);
        // A tool can answer with a failure: the request was valid, the work was
        // not done (`CallToolResult::error`). The call is only `ok` when the
        // tool says it is, or says nothing — a denied write once drew a
        // `Created` card because the answer's flag was never read.
        let failed = result.is_error.unwrap_or(false);
        let mut value = serde_json::to_value(result).map_err(|e| (-32603, e.to_string()))?;
        self.publish_images(&mut value, &tool);
        let stored = if answered {
            value
                .pointer("/content/0/text")
                .and_then(Value::as_str)
                .map(stored_result)
        } else {
            None
        };
        let _ = self.note(CallRecord {
            server: &server,
            tool: &tool,
            arguments: &arguments,
            started,
            status: if failed { "error" } else { "ok" },
            result: stored,
        });
        Ok(value)
    }
}
