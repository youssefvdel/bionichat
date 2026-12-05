//! Starting the hub, in one place, for every shell that needs one.
//!
//! The window and the headless binary must agree on the registry and the
//! policy, or they are two different products reading the same files. So
//! neither of them builds a `Hub` by hand: they call `prepare`.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::{Decision, Hub, Registry, registry};

/// A hub ready to `serve`.
pub struct Prepared {
    pub hub: Arc<Hub>,
}

/// The one error when no candidate names a home. Naming every variable tried
/// turns "empty window" into something a person can act on.
const NO_HOME: &str =
    "state dir: no home directory; tried HOME, LOCALAPPDATA, USERPROFILE, HOMEDRIVE+HOMEPATH";

/// `$HOME/.local/share/bionichat` on Unix, `%LOCALAPPDATA%\bionichat` on
/// Windows, created if missing.
pub fn state_dir() -> Result<PathBuf, String> {
    // HOMEDRIVE + HOMEPATH is one candidate, and it is only usable when both
    // halves are there.
    let drive_and_path = match (std::env::var_os("HOMEDRIVE"), std::env::var_os("HOMEPATH")) {
        (Some(drive), Some(path)) => Some((drive, path)),
        _ => None,
    };
    let dir = state_dir_from(
        cfg!(windows),
        std::env::var_os("HOME").as_deref(),
        std::env::var_os("LOCALAPPDATA").as_deref(),
        std::env::var_os("USERPROFILE").as_deref(),
        drive_and_path
            .as_ref()
            .map(|(drive, path)| (drive.as_os_str(), path.as_os_str())),
    )?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    Ok(dir)
}

/// The decision [`state_dir`] makes, with the environment handed in, so every
/// platform branch can be tested on any host. An empty value counts as unset:
/// `""` would otherwise mean "this folder, relative to wherever we started".
pub fn state_dir_from(
    windows: bool,
    home: Option<&OsStr>,
    local_app_data: Option<&OsStr>,
    user_profile: Option<&OsStr>,
    home_drive_home_path: Option<(&OsStr, &OsStr)>,
) -> Result<PathBuf, String> {
    if windows {
        if let Some(local) = non_empty(local_app_data) {
            return Ok(PathBuf::from(local).join("bionichat"));
        }
        if let Some(profile) = non_empty(user_profile) {
            return Ok(PathBuf::from(profile).join(".local/share/bionichat"));
        }
        if let Some((drive, path)) = home_drive_home_path
            && !drive.is_empty()
            && !path.is_empty()
        {
            // Windows itself concatenates the two halves; HOMEPATH starts
            // with the separator, so no separator is inserted here.
            let mut root = drive.to_os_string();
            root.push(path);
            return Ok(PathBuf::from(root).join(".local/share/bionichat"));
        }
    } else if let Some(home) = non_empty(home) {
        return Ok(PathBuf::from(home).join(".local/share/bionichat"));
    }
    Err(NO_HOME.to_string())
}

/// `Some` only when the value names a path.
fn non_empty(value: Option<&OsStr>) -> Option<&OsStr> {
    value.filter(|value| !value.is_empty())
}

/// Where the tunnel helper's output is logged, beside the registry.
pub fn tunnel_log() -> Result<PathBuf, String> {
    Ok(state_dir()?.join("tunnel.log"))
}

/// Every file this app keeps in the state dir.
const STATE_FILES: [&str; 10] = [
    "sessions.json",
    "activity.jsonl",
    "projects.json",
    "deleted-sessions.json",
    "prefs.json",
    "registry.json",
    "requests.jsonl",
    "tunnel.log",
    "access.json",
    "oauth.json",
];

/// Make the state files 0600 on unix, so a file an older version left 0664 is
/// repaired at startup instead of on its next write.
///
/// Best effort, and silent: a missing file is the normal first run, and a file
/// this process cannot repair is not a reason to refuse to start — whatever
/// writes it next lands private anyway.
pub(crate) fn tighten_state_files(dir: &Path) {
    for name in STATE_FILES {
        private(&dir.join(name));
    }
    // A killed atomic write leaves `<name>.tmp` beside `<name>` — and the one
    // for `access.json` holds the credential. The suffix is the only thing
    // these have in common, so they are found by it rather than by name.
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.path().extension() == Some(OsStr::new("tmp")) {
            private(&entry.path());
        }
    }
}

