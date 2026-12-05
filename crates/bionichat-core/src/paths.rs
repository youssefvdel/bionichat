//! Plain paths.
//!
//! On Windows, `canonicalize` answers with a **verbatim** path — `\\?\C:\Users\…`
//! — because that form skips the old length limits and the normalisation rules.
//! Nothing a person reads or types should carry that prefix: it is not what
//! Explorer shows, it is not what anyone pastes, and it makes every stored
//! project look broken. The filesystem call keeps its guarantees; only the text
//! a user sees is turned back into the ordinary form.

use std::path::PathBuf;

/// The ordinary form of a verbatim path, or `None` when it is not one.
///
/// `\\?\C:\x` → `C:\x`; a UNC share keeps its shape, `\\?\UNC\host\share` →
/// `\\host\share`. Kept as a string function so the rule is testable on any
/// platform, not only on the one that produces the prefix.
pub fn plain_text(text: &str) -> Option<String> {
    let rest = text.strip_prefix(r"\\?\")?;
    Some(match rest.strip_prefix("UNC\\") {
        Some(unc) => format!(r"\\{unc}"),
        None => rest.to_string(),
    })
}

/// `plain_text` for a path. Anything without the prefix is returned untouched.
pub fn plain(path: PathBuf) -> PathBuf {
    match plain_text(&path.to_string_lossy()) {
        Some(text) => PathBuf::from(text),
        None => path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_verbatim_prefix_is_removed() {
        assert_eq!(plain_text(r"\\?\C:\Users\youssefvdel"), Some(r"C:\Users\youssefvdel".into()));
        assert_eq!(
            plain_text(r"\\?\C:\Users\Administrator\Documents\ICS"),
            Some(r"C:\Users\Administrator\Documents\ICS".into())
        );
    }

    #[test]
    fn a_unc_share_keeps_its_shape() {
        assert_eq!(
            plain_text(r"\\?\UNC\server\share\folder"),
            Some(r"\\server\share\folder".into())
        );
    }

    #[test]
    fn an_ordinary_path_is_left_alone() {
        assert_eq!(plain_text(r"C:\Users\me"), None);
        assert_eq!(plain_text("/home/me"), None);
        assert_eq!(plain(PathBuf::from("/home/me")), PathBuf::from("/home/me"));
    }

    #[test]
    fn a_path_whose_text_only_looks_verbatim_is_still_handled() {
        // Not reachable on Windows, but the rule must not corrupt a name that
        // happens to start with the prefix on another platform.
        let path = PathBuf::from(r"\\?\C:\x");
        assert_eq!(plain(path), PathBuf::from(r"C:\x"));
    }
}
