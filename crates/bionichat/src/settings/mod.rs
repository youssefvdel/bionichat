//! Settings: the two-pane screen — a rail of five pages beside the open page.
//!
//! The reference (`features/settings/src/shell.rs`) centres a 256 pt rail and a
//! 728 pt page column 28 pt apart inside 1056. This app's pane is 1024 wide once
//! the 240 pt sidebar is in, so the rail gives 36 of its points back: 220, then
//! the same 28 pt gap, then a 720 pt column. Every other number — the 28 pt nav
//! item, its 4 pt group gap and 16 pt between groups, the card and row metrics
//! in `widgets` — is the reference's.

mod about;
mod appearance;
pub(crate) mod connection;
mod servers;
pub(crate) mod themes;
mod timeline;
mod widgets;

use rune::{Color, El, Icon, ScrollSpec, TextStyle, col, icon, row, text};
use rune_kit::Kit;
use rune_theme_opencode as theme;

use crate::state::{State, save_prefs};

/// The rail's width, its gap to the page, and the page column's widest.
const RAIL: f32 = 220.0;
const GAP: f32 = 28.0;
const CONTENT: f32 = 720.0;

/// `tabs-v2-trigger`: 13 on 16 at 440, -0.04 tracking.
const NAV: TextStyle = TextStyle::new(13.0, 440.0).lh(16.0).tracking(-0.04);

/// The five pages this app has. The reference has thirteen; these are the ones
/// whose settings change something here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Page {
    #[default]
    Timeline,
    Appearance,
    Tools,
    Connection,
    About,
}

impl Page {
    pub(crate) fn id(self) -> &'static str {
        match self {
            Page::Timeline => "timeline",
            Page::Appearance => "appearance",
            Page::Tools => "tools",
            Page::Connection => "connection",
            Page::About => "about",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Page::Timeline => "Timeline",
            Page::Appearance => "Appearance",
            Page::Tools => "Tools",
            Page::Connection => "Connection",
            Page::About => "About",
        }
    }

    fn icon(self) -> &'static Icon {
        match self {
            Page::Timeline => &theme::icons::PROMPT,
            Page::Appearance => &theme::icons::APPEARANCE,
            Page::Tools => &theme::icons::MCP,
            Page::Connection => &theme::icons::LINK,
            Page::About => &theme::icons::INFO,
        }
    }
}

/// A setting's click writes through: the state this frame draws is what the next
/// launch reads, and the session view re-reads the detail at once instead of
/// waiting for the next poll.
pub(crate) fn change(s: &mut State, edit: impl FnOnce(&mut bionichat_core::Prefs)) {
    edit(&mut s.prefs);
    s.apply_detail();
    save_prefs(&s.prefs);
}

/// The whole screen: the rail, then the open page. It scrolls as one, so the
/// wheel anywhere moves the page, and the rail holds at its top.
pub(crate) fn settings(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    // The page scrolls as one; the rail is held at the top of that scroll by
    // `sticky_top`, which is what keeps the index in place without a second
    // scroll container (a nested viewport inside a row measured taller than the
    // window and pushed the whole shell down).
    col()
        .key("settings-page")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(
            row()
                .key("settings-body")
                .w_full()
                .px(20.0)
                .pt(24.0)
                .pb(40.0)
                .child(rail(s, k))
                .child(
                    // Only this column scrolls: the rail is a fixed index, and a
                    // page's scrollbar dragging the navigation out of view makes
                    // the reader lose their place.
                    col()
                        .key("settings-content")
                        .grow(1.0)
                        .min_h(0.0)
                        .min_w(0.0)
                        .max_w(CONTENT)
                        .ml(GAP)
                        .child(match s.page {
                            Page::Timeline => timeline::timeline(s, k),
                            Page::Appearance => appearance::appearance(s, k, layer),
                            Page::Tools => servers::servers(s, k),
                            Page::Connection => connection::connection(s, k),
                            Page::About => about::about(s, k),
                        }),
                ),
        )
}

/// `.settings-nav`: two groups of pages, 4 pt between the rows of a group and
/// 16 pt between the groups.
fn rail(s: &State, k: &Kit) -> El {
    let groups: [&[Page]; 2] = [
        &[Page::Timeline, Page::Appearance],
        &[Page::Tools, Page::Connection, Page::About],
    ];
    groups.into_iter().enumerate().fold(
        col()
            .key("settings-nav")
            .w(RAIL)
            .shrink()
            .gap(16.0)
            .sticky_top(24.0),
        |rail, (group, pages)| {
            rail.child(
                col()
                    .key(format!("settings-nav-group-{group}"))
                    .w_full()
                    .gap(4.0)
                    .children(pages.iter().map(|page| nav_item(s, k, *page))),
            )
        },
    )
}

/// One page row: `h 28`, `px 6`, `gap 8`, 6 pt corners, a 16 pt glyph. The open
/// page takes `layer-03` and the base ink; the others light under the pointer.
fn nav_item(s: &State, k: &Kit, page: Page) -> El {
    let on = s.page == page;
    let ink = if on { k.c.text_base } else { k.c.text_muted };
    let fill = if on { k.c.layer_03 } else { Color::TRANSPARENT };
    // Under the pointer a row that is not the open page takes `layer-01`.
    let hover = if on { k.c.layer_03 } else { k.c.layer_01 };
    let to = page;
    row()
        .key(format!("settings-nav-{}", page.id()))
        .role("tab")
        .label(page.label())
        .focusable(true)
        .focus_selected(on)
        .w_full()
        .h(28.0)
        .px(6.0)
        .gap(8.0)
        .center_y()
        .radius(6.0)
        .fill(fill)
        .hover(hover)
        .on_press(move |s: &mut State| s.page = to)
        .child(icon(page.icon(), 16.0).color(ink))
        .child(text(page.label()).font(NAV).color(ink).truncate())
}

/// A row the pages share: a value in mono, set off from its label.
pub(crate) fn value(k: &Kit, words: impl Into<String>) -> El {
    text(words.into())
        .font(TextStyle::new(13.0, 400.0).mono().lh(20.0))
        .color(k.c.text_base)
}

/// A muted word beside a value: "built-in", "stdio".
pub(crate) fn tag(k: &Kit, words: impl Into<String>) -> El {
    text(words.into())
        .font(k.ty.caption())
        .color(k.c.text_muted)
}
