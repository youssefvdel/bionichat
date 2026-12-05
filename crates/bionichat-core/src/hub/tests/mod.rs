//! Every hub test, grouped by what it exercises.
//!
//! The helpers here are shared by all of them: a registry with the built-in
//! tool servers, and a hub wired to it. The store tests use `file_hub`
//! instead so they never start a server.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::hub::{ChatSession, Hub};
use crate::registry::{self, Registry};

mod access;
mod approvals;
mod bash;
mod counter;
mod edit;
mod files;
mod http;
mod oauth;
mod policy;
mod projects;
mod redaction;
mod results;
mod rpc;
mod startup;
mod store;
mod tools_list;

/// The directory the demo helper actually sits in.
///
/// Derived from the running test binary, but never assumed: Windows places the
/// test exe under `target\debug\build\<pkg>\<hash>`, which also holds a `deps`
/// dir, so "the ancestor with deps" is not the profile dir there. The honest
/// question is "where is `core`?", asked upward, and a build only when no
/// ancestor answers it.
fn demo_dir() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let exe = std::env::current_exe().expect("test exe path");
        // A binary left in `target/debug` by an older tree made this suite pass
        // against a server that no longer matched the source — once green, once
        // red, both wrong. Rebuild when anything the demo server is made of is
        // newer than the binary; leave it alone otherwise, because a nested
        // `cargo build` fights this crate's own feature set and costs a minute.
        if locate_demo(&exe).is_some_and(|dir| !demo_is_stale(&dir.join(demo_bin("core")))) {
            return locate_demo(&exe).expect("checked above");
        }
        let status = std::process::Command::new("cargo")
            .args(["build", "-p", "core", "--quiet"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status()
            .expect("cargo build for demo servers");
        assert!(status.success(), "demo server build failed");
        locate_demo(&exe).unwrap_or_else(|| {
            exe.parent()
                .and_then(Path::parent)
                .expect("target/debug")
                .to_path_buf()
        })
    })
    .clone()
}

/// Is the demo server older than any source it is built from?
fn demo_is_stale(binary: &Path) -> bool {
    let Ok(built) = std::fs::metadata(binary).and_then(|meta| meta.modified()) else {
        return true;
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut newest = std::time::SystemTime::UNIX_EPOCH;
    let mut consider = |path: &Path| {
        if let Ok(modified) = std::fs::metadata(path).and_then(|meta| meta.modified())
            && modified > newest
        {
            newest = modified;
        }
    };
    // The demo server compiles this crate, every tool crate, and the manifests
    // that decide what goes into it.
    for dir in [root.join("src"), root.join("../..").join("tools")] {
        walk(&dir, &mut consider);
    }
    for file in ["Cargo.toml", "Cargo.lock"] {
        consider(&root.join("../..").join(file));
    }
    newest > built
}

fn walk(dir: &Path, consider: &mut impl FnMut(&Path)) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, consider);
            continue;
        }
        let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        if name.ends_with(".rs") || name == "Cargo.toml" {
            consider(&path);
        }
    }
}

fn locate_demo(exe: &Path) -> Option<PathBuf> {
    exe.ancestors()
        .skip(1)
        .find(|dir| dir.join(demo_bin("core")).is_file())
        .map(Path::to_path_buf)
}

fn demo_bin(name: &str) -> &str {
    // Cargo appends the platform suffix; a test that checks for the bare name
    // rebuilds the demo server on every run and then still cannot find it.
    if cfg!(windows) {
        match name {
            "core" => "core.exe",
            other => other,
        }
    } else {
        name
    }
}

fn test_hub(label: &str) -> Arc<Hub> {
    test_hub_at(label, std::env::temp_dir().join("bionichat-tests"))
}

/// A hub whose built-in server resolves against `base`, so a test can put an
/// `AGENTS.md` there and read the handshake it produces.
fn test_hub_at(label: &str, base: PathBuf) -> Arc<Hub> {
    let dir = demo_dir();
    let root = base;
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join(format!("registry-{label}.json"));
    let agents = root.join(format!(".agents-{label}"));
    let skill_dir = agents.join("skills").join("demo");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(skill_dir.join("SKILL.md"), "# demo\n\nDemo skill.\n").unwrap();
    let registry = Registry {
        servers: registry::default_specs(&dir.join(demo_bin("core")), &root, &agents),
        ..Default::default()
    };
    registry::save(&path, &registry).expect("write test registry");
    Hub::new(path, 0, None)
}

/// Serve a hub on an ephemeral port and return its base URL. The socket is
/// the point: a test must prove which route a request lands on, not just what
/// a handler returns.
async fn listen(hub: &Arc<Hub>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    let app = hub.router();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}")
}

/// One client for the HTTP tests, with a deadline so a hung route fails the
/// test instead of the whole run. Redirects are not followed: a test that wants
/// the `Location` has to read it, and an approval must not chase the client's
/// callback off this machine.
fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(5))
        .build()
        .expect("http client")
}

/// The `/files/<token>/<name>` path a published image came back with, read
/// from the text block a tool result carries.
fn published_path(result: &serde_json::Value) -> String {
    let text = result
        .pointer("/content")
        .and_then(serde_json::Value::as_array)
        .expect("content")
        .iter()
        .filter_map(|block| block.get("text").and_then(serde_json::Value::as_str))
        .find_map(|text| text.split("Image URL: ").nth(1))
        .expect("the image link");
    let url = text.split_whitespace().next().expect("one url");
    let at = url.find("/files/").expect("an image path");
    url[at..].to_string()
}

/// Test-only shortcut: allow one tool so the test exercises the tool
/// itself instead of the approval prompt.
trait AllowTool {
    fn registry_mut_allow(&self, server: &str, tool: &str);
}

impl AllowTool for Arc<Hub> {
    fn registry_mut_allow(&self, server: &str, tool: &str) {
        let mut registry = self.registry();
        registry.set_policy(server, tool, crate::Decision::Allow);
        registry::save(&self.registry_path, &registry).expect("write test policy");
    }
}
