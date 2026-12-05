//! What the app remembers between launches.
//!
//! This lived in the Tauri shell until 2026-11-27. It is here because both
//! shells need it and a second copy would drift — the same reason the hub and
//! the registry moved first.

use serde::{Deserialize, Serialize};
use std::path::Path;

/// The settings file: one small object, no secrets, safe to delete.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// Start the public link with the app.
    #[serde(default)]
    pub tunnel_autostart: bool,
    /// Run with no window: hub, tools and link only.
    #[serde(default)]
    pub headless: bool,
    /// The directory every relative path resolves against. Empty means the
    /// account's home; a relative value is ignored rather than guessed at.
    #[serde(default)]
    pub root: Option<String>,
}

/// Read the file. A missing file and an unreadable one both mean "defaults",
/// never an error: a corrupt `settings.json` must not stop the app from
/// starting, and it must not be overwritten until the user saves.
///
/// Unknown fields are ignored on purpose, so a newer build's file loads in an
/// older one instead of being treated as corrupt.
pub fn load(path: &Path) -> Settings {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Write the file, pretty-printed so it stays hand-editable.
pub fn store(path: &Path, settings: &Settings) -> Result<(), String> {
    let text = serde_json::to_string_pretty(settings).map_err(|error| error.to_string())?;
    std::fs::write(path, text).map_err(|error| format!("cannot write {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A path no other test uses, so the suite stays parallel-safe.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join("bionichat-tests")
            .join(format!("settings-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch dir");
        dir.join("settings.json")
    }

    #[test]
    fn missing_file_reads_as_default() {
        let path = scratch("missing");
        assert_eq!(load(&path), Settings::default());
        assert!(!path.exists(), "load must not create the file");
    }

    #[test]
    fn unreadable_file_reads_as_default() {
        let path = scratch("broken");
        std::fs::write(&path, "{ this is not json").expect("write");
        assert_eq!(load(&path), Settings::default());
    }

    #[test]
    fn roundtrip_keeps_both_fields() {
        let path = scratch("roundtrip");
        let wanted = Settings {
            tunnel_autostart: true,
            headless: true,
            root: Some("/data".into()),
        };
        store(&path, &wanted).expect("store");
        assert_eq!(load(&path), wanted);
    }

    /// The real reason `#[serde(default)]` is on every field: you hand-edit the
    /// file or an older build wrote it, and the missing keys stay at defaults.
    #[test]
    fn partial_file_keeps_defaults_for_absent_keys() {
        let path = scratch("partial");
        std::fs::write(&path, r#"{"headless": true}"#).expect("write");
        let got = load(&path);
        assert!(got.headless);
        assert!(!got.tunnel_autostart);
    }

    #[test]
    fn unknown_keys_are_ignored() {
        let path = scratch("unknown");
        std::fs::write(&path, r#"{"headless": true, "from_the_future": 7}"#).expect("write");
        assert!(load(&path).headless);
    }
}
