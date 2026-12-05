//! The add-a-project draft: which folder the picker is on, what that folder
//! holds, and what went wrong.
//!
//! The dialog in `projects` draws it; this module only knows the filesystem
//! and the path typed into the field, so every rule here is testable without
//! a window.

use std::path::{Path, PathBuf};

use rune::TextEdit;

/// The most folders one listing shows. A project folder with thousands of
/// children would otherwise build thousands of rows to read one glance.
pub(crate) const CAP: usize = 500;

/// One folder's listing: its immediate subdirectories, sorted, and whether the
/// cap cut the tail off.
#[derive(Debug)]
pub(crate) struct Scan {
    pub(crate) entries: Vec<PathBuf>,
    pub(crate) truncated: bool,
}

/// A folder being chosen. `path` is what Add commits; `edit` is what the field
/// shows and the user can type into.
pub(crate) struct ProjectDraft {
    pub(crate) path: PathBuf,
    pub(crate) edit: TextEdit,
    pub(crate) error: Option<String>,
    pub(crate) entries: Vec<PathBuf>,
    pub(crate) truncated: bool,
}

impl ProjectDraft {
    /// A draft at the user's home folder, its listing already read.
    pub(crate) fn open() -> ProjectDraft {
        ProjectDraft::at(start_path())
    }

    /// A draft at one folder. A folder that cannot be read keeps the dialog
    /// open with the reason instead of guessing another path.
    pub(crate) fn at(path: PathBuf) -> ProjectDraft {
        let mut draft = ProjectDraft {
            edit: TextEdit::new(path.to_string_lossy()),
            path,
            error: None,
            entries: Vec::new(),
            truncated: false,
        };
        draft.refresh();
        draft
    }

    /// The immediate subdirectories of `root`, sorted by name, at most [`CAP`]
    /// of them. Only a folder can be a project, so files are never listed.
    pub(crate) fn scan(root: &Path) -> Result<Scan, String> {
        let reader = std::fs::read_dir(root)
            .map_err(|error| format!("cannot read {}: {error}", root.display()))?;
        let mut entries: Vec<PathBuf> = reader
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        entries.sort_by_cached_key(|path| sort_key(path));
        let truncated = entries.len() > CAP;
        entries.truncate(CAP);
        Ok(Scan { entries, truncated })
    }

    /// Enter `path`, or stay on the current folder and say why it is not one.
    /// A directory that still resolves is entered by its canonical path, so
    /// the field never carries `.` or a trailing separator onward.
    pub(crate) fn enter(&mut self, path: PathBuf) -> bool {
        let resolved = bionichat_core::plain(path.canonicalize().unwrap_or(path));
        if !resolved.is_dir() {
            self.error = Some(format!("{} is not a folder", resolved.display()));
            return false;
        }
        self.path = resolved;
        self.error = None;
        self.refresh();
        true
    }

    /// Read the path field: a folder there becomes the current one, anything
    /// else leaves the dialog open with the reason.
    pub(crate) fn navigate(&mut self) -> bool {
        let typed = self.edit.text.trim().to_string();
        if typed.is_empty() {
            self.error = Some("Type a folder path first".into());
            return false;
        }
        self.enter(PathBuf::from(typed))
    }

    /// The parent folder, unless this is already a root.
    pub(crate) fn up(&mut self) {
        if let Some(parent) = self.path.parent() {
            self.enter(parent.to_path_buf());
        }
    }

    /// Back to where the dialog opened: the user's home folder.
    pub(crate) fn home(&mut self) {
        self.enter(start_path());
    }

    fn refresh(&mut self) {
        self.edit.replace_text(self.path.to_string_lossy());
        match Self::scan(&self.path) {
            Ok(scan) => {
                self.entries = scan.entries;
                self.truncated = scan.truncated;
            }
            Err(error) => {
                self.entries.clear();
                self.truncated = false;
                self.error = Some(error);
            }
        }
    }
}

/// The folder a new draft starts in: the configured base (the same directory
/// every tool resolves against), else the user's home, else the filesystem root.
fn start_path() -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let base = bionichat_core::app::file_root(&cwd);
    if base.is_dir() {
        return base;
    }
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
        .unwrap_or_else(|| PathBuf::from(std::path::MAIN_SEPARATOR.to_string()))
}

