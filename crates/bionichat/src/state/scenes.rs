//! The scenes a measurement run can ask for: fixture visits and calls, so a
//! `--tree` or `--snap` render has content to measure. Pictures, never defaults:
//! the live window starts empty and fills from the hub.

use rune_kit::diff::FileDiff;

use super::call::CONTEXT;
use super::{Body, Call, FileKind, ServerInfo, State, Status, View};
use crate::project_picker::ProjectDraft;
use crate::settings::Page;

/// The demo session the scene fixtures draw. A real visit, so the header names
/// it and the session filter shows its calls: without one the pane would draw
/// its empty state and every tool measurement would be of nothing.
const DEMO: &str = "d3m0t00lpr3v13w0000";

/// The file the demo edit changes: the shape of a row, replaced.
const TOOL_BEFORE: &str = "fn tool_head(call: &Call) -> El {\n    row()\n        .h(36.0)\n        .gap(6.0)\n        .child(subject(call))\n}\n";
const TOOL_AFTER: &str = "fn tool_head(call: &Call) -> El {\n    row()\n        .h(28.0)\n        .gap(6.0)\n        .child(title(call))\n        .child(subtitle(call))\n}\n";

/// Sample calls for the scenes that need content to draw: a shell whose console
/// opens, an edit whose card does, a command that exits non-zero (the hub calls
/// that `ok`; only its report knows), and the two tools that never open.
///
/// A fixture, not a default: the live window starts empty and fills from the
/// hub, so a fresh `State` never shows a call that did not happen.
fn seed_demo_calls(s: &mut State) {
    let sid = DEMO.to_string();
    s.visits = vec![bionichat_core::ChatSession {
        sid: sid.clone(),
        client: "chatgpt".into(),
        opened: 0,
        calls: 5,
        project: None,
        title: Some("Tool preview".into()),
        hidden: false,
                grant_client: None,
    }];
    s.focused = Some(sid.clone());
    s.calls = vec![
        demo_call(
            1,
            "bash",
            "echo \"bionichat bash works\" && pwd",
            Vec::new(),
            Body::Shell {
                command: "echo \"bionichat bash works\" && pwd".into(),
                out: "bionichat bash works\n/home/agent/Projects/bionichat".into(),
            },
            Status::Running,
        ),
        demo_call(
            2,
            "edit",
            "src/tool.rs",
            Vec::new(),
            Body::File {
                diff: FileDiff::from_texts_with_context(
                    "src/tool.rs",
                    TOOL_BEFORE,
                    TOOL_AFTER,
                    CONTEXT,
                ),
                kind: FileKind::Update,
            },
            Status::Running,
        ),
        demo_call(
            3,
            "read",
            "session_view.rs",
            vec!["offset=120".into(), "limit=40".into()],
            Body::None,
            Status::Ok,
        ),
        demo_call(4, "skill", "browser", Vec::new(), Body::None, Status::Ok),
        failed_command(5),
    ];
    for call in &mut s.calls {
        call.chat = Some(sid.clone());
    }
    // The demo draws the unfolded state: every fixture call that has something
    // to show open, the read and the skill (which have nothing) shut.
    s.expanded = s
        .calls
        .iter()
        .filter(|call| call.readable())
        .map(|call| call.id)
        .collect();
}

/// A command that ran and failed: the hub records it as a finished call with
/// the report in its result, so the row's tag reads the code, not the status.
fn failed_command(id: u64) -> Call {
    let mut call = demo_call(
        id,
        "bash",
        "cargo test -p bionichat",
        Vec::new(),
        Body::Shell {
            command: "cargo test -p bionichat".into(),
            out: "test result: FAILED. 3 passed; 1 failed".into(),
        },
        Status::Ok,
    );
    call.exit = Some(1);
    call
}

/// One fixture call, before it joins the demo session.
fn demo_call(
    id: u64,
    name: &'static str,
    subject: &str,
    args: Vec<String>,
    body: Body,
    status: Status,
) -> Call {
    Call {
        id,
        name,
        subject: subject.to_string(),
        args,
        body,
        exit: None,
        error: None,
        status,
        chat: None,
    }
}

/// The demo calls with nothing in flight: every call finished, the edit's card
/// still open.
fn seed_idle_calls(s: &mut State) {
    seed_demo_calls(s);
    for call in &mut s.calls {
        call.status = Status::Ok;
    }
}

