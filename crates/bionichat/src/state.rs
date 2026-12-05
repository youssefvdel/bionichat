//! The window's state, and the data every pane reads.
//!
//! `State` is the shape the hub fills; `apply` is the one place a poll lands.
//! The layout tokens here are the ones more than one pane needs, so a pane
//! imports them from here rather than from the window that draws them.

use crate::project_picker::ProjectDraft;
use crate::settings::Page;

pub(crate) mod update;

/// OpenCode's titlebar band. 40 pt keeps the caption buttons comfortable and
/// matches the strip height below it.
pub const TITLEBAR: f32 = 40.0;
/// The sidebar's width. Wide enough for `playwright` at 13 pt plus its count.
pub const SIDEBAR: f32 = 240.0;


/// The app owns the hub: one process, one state, no second source of truth.
/// Set once by `feed`; the panes read it for the writes a poll cannot express
/// (hide, restore, delete), so a click reaches the store the poll reads.
pub static HUB: std::sync::OnceLock<std::sync::Arc<bionichat_core::Hub>> =
    std::sync::OnceLock::new();

/// The tunnel and the runtime that drives it.
///
/// The Address row is the user's only switch, so both live here rather than in
/// the startup closure: the manager has to outlive `start` (dropping the
/// tunnel handle shuts the link down), and a press has to reach it from the UI
/// thread, which cannot await.
pub(crate) static TUNNEL: std::sync::OnceLock<
    std::sync::Arc<bionichat_core::tunnel::TunnelManager>,
> = std::sync::OnceLock::new();
pub(crate) static RUNTIME: std::sync::OnceLock<tokio::runtime::Handle> = std::sync::OnceLock::new();

/// Start or stop the public link, detached.
///
/// The press returns at once and the 400 ms poll picks the address up: a
/// blocking start would freeze the window for the seconds provisioning takes, and
/// a failure has to be shown, not swallowed. `BIONICHAT_PUBLIC_URL` means the
/// link is the operator's, not ours to switch.
/// Re-read every server's tool list after the registry changed.
///
/// The Tools page draws the hub's cached listing, so an added or removed server
/// would show a stale set until some client called `tools/list`.
pub(crate) fn refresh_tools() {
    let (Some(hub), Some(runtime)) = (HUB.get().cloned(), RUNTIME.get().cloned()) else {
        return;
    };
    runtime.spawn(async move {
        let _ = hub.tools_union().await;
    });
}

