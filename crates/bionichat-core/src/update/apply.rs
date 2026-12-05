//! Applying: put the verified build where the running executable is, and keep
//! a way back.

use std::path::{Path, PathBuf};

/// Prove the install directory accepts the operations a swap needs.
///
/// A create-only probe is not enough: Windows ACLs routinely allow a file to be
/// created in a directory while denying a rename or a delete of an entry, and
/// a read-only attribute on the exe fails the same way. The swap renames the
/// running exe and renames a copy over it, so the probe does both, in the
/// exe's own directory, while the old build is still running.
pub fn writable(exe: &Path) -> Result<(), String> {
    let dir = exe
        .parent()
        .ok_or_else(|| format!("install: {} has no directory", exe.display()))?;
    let probe = dir.join(format!(".bionichat-probe-{}.tmp", std::process::id()));
    let renamed = probe.with_extension("renamed");
    let step = std::fs::write(&probe, b"probe")
        .and_then(|()| std::fs::rename(&probe, &renamed))
        .and_then(|()| std::fs::remove_file(&renamed));
    match step {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = std::fs::remove_file(&probe);
            let _ = std::fs::remove_file(&renamed);
            Err(format!(
                "install: {} cannot be replaced ({error}). Move the app to a folder your \
                 account owns, or run the update from an account that can write there.",
                dir.display()
            ))
        }
    }
}

/// Where the build that is running now is kept, for a manual restore.
pub fn previous_path(state: &Path, exe: &Path) -> PathBuf {
    let name = exe
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "bionichat".to_string());
    state.join("updates").join("previous").join(name)
}

/// Swap the staged build in under the running executable's path.
///
/// `self-replace` renames the running exe aside and then copies the new one in
/// — on Windows that rename is the only way to replace a locked executable, but
/// it also means a failed copy leaves **no executable at the launch path**. So
/// the copy happens first, next to the target and verified, and if the crate
/// fails after the rename the launch path is restored from it.
///
/// The caller relaunches afterwards: this process keeps running from the old
/// image until it exits.
pub fn replace_running(staged: &Path, state: &Path) -> Result<(), String> {
    let exe = std::env::current_exe()
        .map_err(|error| format!("install: cannot find this executable: {error}"))?;
    writable(&exe)?;
    if !staged.is_file() {
        return Err(format!(
            "install: the staged build is gone ({}). Check for updates again.",
            staged.display()
        ));
    }
    let dir = exe
        .parent()
        .ok_or_else(|| format!("install: {} has no directory", exe.display()))?;

    // A rollback copy of what is running now. `self-readonly` deletes the file
    // it renames, so this is the only copy that survives the swap.
    let previous = previous_path(state, &exe);
    if let Some(parent) = previous.parent() {
        std::fs::create_dir_all(parent).map_err(|error| {
            format!("install: cannot keep a copy of this build at {}: {error}", parent.display())
        })?;
    }
    // The way back is part of the contract: no copy, no swap.
    std::fs::copy(&exe, &previous).map_err(|error| {
        format!(
            "install: cannot keep a copy of this build at {}: {error}. Nothing was replaced.",
            previous.display()
        )
    })?;

    // Copy beside the target first: the bytes are then on the same volume, so
    // the crate's own copy is a local one and its failure window is a rename.
    let staged_beside = dir.join(format!(
        ".bionichat-{}-{}.new{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default(),
        if cfg!(windows) { ".exe" } else { "" }
    ));
    std::fs::copy(staged, &staged_beside)
        .map_err(|error| format!("install: cannot stage beside the app: {error}"))?;
    let same = std::fs::read(&staged_beside).map(|bytes| bytes == std::fs::read(staged).unwrap_or_default())
        .unwrap_or(false);
    if !same {
        let _ = std::fs::remove_file(&staged_beside);
        return Err("install: the copy beside the app is not the staged build".into());
    }

    match self_replace::self_replace(&staged_beside) {
        Ok(()) => Ok(()),
        Err(error) => {
            // The crate renames the running exe before it copies. If it failed
            // in between, the launch path is empty and the app would not start
            // again — put the verified copy there.
            let restored = if exe.exists() {
                false
            } else {
                std::fs::copy(&staged_beside, &exe).is_ok()
            };
            let _ = std::fs::remove_file(&staged_beside);
            Err(if restored {
                format!(
                    "install: the swap failed ({error}); the new build was put in place by a \
                     plain copy, so restart to finish"
                )
            } else {
                format!("install: cannot replace {}: {error}", exe.display())
            })
        }
    }
}

/// Remove what an earlier update left behind: staged downloads, and the
/// relocated copies `self-replace` schedules for deletion when it cannot finish
/// the job itself. `previous/` is kept — it is the way back.
///
/// Best effort, at startup, and never fatal: a busy file is skipped.
pub fn sweep(state: &Path) -> usize {
    let mut removed = 0;
    if let Ok(entries) = std::fs::read_dir(state.join("updates")) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.file_name().and_then(|name| name.to_str()) == Some("previous") {
                continue;
            }
            let ok = if path.is_dir() {
                std::fs::remove_dir_all(&path).is_ok()
            } else {
                std::fs::remove_file(&path).is_ok()
            };
            removed += usize::from(ok);
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
        && let Ok(entries) = std::fs::read_dir(dir)
    {
        for entry in entries.flatten() {
            let path = entry.path();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            // The two names `self-replace` writes and could not clean up.
            let leftover = name.ends_with(".__relocated__.exe")
                || name.ends_with(".new")
                || name.ends_with(".new.exe");
            if name.starts_with(".bionichat") && leftover {
                removed += usize::from(std::fs::remove_file(&path).is_ok());
            }
        }
    }
    removed
}

/// Where a build for `version` is staged.
pub fn staging_dir(state: &Path, version: &str) -> PathBuf {
    state.join("updates").join(version)
}
