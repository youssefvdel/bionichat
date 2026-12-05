//! One tool call: the row, what it opens, and the record it was built from.
//!
//! Split out of `state.rs` so the file stays under the size gate; the shapes are
//! the same and `state` re-exports them.

use rune_kit::diff::FileDiff;

/// Unchanged lines around each change in a diff: what OpenCode Desktop's text
/// diffs keep (`TEXT_CONTEXT` in the reference's `tools/mod.rs`).
pub(crate) const CONTEXT: u32 = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Status {
    Running,
    Ok,
    Failed,
}

/// What a file call's card says it did to the file.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FileKind {
    /// A `write`: every line of the file is new.
    Add,
    /// An `edit` that replaced lines.
    Update,
    /// An `edit` that put nothing back: the lines it matched are gone.
    Delete,
}

/// What a call reveals when opened. A shell call is its console, a file call its
/// card and diff; a read or a skill has nothing to open, and neither does a call
/// that changed no line.
pub(crate) enum Body {
    /// A command, and what it printed.
    Shell {
        command: String,
        out: String,
    },
    File {
        diff: FileDiff,
        kind: FileKind,
    },
    None,
}

/// One tool call, drawn as the reference's trigger row and the body under it: a
/// 28 pt line (title, subtitle, `key=value` args, arrow), then the console or
/// the file card.
pub(crate) struct Call {
    pub(crate) id: u64,
    /// The tool id: `bash`, `read`, `write`, `edit` or `skill`.
    pub(crate) name: &'static str,
    /// The command, path or name the row and its card show.
    pub(crate) subject: String,
    /// `key=value` words after the subtitle (`offset=`, `limit=`).
    pub(crate) args: Vec<String>,
    pub(crate) body: Body,
    /// The code a shell exited with, read from its result's report. The hub
    /// records a command that exits non-zero as `ok` (`hub/tools.rs:504`), so
    /// the row's tag reads this and never the status.
    pub(crate) exit: Option<i64>,
    /// Why a failed call failed, whatever tool it was: the reference puts the
    /// result's own text on the card for every tool (`tools/error.rs:25-26`,
    /// 113), and a denied `edit` has no console to read it from.
    pub(crate) error: Option<String>,
    pub(crate) status: Status,
    /// Which chat asked, when the hub knows: the session filter, never drawn.
    pub(crate) chat: Option<String>,
}

impl Call {
    /// Whether opening this call reveals anything: a console, a change, or a
    /// failure's own words. A read or a skill has nothing to open, and neither
    /// does a call that changed no line.
    pub(crate) fn readable(&self) -> bool {
        !matches!(self.body, Body::None) || self.status == Status::Failed
    }

    /// The timeline category this call belongs to. Bionichat renders three of
    /// the reference's seven: a shell's console, a file's change, and every other
    /// call. Thinking, subagents, notices and commentary have no renderer here,
    /// which is why Settings draws no row for them.
    pub(crate) fn category(&self) -> bionichat_core::prefs::Category {
        use bionichat_core::prefs::Category;
        match self.name {
            "bash" => Category::Shell,
            "edit" | "write" => Category::Edit,
            _ => Category::Tools,
        }
    }

    /// One hub record as a call. The body is whatever the tool actually
    /// returned, trimmed to a preview: the row is a glance, not a log viewer.
    pub(crate) fn from_entry(entry: &bionichat_core::ActivityEntry) -> Call {
        let name = tool_id(&entry.tool);
        let status = match entry.status.as_str() {
            "ok" => Status::Ok,
            "running" => Status::Running,
            _ => Status::Failed,
        };
        let path = text_arg(entry, "path");
        let (subject, args, body, exit) = match name {
            "bash" => {
                let command = text_arg(entry, "command");
                let (out, exit) = shell_output(entry.result.as_deref().unwrap_or_default());
                (
                    command.clone(),
                    Vec::new(),
                    Body::Shell { command, out },
                    exit,
                )
            }
            "edit" => (
                path.clone(),
                Vec::new(),
                file_body(
                    &path,
                    &text_arg(entry, "oldString"),
                    &text_arg(entry, "newString"),
                    FileKind::Update,
                ),
                None,
            ),
            "write" => (
                path.clone(),
                Vec::new(),
                file_body(&path, "", &text_arg(entry, "content"), FileKind::Add),
                None,
            ),
            "read" => (
                file_name(&path),
                ["offset", "limit"]
                    .iter()
                    .filter_map(|key| number_arg(entry, key))
                    .collect(),
                Body::None,
                None,
            ),
            "skill" => {
                // The skill the model loaded, as the name the row shows. A call
                // whose name is not known yet has none, not the name of the action.
                (text_arg(entry, "name"), Vec::new(), Body::None, None)
            }
            _ => (entry.tool.clone(), Vec::new(), Body::None, None),
        };
        // What a failed call says it failed with. A shell's is its console text,
        // so a report shows the command's own message and never its JSON; any
        // other tool reads its result, and a policy deny carries none.
        let error = (status == Status::Failed).then(|| match &body {
            Body::Shell { out, .. } => out.clone(),
            Body::File { .. } | Body::None => {
                unstamped(entry.result.as_deref().unwrap_or_default()).to_string()
            }
        });
        Call {
            id: entry.seq,
            name,
            subject,
            args,
            body,
            exit,
            // Absent text stays absent: the card draws its own fallback rather
            // than a blank line or, worse, the hub's clock.
            error: error.filter(|text| !text.trim().is_empty()),
            chat: entry.chat.clone(),
            status,
        }
    }
}

