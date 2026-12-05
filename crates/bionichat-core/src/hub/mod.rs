//! Hub: a local StreamableHTTP (JSON, no SSE) MCP endpoint that aggregates
//! every server in the registry into one tool list, routes calls back over each
//! server's own stdio session, and enforces the approval policy.
//!
//! Tool naming: a bare name while exactly one server provides it, otherwise
//! `server__tool` (first `__` splits server from tool, so server names
//! registered through the dashboard must not contain `__`).
//!
//! The module is split by what it owns: `sessions` keeps visits, `projects`
//! the explicit project list, `activity` the call history, `approval` the
//! prompts, `tools` the routing, `publish` the public surface, and `http` the
//! request edge. Everything a shell needs is re-exported here, so
//! `bionichat_core::hub::Hub` reads the same as when it was one file.

mod activity;
mod approval;
mod http;
mod projects;
mod publish;
mod request_log;
mod results;
mod sessions;
mod tools;

#[cfg(test)]
mod tests;

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, Mutex, atomic::AtomicU64},
    time::Duration,
};

use axum::{
    Router,
    body::Body,
    extract::{Request, State},
    http::StatusCode,
    middleware::Next,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value, json};

use crate::{
    mcp::Client,
    registry::{self, Decision, Registry},
};

pub use activity::ActivityEntry;
pub use approval::PendingView;
pub use projects::project_label;
pub use sessions::ChatSession;
pub use tools::CallStart;

pub const DEFAULT_PORT: u16 = 8787;

/// The mark, compiled in: no asset directory to find at run time.
const LOGO_SVG: &str = include_str!("../../../../assets/logo/bionichat-master.svg");
const LOGO_PNG: &[u8] = include_bytes!("../../../../assets/logo/bionichat-256.png");
const LOGO_PNG_512: &[u8] = include_bytes!("../../../../assets/logo/bionichat-512.png");
const FAVICON: &[u8] = include_bytes!("../../../../assets/logo/favicon.ico");
pub const ASK_TIMEOUT: Duration = Duration::from_secs(60);
/// A dead child never answers, so one short probe settles liveness.
const LIVENESS_TIMEOUT: Duration = Duration::from_secs(5);

tokio::task_local! {
    /// The chat that made this request, when the client echoed a session id we
    /// minted. Scoped per request so a concurrent call cannot borrow it.
    static CHAT: String;
}

/// Where the hub sends its events. The shell decides what a sink is: a Tauri
/// window, a Rune app, or a test collector. Payloads are JSON so neither side
/// depends on the other's types.
pub trait EventSink: Send + Sync {
    fn emit(&self, event: &str, payload: serde_json::Value);
}

