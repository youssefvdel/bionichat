//! What the hub keeps of a tool's answer, and the clock every answer carries.
//!
//! The history and the wire want different things from the same text: the
//! history keeps essentially everything (the window parses a shell's report),
//! while an error preview on a card is a line or two. Both cuts live here, next
//! to the constant that sets the ceiling — the split out of `tools.rs` is also
//! what keeps that file under the 600-line gate.

use rmcp::model::{CallToolResult, ContentBlock};

/// Shorten long text for the activity feed.
pub(super) fn preview_of(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_string();
    }
    format!("{}…", text.chars().take(limit).collect::<String>())
}

/// The most one result may keep in the history.
///
/// Above it a text is cut by [`preview_of`], so the ceiling is set past the
/// largest report a tool can build: the bash tool caps each of its two streams
/// at 8 KiB, and a JSON string spends six bytes on one escaped control
/// character, so its report tops out near 96 KiB. Nothing a reader parses is
/// ever cut. What does reach the ceiling — a 10,000-line `read` — is prose the
/// window never opens.
const RESULT_LIMIT: usize = 256 * 1024;

/// What the history keeps of a tool's result.
///
/// Whole, not a preview. The window parses a shell's report to find what the
/// command printed and the code it exited with, and a preview cut mid-object is
/// not JSON: the console then printed the raw object and the exit tag was lost,
/// so a failing build showed `{ "exit_code": 1, …` and no tag at all. A cut
/// belongs to the view, which shows what it can and scrolls the rest.
pub(super) fn stored_result(text: &str) -> String {
    preview_of(text, RESULT_LIMIT)
}

/// Time-awareness: every result carries the server clock, so a remote agent
/// always knows *when* it observed something. The stamp rides inside the
/// payload's own text block: clients that render only one block were dropping
/// the actual output otherwise.
pub(super) fn stamp(result: &mut CallToolResult) {
    let stamp = format!(
        "[server time {} (local) = {}]",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S %:z"),
        chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ"),
    );
    match result
        .content
        .iter_mut()
        .rev()
        .find_map(|block| match block {
            ContentBlock::Text(text) => Some(text),
            _ => None,
        }) {
        Some(text) => {
            text.text.push_str("\n\n");
            text.text.push_str(&stamp);
        }
        None => result.content.push(ContentBlock::text(stamp)),
    }
}
