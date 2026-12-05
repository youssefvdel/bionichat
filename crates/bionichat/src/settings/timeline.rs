//! Settings › Timeline (`pages/timeline.rs`): the detail scale over the five
//! presets, this app's three Advanced rows, and wrap code blocks.
//!
//! The reference draws the scale as a drag handle over five stops and lists all
//! seven categories under Advanced. Bionichat has no turn group and renders
//! three of the seven, so `grouped` here means "drawn folded", the Advanced list
//! has three rows, and only shell and edits — the two with a body — have an
//! expand switch. The other four categories are still stored, unchanged, so the
//! preset table stays the reference's own.

use rune::{El, col, el, row, text};
use rune_kit::{Kit, Slider};

use bionichat_core::prefs::{Activity, Category, PRESETS, Placement};

use super::change;
use super::widgets::{self, BODY, TITLE};
use crate::state::State;

/// The placements a category can take, in the order the control shows them.
const PLACEMENTS: [Placement; 3] = [Placement::Separate, Placement::Grouped, Placement::Hidden];

pub(crate) fn timeline(s: &State, k: &Kit) -> El {
    let mut rows = vec![detail(s, k)];
    // Advanced folds the per-category rows away, like the reference: the scale
    // above covers the common case, and a list of three segment controls under
    // it is noise until someone wants to overrule the preset.
    rows.push(advanced(s, k));
    if s.advanced_open {
        // Only what this app draws: a row for subagents would be a switch that
        // changes nothing.
        for category in [Category::Shell, Category::Edit, Category::Tools] {
            rows.push(category_row(s, k, category));
        }
    }
    rows.push(width(s, k));
    let wrap = s.prefs.wrap_code_blocks;
    rows.push(widgets::setting(
        k,
        "wrap-code-blocks",
        "Wrap code blocks",
        "Draw a console's whole output under its call instead of clipping it at 240 points.",
        widgets::switch(k, "wrap-code-blocks-switch", "Wrap code blocks", wrap).on_press(
            move |s: &mut State| {
                change(s, |p| p.wrap_code_blocks = !p.wrap_code_blocks);
            },
        ),
    ));
    widgets::section(
        k,
        "timeline-section",
        "Timeline",
        widgets::list(k, "timeline-list", rows),
    )
}

/// The fold that hides the per-category rows.
fn advanced(s: &State, k: &Kit) -> El {
    let open = s.advanced_open;
    row()
        .key("advanced")
        .w_full()
        .py(12.0)
        .gap(6.0)
        .center_y()
        .child(
            text("Advanced")
                .font(BODY)
                .color(k.c.text_base),
        )
        .child(
            rune::icon(if open { &rune_theme_opencode::icons::CHEVRON_DOWN } else { &rune_theme_opencode::icons::CHEVRON_RIGHT }, 14.0)
                .color(k.c.text_muted),
        )
        .child(el().grow(1.0))
        .on_press(|s: &mut State| s.advanced_open = !s.advanced_open)
}

/// How wide the session column is drawn.
fn width(s: &State, k: &Kit) -> El {
    let at = usize::from(s.prefs.timeline_width == "narrow");
    widgets::setting(
        k,
        "timeline-width",
        "Timeline width",
        "Narrower lines are easier to scan. Wider lines show more at once.",
        widgets::segmented(k, "timeline-width", &["Wide", "Narrow"], at, |s, i| {
            change(s, |p| {
                p.timeline_width = if i == 1 { "narrow" } else { "wide" }.to_string();
            });
        }),
    )
}

/// The detail block: its title and description, the five stops, and what the
/// chosen one does. Full width, because the sentence under it is longer than a
/// row's trailing control could hold.
fn detail(s: &State, k: &Kit) -> El {
    col()
        .key("setting-detail")
        .w_full()
        .py(20.0)
        .gap(8.0)
        .child(
            text("Timeline detail")
                .key("title")
                .font(TITLE)
                .color(k.c.text_base),
        )
        .child(
            text("How much of a session's work the timeline shows.")
                .key("about")
                .font(BODY)
                .color(k.c.text_muted)
                .wrap()
                .my(-3.5),
        )
        .child(stops(s, k).mt(4.0))
        .child(
            row()
                .key("detail-summary")
                .w_full()
                .child(text(s.prefs.name()).font(BODY).color(k.c.text_base))
                .child(
                    text(format!(" — {}", s.prefs.description()))
                        .font(BODY)
                        .color(k.c.text_muted)
                        .wrap()
                        .shrink()
                        .min_w(0.0),
                ),
        )
}

/// The five presets as the kit's own slider: a draggable handle over five
/// stops, snapped, with the chosen stop's name under it.
///
/// The reference is a slider, not five buttons on a line — a drag has to move
/// through the stops and land on one, and the handle has to be pickable with a
/// pointer that never lands exactly on a dot.
fn stops(s: &State, k: &Kit) -> El {
    let current = s
        .prefs
        .current()
        .and_then(|preset| PRESETS.iter().position(|p| p.id == preset.id))
        .unwrap_or(0) as f32;
    let last = (PRESETS.len() - 1) as f32;
    // 620 pt is the settings column's own width: the kit's default 180 pt track
    // made the whole control a lone knob with no line to sit on.
    Slider::new("detail-slider", current)
        .range(0.0..=last)
        .step(1.0)
        .hide_label()
        .value_text(s.prefs.name())
        .width(620.0)
        .on_change(|s: &mut State, value: f32, _done: bool| {
            let at = value.round().clamp(0.0, (PRESETS.len() - 1) as f32) as usize;
            let id = PRESETS[at].id;
            // The value is written once per landed stop, not on every pixel of
            // a drag: the slider reports intermediary values, the preset is the
            // unit the timeline actually reads.
            if s.prefs.detail == id {
                return;
            }
            change(s, |p| {
                p.pick(id);
            });
        })
        .build(k)
}

/// One category's row: its placement, and for a category with a body, whether
/// that body shows open.
fn category_row(s: &State, k: &Kit, category: Category) -> El {
    let activity = s.prefs.activity(category);
    let at = PLACEMENTS
        .iter()
        .position(|p| *p == activity.placement)
        .unwrap_or_default();
    let mut control = row().gap(8.0).center_y().child(widgets::segmented(
        k,
        category.label(),
        &["Separate", "Grouped", "Hidden"],
        at,
        move |s: &mut State, i: usize| {
            let placement = PLACEMENTS[i.min(PLACEMENTS.len() - 1)];
            change(s, |p| {
                let expanded = p.activity(category).expanded;
                p.set_activity(
                    category,
                    Activity {
                        placement,
                        expanded,
                    },
                );
            });
        },
    ));
    if category.has_details() {
        control = control.child(
            widgets::switch(
                k,
                &format!("{}-expanded", category.id()),
                &format!("{} show open", category.label()),
                activity.expanded,
            )
            .on_press(move |s: &mut State| {
                change(s, |p| {
                    let activity = p.activity(category);
                    p.set_activity(
                        category,
                        Activity {
                            expanded: !activity.expanded,
                            ..activity
                        },
                    );
                });
            }),
        );
    }
    widgets::setting(
        k,
        category.id(),
        category.label(),
        description(category),
        control,
    )
}

/// What each rendered category is, in the words of what this app draws for it.
fn description(category: Category) -> &'static str {
    match category {
        Category::Shell => "A command's console, and what it printed.",
        Category::Edit => "A file's change, drawn as its diff.",
        Category::Tools => "Reads, skills and every other call.",
        // Not drawn: the page has no row for these.
        Category::Thinking | Category::Subagents | Category::Notices | Category::Commentary => "",
    }
}