/// 0600 on unix. On Windows there are no mode bits to set: the file is
/// protected by the ACL on the profile directory, not by this process.
fn private(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = path;
}

pub(crate) fn mint() -> String {
    // `/dev/urandom` does not exist on Windows, and stateless clients mint on
    // every call, so the OS generator is reached through `getrandom`.
    let mut bytes = [0u8; 12];
    getrandom::getrandom(&mut bytes).expect("cannot mint a session id");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The directory every relative path resolves against: `read`, `write`, `edit`
/// and a `bash` call that names no workdir.
///
/// Order: `BIONICHAT_ROOT`, then `settings.json`'s `root`, then the account's
/// home, then the working directory. Two bases was the bug — a relative write
/// landed in the launch folder while the same relative read looked in the home
/// directory, and neither answer said which one it used.
///
/// A relative setting is ignored, not resolved: a base that depends on the
/// working directory is the thing this exists to stop depending on.
pub fn file_root(cwd: &Path) -> PathBuf {
    let setting = state_dir()
        .ok()
        .map(|dir| dir.join("settings.json"))
        .and_then(|path| crate::settings::load(&path).root);
    let env = std::env::var("BIONICHAT_ROOT").ok();
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from);
    root_from(env.as_deref(), setting.as_deref(), home.as_deref(), cwd)
}

/// The rule itself, without the environment, so the precedence is testable.
pub fn root_from(
    env: Option<&str>,
    setting: Option<&str>,
    home: Option<&Path>,
    cwd: &Path,
) -> PathBuf {
    for candidate in [env, setting].into_iter().flatten() {
        let trimmed = candidate.trim();
        let path = PathBuf::from(trimmed);
        if !trimmed.is_empty() && path.is_absolute() {
            return path;
        }
    }
    match home.filter(|home| !home.as_os_str().is_empty()) {
        Some(home) => home.to_path_buf(),
        None => cwd.to_path_buf(),
    }
}

/// Seed the core tools with Allow, without overriding a choice already stored.
///
/// The tunnel URL is the gate: a tool the registry names is callable. But the
/// Servers page writes an explicit decision, and that decision has to survive a
/// restart — so this only fills the keys that are absent.
fn default_policies(registry: &mut Registry) {
    for tool in ["bash", "write", "edit"] {
        registry
            .policies
            .entry(format!("core__{tool}"))
            .or_insert(Decision::Allow);
    }
}

