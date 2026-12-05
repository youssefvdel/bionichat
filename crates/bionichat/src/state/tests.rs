//! The model's own tests: a hub record read as a call, and what a poll opens.

use super::*;
use bionichat_core::prefs::Category;
use serde_json::json;

fn entry(
    seq: u64,
    tool: &str,
    status: &str,
    arguments: serde_json::Value,
    result: Option<&str>,
) -> bionichat_core::ActivityEntry {
    bionichat_core::ActivityEntry {
        seq,
        time: String::new(),
        server: tool.to_string(),
        tool: tool.to_string(),
        arguments: arguments.as_object().cloned(),
        status: status.to_string(),
        result: result.map(str::to_string),
        duration_ms: 0,
        chat: None,
        client: None,
    }
}

fn polled(entries: Vec<bionichat_core::ActivityEntry>) -> Polled {
    Polled {
        entries,
        visits: Vec::new(),
        projects: Vec::new(),
        project_error: None,
        busy: Vec::new(),
        link: None,
        servers: Vec::new(),
        grants: Vec::new(),
        require_auth: false,
        update: crate::state::update::UpdateView::default(),
    }
}

// The Address toggle must fail loudly: a press that silently does nothing is
// the same defect as a link that never comes up.
#[test]
fn a_link_press_without_a_helper_names_the_reason() {
    let error = set_tunnel(true).expect_err("no manager is installed in a unit test");
    assert!(
        error.contains("BIONICHAT_PUBLIC_URL") || error.contains("runtime"),
        "unexpected reason: {error}"
    );
}

/// A report as the hub serves it: the bash tool's JSON, then its stamp.
fn reported(exit: i64, stdout: &str, stderr: &str) -> String {
    let report = serde_json::to_string_pretty(&json!({
        "exit_code": exit,
        "stdout": stdout,
        "stderr": stderr,
    }))
    .expect("a report serializes");
    format!("{report}\n\n[server time 2026-11-30 09:00:00 +03:00 = 2026-11-30T06:00:00Z]")
}

fn shell(out: &str) -> (String, Option<i64>) {
    let call = Call::from_entry(&entry(
        1,
        "bash",
        "ok",
        json!({ "command": "pwd" }),
        Some(out),
    ));
    let Body::Shell { out, .. } = call.body else {
        panic!("a shell call draws a console");
    };
    (out, call.exit)
}

#[test]
fn a_console_shows_what_the_command_printed() {
    let (out, code) = shell(&reported(0, "bionichat bash works\n/home/agent", ""));
    assert_eq!(out, "bionichat bash works\n/home/agent");
    assert_eq!(code, Some(0));
    assert!(
        !out.contains("exit_code") && !out.contains("server time"),
        "the report and the hub's stamp stay out of the console: {out:?}"
    );
}

#[test]
fn a_console_keeps_stderr_under_stdout() {
    let (out, code) = shell(&reported(
        1,
        "",
        "cat: missing.txt: No such file or directory\n",
    ));
    assert_eq!(out, "cat: missing.txt: No such file or directory\n");
    assert_eq!(code, Some(1), "the tag reads the report's code");
}

#[test]
fn a_long_report_reaches_the_console_whole() {
    // The hub keeps a bash report whole, so the console has to read all of one:
    // 8.9 KiB of stdout, past the tool's own 8 KiB cut, and the code with it.
    let lines: String = (1..=2000).map(|n| format!("{n}\n")).collect();
    let (out, code) = shell(&reported(1, &lines, ""));
    assert!(
        out.len() > 8 * 1024,
        "the whole output reaches the console, not a preview: {} bytes",
        out.len()
    );
    assert_eq!(code, Some(1), "the tag reads the report's code");
    assert!(
        !out.contains("exit_code"),
        "no JSON leaks into the console: {:.80}",
        out
    );
}

