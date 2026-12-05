//! Edit and Write: the reference's file card (`tools/files.rs`) and the diff
//! rows inside it (`tools/diff.rs`) — a 32 pt row of icon, path and `+N -M`,
//! and under it 24 pt lines with a 2 pt bar at the edge of each changed one.

use rune::{Color, Direction, El, TextStyle, col, el, icon, row, rule, text};
use rune_kit::Kit;
use rune_kit::diff::{FileDiff, Line, LineKind};
use rune_theme_opencode as theme;

use super::FADE;
use crate::state::{Call, FileKind, State};

/// `--radius-lg`: the card's outer corners.
const RADIUS: f32 = 8.0;
/// Pierre's row height (`--diffs-line-height`).
const ROW: f32 = 24.0;
/// The card's row height (`files.rs:299`).
const HEAD: f32 = 32.0;

/// A row's path: 13 pt regular at 150 % (`accordion-trigger`).
fn path_font(k: &Kit) -> TextStyle {
    k.ty.ui.lh(19.5)
}

/// A file row's `+N -M`: 14 pt mono at 150 % (`files.rs:20`).
fn counts_font() -> TextStyle {
    TextStyle::new(14.0, 400.0).mono().lh(21.0)
}

/// A change's code: 13 pt mono on Pierre's 24 pt row (`diff.rs:39`).
fn code_font() -> TextStyle {
    TextStyle::new(13.0, 400.0).mono().lh(ROW)
}

/// A token from the theme's diff family (`palette.rs:551-586`). The word, the
/// counts, the bar and a line's fill are four *different* tokens in the
/// reference, and `k.c.success.icon` — `icon-success-active` — is none of them.
fn diff_token(k: &Kit, name: &str) -> Color {
    theme::theme(k.dark).color(name)
}

/// A diff token at opacity `a`, re-solved for the window's blend mode.
fn diff_tint(k: &Kit, name: &str, a: f32) -> Color {
    theme::theme(k.dark).alpha(diff_token(k, name), a)
}

/// One file's card: the row that names it — the call's own row, since an
/// `edit` or a `write` draws no trigger above it (`tools/mod.rs:227`) — and,
/// while open, its change flush under it. Shut, the row rounds its own foot.
pub(crate) fn card(call: &Call, diff: &FileDiff, kind: FileKind, open: bool, k: &Kit) -> El {
    let shown = call.subject.as_str();
    let (dir, name) = match shown.rfind(['/', '\\']) {
        Some(at) => (&shown[..=at], &shown[at + 1..]),
        None => ("", shown),
    };
    let mut words = row()
        .key("name")
        .dir(Direction::Ltr)
        .shrink()
        .min_w(0.0)
        .center_y();
    if !dir.is_empty() {
        words = words.child(
            text(dir.to_string())
                .key("dir")
                .font(path_font(k))
                .color(k.c.text_muted)
                .truncate_head()
                .shrink()
                .min_w(0.0),
        );
    }
    words = words.child(
        text(name.to_string())
            .key("file")
            .font(path_font(k))
            .color(k.c.text_base)
            .truncate_fade()
            .shrink()
            .min_w(0.0),
    );
    let info = row()
        .key("info")
        .h_full()
        .gap(8.0)
        .center_y()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(
            icon(theme::file_icons::file(name), 16.0)
                .key("icon")
                .color(k.c.text_base),
        )
        .child(words)
        .children(change(diff, kind, k));
    let id = call.id;
    let foot = if open { 0.0 } else { RADIUS };
    let trigger = row()
        .key(format!("file-{}", call.id))
        .role("button")
        .label(shown.to_string())
        .expanded(open)
        .w_full()
        .h(HEAD)
        .px(12.0)
        .gap(20.0)
        .center_y()
        .focusable(true)
        .fill(k.c.layer_01)
        .border(1.0, k.c.border_weak)
        .border_layout()
        // The change rounds the card's bottom, the row its top; shut, the row
        // is the whole card. The row is the only element that paints the
        // fill, so the radius is on the fill and not only on the border.
        .corners([RADIUS, RADIUS, foot, foot])
        .clip_rounded(RADIUS)
        .hover(k.c.hover.alpha(k.c.hover.a * 0.5))
        .hover_motion(FADE, FADE)
        .on_press(move |s: &mut State| super::toggle(s, id))
        .child(info)
        .child(
            icon(&theme::icons::CHEVRON_GRABBER_VERTICAL, 16.0)
                .key("grabber")
                .mr(-4.0)
                .color(k.c.text_base),
        );
    let mut out = col()
        .key(format!("files-{}", call.id))
        .w_full()
        // The row sticks under the pane's top while its change scrolls away
        // (`files.rs:320`). It carries no fill of its own: the row inside it
        // paints the card, so the card's corners are the pane's, not a square
        // band behind them.
        .child(row().key("head").w_full().sticky_top(0.0).child(trigger));
    if open {
        out = out.child(
            col()
                .key("content")
                .w_full()
                .border_sides([0.0, 1.0, 1.0, 1.0], k.c.border_weak)
                .border_layout()
                // One step above the row, so the change reads as nested in the
                // card without going back to the window's black.
                .fill(k.c.layer_02)
                .corners([0.0, 0.0, RADIUS, RADIUS])
                .clip_corners([0.0, 0.0, RADIUS, RADIUS])
                .child(rule(0.5, k.c.border_weak).key("hairline"))
                .child(diff_rows(diff, k)),
        );
    }
    out
}

