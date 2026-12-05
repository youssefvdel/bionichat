//! bionichat's backend: the MCP hub, the tool catalog, policy, the server
//! registry and the public-link helper. No windowing, no Tauri: any shell can
//! drive it, and events go to whatever sink the shell installs.

pub mod access;
pub mod app;
pub mod hub;
pub mod machine;
pub mod mcp;
pub mod mcp_core;
pub mod oauth;
pub mod paths;
pub mod policy;
pub mod prefs;
pub mod registry;
pub mod settings;
pub mod tunnel;
pub mod update;

pub use hub::{ActivityEntry, ChatSession, EventSink, Hub};
pub use mcp::ToolInfo;
pub use paths::plain;
pub use prefs::Prefs;
pub use registry::{Decision, Registry, ServerSpec};
pub use settings::Settings;
pub use tunnel::{TunnelInfo, TunnelManager};

/// Write `text` to `path` through a sibling temp file, so a crash mid-write
/// leaves the previous file whole instead of half of the new one.
///
/// The temp is created fresh and 0600, then renamed over the target: the rename
/// replaces the old inode, so a file that a previous version left world-readable
/// comes out private on its next write. Nothing fallible runs after the rename.
pub(crate) fn write_atomic_private(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write as _;

    let temp = path.with_extension("tmp");
    // A temp left by a killed run would make `create_new` fail for good.
    match std::fs::remove_file(&temp) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options.open(&temp)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    std::fs::rename(&temp, path)
}

/// Open a state file that is appended to, never rewritten: created 0600, and an
/// older world-readable one is repaired on the next write, because `create`
/// never re-applies a mode to an inode that already exists.
pub(crate) fn open_append_private(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let file = options.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if let Ok(meta) = file.metadata()
            && meta.permissions().mode() & 0o777 != 0o600
        {
            // Reported nowhere: a file that stays readable is worse than an
            // append that fails, and the append still has to happen.
            let _ = file.set_permissions(std::fs::Permissions::from_mode(0o600));
        }
    }
    Ok(file)
}

/// Child processes on Windows must not flash a console window.
pub fn hide_window(command: &mut tokio::process::Command) {
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = command;
}
