//! One tool call: the reference's trigger row (`tools/mod.rs`) and the body it
//! opens — a shell's console card (`tools/console.rs`). A failed call is its
//! error card and nothing else (`tools/error.rs`). A file call has no trigger:
//! its card (`tools/files.rs`) is the call. A read draws the row alone, and a
//! skill its loaded row.
//!
//! Every measurement here is the reference's: a 28 pt row, 6 pt gaps for the
//! compact shell and 8 pt for the rest, a 16×24 or 24×24 arrow, and a console
//! capped at 240 pt with no scroll bar.

use rune::{Color, Direction, El, ScrollSpec, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::Kit;
use rune_theme_opencode as theme;

use super::{FADE, error, file};
use crate::state::{Body, Call, State, Status};

/// The trigger's height, every tool (`tools/mod.rs:454`).
const ROW: f32 = 28.0;
/// Desktop caps a console at 240 pt and scrolls the rest (`console.rs:15`).
const CONSOLE_MAX: f32 = 240.0;
/// A console section's text inset, kept while it scrolls (`console.rs:93`).
const PAD: f32 = 12.0;
/// The console's ring, one device pixel (`console.rs:97`).
const RING: f32 = 0.5;

pub(super) fn mono(size: f32, lh: f32) -> TextStyle {
    TextStyle::new(size, 400.0).mono().lh(lh)
}

/// A call's row, and the body under it while open. The two are one element, so
/// a body sits flush under its row and the session's gap separates the calls.
/// A file tool has no trigger: its 32 pt card row is the call, and only the
/// diff under it folds (`files::group`, `tools/mod.rs:227`).
///
/// `wrap` is Settings › Timeline › Wrap code blocks: on, a console draws its
/// whole output under the call instead of clipping it into a 240 pt viewport.
pub(crate) fn tool(call: &Call, open: bool, wrap: bool, k: &Kit) -> El {
    let out = col()
        .key(format!("call-{}", call.id))
        .w_full()
        .hover_group_focus();
    // A call the transport failed is the error card, before any trigger exists
    // (`tools/mod.rs:216-219`).
    if call.status == Status::Failed {
        return out.child(error::card(call, open, k));
    }
    // A call still running has no result: the row shows what it is doing and
    // nothing to open. A file card here would claim a change that has not
    // happened yet.
    if call.status == Status::Running {
        return out.child(trigger(call, false, k));
    }
    if let Body::File { diff, kind } = &call.body {
        return out.child(file::card(call, diff, *kind, open, k));
    }
    if call.name == "skill" {
        // A skill never opens: its row is the whole call (`lists.rs:231-278`).
        return out.child(skill(call, k));
    }
    let mut out = out.child(trigger(call, open, k));
    if open && let Some(content) = body(call, wrap, k) {
        // The console starts the small gap under the row; a file card is flush.
        let gap = if call.name == "bash" { 2.0 } else { 0.0 };
        out = out.child(col().key("body").w_full().pt(gap).child(content));
    }
    out
}

/// The trigger line: the tool's name, what it worked on, its `key=value` args,
/// how it failed, and the arrow that opens it.
fn trigger(call: &Call, open: bool, k: &Kit) -> El {
    let compact = call.name == "bash";
    let mut words = row()
        .key("words")
        .gap(if compact { 6.0 } else { 8.0 })
        .center_y()
        .shrink()
        .min_w(0.0)
        .child(text(title(call)).font(k.ty.ui).color(k.c.text_muted));
    if let Some(sub) = subtitle(call, open) {
        // A command reads left to right in any window; a path reads its own way.
        let font = if compact {
            mono(12.0, 16.0)
        } else {
            k.ty.ui.features("\"tnum\"")
        };
        let dir = if compact {
            Direction::Ltr
        } else {
            Direction::Auto
        };
        words = words.child(
            text(sub)
                .key("subtitle")
                .font(font)
                .color(k.c.text_base)
                .dir(dir)
                .truncate_fade()
                .shrink()
                .min_w(0.0),
        );
    }
    for (n, arg) in call.args.iter().enumerate() {
        words = words.child(
            text(arg.clone())
                .key(format!("arg-{n}"))
                .font(k.ty.ui.features("\"tnum\""))
                .color(k.c.text_base)
                .truncate_fade()
                .shrink()
                .min_w(0.0),
        );
    }
    if call.status == Status::Running {
        words = words.child(running_word(k));
    }
    if let Some(tag) = exit_tag(call) {
        // A command that exits non-zero is a failure of the command, not of the
        // call: the hub still records it `ok`, so the tag reads the report's
        // code (`console.rs:30-37, 59-71`).
        words = words.child(
            text(tag)
                .key("tag")
                .font(k.ty.caption())
                .color(k.c.danger.fg),
        );
    }
    let mut button = row()
        .key(format!("tool-{}", call.id))
        .h(ROW)
        .gap(if compact { 6.0 } else { 0.0 })
        .center_y()
        .shrink()
        .min_w(0.0)
        .child(words);
    if opens(call) && call.status != Status::Running {
        let id = call.id;
        let arrow = el()
            .key("arrow")
            .w(if compact { 16.0 } else { 24.0 })
            .h(24.0)
            .center()
            .child(
                icon(&theme::icons::CHEVRON_DOWN, 16.0)
                    .color(k.c.text_faint)
                    .rotate(if open {
                        0.0
                    } else {
                        -std::f32::consts::FRAC_PI_2
                    }),
            );
        // The arrow fades in under the pointer while the call is shut.
        button = button
            .child(if open {
                arrow
            } else {
                arrow.group_opacity(0.0, 1.0)
            })
            .role("button")
            .label(title(call))
            .expanded(open)
            .radius(4.0)
            .focusable(true)
            .hover_motion(FADE, FADE)
            .on_press(move |s: &mut State| super::toggle(s, id));
    } else {
        button = button.role("group").label(title(call));
    }
    row()
        .key("line")
        .w_full()
        .h(ROW)
        .center_y()
        .child(button.grow(1.0))
}

/// The live marker on a running row: muted, after the words, never a spinner.
fn running_word(k: &Kit) -> El {
    text("running")
        .key("state")
        .font(k.ty.caption())
        .color(k.c.text_muted)
}

/// The tool's name in the row, as the reference's `ui.tool.*` keys read it.
pub(super) fn title(call: &Call) -> &'static str {
    match call.name {
        "bash" => "Shell",
        "read" => "Read",
        "write" => "Write",
        "edit" => "Edit",
        "skill" => "Skill",
        _ => "Tool",
    }
}