/// Folders sort the way a person reads them: case-insensitive name first, the
/// full path only to keep two equally named entries in a stable order.
fn sort_key(path: &Path) -> (String, String) {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    (name, path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join("bionichat-tests")
            .join(format!("picker-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    fn mkdir(parent: &Path, name: &str) -> PathBuf {
        let path = parent.join(name);
        std::fs::create_dir_all(&path).expect("folder");
        path
    }

    #[test]
    fn scan_lists_only_folders_sorted_by_name() {
        let root = temp_dir("scan");
        let beta = mkdir(&root, "beta");
        let alpha = mkdir(&root, "Alpha");
        std::fs::write(root.join("notes.txt"), "not a folder").expect("file");

        let scan = ProjectDraft::scan(&root).expect("scan");
        assert_eq!(
            scan.entries,
            vec![alpha, beta],
            "only directories, sorted case-insensitively"
        );
        assert!(!scan.truncated, "two entries are under the cap");
    }

    #[test]
    fn scan_caps_the_listing_and_reports_truncation() {
        let root = temp_dir("cap");
        for index in 0..CAP + 5 {
            mkdir(&root, &format!("dir-{index:04}"));
        }

        let scan = ProjectDraft::scan(&root).expect("scan");
        assert_eq!(scan.entries.len(), CAP, "the listing stops at the cap");
        assert!(scan.truncated, "the cut tail is disclosed, not silent");
        assert_eq!(
            scan.entries[0].file_name().and_then(|n| n.to_str()),
            Some("dir-0000"),
            "the cap keeps the first names, not a random sample"
        );
    }

    #[test]
    fn scan_reports_a_missing_folder() {
        let root = temp_dir("missing").join("not-there");
        let error = ProjectDraft::scan(&root).expect_err("a missing folder cannot be read");
        assert!(
            error.contains("cannot read") && error.contains("not-there"),
            "the reason names the folder: {error}"
        );
    }

    #[test]
    fn navigating_reads_the_field_and_refreshes_the_listing() {
        let root = temp_dir("navigate");
        let child = mkdir(&root, "child");
        mkdir(&child, "grandchild");
        let mut draft = ProjectDraft::at(root.clone());
        assert_eq!(draft.entries, vec![child.clone()], "the child is listed");

        draft.edit.replace_text(child.to_string_lossy());
        assert!(draft.navigate(), "a directory in the field is entered");
        assert_eq!(draft.path, bionichat_core::plain(child.canonicalize().expect("canonical")));
        assert_eq!(
            draft.entries[0].file_name().and_then(|n| n.to_str()),
            Some("grandchild"),
            "the listing follows the folder"
        );
        assert_eq!(
            draft.edit.text,
            draft.path.to_string_lossy(),
            "the field shows the folder it entered"
        );
    }

    #[test]
    fn a_file_or_missing_path_keeps_the_folder_and_says_why() {
        let root = temp_dir("reject");
        mkdir(&root, "kept");
        let file = root.join("notes.txt");
        std::fs::write(&file, "x").expect("file");
        let mut draft = ProjectDraft::at(root.clone());
        let before = draft.path.clone();

        draft.edit.replace_text(file.to_string_lossy());
        assert!(!draft.navigate(), "a file is not a folder");
        assert_eq!(draft.path, before, "the dialog stays where it was");
        assert!(
            draft
                .error
                .as_deref()
                .is_some_and(|error| error.contains("is not a folder")),
            "the reason is shown: {:?}",
            draft.error
        );

        draft.edit.replace_text(root.join("gone").to_string_lossy());
        assert!(!draft.navigate());
        assert_eq!(draft.path, before);
    }

    #[test]
    fn up_moves_to_the_parent_and_stops_at_the_root() {
        let root = temp_dir("up");
        let child = mkdir(&root, "child");
        let mut draft = ProjectDraft::at(child);
        draft.up();
        assert_eq!(draft.path, bionichat_core::plain(root.canonicalize().expect("canonical")));
        let mut root_draft = ProjectDraft::at(PathBuf::from("/"));
        root_draft.up();
        assert_eq!(
            root_draft.path,
            PathBuf::from("/"),
            "the root has no parent"
        );
    }

    #[test]
    fn enter_into_a_folder_that_vanished_is_refused() {
        let root = temp_dir("vanished");
        let child = mkdir(&root, "child");
        let mut draft = ProjectDraft::at(root.clone());
        std::fs::remove_dir(&child).expect("remove");
        assert!(!draft.enter(child));
        assert_eq!(draft.path, root, "still on the readable folder");
        assert!(draft.error.is_some());
    }
}
