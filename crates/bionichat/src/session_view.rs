//! The selected session's tool calls, and the delete confirmation.
//!
//! The rows follow opencode-rune's own tool renderer (`tools/mod.rs`): a 28 pt
//! trigger line — the tool's name, what it worked on, its `key=value` args, an
//! arrow — and under it, once opened, a shell's console or a failure's card. A
//! file tool draws no trigger: its 32 pt card row is the call and its diff folds
//! under it. The measurements are the reference's, listed in
//! `docs/tasks/tool-preview/build-spec.md`.

use rune::{Curve, El, TextStyle, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, scrim};
use rune_theme_opencode as theme;

use crate::state::{HUB, State, client_name, session_title};

mod error;
mod file;
mod tool;

/// How a hovered arrow and a console's copy button fade in and out: 0.15 s ease.
const FADE: Curve = Curve::ease_in_out(0.15);

/// Open or close a call's body.
fn toggle(s: &mut State, id: u64) {
    match s.expanded.iter().position(|x| *x == id) {
        Some(at) => {
            s.expanded.remove(at);
        }
        None => s.expanded.push(id),
    }
}

/// A visit whose calls predate the activity ring: the count is real, the
/// detail is gone. A card, so the gap reads as a state, not an empty row.
fn unsaved_calls(recorded: u64, k: &Kit) -> El {
    let noun = if recorded == 1 { "call" } else { "calls" };
    col()
        .w_full()
        .radius(k.radius.md)
        .border(1.0, k.c.border_weak)
        .fill(k.c.layer_03)
        .padding(12.0)
        .gap(4.0)
        .child(
            text("Call details weren't saved")
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(
            text(format!(
                "No saved call details for this session's {recorded} earlier {noun}."
            ))
            .font(k.ty.ui.lh(18.0))
            .color(k.c.text_muted)
            .wrap()
            .w_full(),
        )
}

/// Above the panels, when only part of the count survived: name the calls the
/// ring lost, so the visible list is never mistaken for the whole session.
fn partial_history(shown: u64, recorded: u64, k: &Kit) -> El {
    let missing = recorded.saturating_sub(shown);
    let (noun, verb) = if missing == 1 {
        ("call", "has")
    } else {
        ("calls", "have")
    };
    col()
        .w_full()
        .radius(k.radius.sm)
        .fill(k.c.layer_03)
        .padding(10.0)
        .child(
            text(format!(
                "Showing {shown} of {recorded} calls. {missing} earlier {noun} {verb} no saved details."
            ))
            .font(k.ty.ui)
            .color(k.c.text_muted)
            .wrap()
            .w_full(),
        )
}

/// The session's header row: its name and client, the visit's call count, the
/// Web toggle, and the delete action. The toggle is the only way into the pane.
fn session_header(
    s: &State,
    k: &Kit,
    title: String,
    visit: Option<&bionichat_core::ChatSession>,
    recorded: u64,
    sid: &str,
) -> El {
    let header_sid = sid.to_owned();
    let web_sid = sid.to_owned();
    let web_open = s.web.is_open(sid);
    let mut header = row()
        .key("session-header")
        .w_full()
        .h(28.0)
        .gap(8.0)
        .center_y()
        .child(text(title).font(k.ty.ui_medium).color(k.c.text_muted))
        // Which client this chat came from: two ChatGPT connectors are two
        // different things, and the log is useless without that line.
        .children(
            visit
                .and_then(|visit| client_name(s, visit))
                .map(|client| {
                    text(client)
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .key("session-client")
                }),
        )
        .child(el().grow(1.0));
    if recorded > 0 {
        let count = if recorded == 1 {
            "1 call".to_string()
        } else {
            format!("{recorded} calls")
        };
        header = header.child(text(count).font(k.ty.ui).color(k.c.text_muted));
    }
    header
        // The one way into the web pane: opening it is the only action that
        // makes a browser host, so Web off keeps the engine unstarted.
        .child(
            Button::new("Web")
                .variant(if web_open {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::GhostMuted
                })
                .control_size(ControlSize::Regular)
                .on_press(move |s: &mut State| crate::web::toggle(s, &web_sid))
                .build(k)
                // The filled variant is the only visual sign of an open pane;
                // the accessible name carries the state too, for a reader who
                // cannot see the fill.
                .label(if web_open { "Web pane, on" } else { "Web pane, off" }),
        )
        .child(
            rune_kit::IconButton::new(&theme::icons::TRASH)
                .variant(rune_kit::IconButtonVariant::Ghost)
                .control_size(ControlSize::Regular)
                .label("Delete session")
                .on_press(move |s: &mut State| s.delete_confirm = Some(header_sid.clone()))
                .build(k),
        )
}

/// The selected session's calls, straight on the surface. There is no global
/// Live feed: every call belongs to the session the user opened.
///
/// What is drawn is the timeline detail's business: a category set to `hidden`
/// is not rendered at all, and the rest open per their own flag. The count in
/// the header is the visit's, so a session whose calls are all hidden says so
/// instead of reading as one that never recorded anything. With Web open the
/// same list keeps the left column and the page draws on the right.
pub(crate) fn session_view(s: &State, k: &Kit) -> El {
    let Some(sid) = &s.focused else {
        return placeholder("Select a session", "Its tool calls will appear here.", k, s.prefs.column());
    };
    let calls = s.visible_calls(sid);
    let hidden = s
        .calls
        .iter()
        .filter(|call| call.chat.as_deref() == Some(sid.as_str()))
        .count()
        .saturating_sub(calls.len());
    // One lookup: the visit carries the count the activity ring may not fill.
    let visit = s.visits.iter().find(|visit| visit.sid == *sid);
    let recorded = visit.map_or(0, |v| v.calls);
    let title = visit
        .map(session_title)
        .unwrap_or_else(|| sid.chars().take(6).collect());
    let web_open = s.web.is_open(sid);
    let mut body = col()
        .w_full()
        .gap(8.0)
        .child(session_header(s, k, title, visit, recorded, sid));
    let shown = calls.len() as u64;
    let stored = shown + hidden as u64;
    if shown == 0 && recorded == 0 {
        body = body.child(
            row().h(36.0).px(2.0).center_y().child(
                text("No tool calls yet.")
                    .font(k.ty.ui)
                    .color(k.c.text_muted),
            ),
        );
    } else if shown == 0 && hidden > 0 {
        body = body.child(rows_missing(
            "These calls are hidden by Timeline detail.",
            k,
        ));
    } else if shown == 0 {
        body = body.child(unsaved_calls(recorded, k));
    } else {
        if hidden > 0 {
            let noun = if hidden == 1 { "call" } else { "calls" };
            body = body.child(rows_missing(
                &format!("{hidden} {noun} hidden by Timeline detail."),
                k,
            ));
        }
        // Only a call the ring never had is missing: a hidden one is not lost.
        if recorded > stored {
            body = body.child(partial_history(shown, recorded, k));
        }
        for call in calls {
            body = body.child(tool::tool(
                call,
                s.expanded.contains(&call.id),
                s.prefs.wrap_code_blocks,
                k,
            ));
        }
    }

    let calls = col()
        .key("session-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .child(body);
    if web_open {
        // Web is on: the calls keep their list on the left, the page draws in
        // its own column on the right. The pane never makes a host here; the
        // toggle is the only caller that does.
        row()
            .key("session-split")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .padding(16.0)
            .gap(12.0)
            .child(col().grow(1.0).min_w(0.0).min_h(0.0).child(calls))
            .child(crate::web::pane(s, sid, k))
    } else {
        // Web is off: this is exactly the layout that shipped, with no gap and
        // no second column reserved for a pane nobody opened.
        col().w_full().grow(1.0).min_h(0.0).padding(16.0).child(calls)
    }
}

/// A quiet line where calls are: what the timeline detail left out, so the list
/// is never mistaken for the whole session.
fn rows_missing(words: &str, k: &Kit) -> El {
    col()
        .w_full()
        .radius(k.radius.sm)
        .fill(k.c.layer_03)
        .padding(10.0)
        .child(
            text(words.to_string())
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .wrap()
                .w_full(),
        )
}

pub fn placeholder(title: &'static str, body: &'static str, k: &Kit, column: f32) -> El {
    col()
        .w(column)
        .grow(1.0)
        .center()
        .gap(6.0)
        .child(text(title).font(k.ty.ui_medium).color(k.c.text_base))
        .child(text(body).font(k.ty.ui).color(k.c.text_muted))
}

/// The delete confirmation's surface, built from the kit's own pieces.
///
/// `rune_kit::Dialog` draws its header close at 20 pt and gives no way to drop
/// or enlarge it, which is under this app's 24 pt target floor (WCAG 2.5.8).
/// So the same surface is composed here — scrim, `Kit::elevate`, `El::modal`
/// for Escape and an outside press — with only two 24 pt buttons as targets.
/// Swap it back to `Dialog` when its close meets the floor.
fn delete_panel(target: &str, s: &State, k: &Kit) -> El {
    let named = s
        .visits
        .iter()
        .find(|visit| visit.sid == target)
        .map(session_title)
        .unwrap_or_else(|| target.chars().take(6).collect());
    let description =
        format!("{named} and its tool-call history will be removed. This cannot be undone.");
    let dismiss = |s: &mut State| s.delete_confirm = None;
    let confirm = target.to_string();
    let title_font = TextStyle {
        size: 15.0,
        tracking: -0.13,
        ..k.ty.ui_medium
    }
    .lh(20.0);

    col()
        .key("delete-session-dialog")
        .role("dialog")
        .label("Delete session?")
        .description(description.clone())
        .w_full()
        .max_w(480.0)
        .shrink()
        .min_h(0.0)
        .radius(k.radius.md)
        .fill(k.c.layer_01)
        .token_motion(k.motion.overlay)
        .child(
            row()
                .key("header")
                .w_full()
                .padding(16.0)
                .items_start()
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .gap(4.0)
                        .child(
                            text("Delete session?")
                                .font(title_font)
                                .color(k.c.text_base),
                        )
                        .child(
                            text(description)
                                .font(k.ty.ui.lh(20.0))
                                .color(k.c.text_muted)
                                .wrap()
                                .w_full(),
                        ),
                ),
        )
        .child(
            row()
                .key("body")
                .w_full()
                .gap(8.0)
                .px(16.0)
                .pb(16.0)
                .child(el().grow(1.0))
                // Cancel holds focus: the safe answer is the one Return takes.
                .child(
                    Button::new("Cancel")
                        .control_size(ControlSize::Regular)
                        .on_press(dismiss)
                        .build(k)
                        .autofocus(),
                )
                .child(
                    Button::new("Delete")
                        .variant(ButtonVariant::Danger)
                        .control_size(ControlSize::Regular)
                        .on_press(move |s: &mut State| {
                            if let Some(hub) = HUB.get()
                                && let Err(error) = hub.delete_session(&confirm)
                            {
                                eprintln!("bionichat: cannot delete session: {error}");
                            }
                            if s.focused.as_deref() == Some(confirm.as_str()) {
                                s.focused = None;
                            }
                            s.seen.remove(&confirm);
                            crate::web::forget(s, &confirm);
                            s.delete_confirm = None;
                        })
                        .build(k),
                ),
        )
}

/// The modal around [`delete_panel`]: a scrim that dismisses, and the panel
/// centred in it, which takes focus and closes on Escape.
pub fn delete_confirm(target: &str, s: &State, k: &Kit, layer: &mut Vec<El>) {
    let dismiss = |s: &mut State| s.delete_confirm = None;
    layer.push(
        scrim("delete-session-scrim", dismiss)
            .fill(k.c.scrim)
            .token_motion(k.motion.overlay)
            .a11y_hidden(),
    );
    layer.push(
        col()
            .key("delete-session-layer")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .padding(16.0)
            .center()
            .child(
                k.elevate(delete_panel(target, s, k), &k.elevation.overlay)
                    .modal(true, dismiss)
                    .modal_click_outside(true),
            ),
    );
}