/// A visit whose calls predate the activity ring: the hub counted three, but
/// no record of them was ever saved.
fn seed_legacy_history(s: &mut State) {
    let sid = "h1570ry0000000000".to_string();
    s.calls.clear();
    s.visits = vec![bionichat_core::ChatSession {
        sid: sid.clone(),
        client: "chatgpt".into(),
        opened: 0,
        calls: 3,
        project: None,
        title: Some("Old session without saved calls".into()),
        hidden: false,
                grant_client: None,
    }];
    s.focused = Some(sid);
}

/// The same legacy visit with one call the ring still holds: the view has to
/// say which calls are missing, not just draw the one it can.
fn seed_legacy_partial(s: &mut State) {
    let sid = "l3g4cyp4r714l00000".to_string();
    s.visits = vec![bionichat_core::ChatSession {
        sid: sid.clone(),
        client: "chatgpt".into(),
        opened: 0,
        calls: 3,
        project: None,
        title: Some("Partially saved session".into()),
        hidden: false,
                grant_client: None,
    }];
    s.calls = vec![Call {
        id: 1,
        name: "bash",
        subject: "cargo test -p bionichat".into(),
        args: Vec::new(),
        body: Body::Shell {
            command: "cargo test -p bionichat".into(),
            out: "test result: ok. 43 passed".into(),
        },
        exit: Some(0),
        error: None,
        status: Status::Ok,
        chat: Some(sid.clone()),
    }];
    s.focused = Some(sid);
}