#[test]
fn a_result_that_is_not_a_report_is_kept_as_it_came() {
    let (out, code) = shell("denied by policy\n\n[server time 2026-11-30 09:00:00]");
    assert_eq!(out, "denied by policy", "the stamp still goes");
    assert_eq!(code, None, "no report, no code to read");
}

#[test]
fn a_job_report_reads_its_output_and_its_state() {
    // A background job's report names its output `output` and carries a code
    // only once it finished (`tools/bash/src/lib.rs:190-197`).
    let body = serde_json::to_string_pretty(&json!({
        "state": "done",
        "exit_code": 3,
        "job": "18f0c0ffee",
        "output": "built\n",
    }))
    .expect("a job report serializes");
    let (out, code) = shell(&format!("{body}\n\n[server time 2026-11-30 09:00:00]"));
    assert_eq!(out, "built\n", "the job's tail is the console's text");
    assert_eq!(code, Some(3), "a finished job's code reaches the tag");
}

#[test]
fn a_failed_call_carries_its_own_words() {
    let failed = Call::from_entry(&entry(
        1,
        "edit",
        "error",
        json!({ "path": "src/untouched.rs", "oldString": "a", "newString": "a" }),
        Some(
            "oldString and newString are identical — nothing to do\n\n[server time 2026-11-30 09:00:00 +03:00]",
        ),
    ));
    assert_eq!(
        failed.error.as_deref(),
        Some("oldString and newString are identical — nothing to do"),
        "a failed edit carries the tool's text, without the hub's stamp"
    );
    let denied = Call::from_entry(&entry(2, "read", "denied", json!({ "path": "a.rs" }), None));
    assert_eq!(
        denied.error, None,
        "a policy deny reported no text: the card says the call failed, never that its tool did"
    );
    let worked = Call::from_entry(&entry(
        3,
        "write",
        "ok",
        json!({ "path": "a.rs", "content": "x" }),
        Some("Wrote 1 line to `a.rs`"),
    ));
    assert_eq!(
        worked.error, None,
        "a call that worked carries no failure text"
    );
}

#[test]
fn an_error_with_no_words_carries_no_message() {
    // A tool can answer `isError: true` with an empty content list. The hub
    // keeps no result for that shape, so there is nothing to put on the card.
    let silent = Call::from_entry(&entry(
        1,
        "write",
        "error",
        json!({ "path": "src/untouched.rs", "content": "x" }),
        None,
    ));
    assert_eq!(
        silent.error, None,
        "an answer with no content has no text to show"
    );
    // A record written before the hub stopped storing the stamp on its own
    // still must not print the clock as the reason the call failed.
    let stamped = Call::from_entry(&entry(
        2,
        "write",
        "error",
        json!({ "path": "src/untouched.rs", "content": "x" }),
        Some("[server time 2026-11-30 20:14:40 +02:00 (local) = 2026-11-30T18:14:40Z]"),
    ));
    assert_eq!(
        stamped.error, None,
        "the hub's clock is not the tool's reason"
    );
    let worked = Call::from_entry(&entry(
        3,
        "write",
        "ok",
        json!({ "path": "a.rs", "content": "x" }),
        None,
    ));
    assert_eq!(
        worked.error, None,
        "a call that worked carries no failure text"
    );
}

/// One poll's calls: a shell, an edit with a change, a read, a skill, and a
/// read the policy denied.
fn body_calls(shell: &str) -> Vec<bionichat_core::ActivityEntry> {
    vec![
        entry(1, "bash", shell, json!({ "command": "sleep 5" }), None),
        entry(
            2,
            "edit",
            "ok",
            json!({ "path": "a.rs", "oldString": "a", "newString": "b" }),
            None,
        ),
        entry(3, "read", "ok", json!({ "path": "b.rs" }), None),
        entry(4, "skill", "ok", json!({ "name": "browser" }), None),
        entry(5, "read", "denied", json!({ "path": "c.rs" }), None),
    ]
}