/// The tool ids the panel draws. A tool the hub serves from somewhere else keeps
/// its own name as the row's subtitle and draws as a plain, bodiless row.
fn tool_id(tool: &str) -> &'static str {
    match tool {
        "bash" => "bash",
        "read" => "read",
        "write" => "write",
        "edit" => "edit",
        "skill" => "skill",
        _ => "tool",
    }
}

fn text_arg(entry: &bionichat_core::ActivityEntry, key: &str) -> String {
    entry
        .arguments
        .as_ref()
        .and_then(|map| map.get(key))
        .and_then(|value| value.as_str())
        .unwrap_or_default()
        .to_string()
}

fn number_arg(entry: &bionichat_core::ActivityEntry, key: &str) -> Option<String> {
    entry
        .arguments
        .as_ref()
        .and_then(|map| map.get(key))
        .and_then(|value| value.as_u64())
        .map(|n| format!("{key}={n}"))
}

/// A result's own text, without the `[server time …]` stamp the hub appends
/// after it. A body that is only the stamp carries no tool text at all: the
/// clock says when the answer arrived, never why it failed.
fn unstamped(result: &str) -> &str {
    let text = result.split("\n\n[server time ").next().unwrap_or(result);
    if text.starts_with("[server time ") && text.ends_with(']') {
        return "";
    }
    text
}

/// What a shell call printed, and the code it exited with: the hub's report
/// (`{"exit_code", "stdout", "stderr"}`, `tools/bash/src/lib.rs:136`) read as
/// the command's own output, with the `[server time …]` stamp the hub appends
/// after it dropped. A job's report names its output `output` and carries its
/// code only once the job is done (`tools/bash/src/lib.rs:190-197`). A result
/// that is not a report is kept as it came, minus the stamp.
fn shell_output(result: &str) -> (String, Option<i64>) {
    let body = unstamped(result);
    let report = serde_json::Deserializer::from_str(body)
        .into_iter::<serde_json::Value>()
        .next()
        .and_then(Result::ok)
        .filter(|value| {
            ["stdout", "output"]
                .iter()
                .any(|key| value.get(*key).is_some_and(|text| text.is_string()))
        });
    let Some(report) = report else {
        return (body.to_string(), None);
    };
    let word = |key: &str| {
        report
            .get(key)
            .and_then(|value| value.as_str())
            .unwrap_or_default()
    };
    let mut out = ["stdout", "output"]
        .iter()
        .find_map(|key| report.get(*key).and_then(|value| value.as_str()))
        .unwrap_or_default()
        .to_string();
    let stderr = word("stderr");
    if !stderr.is_empty() {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(stderr);
    }
    (out, report.get("exit_code").and_then(|code| code.as_i64()))
}

/// The last part of a path: the file a read's row names.
fn file_name(path: &str) -> String {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_string()
}

/// A file call's body: the change it made, or nothing when it changed no line.
/// An edit that puts nothing back deleted the lines it matched.
fn file_body(path: &str, old: &str, new: &str, kind: FileKind) -> Body {
    let diff = FileDiff::from_texts_with_context(path, old, new, CONTEXT);
    if diff.additions() + diff.deletions() == 0 {
        return Body::None;
    }
    let kind = if kind == FileKind::Update && new.is_empty() {
        FileKind::Delete
    } else {
        kind
    };
    Body::File { diff, kind }
}

