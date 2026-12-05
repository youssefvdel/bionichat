//! The session layout, measured from the tree the window draws.
//!
//! Web is off by default: a fresh session draws its call list and nothing else.
//! The split and the engine surface appear only once the reader opens Web, so
//! this test proves the shipped layout is the one that was there before.

use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;

fn scene_tree(scene: &str) -> Value {
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("session-view-{scene}.json"));
    let _ = std::fs::remove_file(&out);
    let status = Command::new(env!("CARGO_BIN_EXE_bionichat"))
        .args([
            "--tree",
            out.to_str().expect("utf-8 path"),
            "--scene",
            scene,
            "--size",
            "1280x720",
        ])
        .status()
        .expect("run the app headlessly");
    assert!(status.success(), "headless run failed for scene {scene}");
    let text = std::fs::read_to_string(&out).expect("tree json");
    serde_json::from_str(&text).expect("tree is json")
}

/// With Web off the session draws the call list, and no split, no web column,
/// and no engine surface. A default that reserved the second column (or made a
/// host) would show one of those keys here.
#[test]
fn session_view_default_draws_the_calls_and_no_web_split() {
    let tree = scene_tree("open");
    let elements = tree["elements"]
        .as_array()
        .or_else(|| tree.as_array())
        .expect("elements array");
    let keyed = |key: &str| {
        elements
            .iter()
            .any(|element| element["key"].as_str() == Some(key))
    };

    let scroll = elements
        .iter()
        .find(|element| element["key"].as_str() == Some("session-scroll"))
        .expect("the call list is drawn");
    let path = scroll["path"].as_str().expect("the list has a path");
    let calls = elements
        .iter()
        .filter(|element| {
            element["path"]
                .as_str()
                .is_some_and(|other| other.len() > path.len() && other.starts_with(path))
        })
        .count();
    assert!(calls > 1, "the calls are inside the list: {calls} elements");

    for absent in ["session-split", "web-column", "web-page", "web-surface"] {
        assert!(
            !keyed(absent),
            "Web is off, so {absent} must not be drawn"
        );
    }
}