/// What the row names after the title. While a shell is open its command is in
/// the console, so the row drops it. An edit or a write that changed no line
/// shows its title alone, the way the reference's trigger carries no subtitle
/// until there is a card to name (`files.rs:209-218`).
fn subtitle(call: &Call, open: bool) -> Option<String> {
    if open && call.name == "bash" {
        return None;
    }
    if matches!(call.name, "edit" | "write") && matches!(call.body, Body::None) {
        return None;
    }
    (!call.subject.is_empty()).then(|| call.subject.clone())
}

/// A skill's row: `Loaded <name> skill` — the muted label, the name in the text
/// ink, the muted kind, 6 apart on a 28 pt line (`lists.rs:231-278`). A call
/// whose name is not known yet reads `Skill` alone.
fn skill(call: &Call, k: &Kit) -> El {
    let mut words = row().key("words").gap(6.0).center_y().shrink().min_w(0.0);
    let label;
    if call.subject.is_empty() {
        label = "Skill".to_string();
        words = words.child(
            text(label.clone())
                .key("title")
                .font(k.ty.ui)
                .color(k.c.text_muted),
        );
    } else {
        label = format!("Loaded {} skill", call.subject);
        words = words
            .child(
                text("Loaded")
                    .key("label")
                    .font(k.ty.ui)
                    .color(k.c.text_muted),
            )
            .child(
                text(call.subject.clone())
                    .key("subtitle")
                    .font(k.ty.ui)
                    .color(k.c.text_base)
                    .truncate_fade()
                    .shrink()
                    .min_w(0.0),
            )
            // The kind sits 4 pt under its name: a 6 pt gap pulled back 2.
            .child(
                text("skill")
                    .key("kind")
                    .font(k.ty.ui)
                    .color(k.c.text_muted)
                    .ml(-2.0),
            );
    }
    row()
        .key(format!("tool-{}", call.id))
        .w_full()
        .h(ROW)
        .center_y()
        .role("group")
        .label(label)
        .child(words)
}

/// Whether the call has a body to open at all.
fn opens(call: &Call) -> bool {
    !matches!(call.body, Body::None)
}

/// The row's tag: the code a shell exited with, when it is not zero. A clean
/// exit says nothing, and a failed call draws its own card instead of a row.
fn exit_tag(call: &Call) -> Option<String> {
    let code = call.exit?;
    (code != 0).then(|| format!("exit {code}"))
}

/// What opens under the row: a shell's console, or nothing. A file card is the
/// call itself, drawn by [`tool`], and a failed call's body is its card.
fn body(call: &Call, wrap: bool, k: &Kit) -> Option<El> {
    match &call.body {
        Body::Shell { command, out } => Some(console(command, out, wrap, k)),
        Body::File { .. } | Body::None => None,
    }
}

