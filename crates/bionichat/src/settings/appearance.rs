//! Settings › Appearance: the two switches this app can honour.
//!
//! Reduce motion is the window's own: the frame sets `Cx::reduced_motion` from
//! it, so travel jumps and fades shorten, and the sidebar's fold commits at
//! once. Sidebar starts folded is the launch state: toggling it folds the column
//! here and now, so the change is visible before the next launch proves it.

use rune::El;
use rune_kit::{Kit, Select};

use super::change;
use super::widgets;
use crate::state::State;

/// The three schemes, in the order the row shows them.
const SCHEMES: [&str; 3] = ["System", "Light", "Dark"];

pub(crate) fn appearance(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let motion = s.prefs.reduce_motion;
    let folded = s.prefs.sidebar_folded;
    let scheme = crate::state::scheme_index(&s.prefs.color_scheme);
    let rows = vec![
        theme_row(s, k, layer),
        widgets::setting(
            k,
            "color-scheme",
            "Color scheme",
            "Follow the system, or pin the window to light or dark.",
            widgets::segmented(k, "color-scheme", &SCHEMES, scheme, |s, i| {
                change(s, |p| {
                    p.color_scheme = ["system", "light", "dark"][i.min(2)].to_string();
                });
            }),
        ),
        widgets::setting(
            k,
            "reduce-motion",
            "Reduce motion",
            "Reduced motion shortens travel and fades across the window.",
            widgets::switch(k, "reduce-motion-switch", "Reduce motion", motion).on_press(
                move |s: &mut State| {
                    change(s, |p| p.reduce_motion = !p.reduce_motion);
                },
            ),
        ),
        widgets::setting(
            k,
            "sidebar-folded",
            "Sidebar starts folded",
            "Open the window with the session column out of the way. The band's toggle brings it back.",
            widgets::switch(k, "sidebar-folded-switch", "Sidebar starts folded", folded).on_press(
                move |s: &mut State| {
                    change(s, |p| p.sidebar_folded = !p.sidebar_folded);
                    s.sidebar_open = !s.prefs.sidebar_folded;
                },
            ),
        ),
    ];
    widgets::section(
        k,
        "appearance-section",
        "Appearance",
        widgets::list(k, "appearance-list", rows),
    )
}

/// The theme: a dropdown of every palette this build carries.
///
/// The `Select` is the kit's own popup, so the open list is drawn, focused and
/// dismissed by the same code as every other menu here rather than by a second
/// implementation of "a list of names".
fn theme_row(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let all = crate::settings::themes::themes();
    let labels: Vec<&str> = all.iter().map(|theme| theme.label).collect();
    let current = crate::settings::themes::find(&s.prefs.theme).label;
    let fixed = match crate::settings::themes::find(&s.prefs.theme).fixed_dark {
        Some(true) => " This one is dark only.",
        Some(false) => " This one is light only.",
        None => "",
    };
    let picker = Select::new("theme", &labels)
        .current(Some(current))
        .open(s.theme_menu_open)
        .on_toggle(|s: &mut State| s.theme_menu_open = !s.theme_menu_open)
        .on_close(|s: &mut State| s.theme_menu_open = false)
        .on_choose(|s: &mut State, label: &str, _tx| {
            let id = crate::settings::themes::themes()
                .iter()
                .find(|theme| theme.label == label)
                .map(|theme| theme.id);
            s.theme_menu_open = false;
            if let Some(id) = id {
                change(s, |p| p.theme = id.to_string());
            }
        })
        .build(k, layer);
    widgets::setting(
        k,
        "theme",
        "Theme",
        &format!("How the window is coloured.{fixed}"),
        picker,
    )
}
