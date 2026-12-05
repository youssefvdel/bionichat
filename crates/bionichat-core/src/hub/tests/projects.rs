//! Projects are explicit: a folder is a project because the user added it,
//! never because it happens to sit under `~/Projects`.
//!
//! Every test owns a temp home, so `~/Projects` here is a fixture and the
//! operator's real `projects.json` is never read or written.

use super::super::CHAT;
use super::*;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join("bionichat-tests")
        .join(format!("projects-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn file_hub(dir: &Path) -> Arc<Hub> {
    Hub::new(dir.join("registry.json"), 0, None)
}

fn folder(parent: &Path, name: &str) -> PathBuf {
    let path = parent.join(name);
    std::fs::create_dir_all(&path).expect("folder");
    path
}

fn text(path: &Path) -> String {
    crate::paths::plain(path.canonicalize().expect("canonical path"))
        .to_str()
        .expect("utf-8 path")
        .to_string()
}

fn visit(sid: &str, project: Option<&str>) -> ChatSession {
    ChatSession {
        sid: sid.to_string(),
        client: "t".into(),
        opened: 1,
        calls: 0,
        project: project.map(str::to_string),
        title: None,
        hidden: false,
        grant_client: None,
    }
}

#[test]
fn projects_are_explicit_not_scanned() {
    let dir = temp_dir("explicit");
    let home = dir.join("home");
    let chosen = folder(&home.join("Projects"), "chosen");
    let sibling = folder(&home.join("Projects"), "sibling");
    let store = dir.join("projects.json");

    let hub = file_hub(&dir);
    hub.attach_projects_at(store, home);
    assert!(
        hub.projects().is_empty(),
        "a folder on disk is not a project until the user adds it"
    );

    let added = hub
        .add_project(chosen.clone())
        .expect("add the chosen folder");
    assert_eq!(added, text(&chosen), "the list stores the absolute path");
    assert_eq!(
        hub.projects(),
        vec![added.clone()],
        "only the folder the user added is returned"
    );
    assert!(
        !hub.projects().iter().any(|path| path.ends_with("sibling")),
        "the sibling folder stays a folder: {:?}",
        hub.projects()
    );
    assert!(
        sibling.is_dir(),
        "nothing is deleted from disk by leaving it out"
    );
}

#[test]
fn legacy_projects_migrate_only_referenced() {
    let dir = temp_dir("migrate");
    let home = dir.join("home");
    let used = folder(&home.join("Projects"), "Used");
    let unused = folder(&home.join("Projects"), "Unused");
    let sessions = dir.join("sessions.json");
    let store = dir.join("projects.json");
    std::fs::write(
        &sessions,
        serde_json::to_string(&[visit("legacy", Some("Used"))]).expect("sessions json"),
    )
    .expect("write sessions");

    let hub = file_hub(&dir);
    hub.attach_store(sessions.clone());
    hub.attach_projects_at(store.clone(), home);

    assert_eq!(
        hub.projects(),
        vec![text(&used)],
        "only the folder a visit references migrates"
    );
    assert!(
        !hub.projects().iter().any(|path| path.ends_with("Unused")),
        "an unreferenced sibling is not a project: {:?}",
        hub.projects()
    );
    assert!(unused.is_dir(), "migration does not touch the folders");
    let loaded = hub
        .visits()
        .into_iter()
        .find(|visit| visit.sid == "legacy")
        .expect("saved visit loads");
    assert_eq!(
        loaded.project.as_deref(),
        Some(text(&used).as_str()),
        "the visit now names the absolute path"
    );
    let saved = std::fs::read_to_string(&sessions).expect("sessions file");
    // JSON escapes the backslash in a Windows path, so the raw text is not the
    // substring to look for; compare against the encoded form.
    let encoded = text(&used).replace('\\', "\\\\");
    assert!(
        saved.contains(&encoded),
        "the rewrite is saved, not only in memory: {saved}"
    );
}

#[test]
fn project_assignment_rejects_unadded_path() {
    let dir = temp_dir("reject");
    let home = dir.join("home");
    let added = folder(&home.join("Projects"), "added");
    let other = folder(&home.join("Projects"), "other");
    let hub = file_hub(&dir);
    hub.attach_store(dir.join("sessions.json"));
    hub.attach_projects_at(dir.join("projects.json"), home);
    let sid = hub.open_client_session("t".into());

    assert!(
        !hub.set_session_project(&sid, Some(text(&other))),
        "a folder nobody added is not a destination"
    );
    assert_eq!(hub.visits()[0].project, None, "the refusal changed nothing");

    let added_path = hub.add_project(added).expect("add the folder");
    assert!(
        hub.set_session_project(&sid, Some(added_path.clone())),
        "an added project can be assigned"
    );
    assert_eq!(
        hub.visits()[0].project.as_deref(),
        Some(added_path.as_str())
    );

    assert!(
        hub.set_session_project(&sid, None),
        "`No project` keeps working"
    );
    assert_eq!(hub.visits()[0].project, None);
}

#[test]
fn session_root_uses_absolute_project() {
    let dir = temp_dir("root");
    let home = dir.join("home");
    let project = folder(&home.join("Projects"), "Root-Probe");
    let hub = file_hub(&dir);
    hub.attach_store(dir.join("sessions.json"));
    hub.attach_projects_at(dir.join("projects.json"), home);
    let sid = hub.open_client_session("t".into());

    let absolute = hub.add_project(project.clone()).expect("add the folder");
    assert!(hub.set_session_project(&sid, Some(absolute.clone())));
    assert_eq!(
        hub.session_root(&sid),
        PathBuf::from(&absolute),
        "the root is exactly the added folder, not a `~/Projects` join"
    );
}

#[tokio::test]
async fn a_project_chat_rewrites_relative_paths_into_the_project() {
    // `scope_arguments` is what makes "the chat is in this folder" true for the
    // tools: a relative path and a missing workdir become the project's.
    let dir = temp_dir("scope-args");
    let home = dir.join("home");
    let project = folder(&home.join("Projects"), "Scoped");
    let hub = file_hub(&dir);
    hub.attach_store(dir.join("sessions.json"));
    hub.attach_projects_at(dir.join("projects.json"), home);
    let sid = hub.open_client_session("t".into());
    let absolute = hub.add_project(project.clone()).expect("add the folder");
    assert!(hub.set_session_project(&sid, Some(absolute.clone())));

    let mut args = Map::new();
    args.insert("path".into(), json!("note.md"));
    let rewritten = CHAT
        .scope(sid.clone(), async {
            hub.scope_arguments("write", Some(args))
                .expect("arguments survive")
        })
        .await;
    assert_eq!(
        rewritten.get("path").and_then(Value::as_str),
        Some(
            PathBuf::from(&absolute)
                .join("note.md")
                .to_string_lossy()
                .as_ref()
        ),
        "a relative path in a project chat must land in the project"
    );

    let mut bash = Map::new();
    bash.insert("command".into(), json!("ls"));
    let scoped_bash = CHAT
        .scope(sid.clone(), async {
            hub.scope_arguments("bash", Some(bash))
                .expect("arguments survive")
        })
        .await;
    assert_eq!(
        scoped_bash.get("workdir").and_then(Value::as_str),
        Some(absolute.as_str()),
        "bash must run in the project"
    );

    // A chat with no project is untouched.
    let free = hub.open_client_session("t".into());
    let mut args = Map::new();
    args.insert("path".into(), json!("note.md"));
    let untouched = CHAT
        .scope(free, async {
            hub.scope_arguments("write", Some(args))
                .expect("arguments survive")
        })
        .await;
    assert_eq!(
        untouched.get("path").and_then(Value::as_str),
        Some("note.md")
    );
}

#[test]
fn add_project_rejects_missing_and_files() {
    let dir = temp_dir("reject-add");
    let hub = file_hub(&dir);
    hub.attach_projects_at(dir.join("projects.json"), dir.join("home"));

    assert!(
        hub.add_project(dir.join("not-there")).is_err(),
        "a path that does not exist is not a project"
    );
    let file = dir.join("a-file.txt");
    std::fs::write(&file, "x").expect("write file");
    let error = hub.add_project(file).expect_err("a file is not a folder");
    assert!(
        error.contains("not a folder"),
        "the reason names the problem: {error}"
    );
    assert_eq!(
        hub.project_error().as_deref(),
        Some(error.as_str()),
        "the failure reaches the window"
    );

    hub.add_project(folder(&dir, "good"))
        .expect("a real folder is added");
    assert!(
        hub.project_error().is_none(),
        "a successful add clears the error"
    );
}

#[test]
fn migration_writes_projects_json_and_a_fresh_hub_keeps_it() {
    let dir = temp_dir("persist");
    let home = dir.join("home");
    let store = dir.join("projects.json");

    let first = file_hub(&dir);
    first.attach_projects_at(store.clone(), home.clone());
    assert!(store.exists(), "the explicit store exists even when empty");
    assert_eq!(
        std::fs::read_to_string(&store).expect("store file"),
        "[]",
        "an empty list is written, not skipped"
    );

    let added = first
        .add_project(folder(&home.join("Projects"), "kept"))
        .expect("add the folder");
    let saved: Vec<String> =
        serde_json::from_str(&std::fs::read_to_string(&store).expect("store file"))
            .expect("store is a JSON array");
    assert_eq!(saved, vec![added.clone()], "the add is on disk");

    let fresh = file_hub(&dir);
    fresh.attach_projects_at(store, home);
    assert_eq!(
        fresh.projects(),
        vec![added],
        "a new Hub on the same file keeps the explicit list"
    );
}

#[test]
fn remove_project_moves_its_sessions_back_home() {
    let dir = temp_dir("remove");
    let home = dir.join("home");
    let project = folder(&home.join("Projects"), "leaving");
    let sessions = dir.join("sessions.json");
    let hub = file_hub(&dir);
    hub.attach_store(sessions.clone());
    hub.attach_projects_at(dir.join("projects.json"), home);
    let sid = hub.open_client_session("t".into());
    let absolute = hub.add_project(project.clone()).expect("add the folder");
    assert!(hub.set_session_project(&sid, Some(absolute.clone())));

    assert!(
        hub.remove_project(&absolute),
        "an added project is removable"
    );
    assert!(hub.projects().is_empty(), "the list no longer holds it");
    assert_eq!(
        hub.visits()[0].project,
        None,
        "its sessions go back to the home root instead of dangling"
    );
    assert!(project.is_dir(), "removing a project deletes no files");
    assert!(
        !hub.remove_project(&absolute),
        "removing it twice is not a second change"
    );
}

#[cfg(unix)]
#[test]
fn add_project_rejects_a_non_utf8_name() {
    use std::os::unix::ffi::OsStringExt as _;

    let dir = temp_dir("utf8");
    let path = dir.join(std::ffi::OsString::from_vec(b"bad-\xff-name".to_vec()));
    std::fs::create_dir(&path).expect("create the folder");
    let hub = file_hub(&dir);
    hub.attach_projects_at(dir.join("projects.json"), dir.join("home"));

    let error = hub
        .add_project(path)
        .expect_err("the project schema stores UTF-8 text");
    assert!(
        error.contains("UTF-8"),
        "the reason names the problem: {error}"
    );
}
