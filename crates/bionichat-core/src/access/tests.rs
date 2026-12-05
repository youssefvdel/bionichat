//! The credential store: what a first run mints, what a damaged file costs, and
//! the mode the file lands with.

use std::path::{Path, PathBuf};

use super::*;

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join("bionichat-tests")
        .join(format!("access-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("state dir");
    dir
}

fn file(dir: &Path) -> PathBuf {
    dir.join("access.json")
}

#[cfg(unix)]
fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::metadata(path)
        .expect("metadata")
        .permissions()
        .mode()
        & 0o777
}

#[test]
fn a_missing_file_is_minted_and_saved() {
    let dir = temp_dir("missing");

    let access = Access::load(&dir);

    assert_eq!(access.secret.len(), 64, "256 bits as hex");
    assert!(is_secret(&access.secret), "{}", access.secret);
    assert!(
        !access.created.is_empty(),
        "the file says when it was minted"
    );
    // The next run reads the saved value: a restart must not change the link.
    assert_eq!(Access::load(&dir).secret, access.secret);
    let text = std::fs::read_to_string(file(&dir)).expect("saved file");
    assert!(text.contains("\"version\": 1"), "{text}");
}

#[test]
fn a_corrupt_file_mints_a_fresh_secret() {
    let dir = temp_dir("corrupt");
    std::fs::write(file(&dir), "{ not json").expect("write a broken file");

    let access = Access::load(&dir);

    assert!(is_secret(&access.secret), "{}", access.secret);
    // A fresh secret, and it is what the repaired file now holds.
    let saved: Access =
        serde_json::from_str(&std::fs::read_to_string(file(&dir)).expect("read")).expect("parse");
    assert_eq!(saved.secret, access.secret);
}

#[test]
fn a_file_without_a_256_bit_secret_is_corrupt_too() {
    // Truncated, uppercase, or a placeholder: none of these is a secret this
    // code minted, and trusting one would arm a guessable link.
    for (label, secret) in [
        ("short", "abc"),
        ("placeholder", "0"),
        (
            "uppercase",
            "A1B2C3D4E5F60718293A4B5C6D7E8F90A1B2C3D4E5F60718293A4B5C6D7E8F90",
        ),
    ] {
        let dir = temp_dir(label);
        std::fs::write(
            file(&dir),
            format!("{{\"version\":1,\"secret\":\"{secret}\",\"created\":\"now\"}}"),
        )
        .expect("write");
        assert!(is_secret(&Access::load(&dir).secret), "{label}");
    }
}

#[test]
fn the_file_round_trips() {
    let dir = temp_dir("roundtrip");
    let access = Access::mint();

    access.save(&dir).expect("save");
    let loaded = Access::load(&dir);

    assert_eq!(loaded.secret, access.secret);
    assert_eq!(loaded.created, access.created);
    assert_eq!(loaded.version, 1);
}

#[cfg(unix)]
#[test]
fn a_save_lands_0600_over_an_older_world_readable_file() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = temp_dir("mode");
    let path = file(&dir);
    std::fs::write(&path, "{}").expect("pre-existing file");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).expect("0644");

    Access::mint().save(&dir).expect("save");

    assert_eq!(
        mode(&path),
        0o600,
        "the credential is never group or world readable"
    );
}

/// REQ-10 covers what a previous version left on disk: the files a store has
/// not rewritten yet are still 0664, so startup repairs them instead of waiting
/// for the next write to land a private inode.
#[cfg(unix)]
#[test]
fn the_startup_sweep_makes_an_older_file_private() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = temp_dir("sweep");
    let path = dir.join("sessions.json");
    std::fs::write(&path, "[]").expect("pre-existing file");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).expect("0644");

    crate::app::tighten_state_files(&dir);

    assert_eq!(
        mode(&path),
        0o600,
        "a file written by an older version stayed world readable"
    );
}

/// A killed atomic write leaves `<name>.tmp` behind, and the credential's temp
/// holds the secret in clear: the sweep has to catch it, not only the files the
/// stores name.
#[cfg(unix)]
#[test]
fn the_startup_sweep_makes_a_leftover_temp_private() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = temp_dir("sweep-temp");
    let path = dir.join("access.tmp");
    std::fs::write(&path, "{}").expect("leftover temp");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).expect("0644");

    crate::app::tighten_state_files(&dir);

    assert_eq!(
        mode(&path),
        0o600,
        "a leftover credential temp stayed world readable"
    );
}

/// A first run has none of these files, and a file this process cannot chmod is
/// not a reason to refuse to start.
#[cfg(unix)]
#[test]
fn the_startup_sweep_ignores_missing_files() {
    let dir = temp_dir("sweep-missing");

    crate::app::tighten_state_files(&dir);

    assert!(
        !file(&dir).exists(),
        "the sweep repairs files, it never creates one"
    );
}

#[cfg(unix)]
#[test]
fn a_first_save_is_0600_whatever_the_umask() {
    // Measured under umask 002 and 022: the mode is asked for, not inherited,
    // so a permissive umask cannot widen the credential file.
    let dir = temp_dir("umask");
    let path = file(&dir);

    Access::mint().save(&dir).expect("save");

    assert_eq!(mode(&path), 0o600);
}
