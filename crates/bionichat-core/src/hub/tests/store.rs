//! The visit, activity and delete stores: each one persists across a new
//! Hub on the same files, which is the only promise that matters.

use super::*;
use crate::hub::{CHAT, activity::CallRecord};
use std::path::Path;

/// A hub with no MCP servers attached. These tests exercise the visit,
/// activity and delete stores only, so nothing has to be spawned.
fn file_hub(dir: &Path) -> Arc<Hub> {
    Hub::new(dir.join("registry.json"), 0, None)
}

fn temp_state(label: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join("bionichat-tests")
        .join(format!("state-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("state dir");
    dir
}

fn saved_session(sid: &str) -> ChatSession {
    ChatSession {
        sid: sid.to_string(),
        client: "t".into(),
        opened: 1,
        calls: 0,
        project: None,
        title: None,
        hidden: false,
        grant_client: None,
    }
}

#[test]
fn activity_survives_restart_and_seq_stays_monotonic() {
    let dir = temp_state("activity-restart");
    let path = dir.join("activity.jsonl");
    let started = std::time::Instant::now();
    let hub = file_hub(&dir);
    hub.attach_activity_store(path.clone());
    let record = |tool: &'static str, result: Option<String>| CallRecord {
        server: "core",
        tool,
        arguments: &None,
        started,
        status: "ok",
        running: None,
        result,
    };
    hub.note(record("read", Some("first".into()))).unwrap();
    hub.note(record("bash", Some("second".into()))).unwrap();
    let before = hub.activity();
    assert_eq!(before.len(), 2, "both calls recorded: {before:?}");
    assert!(
        before[0].seq > before[1].seq,
        "newest first in memory: {before:?}"
    );
    let written = std::fs::read_to_string(&path).expect("history file exists");
    assert_eq!(
        written.lines().count(),
        2,
        "one JSON object per line as it happens: {written}"
    );

    // A restart is a new Hub on the same file: the history comes back.
    let fresh = file_hub(&dir);
    fresh.attach_activity_store(path.clone());
    let restored = fresh.activity();
    assert_eq!(restored.len(), 2, "history restored: {restored:?}");
    assert_eq!(restored[0].seq, before[0].seq, "newest first after load");
    assert_eq!(restored[0].result.as_deref(), Some("second"));
    assert_eq!(restored[1].seq, before[1].seq);

    // The full history is kept: no 50-entry cap.
    for _ in 0..55 {
        fresh
            .note(CallRecord {
                server: "core",
                tool: "read",
                arguments: &None,
                started,
                status: "ok",
                running: None,
                result: None,
            })
            .unwrap();
    }
    assert_eq!(fresh.activity().len(), 57, "nothing is truncated");
    let newest = fresh.activity()[0].seq;
    assert!(
        newest > before[0].seq,
        "seq keeps climbing across a restart: {newest} > {}",
        before[0].seq
    );
    assert_eq!(
        std::fs::read_to_string(&path)
            .expect("history file")
            .lines()
            .count(),
        57,
        "every call appended to the file"
    );
}

#[test]
fn hidden_state_persists_and_unhide_restores() {
    let dir = temp_state("hidden");
    let sessions = dir.join("sessions.json");
    let hub = file_hub(&dir);
    hub.attach_store(sessions.clone());
    let sid = hub.open_client_session("t".into());

    assert!(hub.set_session_hidden(&sid, true));
    let listed = hub.visits();
    assert!(
        listed.iter().any(|visit| visit.sid == sid && visit.hidden),
        "visits() still returns hidden ones, so they can be restored: {listed:?}"
    );

    let fresh = file_hub(&dir);
    fresh.attach_store(sessions.clone());
    let restored = fresh
        .visits()
        .into_iter()
        .find(|visit| visit.sid == sid)
        .expect("session still saved");
    assert!(restored.hidden, "hidden survives a restart");

    assert!(fresh.set_session_hidden(&sid, false));
    let again = file_hub(&dir);
    again.attach_store(sessions.clone());
    let shown = again
        .visits()
        .into_iter()
        .find(|visit| visit.sid == sid)
        .expect("session still saved");
    assert!(!shown.hidden, "restore survives a restart");
    assert!(
        !again.set_session_hidden("missing", true),
        "an unknown id is not created"
    );
}

#[tokio::test]
async fn delete_removes_session_and_activity_and_never_resurrects() {
    let dir = temp_state("delete");
    let sessions = dir.join("sessions.json");
    let activity = dir.join("activity.jsonl");
    let tombstones = dir.join("deleted-sessions.json");
    let started = std::time::Instant::now();
    let hub = file_hub(&dir);
    hub.attach_deleted_store(tombstones.clone());
    hub.attach_store(sessions.clone());
    hub.attach_activity_store(activity.clone());
    let sid = hub.open_client_session("t".into());
    CHAT.scope(sid.clone(), async {
        hub.note(CallRecord {
            server: "core",
            tool: "read",
            arguments: &None,
            started,
            status: "ok",
            running: None,
            result: Some("x".into()),
        })
        .unwrap();
    })
    .await;
    assert_eq!(hub.activity().len(), 1, "the call belongs to this chat");

    hub.delete_session(&sid).expect("delete");
    assert!(hub.visits().is_empty(), "session removed from memory");
    assert!(hub.activity().is_empty(), "its calls removed from memory");
    let ledger = std::fs::read_to_string(&tombstones).expect("tombstone file written");
    assert!(
        ledger.contains(&sid),
        "the tombstone is persisted: {ledger}"
    );
    let kept = std::fs::read_to_string(&activity).expect("activity file");
    assert!(
        !kept.contains(&sid),
        "the deleted chat's line is gone from the file: {kept}"
    );

    // A new start must not bring it back, from the saved file or the ledger.
    let fresh = file_hub(&dir);
    fresh.attach_deleted_store(tombstones.clone());
    fresh.attach_store(sessions.clone());
    fresh.attach_activity_store(activity.clone());
    assert!(
        fresh.visits().iter().all(|visit| visit.sid != sid),
        "restart must not resurrect the deleted session"
    );
    assert!(fresh.is_deleted(&sid), "the ledger loads before the visits");

    // A stable external id is answered with a replacement id, once.
    let replacement = fresh.ensure_client_session(sid.clone(), "ChatGPT".into());
    assert_ne!(replacement, sid, "a deleted id is never recreated");
    assert!(!fresh.is_deleted(&replacement));
    assert_eq!(
        fresh.ensure_client_session(sid.clone(), "ChatGPT".into()),
        replacement,
        "the same external id keeps one replacement, not a new one per request"
    );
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

/// REQ-10: every store in the state dir is 0600 on unix, not only the
/// credential. Tool arguments, session titles and the tunnel hostname live in
/// these files, and a previous version left them world-readable.
///
/// Each one starts at 0644 here, so the test proves the repair as well as the
/// creation: a rewrite renames a fresh inode over the old one, and an append
/// fixes the mode of the inode it opens.
#[cfg(unix)]
#[test]
fn every_state_file_is_private() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = temp_state("private");
    let sessions = dir.join("sessions.json");
    let projects = dir.join("projects.json");
    let deleted = dir.join("deleted-sessions.json");
    let activity = dir.join("activity.jsonl");
    let prefs = dir.join("prefs.json");
    let registry = dir.join("registry.json");
    let all = [&sessions, &projects, &deleted, &activity, &prefs, &registry];
    for path in all {
        std::fs::write(path, "").expect("pre-existing file");
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o644)).expect("0644");
    }
    let hub = file_hub(&dir);
    hub.attach_deleted_store(deleted.clone());
    hub.attach_store(sessions.clone());
    hub.attach_projects_store(projects.clone());
    hub.attach_activity_store(activity.clone());

    let sid = hub.open_client_session("t".into());
    hub.add_project(dir.clone())
        .expect("a real folder is a project");
    hub.note(CallRecord {
        server: "core",
        tool: "read",
        arguments: &None,
        started: std::time::Instant::now(),
        status: "ok",
        running: None,
        result: None,
    })
    .unwrap();
    hub.delete_session(&sid).expect("delete");
    crate::prefs::save(&prefs, &crate::Prefs::default()).expect("prefs");
    crate::registry::save(&registry, &crate::Registry::default()).expect("registry");

    for path in all {
        assert_eq!(mode(path), 0o600, "{} is not private", path.display());
    }
}