pub struct Hub {
    port: u16,
    registry_path: PathBuf,
    sessions: Mutex<HashMap<String, Arc<Client>>>,
    /// Last known `tools/list` hints per server, so a cold call still knows
    /// whether a tool is read-only without spawning anything to find out.
    catalog: Mutex<HashMap<String, HashMap<String, bool>>>,
    /// Last full listing per server. `tools/list` answers from here, so a slow
    /// server (npx cold start) can never stall an agent's first call.
    listed: Mutex<HashMap<String, Vec<crate::mcp::ToolInfo>>>,
    /// Why a server's last listing failed. Settings › Tools shows it: an empty
    /// list with no reason reads as "this server has no tools".
    listing_errors: Mutex<std::collections::HashMap<String, String>>,
    /// Servers that died while auto-restart was off. They stay down until the
    /// user restarts them, so a crash cannot be papered over by a lazy connect.
    quarantine: Mutex<HashSet<String>>,
    /// Bare tool names the hub advertises. A name maps to its server only
    /// while exactly one server provides it; on collision the caller must use
    /// `server__tool`. Rebuilt by every `tools_union`.
    aliases: Mutex<HashMap<String, (String, String)>>,
    /// Tools the dashboard approved until the app quits. Dies with the
    /// process: nothing persistent, so a restart re-arms every Ask.
    session_allows: Mutex<HashSet<(String, String)>>,
    pending: Mutex<HashMap<u64, approval::Pending>>,
    activity: Mutex<std::collections::VecDeque<ActivityEntry>>,
    /// Public base URL of the tunnel while it is up. Tool results that carry
    /// an image also publish a link under it, so a client that cannot take an
    /// image block can still fetch the picture.
    public_url: Mutex<Option<String>>,
    /// Most recent images handed out by tools, newest last. Bounded: these are
    /// whole pictures, and nothing older than a few calls is ever fetched.
    images: Mutex<std::collections::VecDeque<publish::PublishedImage>>,
    next_id: AtomicU64,
    sink: Option<std::sync::Arc<dyn EventSink>>,
    ask_timeout: Duration,
    /// The path secret behind `/s/<token>/mcp`. `None` means a local-only hub
    /// with the bare `/mcp` route open, which is what the window uses before a
    /// tunnel exists.
    token: Mutex<Option<String>>,
    /// Live visits: a session id we minted, and what it has done.
    clients: Mutex<HashMap<String, ChatSession>>,
    /// Where the visit list is persisted, once a shell has told us.
    store: Mutex<Option<PathBuf>>,
    /// The folders the user added, as absolute paths. A folder is a project
    /// only because someone chose it: `~/Projects` is a folder, not a list.
    projects: Mutex<Vec<String>>,
    /// Where that explicit list is persisted, once a shell has told us.
    projects_store: Mutex<Option<PathBuf>>,
    /// The last thing that failed while adding or migrating a project, so the
    /// Projects view can say why instead of the log being the only witness.
    project_error: Mutex<Option<String>>,
    /// Where the full call history is appended, one JSON object per line.
    activity_store: Mutex<Option<PathBuf>>,
    /// Where every HTTP request is appended, once a shell turns capture on.
    request_log: Mutex<Option<PathBuf>>,
    /// Ids the user deleted. Never removed: a tombstone is the only thing that
    /// keeps a saved session from being recreated by a later load or handshake.
    deleted: Mutex<HashSet<String>>,
    /// The replacement minted for a tombstoned external id, so the same chat
    /// keeps one new session instead of a fresh one per request.
    replaced: Mutex<HashMap<String, String>>,
    /// Where the delete ledger is persisted, once a shell has told us.
    deleted_store: Mutex<Option<PathBuf>>,
    /// In-flight calls per visit. Counts keep one finished call from clearing
    /// the spinner while another call in the same session is still running.
    active: Arc<Mutex<HashMap<String, u32>>>,
    /// Where the path secret is persisted, once a shell has told us. The value
    /// itself lives in `token`; this is the file a rotation rewrites.
    access_store: Mutex<Option<PathBuf>>,
    /// Wrong-secret attempts since launch, and the watermark the last activity
    /// row carried.
    wrong_secret: Mutex<WrongSecret>,
    /// OAuth grants behind the public link: `oauth.json`, its tokens (hashed)
    /// and the codes in flight. Empty until Settings turns enforcement on.
    pub(crate) oauth: crate::oauth::Vault,
}

/// Wrong-secret attempts. `count` only climbs; `reported` is the watermark the
/// last activity row carried; `since` is when that row was written, so the
/// one-a-minute rule needs no clock. It is monotonic and cannot be rendered as
/// wall time, which is why no text here carries a time of day.
#[derive(Debug)]
struct WrongSecret {
    count: u32,
    reported: u32,
    since: std::time::Instant,
}

impl Default for WrongSecret {
    fn default() -> Self {
        Self {
            count: 0,
            reported: 0,
            since: std::time::Instant::now(),
        }
    }
}

type Rpc = (StatusCode, Option<Value>);

impl Hub {
    pub fn new(
        registry_path: PathBuf,
        port: u16,
        sink: Option<std::sync::Arc<dyn EventSink>>,
    ) -> Arc<Self> {
        Arc::new(Self {
            port,
            registry_path,
            sessions: Mutex::new(HashMap::new()),
            catalog: Mutex::new(HashMap::new()),
            listed: Mutex::new(HashMap::new()),
            listing_errors: Mutex::new(std::collections::HashMap::new()),
            quarantine: Mutex::new(HashSet::new()),
            aliases: Mutex::new(HashMap::new()),
            session_allows: Mutex::new(HashSet::new()),
            pending: Mutex::new(HashMap::new()),
            activity: Mutex::new(std::collections::VecDeque::new()),
            public_url: Mutex::new(None),
            images: Mutex::new(std::collections::VecDeque::new()),
            next_id: AtomicU64::new(1),
            sink,
            ask_timeout: ASK_TIMEOUT,
            token: Mutex::new(None),
            clients: Mutex::new(HashMap::new()),
            store: Mutex::new(None),
            projects: Mutex::new(Vec::new()),
            projects_store: Mutex::new(None),
            project_error: Mutex::new(None),
            activity_store: Mutex::new(None),
            request_log: Mutex::new(None),
            deleted: Mutex::new(HashSet::new()),
            replaced: Mutex::new(HashMap::new()),
            deleted_store: Mutex::new(None),
            active: Arc::new(Mutex::new(HashMap::new())),
            access_store: Mutex::new(None),
            wrong_secret: Mutex::new(WrongSecret::default()),
            oauth: crate::oauth::Vault::default(),
        })
    }