/// Desktop's console card: the command over what it printed, in one region at
/// most 240 pt tall that scrolls both without a bar (`console.rs:103`).
///
/// With Settings › Timeline › Wrap code blocks on, the 240 pt window is dropped:
/// the whole output is drawn under the call and the session's own scroll moves
/// over it, which is what that setting promises instead of a clip.
fn console(command: &str, out: &str, wrap: bool, k: &Kit) -> El {
    let mut stack =
        col()
            .key("bash-body")
            .w_full()
            .child(section("command", command, k.c.layer_01, false, k));
    if !out.is_empty() {
        stack = stack.child(section("result", out, k.c.layer_02, true, k));
    }
    // A terminal reads left to right in any window.
    let column = col()
        .key("console")
        .dir(Direction::Ltr)
        .w_full()
        .radius(6.0)
        .border(RING, k.c.border_weak)
        .border_layout()
        .fill(k.c.layer_01)
        .hover_group_focus()
        .hover_motion(FADE, FADE);
    let viewport = col()
        .w_full()
        .shrink()
        .min_h(0.0)
        .corners([6.0 - RING; 4])
        .clip_corners([6.0 - RING; 4])
        // One named region, so a screen reader and the keyboard can reach the
        // output (`console.rs:135-149`): click-focusable for keyboard paging,
        // not a Tab stop, and it draws no ring.
        .focusable(true)
        .tab_index(-1)
        .no_focus_ring()
        .role("region")
        .label_static("Tool output")
        .child(stack);
    if wrap {
        // No cap and no viewport: the whole output, moved by the session's scroll.
        return column.child(viewport);
    }
    column
        .max_h(CONSOLE_MAX + 2.0 * RING)
        .child(viewport.max_h(CONSOLE_MAX).scroll(ScrollSpec::default()))
}

/// One section of the console: its words 12 pt in from each edge on its own
/// fill, and its copy button 4 pt in from the top right.
fn section(name: &'static str, words: &str, fill: Color, rule: bool, k: &Kit) -> El {
    let hairline = if rule { RING } else { 0.0 };
    let (font, ink) = if rule {
        (mono(12.0, 20.0), k.c.text_muted)
    } else {
        (mono(12.0, 16.0), k.c.text_base)
    };
    let mut section = col()
        .key(name)
        .w_full()
        .fill(fill)
        .child(
            col().w_full().pt(PAD + hairline).px(PAD).pb(PAD).child(
                text(words.to_string())
                    .font(font)
                    .color(ink)
                    .wrap_anywhere()
                    .w_full(),
            ),
        )
        .child(copy(name, words, hairline, k));
    if rule {
        section = section.child(
            el().key("rule")
                .absolute(0.0, 0.0)
                .w_full()
                .h(hairline)
                .fill(k.c.border_weak),
        );
    }
    section
}

/// A section's copy button, 24 pt square 4 pt in from its top right, shown
/// under the pointer. The hairline over a result section sits between them, so
/// its button starts below that one device pixel too (`console.rs:251`).
fn copy(name: &'static str, words: &str, hairline: f32, k: &Kit) -> El {
    let text = words.to_string();
    el().key(format!("copy-{name}"))
        .pin(None, Some(4.0 + hairline), Some(4.0), None)
        .group_opacity(0.0, 1.0)
        .child(
            row()
                .key("copy-button")
                .role("button")
                .label("Copy")
                .size(24.0, 24.0)
                .center()
                .radius(6.0)
                .focusable(true)
                .hover(k.c.hover)
                .on_press_tx(move |_: &mut State, tx: &mut Tx| tx.copy(text.clone()))
                .child(icon(&theme::icons::OUTLINE_COPY, 14.0).color(k.c.icon_muted)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shell(exit: Option<i64>) -> Call {
        Call {
            id: 1,
            name: "bash",
            subject: "sh build.sh".into(),
            args: Vec::new(),
            body: Body::Shell {
                command: "sh build.sh".into(),
                out: "error: could not compile".into(),
            },
            exit,
            error: None,
            status: Status::Ok,
            chat: None,
        }
    }

    #[test]
    fn a_failing_command_is_tagged_by_the_code_its_report_carries() {
        assert_eq!(exit_tag(&shell(Some(1))), Some("exit 1".to_string()));
        assert_eq!(exit_tag(&shell(Some(0))), None, "a clean exit says nothing");
        assert_eq!(
            exit_tag(&shell(None)),
            None,
            "no report, no code: a failed transport draws its card, not a tag"
        );
    }
}
