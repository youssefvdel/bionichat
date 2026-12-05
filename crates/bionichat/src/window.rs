//! The window itself: the band with its caption buttons, the resize grips,
//! and the layout that holds the sidebar and the pane.
//!
//! The app is borderless and transparent, so the window's shape is this file's
//! business: the root surface is rounded while the window floats, and clipped
//! so every child stays inside that shape.

use rune::{Color, Curve, Cx, Easing, El, Icon, ResizeEdge, Tx, col, el, icon, row};
use rune_kit::{
    ControlSize, IconButton, IconButtonVariant, Kit, MenuEntry, MenuItem, context_menu,
};
use rune_theme_opencode as theme;

use crate::projects::{project_add_dialog, projects};
use crate::session_view::{delete_confirm, session_view};
use crate::settings::settings;
use crate::sidebar::nav;
use crate::state::{HUB, SIDEBAR, State, TITLEBAR, View, open_session};

/// A borderless window's resize grips. 5 pt is enough to grab, small enough to
/// never eat a click meant for content.
const GRIP: f32 = 5.0;

/// Maximize has no glyph in the theme's set; it is a plain square outline, the
/// same weight as the other 16 pt caption glyphs.
static MAXIMIZE: Icon = Icon {
    name: "maximize",
    view: 16.0,
    body: r#"<rect x="3.5" y="3.5" width="9" height="9" rx="1.5" stroke="currentColor" fill="none"/>"#,
};

/// A caption button: 32 pt square, its glyph centred, no drag.
fn caption(
    glyph: &'static Icon,
    label: &'static str,
    hover: Color,
    k: &Kit,
    press: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    el().size(32.0, 32.0)
        .center()
        .radius(k.radius.sm)
        .role("button")
        .label(label)
        .focusable(true)
        .no_window_drag()
        .hover(hover)
        .on_press_tx(press)
        .child(icon(glyph, 16.0).color(k.c.icon_muted))
}

/// The app draws its own band, so the window is borderless and these are the
/// only window controls. Drag the empty part of the band to move it.
/// OpenCode has no band across the top: the sidebar and the content both run
/// to the window edge, and the only thing up there is a drag strip with the
/// window buttons at the right.
fn pane_header(s: &State, k: &Kit) -> El {
    let mut header = row()
        .key("pane-header")
        .w_full()
        .h(TITLEBAR)
        .px(10.0)
        .center_y()
        .window_drag();
    // One toggle, always in the same place: it rides the pane's edge, so folding
    // the column never moves the way back.
    header = header.child(
        IconButton::new(&theme::icons::SIDEBAR)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(ControlSize::Regular)
            .label(if s.sidebar_open {
                "Hide sidebar"
            } else {
                "Show sidebar"
            })
            // The fold's speed is set here, on the commit, because layout motion
            // ignores per-element frame curves. Reduce motion commits at once:
            // the column is folded on the next frame, without travelling.
            .on_press_tx(|s: &mut State, tx: &mut Tx| {
                s.sidebar_open = !s.sidebar_open;
                if s.prefs.reduce_motion {
                    tx.instant();
                } else {
                    tx.motion_curve(Curve::tween(0.20, Easing::EASE_IN_OUT));
                }
            })
            .build(k)
            // The band drags the window; a control in it must not.
            .no_window_drag(),
    );
    header
        .child(el().grow(1.0))
        .child(caption(
            &theme::icons::MINUS,
            "Minimize",
            k.c.hover,
            k,
            |_, tx| tx.minimize(),
        ))
        .child(caption(&MAXIMIZE, "Maximize", k.c.hover, k, |_, tx| {
            tx.toggle_maximized()
        }))
        .child(caption(
            &theme::icons::CLOSE,
            "Close",
            k.c.hover,
            k,
            |_, tx| tx.close_window(),
        ))
}

/// Eight resize grips: a borderless window has no frame, so the edges must be
/// grabbable explicitly.
fn resize_grips() -> [El; 8] {
    let g = GRIP;
    [
        el().key("rz-n")
            .pin(Some(g), Some(0.0), Some(g), None)
            .h(g)
            .window_resize(ResizeEdge::North),
        el().key("rz-s")
            .pin(Some(g), None, Some(g), Some(0.0))
            .h(g)
            .window_resize(ResizeEdge::South),
        el().key("rz-w")
            .pin(Some(0.0), Some(g), None, Some(g))
            .w(g)
            .window_resize(ResizeEdge::West),
        el().key("rz-e")
            .pin(None, Some(g), Some(0.0), Some(g))
            .w(g)
            .window_resize(ResizeEdge::East),
        el().key("rz-nw")
            .pin(Some(0.0), Some(0.0), None, None)
            .size(g, g)
            .window_resize(ResizeEdge::NorthWest),
        el().key("rz-ne")
            .pin(None, Some(0.0), Some(0.0), None)
            .size(g, g)
            .window_resize(ResizeEdge::NorthEast),
        el().key("rz-sw")
            .pin(Some(0.0), None, None, Some(0.0))
            .size(g, g)
            .window_resize(ResizeEdge::SouthWest),
        el().key("rz-se")
            .pin(None, None, Some(0.0), Some(0.0))
            .size(g, g)
            .window_resize(ResizeEdge::SouthEast),
    ]
}