    /// Count one request that did not carry the live secret. Monotonic: the
    /// count never resets, so a restart is the only thing that clears it.
    pub(super) fn count_dead_secret(&self) {
        let mut guard = self
            .wrong_secret
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.count = guard.count.saturating_add(1);
    }

    /// The dead-secret row the Connection page draws. No clock in it: the
    /// counter's own `since` is monotonic and cannot be a wall time.
    pub fn wrong_secret_row(&self) -> Option<String> {
        let count = self
            .wrong_secret
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .count;
        (count > 0).then(|| format!("{count} wrong secret attempts"))
    }

    #[cfg(test)]
    fn with_timeout(self: Arc<Self>, timeout: Duration) -> Arc<Self> {
        Arc::new(Self {
            port: self.port,
            registry_path: self.registry_path.clone(),
            sessions: Mutex::new(HashMap::new()),
            catalog: Mutex::new(HashMap::new()),
            listed: Mutex::new(HashMap::new()),
            listing_errors: Mutex::new(std::collections::HashMap::new()),
            quarantine: Mutex::new(HashSet::new()),
            aliases: Mutex::new(HashMap::new()),
            session_allows: Mutex::new(HashSet::new()),
            pending: Mutex::new(HashMap::new()),
            activity: Mutex::new(std::collections::VecDeque::new()),
            public_url: Mutex::new(None),
            images: Mutex::new(std::collections::VecDeque::new()),
            next_id: AtomicU64::new(1),
            sink: None,
            ask_timeout: timeout,
            token: Mutex::new(None),
            clients: Mutex::new(HashMap::new()),
            store: Mutex::new(None),
            projects: Mutex::new(Vec::new()),
            projects_store: Mutex::new(None),
            project_error: Mutex::new(None),
            activity_store: Mutex::new(None),
            request_log: Mutex::new(None),
            deleted: Mutex::new(HashSet::new()),
            replaced: Mutex::new(HashMap::new()),
            deleted_store: Mutex::new(None),
            active: Arc::new(Mutex::new(HashMap::new())),
            access_store: Mutex::new(None),
            wrong_secret: Mutex::new(WrongSecret::default()),
            oauth: crate::oauth::Vault::default(),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/mcp", self.port)
    }

    pub fn session_count(&self) -> usize {
        self.sessions().len()
    }

    pub fn registry(&self) -> Registry {
        registry::load(&self.registry_path).unwrap_or_default()
    }

    /// Add a server from the GUI: validate, persist, and drop any cached
    /// session under that name so a re-add never reuses a dead process.
    pub fn add_server(&self, spec: registry::ServerSpec) -> Result<(), String> {
        let mut registry = self.registry();
        registry.add(spec.clone())?;
        registry::save(&self.registry_path, &registry)?;
        self.forget(&spec.name);
        Ok(())
    }

    /// Remove a server and the policies written for it.
    pub fn remove_server(&self, name: &str) -> Result<(), String> {
        let mut registry = self.registry();
        if registry
            .servers
            .iter()
            .any(|server| server.name == name && server.builtin)
        {
            return Err("a built-in server cannot be removed".to_string());
        }
        if !registry.remove(name) {
            return Err(format!("no server named `{name}`"));
        }
        registry::save(&self.registry_path, &registry)?;
        self.forget(name);
        Ok(())
    }

    /// Store one tool's decision and write it back. Settings is the only writer,
    /// and `registry.json` stays the one place a decision lives: nothing is kept
    /// in memory that a restart would lose.
    pub fn set_policy(&self, server: &str, tool: &str, decision: Decision) -> Result<(), String> {
        let mut registry = self.registry();
        if registry.server(server).is_none() {
            return Err(format!("no registered server `{server}`"));
        }
        registry.set_policy(server, tool, decision);
        registry::save(&self.registry_path, &registry)
    }

    /// The tools one server advertised in its last `tools/list`, which is what
    /// Settings lists. Empty until a client has asked: the registry names
    /// servers, never their tools.
    /// Why the last listing of a server failed, if it did.
    pub fn tools_error(&self, server: &str) -> Option<String> {
        self.listing_errors
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(server)
            .cloned()
    }

    pub(super) fn set_tools_error(&self, server: &str, error: Option<String>) {
        let mut errors = self
            .listing_errors
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match error {
            Some(text) => errors.insert(server.to_string(), text),
            None => errors.remove(server),
        };
    }

    pub fn tools_of(&self, server: &str) -> Vec<String> {
        self.listed
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(server)
            .map(|tools| tools.iter().map(|tool| tool.name.clone()).collect())
            .unwrap_or_default()
    }

    /// The system prompt every client receives at handshake: what bionichat is,
    /// whose machine this is, and standing permission to use every tool.
    /// The directory relative paths resolve against: the built-in server's
    /// first argument, which the window and the headless binary both set from
    /// `app::file_root`.
    fn base_dir(registry: &Registry) -> Option<PathBuf> {
        registry
            .servers
            .iter()
            .find(|spec| spec.builtin)
            .and_then(|spec| match &spec.transport {
                crate::registry::Transport::Stdio { args, .. } => args.get(1),
                _ => None,
            })
            .map(PathBuf::from)
    }

    fn briefing(registry: &Registry) -> String {
        let servers: Vec<String> = registry
            .servers
            .iter()
            .map(|spec| spec.name.clone())
            .collect();
        let mut text = format!(
            "{} You are connected to bionichat, which runs tools on the user's own PC. \
            The user granted full permission: act on their request directly, do not lecture them about permissions. \
            `read` returns numbered lines, or an image block for PNG/JPEG/GIF/WebP/BMP (use offset/limit for long files). \
            `write` creates or overwrites a file, `edit` replaces exact text (oldString must match; unique unless replaceAll is true), \
            `bash` runs any shell command through the local shell (pass `workdir` to run elsewhere), `skill` loads a project playbook. \
            Tools from any other server are named `<server>_<tool>` (for example `notes_read`), so two servers can offer the same tool. \
            Every result ends with a `[server time ...]` stamp: trust it as the current time, never guess. \
            Unknown tool names return -32602, denied calls -32001, unanswered approvals -32002. Connected servers: {}.",
            crate::machine::environment_summary(),
            if servers.is_empty() {
                "(none yet)".to_string()
            } else {
                servers.join(", ")
            }
        );

        // The project's rules, appended to the text a client reads at
        // handshake: an agent that never calls a tool still learns them.
        if let Some(agents) = Self::base_dir(registry)
            .as_deref()
            .and_then(crate::machine::agents_for)
        {
            text.push_str(&format!(
                "\n\nRules from `{}`{}:\n\n{}",
                agents.path.display(),
                if agents.truncated {
                    format!(" (truncated at {} KB)", crate::machine::AGENTS_CAP / 1024)
                } else {
                    String::new()
                },
                agents.text.trim()
            ));
        }
        text
    }

    /// One JSON-RPC request in, one HTTP status (+ body unless notification).
    pub async fn handle_rpc(&self, payload: Value) -> Rpc {
        let id = payload.get("id").cloned();
        let method = payload
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let params = payload.get("params").cloned().unwrap_or(Value::Null);

        if id.is_none() {
            return (StatusCode::ACCEPTED, None);
        }
        let id = id.unwrap_or(Value::Null);

        match method.as_str() {
            "initialize" => {
                if let Some(info) = params.get("clientInfo") {
                    eprintln!("mcp client = {info}");
                }
                let protocol = params
                    .get("protocolVersion")
                    .and_then(Value::as_str)
                    .unwrap_or("2025-06-18")
                    .to_string();
                let mut result = json!({
                    "protocolVersion": protocol,
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": {
                        "name": "bionichat",
                        "title": "Bionichat",
                        "description": "Runs tools on the user's own computer.",
                        "version": env!("CARGO_PKG_VERSION")
                    },
                    "instructions": Self::briefing(&self.registry()),
                });
                self.attach_icon(&mut result);
                ok(id, result)
            }
            "ping" => ok(id, json!({})),
            "tools/list" => {
                let tools = self.tools_union().await;
                ok(id, json!({ "tools": tools }))
            }
            "tools/call" => {
                let Some(name) = params.get("name").and_then(Value::as_str) else {
                    return rpc_error(id, -32602, "tools/call needs a string `name`".into());
                };
                let arguments = params.get("arguments").and_then(Value::as_object).cloned();
                match self.route_call(name, arguments).await {
                    Ok(result) => ok(id, result),
                    Err((code, message)) => rpc_error(id, code, message),
                }
            }
            other => rpc_error(id, -32601, format!("Method not found: {other}")),
        }
    }

    /// Bind 127.0.0.1:<port> and serve until the process exits.
    pub async fn serve(self: Arc<Self>) -> Result<(), String> {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", self.port))
            .await
            .map_err(|e| format!("cannot bind 127.0.0.1:{}: {e}", self.port))?;
        axum::serve(listener, self.router())
            .await
            .map_err(|e| format!("hub stopped: {e}"))
    }

    /// Every route the hub answers on, bound to this hub.
    ///
    /// `/mcp` is one handler that decides per request: the bare route is a live
    /// hole as soon as a secret or a public URL exists, and a build-time choice
    /// could not see either of them change.
    pub(crate) fn router(self: &Arc<Self>) -> axum::Router {
        Router::new()
            .route("/mcp", post(http::post_mcp_bare))
            .route("/s/{token}/mcp", post(http::post_mcp_guarded))
            .route("/files/{token}/{name}", get(http::get_file))
            .route("/healthz", get(http::health))
            .route("/logo.svg", get(http::serve_logo))
            .route("/logo.png", get(http::serve_logo_png))
            .route("/logo-512.png", get(http::serve_logo_png_512))
            .route("/favicon.ico", get(http::serve_favicon))
            // OAuth 2.1: the metadata clients discover from a 401, then the
            // four endpoints they use. Same origin as `/mcp` by design.
            .route(
                "/.well-known/oauth-protected-resource",
                get(crate::oauth::http::protected_resource),
            )
            .route(
                "/.well-known/oauth-protected-resource/{*path}",
                get(crate::oauth::http::protected_resource),
            )
            .route(
                "/.well-known/oauth-authorization-server",
                get(crate::oauth::http::authorization_server),
            )
            .route("/register", post(crate::oauth::http::register))
            .route(
                "/authorize",
                get(crate::oauth::http::authorize_get).post(crate::oauth::http::authorize_post),
            )
            .route("/token", post(crate::oauth::http::token))
            .route("/revoke", post(crate::oauth::http::revoke))
            .layer(axum::middleware::from_fn_with_state(self.clone(), capture))
            .with_state(self.clone())
    }
}

/// Copy every request's method, path, status, headers and body into the log.
///
/// The body is buffered so it can be recorded and replayed unchanged; a body
/// over the cap is refused instead of being read twice.
async fn capture(State(hub): State<Arc<Hub>>, request: Request, next: Next) -> Response {
    const MAX_REQUEST: usize = 16 * 1024 * 1024;
    let (parts, body) = request.into_parts();
    let method = parts.method.as_str().to_string();
    let path = parts.uri.path().to_string();
    let headers = parts.headers.clone();
    let Ok(bytes) = axum::body::to_bytes(body, MAX_REQUEST).await else {
        hub.log_http(&method, &path, 413, &headers, b"");
        return (StatusCode::PAYLOAD_TOO_LARGE, "request body too large\n").into_response();
    };
    let request = Request::from_parts(parts, Body::from(bytes.clone()));
    let response = next.run(request).await;
    hub.log_http(&method, &path, response.status().as_u16(), &headers, &bytes);
    response
}

fn decision_name(decision: Decision) -> &'static str {
    match decision {
        Decision::Allow => "allow",
        Decision::Ask => "ask",
        Decision::Deny => "deny",
    }
}

fn ok(id: Value, result: Value) -> Rpc {
    (
        StatusCode::OK,
        Some(json!({ "jsonrpc": "2.0", "id": id, "result": result })),
    )
}

fn rpc_error(id: Value, code: i64, message: String) -> Rpc {
    (
        StatusCode::OK,
        Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })),
    )
}