/// One named scene, as `AppSpec` wants it.
type Scene = (&'static str, fn(&mut State));

/// The Settings screens, one per page. Each sets its own prefs, so a scene
/// measures the shipped defaults and never the operator's file — the window
/// loads those at launch, and a `--tree` run never launches.
fn settings_page(s: &mut State, page: Page) {
    s.view = View::Settings;
    s.page = page;
    seed_demo_calls(s);
}

/// Appearance with its switches on: the reduced-motion path is what this render
/// measures, so a layout that only survives the animating one cannot hide here.
fn seed_appearance(s: &mut State) {
    settings_page(s, Page::Appearance);
    s.prefs.reduce_motion = true;
    s.prefs.sidebar_folded = true;
}

/// One hidden visit, so the Connection page's hidden-sessions card is drawn: the
/// card is absent when nothing is hidden, and the gate would measure nothing. The
/// link, the secret and the counter are fixtures too: Copy and New link only
/// exist while a secret is armed, and the dead-secret row has to be measured with
/// a count in it. The secret is 64 zeros, never a real one, and the card draws it
/// masked.
fn seed_connection(s: &mut State) {
    settings_page(s, Page::Connection);
    s.link = Some("https://bionichat.example.com".into());
    if let Some(visit) = s.visits.first_mut() {
        visit.hidden = true;
    }
}


/// The registry as the Servers page draws it. A fixture, not a default: it never
/// reads or writes the operator's `registry.json`.
fn seed_servers(s: &mut State) {
    settings_page(s, Page::Tools);
    s.servers = vec![
        ServerInfo {
            spec: bionichat_core::ServerSpec {
                name: "core".into(),
                namespace: Some("core".into()),
                builtin: true,
                autorestart: false,
                transport: bionichat_core::registry::Transport::Stdio {
                    command: "/usr/local/bin/core".into(),
                    args: Vec::new(),
                    env: Default::default(),
                },
            },
            tools: ["bash", "edit", "read", "skill", "write"]
                .into_iter()
                .map(|tool| (tool.to_string(), decision(tool)))
                .collect(),
            error: None,
        },
        ServerInfo {
            spec: bionichat_core::ServerSpec {
                name: "notes".into(),
                namespace: None,
                builtin: false,
                autorestart: true,
                transport: bionichat_core::registry::Transport::Http {
                    url: "https://notes.example.com/mcp".into(),
                    headers: Default::default(),
                },
            },
            tools: Vec::new(),
            // The fixture a page is photographed with: an unreachable server is
            // the case that used to show an empty list and no reason.
            error: Some("401 Unauthorized: this server needs an API key".into()),
        },
    ];
}

/// Two decisions that are not the default, so a control that ignores the stored
/// policy reads wrong instead of agreeing with every row.
fn decision(tool: &str) -> bionichat_core::Decision {
    match tool {
        "write" => bionichat_core::Decision::Ask,
        "edit" => bionichat_core::Decision::Deny,
        _ => bionichat_core::Decision::Allow,
    }
}

/// The session under the quietest preset: every category but commentary hidden,
/// so no console and no file card may appear. ACC-10 pins this.
fn seed_messages_only(s: &mut State) {
    seed_demo_calls(s);
    s.prefs
        .pick("text-only")
        .then_some(())
        .expect("the quietest preset exists");
    s.apply_detail();
}

/// An edit that changed nothing: the real conversion of a hub record whose two
/// strings are the same keeps no diff, so the row is its title alone and never
/// a path under a change that did not happen (`files.rs:209-218`).
fn seed_nochange(s: &mut State) {
    seed_idle_calls(s);
    push_record(
        s,
        9,
        "edit",
        serde_json::json!({
            "path": "src/untouched.rs",
            "oldString": "const ROW: f32 = 28.0;",
            "newString": "const ROW: f32 = 28.0;",
        }),
        "ok",
        None,
    );
}

/// A write, as the hub records one: a file that did not exist, so every line is
/// new and the row's word is `Created` (`files.rs:373-376`). Open, so the diff
/// under it — its fill, its bar and its 24 pt rows — is measured too.
fn seed_write(s: &mut State) {
    seed_idle_calls(s);
    push_record(
        s,
        9,
        "write",
        serde_json::json!({
            "path": "src/drawn.rs",
            "content": "fn drawn() -> El {\n    col().child(text(\"a\"))\n}\n",
        }),
        "ok",
        None,
    );
    s.expanded.push(9);
}

/// An `edit` that put nothing back, as the hub records one: the lines it matched
/// are gone and no text replaced them, so every hunk line is a removal and the
/// row's word is `Deleted` (`file_body` in `state.rs` reads an empty `newString`
/// as `FileKind::Delete`). Open, so the removed ink is measured on the surface
/// it is drawn on, and so the one `Deleted` word the gate can see is measured.
fn seed_deleted(s: &mut State) {
    seed_idle_calls(s);
    push_record(
        s,
        9,
        "edit",
        serde_json::json!({
            "path": "src/legacy.rs",
            "oldString": "fn legacy() -> El {\n    row().child(text(\"old\"))\n}\n",
            "newString": "",
        }),
        "ok",
        None,
    );
    s.expanded.push(9);
}

/// A failed `edit`, as the hub records one now: the tool answered with an error
/// (`oldString and newString are identical`), so the call is `error` with that
/// text and no report. There is no shell behind it, which is the whole point:
/// the card has to read its message off the call, not off a console.
fn seed_failed_edit(s: &mut State) {
    seed_idle_calls(s);
    push_record(
        s,
        9,
        "edit",
        serde_json::json!({
            "path": "src/untouched.rs",
            "oldString": "const ROW: f32 = 28.0;",
            "newString": "const ROW: f32 = 28.0;",
        }),
        "error",
        Some(
            "oldString and newString are identical — nothing to do\n\n[server time 2026-11-30 09:00:00 +03:00 = 2026-11-30T06:00:00Z]",
        ),
    );
    s.expanded.push(9);
}

/// A failed call whose tool sent no words: `isError: true` with an empty
/// content list. The hub keeps no result for it, so the card has to say why it
/// failed without borrowing the hub's clock.
fn seed_empty_error(s: &mut State) {
    seed_idle_calls(s);
    push_record(
        s,
        9,
        "write",
        serde_json::json!({ "path": "src/untouched.rs", "content": "x" }),
        "error",
        None,
    );
    s.expanded.push(9);
}

/// One hub record pushed onto the demo session through the same conversion the
/// poll uses, so a file scene cannot seed a body the hub would never produce.
fn push_record(
    s: &mut State,
    seq: u64,
    tool: &str,
    arguments: serde_json::Value,
    status: &str,
    result: Option<&str>,
) {
    s.calls
        .push(Call::from_entry(&bionichat_core::ActivityEntry {
            client: None,
            seq,
            time: String::new(),
            server: "fs".into(),
            tool: tool.into(),
            arguments: arguments.as_object().cloned(),
            status: status.into(),
            result: result.map(str::to_string),
            duration_ms: 0,
            chat: Some(DEMO.into()),
        }));
    if let Some(visit) = s.visits.first_mut() {
        visit.calls = s.calls.len() as u64;
    }
}

/// The explicit project list a scene draws. A fixture, not a default: scenes
/// never read the operator's home, and the live window starts from the hub.
fn seeded_projects() -> Vec<String> {
    vec![
        "/home/agent/Projects/bionichat".into(),
        "/home/agent/Projects/Recon-decard".into(),
        "/home/agent/Projects/mistaken-hero-game-refs".into(),
    ]
}

/// `Move to` open, over a session inside one of the seeded projects: the menu
/// is what a pointer sees, so it is measured.
fn seed_move(s: &mut State) {
    let sid = "m0v3t0s33d0000000000".to_string();
    s.projects = seeded_projects();
    // A second folder named `bionichat`: the menu has to say which.
    s.projects.push("/home/agent/archive/bionichat".into());
    s.visits = vec![bionichat_core::ChatSession {
        sid: sid.clone(),
        client: "chatgpt".into(),
        opened: 0,
        calls: 3,
        project: Some("/home/agent/Projects/bionichat".into()),
        title: Some("Scaffold the Projects view".into()),
        hidden: false,
                grant_client: None,
    }];
    s.focused = Some(sid.clone());
    s.menu = Some((sid, rune::PointerPress { x: 150.0, y: 180.0 }));
}

/// The scenes every measurement run can ask for, so a new view cannot skip the
/// bar: `cargo test -p bionichat --test ergonomics` walks this list.
pub fn scenes() -> &'static [Scene] {
    &[
        ("live", |_| {}),
        ("idle", seed_idle_calls),
        ("failed", |s| {
            seed_demo_calls(s);
            // The call whose transport failed: the hub records it `error` with a
            // text, not a report, so it draws the error card. A command that
            // merely exits non-zero is not this — call 5 records `ok`, and only
            // its report carries the code.
            for call in &mut s.calls {
                call.status = Status::Ok;
                if call.id == 1 {
                    call.status = Status::Failed;
                    call.exit = None;
                    call.error = Some("bash timed out — process killed".into());
                    call.body = Body::Shell {
                        command: call.subject.clone(),
                        out: "bash timed out — process killed".into(),
                    };
                }
            }
        }),
        ("empty", |s| {
            s.calls.clear();
            s.link = None;
            s.visits.clear();
        }),
        ("open", seed_demo_calls),
        ("history", seed_legacy_history),
        ("nochange", seed_nochange),
        ("write", seed_write),
        ("deleted", seed_deleted),
        ("failed-edit", seed_failed_edit),
        ("empty-error", seed_empty_error),
        ("legacy-partial", seed_legacy_partial),
        ("settings", |s| s.view = View::Settings),
        ("settings-timeline", |s| settings_page(s, Page::Timeline)),
        // The fold open: the per-category rows only exist in this shape, so a
        // page photographed with it shut would never measure them.
        ("settings-timeline-advanced", |s| {
            settings_page(s, Page::Timeline);
            s.advanced_open = true;
        }),
        ("settings-appearance", seed_appearance),
        ("settings-tools", seed_servers),
        ("settings-connection", seed_connection),
        ("settings-about", |s| settings_page(s, Page::About)),
        ("settings-messages-only", seed_messages_only),
        ("projects", |s| {
            s.view = View::Projects;
            s.projects = seeded_projects();
        }),
        ("project-add", |s| {
            s.view = View::Projects;
            s.projects = seeded_projects();
            // Fixture entries: a scene never reads the operator's disk.
            let root = std::path::PathBuf::from("/home/agent/Projects");
            let entries = ["bionichat", "mistaken-hero-game-refs", "Recon-decard"]
                .iter()
                .map(|name| root.join(name))
                .collect();
            s.project_add = Some(ProjectDraft {
                edit: rune::TextEdit::new(root.to_string_lossy()),
                path: root,
                error: None,
                entries,
                truncated: false,
            });
        }),
        ("move", seed_move),
        ("delete", |s| {
            // One named visit, focused, with its delete prompt open.
            let sid = "s3ss10nd3l3t3".to_string();
            s.visits = vec![bionichat_core::ChatSession {
                sid: sid.clone(),
                client: "chatgpt".into(),
                opened: 0,
                calls: 2,
                project: None,
                title: Some("Wire the delete flow".into()),
                hidden: false,
                grant_client: None,
            }];
            s.focused = Some(sid.clone());
            s.delete_confirm = Some(sid);
        }),
        ("folded", |s| {
            s.sidebar_open = false;
            seed_demo_calls(s);
            s.expanded = s.calls.iter().map(|c| c.id).collect();
        }),
    ]
}