#[test]
fn a_call_with_something_to_show_arrives_open() {
    let mut state = State::default();
    // The default preset is Compact, which folds these; this test is about the
    // open case, so it asks for it.
    state.prefs.pick("everything");
    state.apply(polled(body_calls("running")));
    assert_eq!(
        state.expanded,
        vec![1, 2, 5],
        "a console, a change and a failure's words all arrive open; a read and a skill have nothing to open"
    );
    // A poll does not reopen what the reader closed.
    state.expanded.retain(|id| *id != 2);
    state.apply(polled(body_calls("ok")));
    assert_eq!(
        state.expanded,
        vec![1, 5],
        "a call the reader closed stays closed"
    );
}

/// The session the detail is read against: the demo session's id is not in the
/// poll, so the calls are grouped by the chat they name.
fn session_calls() -> Vec<bionichat_core::ActivityEntry> {
    let mut entries = body_calls("ok");
    for entry in &mut entries {
        entry.chat = Some("chat".into());
    }
    entries
}

#[test]
fn the_detail_decides_which_bodies_open() {
    let mut state = State::default();
    state.prefs.pick("everything");
    state.apply(polled(session_calls()));
    assert!(state.expanded.contains(&1) && state.expanded.contains(&2));
    // Compact groups shells and edits, collapsed: every body is drawn shut, but
    // a failure's card still opens by the reference's own rule.
    state.prefs.pick("compact");
    state.apply_detail();
    assert_eq!(
        state.expanded,
        vec![5],
        "grouped and collapsed: nothing but the failed call is open"
    );
    // Everything again: the two bodies come back.
    state.prefs.pick("everything");
    state.apply_detail();
    assert_eq!(state.expanded, vec![1, 2, 5]);
}

#[test]
fn a_hidden_category_is_not_rendered() {
    let mut state = State::default();
    state.apply(polled(session_calls()));
    assert_eq!(
        state.visible_calls("chat").len(),
        5,
        "everything draws every call"
    );
    state.prefs.pick("text-only");
    assert!(
        state.visible_calls("chat").is_empty(),
        "messages only: no shell, no file card, no tool row"
    );
    // Quiet hides shells but keeps edits, grouped.
    state.prefs.pick("quiet");
    let visible = state.visible_calls("chat");
    assert!(
        visible
            .iter()
            .all(|call| call.category() != Category::Shell),
        "quiet hides the console"
    );
    assert!(
        visible.iter().any(|call| call.category() == Category::Edit),
        "quiet keeps the edit, folded"
    );
}

#[test]
fn a_session_whose_calls_are_all_hidden_still_names_the_count() {
    // The header reads the visit's count, so it never drops to zero calls just
    // because the detail hides them.
    let mut state = State::default();
    state.apply(Polled {
        visits: vec![bionichat_core::ChatSession {
            sid: "chat".into(),
            client: "chatgpt".into(),
            opened: 0,
            calls: 5,
            project: None,
            title: Some("Hidden".into()),
            hidden: false,
            grant_client: None,
        }],
        ..polled(session_calls())
    });
    state.prefs.pick("text-only");
    assert_eq!(state.visits.first().map(|v| v.calls), Some(5));
    assert!(state.visible_calls("chat").is_empty());
}

#[test]
fn a_skill_row_is_named_by_its_arguments() {
    let named = Call::from_entry(&entry(
        1,
        "skill",
        "ok",
        json!({ "name": "browser", "action": "load" }),
        None,
    ));
    assert_eq!(named.subject, "browser");
    let unnamed = Call::from_entry(&entry(2, "skill", "ok", json!({ "action": "load" }), None));
    assert!(unnamed.subject.is_empty(), "no name known, no subtitle");
    assert!(matches!(unnamed.body, Body::None), "a skill never opens");
}

#[test]
fn the_copy_url_is_the_bare_mcp_endpoint() {
    assert_eq!(copy_url(None), None);
    assert_eq!(copy_url(Some("https://h/")), Some("https://h/mcp".into()));
    assert_eq!(copy_url(Some("https://h")), Some("https://h/mcp".into()));
}