/// The pane beside the sidebar: the window band, then the session's surface.
/// No fill here — the panel behind the view is the ground, and a fill on the
/// view would paint straight over it.
fn pane(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let main = col().grow(1.0).h_full().min_h(0.0).child(match s.view {
        View::Session => session_view(s, k),
        View::Projects => projects(s, k),
        View::Settings => settings(s, k, layer),
    });
    col()
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .child(pane_header(s, k))
        // The session is its own raised panel, inset from the sidebar the way
        // OpenCode's is: two surfaces, one gap.
        .child(
            el().grow(1.0).min_h(0.0).ml(6.0).mr(8.0).mb(8.0).child(
                col()
                    .w_full()
                    .h_full()
                    .min_h(0.0)
                    .radius(k.radius.lg)
                    .border(1.0, k.c.border_weak)
                    // One step above the window, not a layer up: the tool
                    // cards are the contrast, the panel is the ground.
                    .fill(k.c.layer_02)
                    .child(main),
            ),
        )
}

/// `Move to` labels: each project's folder name, with its parent folder too
/// when two added projects share a name, so no two rows read the same.
fn move_labels(projects: &[String]) -> Vec<String> {
    let names: Vec<String> = projects
        .iter()
        .map(|path| bionichat_core::Hub::project_label(path))
        .collect();
    projects
        .iter()
        .zip(names.iter())
        .map(|(path, name)| {
            if names.iter().filter(|other| *other == name).count() < 2 {
                return name.clone();
            }
            match std::path::Path::new(path)
                .parent()
                .and_then(|parent| parent.file_name())
                .and_then(|parent| parent.to_str())
            {
                Some(parent) => format!("{parent}/{name}"),
                None => path.clone(),
            }
        })
        .collect()
}

/// The right-click menu on a session: open it, hide it, move it to a project,
/// delete it.
fn session_menu(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let Some((sid, point)) = &s.menu else {
        return;
    };
    let open_sid = sid.clone();
    let hide_sid = sid.clone();
    let move_sid = sid.clone();
    let project_entries: Vec<MenuEntry> = s
        .projects
        .iter()
        .zip(move_labels(&s.projects))
        .map(|(path, label)| {
            let sid = move_sid.clone();
            let target = path.clone();
            MenuEntry::item(MenuItem::new(label).on_select(move |s: &mut State| {
                if let Some(hub) = HUB.get() {
                    hub.set_session_project(&sid, Some(target.clone()));
                }
                s.menu = None;
            }))
        })
        .collect();
    let mut destinations = vec![MenuEntry::item(MenuItem::new("No project").on_select({
        let sid = move_sid.clone();
        move |s: &mut State| {
            if let Some(hub) = HUB.get() {
                hub.set_session_project(&sid, None);
            }
            s.menu = None;
        }
    }))];
    destinations.extend(project_entries);
    let delete_sid = sid.clone();
    let _ = context_menu("session-menu", el(), Some(*point))
        .item(
            MenuItem::new("Show this session").on_select(move |s: &mut State| {
                open_session(s, open_sid.clone());
                s.menu = None;
            }),
        )
        .item(
            MenuItem::new("Hide session").on_select(move |s: &mut State| {
                if let Some(hub) = HUB.get() {
                    hub.set_session_hidden(&hide_sid, true);
                }
                s.seen.remove(&hide_sid);
                if s.focused.as_deref() == Some(hide_sid.as_str()) {
                    s.focused = None;
                }
                s.menu = None;
            }),
        )
        .item(MenuItem::new("Move to").submenu(destinations, true))
        .item(
            MenuItem::new("Delete session…")
                .danger(true)
                .on_select(move |s: &mut State| {
                    s.delete_confirm = Some(delete_sid.clone());
                    s.menu = None;
                }),
        )
        .on_close(|s: &mut State| {
            s.menu = None;
        })
        .build(k, layer);
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let k = crate::settings::themes::kit(&s.prefs.theme, s.prefs.dark(cx.system_dark()));
    // Settings › Appearance › Reduce motion is the window's own switch: Rune then
    // jumps travel and fades instead of animating it, for every element below.
    cx.reduced_motion(s.prefs.reduce_motion);
    // A maximized window owns the screen edges: rounding there would cut the
    // content for no reason, so the corner is only round while floating.
    let corner = if cx.is_maximized() { 0.0 } else { k.radius.lg };
    // The window is transparent, so the base surface's own corners are the
    // window's: rounding it and clipping its children is what makes the app
    // read as a rounded window on the desktop, not a rounded panel inside a
    // square one.
    // The box stays mounted so its width can tween: at 0 it is clipped and
    // hidden from the accessibility tree, so nothing inside it is announced.
    // Its key is not "sidebar" because the kit's own `Sidebar` root owns that.
    // The commit curve set by the toggle runs the width, the pane's x and the
    // fade together.
    // The nav keeps its full width so the clip slides the column away instead
    // of re-flowing its labels every frame.
    let sidebar_w = if s.sidebar_open { SIDEBAR } else { 0.0 };
    let mut sidebar = el()
        .key("sidebar-slot")
        .w(sidebar_w)
        .h_full()
        .clip_rounded(0.0)
        .opacity(if s.sidebar_open { 1.0 } else { 0.0 })
        .child(el().w(SIDEBAR).h_full().child(nav(s, k)));
    if !s.sidebar_open {
        sidebar = sidebar.a11y_hidden();
    }
    let shell = row().grow(1.0).w_full().child(sidebar);
    let mut layer = Vec::new();
    let base = col()
        .w_full()
        .h_full()
        .radius(corner)
        .clip_rounded(corner)
        .fill(k.c.bg_base)
        .child(shell.child(pane(s, k, &mut layer)))
        .children(resize_grips());
    session_menu(s, k, &mut layer);
    project_add_dialog(s, k, &mut layer);
    if let Some(target) = &s.delete_confirm {
        delete_confirm(target, s, k, &mut layer);
    }
    if s.oauth_off_confirm {
        crate::settings::connection::oauth_off_confirm(k, &mut layer);
    }
    crate::settings::connection::rename_dialog(s, k, &mut layer);
    rune_kit::root(base, layer)
}