pub(crate) fn set_tunnel(on: bool) -> Result<(), String> {
    let manager = TUNNEL
        .get()
        .cloned()
        .ok_or_else(|| "the link is set by BIONICHAT_PUBLIC_URL".to_string())?;
    let runtime = RUNTIME
        .get()
        .cloned()
        .ok_or_else(|| "the runtime is not up".to_string())?;
    let hub = HUB.get().cloned();
    runtime.spawn(async move {
        let info = if on { manager.start(8787).await } else { manager.stop().await };
        if let Some(hub) = hub {
            hub.set_public_url(info.public_url.clone());
        }
        if let Some(error) = info.error {
            eprintln!("bionichat: tunnel: {error}");
        }
    });
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum View {
    #[default]
    Session,
    Projects,
    Settings,
}


pub(crate) use call::{Body, Call, FileKind, Status};

impl State {
    /// Replace the panel list with the hub's newest-first activity ring.
    pub(crate) fn apply(&mut self, polled: Polled) {
        let Polled {
            entries,
            visits,
            projects,
            project_error,
            busy,
            link,
            servers,
            grants,
            require_auth,
            update,
        } = polled;
        self.visits = visits;
        self.projects = projects;
        self.project_error = project_error;
        self.busy = busy;
        self.link = link;
        self.servers = servers;
        self.grants = grants;
        self.require_auth = require_auth;
        self.update = update;
        let older: Vec<u64> = self.calls.iter().map(|c| c.id).collect();
        self.calls = entries.iter().map(Call::from_entry).collect();
        if let Some(sid) = &self.focused {
            self.seen.insert(
                sid.clone(),
                self.calls
                    .iter()
                    .filter(|call| call.chat.as_deref() == Some(sid.as_str()))
                    .map(|call| call.id)
                    .max()
                    .unwrap_or(0),
            );
        }
        // Every call with something to show arrives open: a shell's console, a
        // file's change, and a failure's own words. A read or a skill has no
        // body, so it has nothing to open. A call the reader closed stays
        // closed: by the next poll it is in `older` and is never re-added
        // (`is_open(s, key, default_open(s, c))`, `tools/mod.rs:120`). The
        // reference opens a shell only while it runs (`default_open`
        // 136-143); opening every body is a product decision recorded in
        // `docs/tasks/tool-preview/build-spec.md`, and it is now the
        // `everything` preset's own table.
        for call in &self.calls {
            if self.starts_open(call)
                && !older.contains(&call.id)
                && !self.expanded.contains(&call.id)
            {
                self.expanded.push(call.id);
            }
        }
        let live: Vec<u64> = self.calls.iter().map(|c| c.id).collect();
        self.expanded.retain(|id| live.contains(id));
    }

    /// Whether a call arrives open. A failure's card always does — that is the
    /// reference's own rule (`tools/error.rs:65`), and it is why the default
    /// still shows every failure's words. Every other call follows its
    /// category: a separate body opens per its flag, a grouped one stays folded.
    /// Hiding a category is separate again: a hidden call is not drawn at all,
    /// failure or not.
    fn starts_open(&self, call: &Call) -> bool {
        call.readable() && (call.status == Status::Failed || self.prefs.shows_open(call.category()))
    }

    /// Re-read every call with the current detail: picking a preset opens or
    /// folds what is already on screen instead of waiting for the next poll.
    /// Clicks the reader made by hand are dropped here — the detail is the
    /// default they chose, and the next one they make sticks until then.
    pub(crate) fn apply_detail(&mut self) {
        self.expanded = self
            .calls
            .iter()
            .filter(|call| self.starts_open(call))
            .map(|call| call.id)
            .collect();
    }

    /// The prefs a launch reads, and the sidebar state they name.
    pub(crate) fn adopt_prefs(&mut self, prefs: bionichat_core::Prefs) {
        self.sidebar_open = !prefs.sidebar_folded;
        // The pages a session remembers, but never an open pane: a launch may
        // not make a browser host before the user asks for one.
        self.web.adopt(&prefs.web);
        self.prefs = prefs;
        self.apply_detail();
    }

    /// The calls the session view draws for `sid`, in the hub's order, minus the
    /// categories the timeline detail hides. A hidden category is not rendered:
    /// no row, no card, no console.
    pub(crate) fn visible_calls(&self, sid: &str) -> Vec<&Call> {
        self.calls
            .iter()
            .filter(|call| call.chat.as_deref() == Some(sid))
            .filter(|call| {
                self.prefs.placement(call.category()) != bionichat_core::prefs::Placement::Hidden
            })
            .collect()
    }
}

/// Where the window's own prefs live: beside the sessions and the registry.
pub(crate) fn prefs_path() -> Option<std::path::PathBuf> {
    bionichat_core::app::state_dir()
        .ok()
        .map(|dir| dir.join("prefs.json"))
}

/// Read the prefs a launch starts from. A missing or corrupt file is defaults,
/// never an error: the window must always open.
pub(crate) fn load_prefs() -> bionichat_core::Prefs {
    match prefs_path() {
        Some(path) => bionichat_core::prefs::load(&path),
        None => bionichat_core::Prefs::default(),
    }
}

/// Write the prefs after a change. A failure is reported once, in the log: the
/// setting still applies to this window, so the click is never silently undone.
pub(crate) fn save_prefs(prefs: &bionichat_core::Prefs) {
    let Some(path) = prefs_path() else {
        return;
    };
    if let Err(error) = bionichat_core::prefs::save(&path, prefs) {
        eprintln!("bionichat: {error}");
    }
}

pub(crate) use polled::Polled;

/// A rename in progress: the registered client id, and the text so far.
pub(crate) struct RenameDraft {
    pub(crate) client_id: String,
    pub(crate) edit: rune::TextEdit,
}

impl RenameDraft {
    pub(crate) fn new(client_id: String, name: &str) -> Self {
        Self {
            client_id,
            edit: rune::TextEdit::new(name),
        }
    }
}

pub(crate) struct State {
    pub(crate) view: View,
    /// False when the sidebar is folded away.
    pub(crate) sidebar_open: bool,
    /// The public MCP endpoint, when the tunnel is up.
    pub(crate) link: Option<String>,
    /// Why the last Address toggle press failed. Shown on the page: a link that
    /// did not come up has to say why, not just stay off.
    pub(crate) tunnel_error: Option<String>,
    pub(crate) port: u16,
    /// One live client visit per minted session id, newest first.
    pub(crate) visits: Vec<bionichat_core::ChatSession>,
    /// The folders the user added, as absolute paths. Only these are projects.
    pub(crate) projects: Vec<String>,
    /// The folder being picked, while the add dialog is open.
    pub(crate) project_add: Option<ProjectDraft>,
    /// The last project add/migration failure the hub reported.
    pub(crate) project_error: Option<String>,
    /// Sessions with a tool call in flight.
    pub(crate) busy: Vec<String>,
    /// Right-click target and screen point for the context menu.
    pub(crate) menu: Option<(String, rune::PointerPress)>,
    /// The session whose calls own the main pane.
    pub(crate) focused: Option<String>,
    /// The session a delete is waiting on confirmation for.
    pub(crate) delete_confirm: Option<String>,
    /// Turning OAuth off is waiting on confirmation: it revokes every grant and
    /// closes `/mcp` until it is turned back on.
    pub(crate) oauth_off_confirm: bool,
    /// The client being renamed, and what the field holds.
    pub(crate) rename: Option<RenameDraft>,
    /// One client's sessions only. Set from a grant row, cleared by the chip.
    pub(crate) client_filter: Option<(String, String)>,
    /// The add-server form, open while the user is filling it in.
    pub(crate) server_draft: Option<server_draft::ServerDraft>,
    /// Settings › Timeline › Advanced: the per-category rows, folded by default.
    pub(crate) advanced_open: bool,
    /// Settings › Appearance › Theme: the dropdown's open state.
    pub(crate) theme_menu_open: bool,
    /// Last call id the user actually opened in each session.
    pub(crate) seen: std::collections::HashMap<String, u64>,
    pub(crate) calls: Vec<Call>,
    /// Which calls the user expanded. OpenCode's detail is closed by default.
    pub(crate) expanded: Vec<u64>,
    /// How much of a session's work the timeline shows, and the two appearance
    /// switches. Loaded once at launch, written on every change.
    pub(crate) prefs: bionichat_core::Prefs,
    /// The per-session web panes and the engine host behind them. Empty, with
    /// no host, until the user opens Web.
    pub(crate) web: crate::web::Web,
    /// The Settings page that is open. Kept while Settings is open, so a poll
    /// repaint never throws the reader back to the first page.
    pub(crate) page: Page,
    /// The registry as the Servers page draws it.
    pub(crate) servers: Vec<ServerInfo>,
    /// OAuth grants behind the public link, newest first.
    pub(crate) grants: Vec<bionichat_core::oauth::GrantView>,
    /// Whether `/mcp` demands a bearer.
    pub(crate) require_auth: bool,
    /// What the About page says about updates.
    pub(crate) update: update::UpdateView,
}

impl Default for State {
    fn default() -> Self {
        State {
            view: View::Session,
            sidebar_open: true,
            // First paint, before the poll: the tunnel's base URL, no `/mcp`.
            link: std::env::var("BIONICHAT_PUBLIC_URL")
                .ok()
                .map(|base| base.trim_end_matches('/').to_string()),
            tunnel_error: None,
            port: 8787,
            visits: Vec::new(),
            projects: Vec::new(),
            project_add: None,
            project_error: None,
            busy: Vec::new(),
            menu: None,
            focused: None,
            delete_confirm: None,
            oauth_off_confirm: false,
            rename: None,
            client_filter: None,
            server_draft: None,
            advanced_open: false,
            theme_menu_open: false,
            seen: std::collections::HashMap::new(),
            calls: Vec::new(),
            expanded: Vec::new(),
            prefs: bionichat_core::Prefs::default(),
            web: crate::web::Web::default(),
            page: Page::default(),
            servers: Vec::new(),
            grants: Vec::new(),
            require_auth: false,
            update: update::UpdateView::default(),
        }
    }
}

/// The live window's first state: the defaults with the remembered prefs on top,
/// read before the first frame. A `--tree` render keeps [`State::default`], so a
/// scene measures the shipped settings and never this operator's file.
pub(crate) fn startup() -> State {
    let mut state = State::default();
    state.adopt_prefs(load_prefs());
    state
}

/// Which of the three schemes a stored name means, as the row's index.
pub(crate) fn scheme_index(name: &str) -> usize {
    match name {
        "light" => 1,
        "dark" => 2,
        _ => 0,
    }
}

/// The URL a client pastes: the bare MCP endpoint on the public base.
pub(crate) fn copy_url(link: Option<&str>) -> Option<String> {
    link.map(|base| format!("{}/mcp", base.trim_end_matches('/')))
}

/// The client a visit came from, under its current name.
///
/// The visit stores the registered client id, so a rename shows up here without
/// rewriting history; a revoked grant falls back to the name the visit recorded
/// when it opened.
pub(crate) fn client_name(state: &State, visit: &bionichat_core::ChatSession) -> Option<String> {
    if let Some(id) = &visit.grant_client
        && let Some(grant) = state.grants.iter().find(|grant| &grant.client_id == id)
    {
        return Some(grant.client.clone());
    }
    Some(visit.client.clone()).filter(|client| !client.is_empty())
}

pub(crate) fn session_title(visit: &bionichat_core::ChatSession) -> String {
    let short: String = visit.sid.chars().take(6).collect();
    let title = visit.title.clone().unwrap_or(short);
    let mut chars = title.chars();
    let clipped: String = chars.by_ref().take(16).collect();
    if chars.next().is_some() {
        format!("{clipped}…")
    } else {
        clipped
    }
}

pub(crate) fn session_latest(s: &State, sid: &str) -> u64 {
    s.calls
        .iter()
        .filter(|call| call.chat.as_deref() == Some(sid))
        .map(|call| call.id)
        .max()
        .unwrap_or(0)
}

pub(crate) fn session_unread(s: &State, sid: &str) -> bool {
    session_latest(s, sid) > s.seen.get(sid).copied().unwrap_or(0)
}

pub(crate) fn session_busy(s: &State, sid: &str) -> bool {
    s.busy.iter().any(|busy| busy == sid)
}

pub(crate) fn open_session(s: &mut State, sid: String) {
    s.seen.insert(sid.clone(), session_latest(s, &sid));
    s.focused = Some(sid);
    s.view = View::Session;
    s.menu = None;
}

mod call;
mod polled;
pub(crate) use bionichat_core::registry::parse_anthropic as servers_parse_anthropic;
pub(crate) mod server_draft;
mod scenes;
mod servers;

pub use scenes::scenes;
pub(crate) use servers::ServerInfo;

#[cfg(test)]
mod tests;