/// What the row says the call did: "Created", "Deleted", or the lines it added
/// and removed, each side only where it isn't zero. The word is UI medium on a
/// 19.5 pt line; only the counts are mono (`files.rs:373-390`).
///
/// "Created" keeps `icon-diff-add-base`. "Deleted" takes the theme's danger
/// *text* ink, not `icon-diff-delete-base`: an icon token is a mark, not words,
/// and that one (#ec2f14) measures 3.68:1 on the row's `layer_01` #242424 —
/// under the 4.5 body-text floor. `state-fg-danger` (#f17471) is the ink the
/// reference itself uses for removal and reads 5.53:1 there. A count is
/// `text-diff-add-base` / `v2-red-500`, the ink `diff_ink` resolves for `+N -M`
/// (`palette.rs:562-586`).
fn change(diff: &FileDiff, kind: FileKind, k: &Kit) -> Option<El> {
    let (added, removed) = (diff.additions(), diff.deletions());
    let word = |label: &'static str, ink: Color| {
        Some(
            text(label)
                .key("change")
                .font(k.ty.ui_medium.lh(19.5))
                .color(ink),
        )
    };
    match kind {
        FileKind::Add => word("Created", diff_token(k, "icon-diff-add-base")),
        FileKind::Delete => word("Deleted", k.c.danger.fg),
        FileKind::Update => (added > 0 || removed > 0).then(|| {
            row()
                .key("change")
                .gap(8.0)
                .center_y()
                .children((added > 0).then(|| {
                    text(format!("+{added}"))
                        .dir(Direction::Ltr)
                        .font(counts_font())
                        .color(diff_token(k, "text-diff-add-base"))
                }))
                .children((removed > 0).then(|| {
                    text(format!("-{removed}"))
                        .dir(Direction::Ltr)
                        .font(counts_font())
                        .color(diff_token(k, "v2-red-500"))
                }))
        }),
    }
}

/// A change's hunks, each line on its own 24 pt row, a quiet row between hunks.
fn diff_rows(diff: &FileDiff, k: &Kit) -> El {
    let font = code_font();
    let ch = rune::text::measure("0", &[], font, None).0;
    let widest = diff
        .hunks
        .iter()
        .map(|h| (h.old_start + h.old_count).max(h.new_start + h.new_count))
        .max()
        .unwrap_or(1);
    // Numbers sit 2ch in (room for the bar), right-aligned in at least 3ch.
    let numbers = ch * (2.0 + widest.to_string().len().max(3) as f32);
    let mut out = col()
        .key("diff")
        .dir(Direction::Ltr)
        .w_full()
        // The change keeps `layer_01`: the reference's removed-line ink
        // (#f17471) over its 10 % tint on the lighter `layer_02` body measures
        // 4.36:1, under the 4.5 gate, and the ink and tint are the reference's.
        // The content above it is the lighter `layer_02`.
        .fill(k.c.layer_01);
    for (hi, hunk) in diff.hunks.iter().enumerate() {
        if hi > 0 {
            // The reference mixes its diff background 5 % toward white in Lab
            // (`palette.rs:584`); over ours (`layer_01` #242424) that is #292929,
            // and the theme's nearest surface token is #282828.
            out = out.child(
                el().key(format!("sep-{hi}"))
                    .w_full()
                    .h(ROW)
                    .fill(k.c.surface_raised_hover),
            );
        }
        for (li, line) in hunk.lines.iter().enumerate() {
            out = out.child(diff_line(line, hi, li, numbers, ch, k));
        }
    }
    out
}

/// One line: its number, then its words, tinted and barred when it changed. A
/// changed line draws `green-400` / `red-500` — the reference's `add_bar` is both
/// its bar and its number's ink — over a fill of `green-800` / `red-600` at 10 %
/// (`palette.rs:582-586`).
fn diff_line(line: &Line, hi: usize, li: usize, numbers: f32, ch: f32, k: &Kit) -> El {
    let font = code_font();
    let (tint, ink, number) = match line.kind {
        LineKind::Added => (
            diff_tint(k, "v2-green-800", 0.10),
            diff_token(k, "v2-green-400"),
            line.new,
        ),
        LineKind::Removed => (
            diff_tint(k, "v2-red-600", 0.10),
            diff_token(k, "v2-red-500"),
            line.old,
        ),
        // `text_faint` is 3.9:1 on the change's `layer_01`: muted clears 4.5:1.
        _ => (Color::TRANSPARENT, k.c.text_muted, line.new),
    };
    let mut out = row()
        .key(format!("l-{hi}-{li}"))
        .w_full()
        .min_h(ROW)
        .items_start()
        .child(
            row()
                .key("n")
                .w(numbers)
                .h(ROW)
                .justify_end()
                .center_y()
                .child(
                    text(number.map(|n| n.to_string()).unwrap_or_default())
                        .font(font)
                        .color(ink),
                ),
        )
        .child(
            text(line.text.clone())
                .font(font)
                .color(ink)
                .wrap_anywhere()
                .grow(1.0)
                .min_w(0.0)
                .pl(2.0 * ch)
                .pr(ch),
        );
    if tint != Color::TRANSPARENT {
        out = out
            .fill(tint)
            .child(el().key("bar").absolute(0.0, 0.0).w(2.0).h_full().fill(ink));
    }
    out
}
