//! A failed call: Desktop's `ToolErrorCard` (`tools/error.rs`). Shut, a 28 pt
//! line holding the card's own 24 pt trigger — the warning mark, the tool's
//! name, what it worked on, a `Failed` tag and a 14 pt arrow. Open, the error
//! itself under a 24 × 24 copy button. The card is the whole call: a failure
//! never draws a console and never a file card (`tools/mod.rs:216-219`).

use rune::{Direction, El, Tx, col, el, icon, row, text};
use rune_kit::Kit;
use rune_theme_opencode as theme;

use super::{FADE, tool};
use crate::state::{Call, State};

/// The line the card's trigger sits in, the height of every tool row.
const LINE: f32 = 28.0;
/// The trigger inside it (`tool-error-card.css`, `tools/error.rs:50-66`).
const TRIGGER: f32 = 24.0;
/// The warning mark before the tool's name.
const MARK: f32 = 14.0;
/// The arrow at the line's end, and its gap from the words.
const ARROW: f32 = 14.0;
/// The copy button over the error's first line.
const COPY: f32 = 24.0;
/// What the card says when the call gave no words of its own. It words the call,
/// not the tool: a policy deny and an approval timeout never reach the tool at
/// all (`hub/tools.rs` `refused()` records `result: None`), and an `isError`
/// answer with an empty content list reports nothing either. The hub's clock,
/// which rides on the wire, is never the reason the call failed.
const NO_MESSAGE: &str = "The call failed with no message.";

/// The card of failed call `c`: one element, trigger and error together.
pub(crate) fn card(call: &Call, open: bool, k: &Kit) -> El {
    let id = call.id;
    let message = match &call.error {
        Some(error) => cleaned(error),
        None => NO_MESSAGE.to_string(),
    };
    let mut words = row()
        .key("words")
        .gap(6.0)
        .center_y()
        .shrink()
        .min_w(0.0)
        .child(
            icon(&theme::icons::WARNING, MARK)
                .key("mark")
                .color(k.c.danger.fg),
        )
        .child(
            text(tool::title(call))
                .key("title")
                .font(k.ty.ui)
                .color(k.c.text_muted),
        );
    if !call.subject.is_empty() {
        // A command reads left to right in any window; a path reads its own way.
        let font = if call.name == "bash" {
            tool::mono(12.0, 16.0)
        } else {
            k.ty.ui
        };
        let dir = if call.name == "bash" {
            Direction::Ltr
        } else {
            Direction::Auto
        };
        words = words.child(
            text(call.subject.clone())
                .key("subtitle")
                .font(font)
                .color(k.c.text_base)
                .dir(dir)
                .truncate_fade()
                .shrink()
                .min_w(0.0),
        );
    }
    words = words.child(
        text("Failed")
            .key("failed")
            .font(k.ty.caption())
            .color(k.c.danger.fg),
    );
    let trigger = row()
        .key(format!("tool-{id}"))
        .h(TRIGGER)
        .center_y()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .role("button")
        .label(format!("Failed {}", tool::title(call)))
        .expanded(open)
        .radius(4.0)
        .focusable(true)
        .hover_motion(FADE, FADE)
        .on_press(move |s: &mut State| super::toggle(s, id))
        .child(words);
    // Every failure opens (`tools/error.rs:65`): a call that reported a failure
    // carries its own words, and one that never reached its tool (a deny, a
    // timeout) opens to the fallback reason rather than to nothing.
    let mut card = col().key("error-card").w_full().hover_group_focus();
    let line = trigger.child(
        el().key("arrow").size(ARROW, ARROW).ml(6.0).center().child(
            icon(&theme::icons::CHEVRON_DOWN, ARROW)
                .color(k.c.text_faint)
                .rotate(if open {
                    0.0
                } else {
                    -std::f32::consts::FRAC_PI_2
                }),
        ),
    );
    card = card.child(row().key("line").w_full().h(LINE).center_y().child(line));
    if open {
        card = card.child(content(message, k));
    }
    card
}

/// The error under the trigger: its words in the danger ink, and the copy
/// button 0 pt in from the block's top right (`tools/error.rs:79-113`).
fn content(message: String, k: &Kit) -> El {
    let copied = message.clone();
    col()
        .key("error")
        .w_full()
        .pr(40.0)
        .pt(2.0)
        .child(
            text(message)
                .key("message")
                .font(tool::mono(13.0, 19.5))
                .color(k.c.danger.fg)
                .wrap_anywhere()
                .w_full(),
        )
        .child(
            el().key("copy-error")
                .pin(None, Some(0.0), Some(0.0), None)
                .group_opacity(0.0, 1.0)
                .child(
                    row()
                        .key("copy-button")
                        .role("button")
                        .label("Copy error")
                        .size(COPY, COPY)
                        .center()
                        .radius(6.0)
                        .focusable(true)
                        .hover(k.c.hover)
                        .on_press_tx(move |_: &mut State, tx: &mut Tx| tx.copy(copied.clone()))
                        .child(icon(&theme::icons::OUTLINE_COPY, 16.0).color(k.c.text_base)),
                ),
        )
}

/// What the call failed with, without the prefix and padding the transport
/// leaves on it (`tools/error.rs:25-26`). The text is on the call for every
/// tool, so a failed `edit` reads its own words and not an empty card.
fn cleaned(error: &str) -> String {
    let raw = error.trim_start();
    raw.strip_prefix("Error:").unwrap_or(raw).trim().to_string()
}
