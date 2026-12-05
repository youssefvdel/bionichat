//! The session's web pane: one engine tab beside the calls.
//!
//! Nothing of the browser runs at launch. `State::default` holds no
//! [`BrowserHost`], and [`ensure_host`] is the only place one is made — from the
//! Web toggle, which is also the only place a tab is opened. The engine's
//! download therefore starts when the user first asks for a page, never before.
//!
//! Repaint is the frame loop's business: Rune's setup hands the window's waker
//! to the host the first time it exists, and [`poll`] drains the host on every
//! frame, so a new engine frame shows without waiting for the 400 ms hub tick.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use browser_pane::{BrowserHost, ENGINE_DOWNLOAD_MB, EngineStatus};
use rune::{El, col, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use crate::state::{State, save_prefs};

/// The page a session shows before it has one of its own.
pub(crate) const DEFAULT_URL: &str = "https://chatgpt.com/";

/// The key the page's surface carries in the element tree.
pub(crate) const SURFACE_KEY: &str = "web-surface";

/// Bytes in a decimal megabyte, the unit the engine states its size in.
const MB: u64 = 1_000_000;

/// One session's pane: whether it is open, the page it remembers, and the tab
/// the host has for it (an id is only live while that tab is in the host).
#[derive(Clone, Default)]
pub(crate) struct SessionWeb {
    pub(crate) open: bool,
    pub(crate) url: String,
    pub(crate) tab: Option<u64>,
}

/// The window's web panes. One host serves them all; it is made on the first
/// open and kept, so closing a pane does not stop the engine under it.
#[derive(Default)]
pub(crate) struct Web {
    host: Option<BrowserHost>,
    /// The window's repaint waker, given by Rune's setup. It reaches the host
    /// when the host is created; until then no engine exists to wake.
    waker: Option<rune::Waker>,
    /// Whether the reader released the download card. The download itself keeps
    /// going: the crate has no public cancel.
    dismissed: bool,
    sessions: HashMap<String, SessionWeb>,
}

impl Web {
    /// Take the pages a previous run remembered. Each session starts closed:
    /// a launch may not make a host before the user opens the pane.
    pub(crate) fn adopt(&mut self, stored: &BTreeMap<String, bionichat_core::prefs::WebPane>) {
        for (sid, pane) in stored {
            self.sessions.insert(
                sid.clone(),
                SessionWeb {
                    open: false,
                    url: pane.url.clone(),
                    tab: None,
                },
            );
        }
    }

    pub(crate) fn is_open(&self, sid: &str) -> bool {
        self.sessions.get(sid).is_some_and(|session| session.open)
    }

    /// The page this session shows: its own, or [`DEFAULT_URL`].
    pub(crate) fn url(&self, sid: &str) -> &str {
        self.sessions
            .get(sid)
            .map(|session| session.url.as_str())
            .filter(|url| !url.is_empty())
            .unwrap_or(DEFAULT_URL)
    }

    /// The tab this session draws, if the host still has it.
    pub(crate) fn tab(&self, sid: &str) -> Option<u64> {
        let tab = self.sessions.get(sid)?.tab?;
        self.host.as_ref()?.tab(tab).map(|_| tab)
    }

    /// Open or close a session's pane. Used by the toggle and by the tests that
    /// need the layout without an engine.
    pub(crate) fn set_open(&mut self, sid: &str, open: bool) {
        let session = self.sessions.entry(sid.to_owned()).or_insert_with(|| SessionWeb {
            open: false,
            url: DEFAULT_URL.to_owned(),
            tab: None,
        });
        session.open = open;
    }

    /// Close a deleted session's tab and forget its pane. The caller persists;
    /// nothing here touches the disk, so a test can prove the removal.
    pub(crate) fn forget(&mut self, sid: &str) {
        if let Some(tab) = self.sessions.get(sid).and_then(|session| session.tab)
            && let Some(host) = self.host.as_mut()
        {
            host.close_tab(tab);
        }
        self.sessions.remove(sid);
    }

    /// Keep the page the reader actually reached, not the one they opened.
    fn remember_live_url(&mut self, sid: &str) {
        let Some(tab) = self.sessions.get(sid).and_then(|session| session.tab) else {
            return;
        };
        let Some(url) = self
            .host
            .as_ref()
            .and_then(|host| host.tab(tab))
            .map(|tab| tab.url.clone())
            .filter(|url| !url.is_empty())
        else {
            return;
        };
        if let Some(session) = self.sessions.get_mut(sid) {
            session.url = url;
        }
    }

    /// Draw `url` in this session's tab, or open one. A tab the host no longer
    /// has — a recreated host, a closed engine tab — is replaced, never drawn.
    fn show(&mut self, sid: &str, url: &str) {
        let Some(host) = self.host.as_mut() else {
            return;
        };
        let session = self.sessions.entry(sid.to_owned()).or_default();
        match session.tab.and_then(|tab| host.tab(tab).map(|_| tab)) {
            Some(tab) => {
                host.navigate(tab, url);
                host.focus_tab(tab);
                session.tab = Some(tab);
            }
            None => session.tab = Some(host.open_tab(url)),
        }
    }

    /// Write the session map into the prefs file's shape.
    fn store(&self, prefs: &mut bionichat_core::Prefs) {
        // Rebuilt, not merged: the map is this window's list of panes, so a
        // session that left it must leave the file too.
        prefs.web = self
            .sessions
            .iter()
            .map(|(sid, session)| {
                (
                    sid.clone(),
                    bionichat_core::prefs::WebPane {
                        open: session.open,
                        url: session.url.clone(),
                    },
                )
            })
            .collect();
    }
}

/// Where the engine keeps this app's cookies and sign-ins.
fn profile_dir_in(state: &std::path::Path) -> PathBuf {
    state.join("browser").join("profile")
}

pub(crate) fn profile_dir() -> Option<PathBuf> {
    bionichat_core::app::state_dir()
        .ok()
        .map(|dir| profile_dir_in(&dir))
}

/// Make the host, once. Called only from [`toggle`]: no launch, no render and
/// no poll reaches the browser crate before the user asks for a page.
fn ensure_host(s: &mut State) {
    if s.web.host.is_some() {
        return;
    }
    let mut host = BrowserHost::new();
    if let Some(dir) = profile_dir() {
        host.set_profile_dir(dir);
    }
    if let Some(waker) = s.web.waker.clone() {
        host.set_waker(waker.clone());
        host.set_message_waker(waker);
    }
    s.web.host = Some(host);
}

/// The header's Web toggle, and the only caller of `open_tab`.
pub(crate) fn toggle(s: &mut State, sid: &str) {
    if s.web.is_open(sid) {
        s.web.remember_live_url(sid);
        s.web.set_open(sid, false);
    } else {
        s.web.set_open(sid, true);
        ensure_host(s);
        let url = s.web.url(sid).to_owned();
        s.web.show(sid, &url);
    }
    s.web.store(&mut s.prefs);
    save_prefs(&s.prefs);
}

/// Drop a deleted session's pane: its tab closes, and its remembered page and
/// open flag leave the prefs map, so a dead session cannot leave one behind.
pub(crate) fn forget(s: &mut State, sid: &str) {
    s.web.forget(sid);
    s.web.store(&mut s.prefs);
    save_prefs(&s.prefs);
}

/// Rune's setup: keep the waker the host will wake when it is made.
pub(crate) fn setup(s: &mut State, waker: rune::Waker) {
    s.web.waker = Some(waker);
}

/// The frame loop's drain. A new engine frame wakes the window through the
/// host's waker, and this reads it at once; the hub's 400 ms tick is not in
/// this path at all.
pub(crate) fn poll(s: &mut State, _seconds: f64, _tx: &mut rune::Tx) -> bool {
    let Some(host) = s.web.host.as_mut() else {
        return false;
    };
    if host.quiet() {
        return false;
    }
    host.poll()
}

/// The Dismiss button: stop showing progress, without pretending to cancel.
pub(crate) fn dismiss(s: &mut State) {
    s.web.dismissed = true;
}

/// Retry a failed install or start.
pub(crate) fn retry(s: &mut State) {
    s.web.dismissed = false;
    if let Some(host) = s.web.host.as_mut() {
        host.retry_install();
    }
}

/// What the pane draws, as data: a pure function of the engine's state, so the
/// Ready branch can be tested without an engine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Pane {
    /// The engine is up: draw the session's tab.
    Surface,
    /// No status yet, on disk, or connecting.
    Starting,
    Downloading {
        downloaded: u64,
        total: Option<u64>,
        dismissed: bool,
    },
    Verifying,
    NotInstalled,
    Paused(&'static str),
    Unsupported,
    Failed { text: String, retryable: bool },
}

pub(crate) fn pane_for(status: &EngineStatus, dismissed: bool) -> Pane {
    match status {
        EngineStatus::Ready => Pane::Surface,
        EngineStatus::Unchecked | EngineStatus::Installed | EngineStatus::Connecting => Pane::Starting,
        EngineStatus::Downloading {
            downloaded_bytes,
            total_bytes,
        } => Pane::Downloading {
            downloaded: *downloaded_bytes,
            total: *total_bytes,
            dismissed,
        },
        EngineStatus::Verifying => Pane::Verifying,
        EngineStatus::NotInstalled => Pane::NotInstalled,
        EngineStatus::Paused(reason) => Pane::Paused(reason.describe()),
        EngineStatus::Unsupported => Pane::Unsupported,
        EngineStatus::Failed(failure) => Pane::Failed {
            text: failure.fault.to_string(),
            retryable: failure.fault.retryable(),
        },
    }
}

/// The key of the page's surface, or `None` for every status that draws a card.
pub(crate) fn surface_key(status: &EngineStatus) -> Option<&'static str> {
    matches!(status, EngineStatus::Ready).then_some(SURFACE_KEY)
}

