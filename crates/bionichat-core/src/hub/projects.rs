//! Projects: the folders the user added, and only those.
//!
//! `~/Projects` is a folder, not a project list. A folder becomes a project
//! when someone adds it in the Projects view, and the list holds absolute
//! paths in `projects.json`. Nothing here scans a directory: a first run with
//! no store migrates only the projects the saved visits already name.
//!
//! Every write is atomic and every failure is kept as `project_error`, so a
//! failed add is visible in the window rather than only in a log.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use super::{Hub, sessions::write_atomic_private};

/// The user's home directory, or an empty path when the environment has none.
fn home_dir() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default())
}

/// The name a project's row reads: its own folder name, else the whole path
/// (the home directory and a bare root have no file name of their own).
pub fn project_label(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::to_string)
        .unwrap_or_else(|| path.to_string())
}

/// One stored entry as the list keeps it: absolute, canonical when it still
/// resolves, with no trailing separator. `None` for anything that is not an
/// absolute path, so a stray relative string cannot become a folder.
fn clean(entry: &str) -> Option<String> {
    let path = PathBuf::from(entry.trim());
    if entry.trim().is_empty() || !path.is_absolute() {
        return None;
    }
    // `canonicalize` answers `\\?\C:\…` on Windows: a filesystem path, not
    // something to show in a list.
    let resolved = crate::paths::plain(path.canonicalize().unwrap_or(path));
    resolved.to_str().map(str::to_string)
}

/// The same path listed twice is still one project: the first one wins.
fn dedupe(paths: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    paths
        .into_iter()
        .filter(|path| seen.insert(path.clone()))
        .collect()
}

/// The absolute path a stored visit project stands for, when it is one the
/// user could have meant: an existing absolute directory, or a legacy
/// basename that resolves to exactly one folder under `~/Projects`.
fn migrate_one(project: &str, legacy_root: &Path) -> Option<String> {
    let stored = Path::new(project);
    let candidate = if stored.is_absolute() {
        stored.to_path_buf()
    } else if is_single_name(stored) {
        legacy_root.join(stored)
    } else {
        return None;
    };
    let resolved = candidate.canonicalize().ok().filter(|path| path.is_dir())?;
    crate::paths::plain(resolved).to_str().map(str::to_string)
}

/// A legacy project is a bare folder name. `.`, `..`, a separator or an
/// absolute path is not one, so a crafted value cannot climb out of
/// `~/Projects` during migration.
fn is_single_name(path: &Path) -> bool {
    let mut parts = path.components();
    matches!(parts.next(), Some(std::path::Component::Normal(_))) && parts.next().is_none()
}

impl Hub {
    /// The folders the user added, and only those, sorted by what their rows
    /// read. Nothing is scanned: a folder under `~/Projects` is a project only
    /// once someone chose it in the Projects view.
    pub fn projects(&self) -> Vec<String> {
        let mut list = self
            .projects
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        list.sort_by_cached_key(|path| (project_label(path).to_lowercase(), path.clone()));
        list
    }

    /// The name a project's row reads: its own folder name. A path with no
    /// file name (a bare root) reads as itself.
    pub fn project_label(path: &str) -> String {
        project_label(path)
    }

    /// Where a visit's tools should run: the project it was moved into, else
    /// the home directory. The stored project is already an absolute path.
    pub fn session_root(&self, sid: &str) -> PathBuf {
        let project = self
            .clients
            .lock()
            .expect("clients lock")
            .get(sid)
            .and_then(|visit| visit.project.clone());
        match project {
            Some(path) => PathBuf::from(path),
            None => home_dir(),
        }
    }

