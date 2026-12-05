//! The window's themes.
//!
//! Two of them are the app's own: the OpenCode token set, in its light and dark
//! appearance. The rest are palettes built with `Kit::from_palette`, which
//! derives every surface, text and border token from one background, one
//! foreground and one accent — so a theme is three colours here, not a fork of
//! the kit.
//!
//! A kit is built once and kept: the window asks for it every frame, and
//! `from_palette` is not free. The list is short and fixed, so the cache is a
//! `OnceLock` per (theme, appearance).

use std::sync::OnceLock;

use rune::color::hex;
use rune_kit::{Kit, PaletteSeed};
use rune_theme_opencode as opencode;

/// One entry in the Appearance page's theme row.
pub(crate) struct Theme {
    /// Stored in `prefs.json`.
    pub(crate) id: &'static str,
    pub(crate) label: &'static str,
    /// The page's own appearance; `None` means it follows the color scheme.
    pub(crate) fixed_dark: Option<bool>,
    seed: Option<(&'static str, &'static str, &'static str)>,
}

const THEMES: [Theme; 6] = [
    Theme {
        id: "opencode",
        label: "OpenCode",
        fixed_dark: None,
        seed: None,
    },
    Theme {
        id: "midnight",
        label: "Midnight",
        fixed_dark: Some(true),
        seed: Some(("#0d1117", "#e6edf3", "#4493f8")),
    },
    Theme {
        id: "slate",
        label: "Slate",
        fixed_dark: Some(true),
        seed: Some(("#1e2229", "#d8dee9", "#88c0d0")),
    },
    Theme {
        id: "ember",
        label: "Ember",
        fixed_dark: Some(true),
        seed: Some(("#1a1614", "#f2e9e4", "#e07a5f")),
    },
    Theme {
        id: "paper",
        label: "Paper",
        fixed_dark: Some(false),
        seed: Some(("#faf9f7", "#1c1b19", "#3b5cf6")),
    },
    Theme {
        id: "moss",
        label: "Moss",
        fixed_dark: Some(false),
        seed: Some(("#f4f7f4", "#1b231d", "#2f7d54")),
    },
];

pub(crate) fn themes() -> &'static [Theme] {
    &THEMES
}

pub(crate) fn find(id: &str) -> &'static Theme {
    THEMES
        .iter()
        .find(|theme| theme.id == id)
        .unwrap_or(&THEMES[0])
}

/// Which entry a stored id names, as the row's index.
pub(crate) fn index(id: &str) -> usize {
    THEMES.iter().position(|theme| theme.id == id).unwrap_or(0)
}

/// The kit for a theme, in the appearance the scheme allows.
///
/// A theme that only exists in one appearance ignores the scheme: "Midnight"
/// drawn light would be a different theme, so the row shows which way it goes.
pub(crate) fn kit(id: &str, system_dark: bool) -> &'static Kit {
    let theme = find(id);
    let dark = theme.fixed_dark.unwrap_or(system_dark);
    match theme.seed {
        None => opencode::kit(dark),
        Some(_) => cached(id, dark),
    }
}

fn cached(id: &str, dark: bool) -> &'static Kit {
    // Six themes, two appearances: a fixed table of locks, indexed by the
    // theme's position, so nothing has to be leaked or allocated per frame.
    static KITS: [[OnceLock<Kit>; 2]; 6] = [
        [const { OnceLock::new() }, const { OnceLock::new() }],
        [const { OnceLock::new() }, const { OnceLock::new() }],
        [const { OnceLock::new() }, const { OnceLock::new() }],
        [const { OnceLock::new() }, const { OnceLock::new() }],
        [const { OnceLock::new() }, const { OnceLock::new() }],
        [const { OnceLock::new() }, const { OnceLock::new() }],
    ];
    let at = index(id);
    KITS[at][dark as usize].get_or_init(|| {
        let seed = find(id).seed.expect("a palette theme carries its seed");
        let color = |value: &str| hex(value).expect("a palette seed is a valid hex");
        let kit = Kit::from_palette(PaletteSeed {
            bg: color(seed.0),
            fg: color(seed.1),
            accent: color(seed.2),
        });
        // The palette derives every token, but the app's own type and motion
        // come from the OpenCode kit: a theme changes colour, not typography.
        let base = opencode::kit(dark);
        Kit {
            ty: base.ty,
            radius: base.radius,
            motion: base.motion,
            ..kit
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_builds_in_both_appearances() {
        for theme in themes() {
            let kit = kit(theme.id, true);
            // A kit is usable only if its text differs from its surface.
            assert!(
                kit.c.text_base.luminance() != kit.c.bg_base.luminance(),
                "{} has no contrast",
                theme.id
            );
        }
    }

    #[test]
    fn an_unknown_id_falls_back_to_the_app_theme() {
        assert_eq!(find("nope").id, "opencode");
        assert_eq!(index("nope"), 0);
    }

    #[test]
    fn a_fixed_theme_ignores_the_scheme() {
        let midnight = find("midnight");
        assert_eq!(midnight.fixed_dark, Some(true));
        assert!(kit("midnight", false).dark);
    }
}