fn megabytes(bytes: u64) -> u64 {
    bytes.div_ceil(MB)
}

/// The download card's one line: percent when the index gave a size, MB always.
pub(crate) fn download_label(downloaded: u64, total: Option<u64>) -> String {
    match total.filter(|total| *total > 0) {
        Some(total) => format!(
            "{} of {} MB ({}%)",
            megabytes(downloaded),
            megabytes(total),
            downloaded.saturating_mul(100) / total
        ),
        None => format!("{} MB so far", megabytes(downloaded)),
    }
}

/// The pane beside the calls: the card for the engine's state, or the page.
pub(crate) fn pane(s: &State, sid: &str, k: &Kit) -> El {
    let status = s
        .web
        .host
        .as_ref()
        .map(BrowserHost::status)
        .unwrap_or(EngineStatus::Unchecked);
    let view = pane_for(&status, s.web.dismissed);
    let body = match surface_key(&status) {
        Some(key) => surface(s, sid, k, key, rune::primary_display_scale().unwrap_or(1.0)),
        None => card_el(&view, k).expect("every non-surface pane has a card"),
    };
    col()
        .key("web-column")
        .grow(1.0)
        .min_w(320.0)
        .min_h(0.0)
        .radius(k.radius.md)
        .border(1.0, k.c.border_weak)
        .fill(k.c.bg_base)
        .child(body)
}