/// Build the hub every shell shares: same registry file, same policy, same
/// public URL.
pub fn prepare(
    root: PathBuf,
    skills: PathBuf,
    port: u16,
    public_url: Option<String>,
) -> Result<Prepared, String> {
    let state = state_dir()?;
    // Before the stores are attached: a file from an older version is still
    // 0664 until someone rewrites it, and this is the one moment that can be
    // made true for every file at once.
    tighten_state_files(&state);
    // The app serves its own built-in MCP tools: one executable, one install.
    let core_program = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("bionichat"));
    let registry_path = state.join("registry.json");
    let mut registry = match registry::load(&registry_path) {
        Some(existing) if !existing.servers.is_empty() => existing,
        _ => Registry {
            version: 1,
            servers: registry::default_specs(&core_program, &root, &skills),
            policies: Default::default(),
        },
    };
    // A registry from an older install still names `core.exe`; serve the same
    // tools from this executable instead.
    registry::merge_builtins(&mut registry.servers, &core_program, &root, &skills);
    default_policies(&mut registry);
    registry::save(&registry_path, &registry)?;

    let hub = Hub::new(registry_path, port, None);
    // The credential every `/s/<secret>/mcp` request must carry. It is loaded
    // (or minted) before the router is built, so the hub is never listenable
    // without it.
    let access = crate::access::Access::load(&state);
    hub.attach_access_store(state.join("access.json"));
    // OAuth grants behind the public link. Attached whether or not
    // enforcement is on, so Settings can show and revoke what exists.
    hub.attach_oauth_store(state.join("oauth.json"));
    // Visits outlive a window restart: a client page keeps its session id.
    // The tombstone ledger loads first, so a deleted visit never comes back.
    hub.attach_deleted_store(state.join("deleted-sessions.json"));
    hub.attach_store(state.join("sessions.json"));
    // After the visits, so a first run can migrate the projects they name
    // into the explicit list instead of scanning a folder.
    hub.attach_projects_store(state.join("projects.json"));
    hub.attach_activity_store(state.join("activity.jsonl"));
    // Off unless asked: every request, header and body, in one file.
    if std::env::var("BIONICHAT_LOG_REQUESTS").is_ok_and(|v| v == "1") {
        hub.attach_request_log(state.join("requests.jsonl"));
    }
    if let Some(url) = public_url {
        hub.set_public_url(Some(url));
    }
    let hub = hub.with_token(access.secret);
    Ok(Prepared { hub })
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    // Windows-style candidates, distinct on purpose: a wrong pick cannot pass
    // by landing on a path another candidate would also produce.
    const HOME: &str = "C:\\Users\\alice";
    const LOCAL_APP_DATA: &str = "C:\\Users\\alice\\AppData\\Local";
    const PROFILE: &str = "D:\\Profiles\\alice";
    const DRIVE: &str = "E:";
    const HOME_PATH: &str = "\\Users\\alice";

    fn os(value: &str) -> Option<&OsStr> {
        Some(OsStr::new(value))
    }

    /// The one message a person sees when nothing names a home: every variable
    /// tried is in it, so "empty window" is diagnosable without a debugger.
    fn assert_names_every_variable(error: &str) {
        assert_eq!(
            error,
            "state dir: no home directory; tried HOME, LOCALAPPDATA, USERPROFILE, HOMEDRIVE+HOMEPATH"
        );
    }

    #[test]
    fn unix_uses_home() {
        let dir = state_dir_from(
            false,
            os("/home/alice"),
            os(LOCAL_APP_DATA),
            os(PROFILE),
            None,
        )
        .expect("HOME is a home on Unix");
        assert!(dir.starts_with("/home/alice"), "{}", dir.display());
        assert_eq!(
            dir,
            PathBuf::from("/home/alice").join(".local/share/bionichat")
        );
    }

    #[test]
    fn unix_without_home_names_every_variable_it_tried() {
        // The Windows variables do not rescue a Unix process: the registry path
        // would then differ between the window and the headless binary.
        let err = state_dir_from(false, None, os(LOCAL_APP_DATA), os(PROFILE), None)
            .expect_err("no HOME on Unix is an error");
        assert_names_every_variable(&err);
    }

    #[test]
    fn windows_prefers_local_app_data() {
        let dir = state_dir_from(true, os(HOME), os(LOCAL_APP_DATA), os(PROFILE), None)
            .expect("LOCALAPPDATA is a home on Windows");
        assert_eq!(dir, PathBuf::from(LOCAL_APP_DATA).join("bionichat"));
        assert_eq!(dir.file_name(), Some(OsStr::new("bionichat")));
    }

    #[test]
    fn windows_falls_back_to_user_profile() {
        let dir = state_dir_from(true, os(HOME), None, os(PROFILE), None)
            .expect("USERPROFILE is a home on Windows");
        assert_eq!(dir, PathBuf::from(PROFILE).join(".local/share/bionichat"));
    }

    #[test]
    fn windows_falls_back_to_home_drive_and_path() {
        let pair = (OsStr::new(DRIVE), OsStr::new(HOME_PATH));
        let dir = state_dir_from(true, os(HOME), None, None, Some(pair))
            .expect("HOMEDRIVE + HOMEPATH is a home on Windows");
        let mut root = DRIVE.to_string();
        root.push_str(HOME_PATH);
        assert_eq!(dir, PathBuf::from(root).join(".local/share/bionichat"));
        assert_eq!(dir.file_name(), Some(OsStr::new("bionichat")));
    }

    #[test]
    fn windows_home_drive_needs_both_halves() {
        let half = (OsStr::new(DRIVE), OsStr::new(""));
        assert!(state_dir_from(true, os(HOME), None, None, Some(half)).is_err());
        let half = (OsStr::new(""), OsStr::new(HOME_PATH));
        assert!(state_dir_from(true, os(HOME), None, None, Some(half)).is_err());
    }

    #[test]
    fn windows_without_any_home_names_every_variable_it_tried() {
        let err = state_dir_from(true, os(HOME), None, None, None)
            .expect_err("HOME alone is not enough on Windows");
        assert_names_every_variable(&err);
    }

    #[test]
    fn empty_value_counts_as_unset() {
        // "" must never become "this folder, relative to the working directory".
        assert!(state_dir_from(false, os(""), None, None, None).is_err());
        let dir = state_dir_from(true, None, os(""), os(PROFILE), None)
            .expect("an empty LOCALAPPDATA falls through to USERPROFILE");
        assert_eq!(dir, PathBuf::from(PROFILE).join(".local/share/bionichat"));
    }

    #[test]
    fn the_base_is_env_then_setting_then_home_then_cwd() {
        let cwd = Path::new("/work");
        let home = Path::new("/home/u");
        assert_eq!(
            root_from(Some("/env"), Some("/settings"), Some(home), cwd),
            PathBuf::from("/env"),
            "the environment wins: it is the operator's override"
        );
        assert_eq!(
            root_from(None, Some("/settings"), Some(home), cwd),
            PathBuf::from("/settings"),
        );
        assert_eq!(root_from(None, None, Some(home), cwd), PathBuf::from(home));
        assert_eq!(root_from(None, None, None, cwd), PathBuf::from(cwd));
    }

    #[test]
    fn a_relative_or_empty_base_is_ignored_not_guessed() {
        // A relative base would depend on the working directory, which is the
        // thing this rule exists to stop depending on.
        let home = Path::new("/home/u");
        let cwd = Path::new("/work");
        for bad in ["relative/dir", "", "   ", "./x"] {
            assert_eq!(
                root_from(Some(bad), None, Some(home), cwd),
                PathBuf::from(home),
                "`{bad}` must not become a base"
            );
            assert_eq!(
                root_from(None, Some(bad), Some(home), cwd),
                PathBuf::from(home),
                "`{bad}` must not become a base"
            );
        }
    }

    #[test]
    fn a_stored_decision_survives_the_defaults() {
        // Settings writes Deny (or Ask) into registry.json; `prepare` must not
        // hand the tool back to every client at the next launch.
        let mut registry = Registry::default();
        registry
            .policies
            .insert("core__bash".into(), Decision::Deny);
        registry
            .policies
            .insert("core__write".into(), Decision::Ask);
        default_policies(&mut registry);
        assert_eq!(registry.policies.get("core__bash"), Some(&Decision::Deny));
        assert_eq!(registry.policies.get("core__write"), Some(&Decision::Ask));
    }

    #[test]
    fn a_fresh_registry_defaults_to_allow() {
        let mut registry = Registry::default();
        default_policies(&mut registry);
        for tool in ["bash", "write", "edit"] {
            assert_eq!(
                registry.policies.get(&format!("core__{tool}")),
                Some(&Decision::Allow),
                "{tool}"
            );
        }
    }

    #[test]
    fn mint_gives_distinct_lowercase_hex_ids() {
        // A client that cannot be told apart from another loses its history.
        // An id that stops being hex breaks the URL and the registry key.
        let mut seen = HashSet::new();
        for _ in 0..100 {
            let sid = mint();
            assert_eq!(sid.len(), 24, "{sid}");
            assert!(
                sid.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
                "{sid}"
            );
            assert!(seen.insert(sid), "duplicate session id");
        }
    }
}