    /// The last thing that failed while adding or migrating projects, for the
    /// Projects view. `None` once a later add succeeded.
    pub fn project_error(&self) -> Option<String> {
        self.project_error
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Surface a failure the shell hit on its side of an add (a rejected
    /// folder, a full disk while the picker closes), so it reaches the same
    /// row as a failure from here. Nothing is written to the log and dropped.
    pub fn report_project_error(&self, message: String) {
        eprintln!("hub: {message}");
        *self
            .project_error
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(message);
    }

    /// Add one folder the user chose. The path is canonicalized, must be a
    /// directory, and is deduped, so the list is one entry per real folder.
    /// The list is saved before this returns; a failed save rolls the entry
    /// back rather than leaving memory ahead of disk.
    ///
    /// Every failure is stored as the current `project_error` too, so the
    /// window can show why nothing was added.
    pub fn add_project(&self, path: PathBuf) -> Result<String, String> {
        match self.store_project(path) {
            Ok(text) => {
                *self
                    .project_error
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
                Ok(text)
            }
            Err(error) => {
                self.report_project_error(error.clone());
                Err(error)
            }
        }
    }

    fn store_project(&self, path: PathBuf) -> Result<String, String> {
        let absolute = crate::paths::plain(
            path.canonicalize()
                .map_err(|error| format!("cannot add {}: {error}", path.display()))?,
        );
        if !absolute.is_dir() {
            return Err(format!(
                "cannot add {}: it is not a folder",
                absolute.display()
            ));
        }
        let Some(text) = absolute.to_str().map(str::to_string) else {
            return Err(format!(
                "cannot add {}: the name is not valid UTF-8, and the project list stores text",
                absolute.display()
            ));
        };
        let added = {
            let mut projects = self
                .projects
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if projects.contains(&text) {
                false
            } else {
                projects.push(text.clone());
                true
            }
        };
        if let Err(error) = self.save_projects() {
            if added {
                self.projects
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .retain(|project| *project != text);
            }
            return Err(error);
        }
        Ok(text)
    }

    /// Drop a project from the list. Every visit inside it moves back to the
    /// home directory in the same write, so no session is left pointing at a
    /// folder that is no longer a project.
    pub fn remove_project(&self, path: &str) -> bool {
        let removed = {
            let mut projects = self
                .projects
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let before = projects.len();
            projects.retain(|project| project != path);
            projects.len() != before
        };
        if !removed {
            return false;
        }
        for visit in self.clients.lock().expect("clients lock").values_mut() {
            if visit.project.as_deref() == Some(path) {
                visit.project = None;
            }
        }
        self.save_sessions();
        if let Err(error) = self.save_projects() {
            self.report_project_error(error);
        }
        true
    }

    /// Point the explicit project list at a file and read it. A missing file
    /// is migrated from the visits already loaded, never from the folders on
    /// disk; the file is written either way, so the store exists from now on.
    pub fn attach_projects_store(self: &Arc<Self>, path: PathBuf) {
        self.attach_projects_at(path, home_dir());
    }

    /// [`Self::attach_projects_store`] with the home directory passed in, so a
    /// test owns the `~/Projects` root instead of the operator's real one.
    pub(super) fn attach_projects_at(self: &Arc<Self>, path: PathBuf, home: PathBuf) {
        *self.projects_store.lock().expect("projects store lock") = Some(path.clone());
        match std::fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<Vec<String>>(&text) {
                Ok(saved) => {
                    let before = saved.clone();
                    let list = dedupe(saved.into_iter().filter_map(|entry| clean(&entry)));
                    // A file written by an older build holds `\\?\C:\…`; the
                    // cleaned list is what the page draws, so write it back
                    // rather than leave the two disagreeing on disk. Comparing
                    // the text, not the count: cleaning keeps the count.
                    let changed = list != before;
                    *self
                        .projects
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner()) = list;
                    if changed && let Err(error) = self.save_projects() {
                        self.report_project_error(error);
                    }
                }
                Err(error) => {
                    // A corrupt file is not replaced by an empty list on a
                    // guess: say so and keep what is in memory untouched.
                    self.report_project_error(format!("cannot read {}: {error}", path.display()));
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                self.migrate_projects(&home);
                if let Err(error) = self.save_projects() {
                    self.report_project_error(error);
                }
            }
            Err(error) => {
                self.report_project_error(format!("cannot read {}: {error}", path.display()));
            }
        }
    }

    /// Turn the visits that already name a project into the explicit list.
    ///
    /// Only what a visit references is migrated: an absolute `project` that is
    /// a directory, or a legacy basename that resolves to exactly one folder
    /// under `~/Projects`. Every other folder on disk stays a folder. Each
    /// migrated visit is rewritten to the absolute path and saved.
    fn migrate_projects(&self, home: &std::path::Path) {
        let legacy_root = home.join("Projects");
        let mut found: Vec<String> = Vec::new();
        for visit in self.clients.lock().expect("clients lock").values_mut() {
            let Some(project) = visit.project.clone() else {
                continue;
            };
            let Some(absolute) = migrate_one(&project, &legacy_root) else {
                continue;
            };
            if visit.project.as_deref() != Some(absolute.as_str()) {
                visit.project = Some(absolute.clone());
            }
            found.push(absolute);
        }
        let list = dedupe(found);
        *self
            .projects
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = list;
        self.save_sessions();
    }

    fn save_projects(&self) -> Result<(), String> {
        let Some(path) = self
            .projects_store
            .lock()
            .expect("projects store lock")
            .clone()
        else {
            return Ok(());
        };
        let list = self
            .projects
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let text = serde_json::to_string_pretty(&list)
            .map_err(|error| format!("cannot encode the project list: {error}"))?;
        write_atomic_private(&path, &text)
            .map_err(|error| format!("cannot write {}: {error}", path.display()))
    }
}
