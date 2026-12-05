//! Update state: what the About page draws, and the three actions behind it.
//!
//! One value, one owner. The page has no way to poll a background task, so
//! every action writes here and the 400 ms window poll copies it into `State` —
//! the only path that repaints. A result that never reaches this value would
//! leave the row reading "Checking…" forever, which is why it is a `static`
//! with one shape rather than a task-local.

use std::path::PathBuf;
use std::sync::Mutex;

use bionichat_core::update::{self, Release};

/// What the row says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Stage {
    #[default]
    Idle,
    Checking,
    Available,
    Downloading,
    /// Downloaded and checked. `restart` is true once the swap is done, so the
    /// row reads "Restarting…" until the poll relaunches.
    Ready,
    Failed,
}

impl Stage {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Stage::Idle => "No check yet",
            Stage::Checking => "Checking…",
            Stage::Available => "Update available",
            Stage::Downloading => "Downloading…",
            Stage::Ready => "Ready to restart",
            Stage::Failed => "Check failed",
        }
    }
}

/// The window's copy.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct UpdateView {
    pub(crate) stage: Stage,
    /// One sentence: the version offered, the error, or what to press.
    pub(crate) detail: String,
    pub(crate) version: String,
    /// The swap is done and the relaunch is pending, so the press has nothing
    /// left to do until the process restarts.
    pub(crate) restarting: bool,
}

#[derive(Default)]
struct Inner {
    stage: Stage,
    detail: String,
    version: String,
    release: Option<Release>,
    staged: Option<PathBuf>,
    restart: bool,
}

static STATE: Mutex<Inner> = Mutex::new(Inner {
    stage: Stage::Idle,
    detail: String::new(),
    version: String::new(),
    release: None,
    staged: None,
    restart: false,
});

fn lock() -> std::sync::MutexGuard<'static, Inner> {
    STATE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The feed: the compile-time default, or `BIONICHAT_UPDATE_FEED` for a test or
/// an operator moving hosting. An environment variable rather than a saved
/// pref, because two installs on one machine share the state directory and a
/// persisted loopback URL would silently redirect the other one.
fn feed() -> String {
    std::env::var("BIONICHAT_UPDATE_FEED")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| update::DEFAULT_FEED.to_string())
}

pub(crate) fn view() -> UpdateView {
    let inner = lock();
    UpdateView {
        stage: inner.stage,
        detail: inner.detail.clone(),
        version: inner.version.clone(),
        restarting: inner.restart,
    }
}

/// The version this build reports, from the app crate's manifest — the same
/// string `--version` prints and the updater compares against.
pub(crate) fn current() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Record a failure the user caused by pressing: it belongs in the update row,
/// not in the public-link problem section.
pub(crate) fn fail(detail: impl Into<String>) {
    set(Stage::Failed, detail);
}

fn set(stage: Stage, detail: impl Into<String>) {
    let mut inner = lock();
    inner.stage = stage;
    inner.detail = detail.into();
}

/// True once the swap has landed: the window poll relaunches on it.
pub(crate) fn restart_requested() -> bool {
    lock().restart
}

/// Ask the feed whether a newer build exists. One press, one request.
pub(crate) fn check() {
    {
        let mut inner = lock();
        if matches!(inner.stage, Stage::Checking | Stage::Downloading) {
            return;
        }
        inner.stage = Stage::Checking;
        inner.detail = format!("Asking {} for the newest build…", feed());
        inner.release = None;
        inner.staged = None;
    }
    let Some(runtime) = crate::state::RUNTIME.get() else {
        set(Stage::Failed, "No background runtime: the hub did not start.");
        return;
    };
    let feed = feed();
    let current = current().to_string();
    runtime.spawn(async move {
        match update::check(&feed, &current).await {
            Ok(Some(release)) => {
                let version = release.manifest.version.clone();
                let mut inner = lock();
                inner.version = version.clone();
                inner.detail = format!("{version} is available.");
                inner.stage = Stage::Available;
                inner.release = Some(release);
            }
            Ok(None) => {
                set(
                    Stage::Idle,
                    format!("Up to date — {current} is the newest build."),
                );
            }
            Err(error) => set(Stage::Failed, error),
        }
    });
}

/// Download, verify, and stage the offered build.
pub(crate) fn install() {
    let release = {
        let inner = lock();
        match (inner.stage, inner.release.clone()) {
            (Stage::Available, Some(release)) => release,
            _ => return,
        }
    };
    let state = match bionichat_core::app::state_dir() {
        Ok(state) => state,
        Err(error) => {
            set(Stage::Failed, error);
            return;
        }
    };
    set(Stage::Downloading, "Downloading the new build…");

    let Some(runtime) = crate::state::RUNTIME.get() else {
        set(Stage::Failed, "No background runtime: the hub did not start.");
        return;
    };
    runtime.spawn(async move {
        let staged = match update::stage(&release, &state).await {
            Ok(path) => path,
            Err(error) => {
                set(Stage::Failed, error);
                return;
            }
        };
        let mut inner = lock();
        inner.staged = Some(staged);
        inner.stage = Stage::Ready;
        inner.detail = format!(
            "{} is downloaded and checked. Restart to finish.",
            release.manifest.version
        );
    });
}

/// Swap the staged build in and ask the poll to relaunch.
///
/// Synchronous on purpose: the swap renames the running executable, so it has
/// to happen before anything else touches the image, and there is no safe
/// moment in a background task.
pub(crate) fn apply_and_restart() -> Result<(), String> {
    let staged = {
        let inner = lock();
        // A second press while the relaunch is pending would run the swap again
        // — and the second time `previous/` would be overwritten with the build
        // that was *new* a moment ago, destroying the way back.
        if inner.restart {
            return Ok(());
        }
        inner
            .staged
            .clone()
            .ok_or_else(|| "No build is staged. Check for updates again.".to_string())?
    };
    let state = bionichat_core::app::state_dir()?;
    update::replace_running(&staged, &state)?;
    let mut inner = lock();
    inner.stage = Stage::Ready;
    inner.detail = "Restarting into the new build…".into();
    inner.staged = None;
    inner.restart = true;
    Ok(())
}