/// The live page. A tab id the host does not hold is never handed to the
/// surface: the card says the pane is starting instead.
fn surface(s: &State, sid: &str, k: &Kit, key: &'static str, scale: f32) -> El {
    let (Some(host), Some(tab)) = (s.web.host.as_ref(), s.web.tab(sid)) else {
        return card_el(&Pane::Starting, k).expect("starting has a card");
    };
    let page = host.surface_el(
        key,
        tab,
        scale,
        1.0,
        host_mut,
        |s: &mut State, tab| {
            if let Some(host) = s.web.host.as_mut() {
                host.focus_tab(tab);
            }
        },
    );
    col()
        .key("web-page")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .clip_rounded(k.radius.md)
        .child(page)
}

fn host_mut(s: &mut State) -> &mut BrowserHost {
    s.web
        .host
        .as_mut()
        .expect("a page is only drawn while its host is alive")
}

/// The card's words before the first download: the size it will fetch.
pub(crate) fn not_installed_body() -> String {
    format!(
        "Opening the page downloads about {ENGINE_DOWNLOAD_MB} MB. Nothing is fetched until Web is opened."
    )
}

/// The status cards, keyed so a test can name the branch it proves.
pub(crate) fn card_el(view: &Pane, k: &Kit) -> Option<El> {
    let (key, title, body, action) = match view {
        Pane::Surface => return None,
        Pane::Starting => (
            "web-status-starting",
            "Starting the browser engine",
            "The page opens here as soon as it answers.".to_owned(),
            None,
        ),
        Pane::Downloading {
            downloaded,
            total,
            dismissed,
        } => {
            if *dismissed {
                (
                    "web-status-downloading-dismissed",
                    "Download continues",
                    "The browser engine keeps downloading in the background. The page opens here when it is ready."
                        .to_owned(),
                    None,
                )
            } else {
                (
                    "web-status-downloading",
                    "Downloading the browser engine",
                    format!(
                        "{}. Dismiss stops showing progress; the download continues.",
                        download_label(*downloaded, *total)
                    ),
                    Some(
                        Button::new("Dismiss")
                            .control_size(ControlSize::Regular)
                            .variant(ButtonVariant::Ghost)
                            .on_press(dismiss)
                            .build(k),
                    ),
                )
            }
        }
        Pane::Verifying => (
            "web-status-verifying",
            "Verifying the browser engine",
            "The download is being checked before any of it runs.".to_owned(),
            None,
        ),
        Pane::NotInstalled => (
            "web-status-not-installed",
            "The browser engine is not installed",
            not_installed_body(),
            None,
        ),
        Pane::Paused(reason) => (
            "web-status-paused",
            "Download paused",
            format!("{reason}. It resumes when the system allows."),
            None,
        ),
        Pane::Unsupported => (
            "web-status-unsupported",
            "No browser engine in this build",
            "This build cannot draw a page, so the pane stays empty.".to_owned(),
            None,
        ),
        Pane::Failed { text, retryable } => (
            "web-status-failed",
            "The browser engine could not start",
            text.clone(),
            retryable.then(|| {
                Button::new("Retry")
                    .control_size(ControlSize::Regular)
                    .on_press(retry)
                    .build(k)
            }),
        ),
    };
    Some(
        col()
            .key(key)
            .w_full()
            .grow(1.0)
            .center()
            .padding(28.0)
            .gap(12.0)
            .role("status")
            .label(title)
            .child(text(title).font(k.ty.ui_medium).color(k.c.text_base))
            .child(
                text(body)
                    .font(k.ty.ui.lh(18.0))
                    .color(k.c.text_muted)
                    .wrap()
                    .align(rune::Align::Center)
                    .max_w(420.0),
            )
            .children(action),
    )
}

#[cfg(test)]
mod tests;