#[test]
fn startup_filters_a_tombstoned_saved_session() {
    let dir = temp_state("filtered");
    let sessions = dir.join("sessions.json");
    let tombstones = dir.join("deleted-sessions.json");
    std::fs::write(
        &sessions,
        serde_json::to_string(&[saved_session("gone"), saved_session("kept")]).expect("sessions"),
    )
    .expect("write sessions");
    std::fs::write(&tombstones, r#"{"deleted":["gone"],"replaced":{}}"#).expect("write tombstones");

    let hub = file_hub(&dir);
    hub.attach_deleted_store(tombstones.clone());
    hub.attach_store(sessions.clone());
    let visits = hub.visits();
    assert_eq!(visits.len(), 1, "only the kept session loads: {visits:?}");
    assert_eq!(visits[0].sid, "kept");
    assert!(hub.is_deleted("gone"));
}

#[tokio::test]
async fn a_running_call_is_visible_and_is_replaced_by_its_result() {
    // The window polls the feed every 400 ms; a row that only appears when the
    // call ends is a row the reader sees after the work is over.
    let hub = test_hub("running");
    let seq = hub.begin("core", "bash", &None);
    let feed = hub.activity();
    let row = feed.iter().find(|entry| entry.seq == seq).expect("the running row");
    assert_eq!(row.status, "running");
    assert!(row.result.is_none(), "nothing has been returned yet");

    let started = std::time::Instant::now();
    hub.note(CallRecord {
        server: "core",
        tool: "bash",
        arguments: &None,
        started,
        status: "ok",
        result: Some("done".into()),
        running: Some(seq),
    })
    .unwrap();

    let feed = hub.activity();
    let rows: Vec<_> = feed.iter().filter(|entry| entry.seq == seq).collect();
    assert_eq!(rows.len(), 1, "the result replaces the row, not adds one");
    assert_eq!(rows[0].status, "ok");
    assert_eq!(rows[0].result.as_deref(), Some("done"));
}
