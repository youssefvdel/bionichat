//! bionichat: the Rune window.
//!
//! Colours, type and components come from `rune-theme-opencode` (which is
//! `@opencode/ui`'s token set as data) and `rune-kit`, so this window measures
//! like OpenCode Desktop. Nothing here is a hand-picked hex.
//!
//! The tool-call row follows OpenCode's own `BasicTool`:
//! `packages/session-ui/src/components/basic-tool.css` — a 28 pt compact row,
//! a 16 pt indicator, a 13/500 title, the command inline in 13 pt mono, the
//! arrow at the trailing edge, and the detail on expand.
//!
//! Data is still fake. `State` is the shape the hub fills; wiring it is
//! `docs/specs/app-layer.md`.
#![forbid(unsafe_code)]

use rune::{
    icon, Align, App, AppSpec, Color, Cx, El, Icon, ResizeEdge, TextStyle, Titlebar, Tx, WindowOptions, col,
    el, row, text,
};
use rune_kit::shell::{Sidebar, SidebarRow, SidebarSection};
use rune_kit::Kit;
use rune_theme_opencode as theme;

/// OpenCode's titlebar band. 40 pt keeps the caption buttons comfortable and
/// matches the strip height below it.
const TITLEBAR: f32 = 40.0;
/// The sidebar's width. Wide enough for `playwright` at 13 pt plus its count.
const SIDEBAR: f32 = 240.0;
/// OpenCode centres a session at 744 pt (`container-session` in its tokens).
const COLUMN: f32 = 744.0;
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

/// The two-way arrow an edit call wears in OpenCode's header.
static DIFF: Icon = Icon {
    name: "diff",
    view: 16.0,
    body: r#"<path d="M2.5 5.5H11M8.5 3L11 5.5L8.5 8" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/><path d="M13.5 10.5H5M7.5 8L5 10.5L7.5 13" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum View {
    #[default]
    Live,
    Projects,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Running,
    Ok,
    Failed,
}

/// How a line reads in a tool panel's body. OpenCode tints added and removed
/// lines; the theme's success/danger ink carries the tint, never a fresh hex.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Plain,
    Add,
    Del,
}

struct Line {
    n: u32,
    text: &'static str,
    tone: Tone,
}

/// What a call reveals when expanded. The two tools read differently: a shell
/// call is a command and its output in separate boxes, an edit is a numbered
/// region of a file.
enum Body {
    Shell {
        command: &'static str,
        out: &'static str,
    },
    Code(&'static [Line]),
}

/// One tool call, drawn as OpenCode's `BasicTool` panel: a header with the
/// subject and its diff stat, and a numbered body behind the chevron.
struct Call {
    id: u32,
    icon: &'static Icon,
    /// The path or command the header names.
    subject: &'static str,
    /// `+3 -2` when the tool changed a file.
    diff: Option<(u32, u32)>,
    body: Body,
    elapsed: &'static str,
    status: Status,
}


/// An edit call's body: the changed region, added lines tinted.
const EDIT_LINES: &[Line] = &[
    Line { n: 88, text: "    let header = row().h(36.0).px(10.0);", tone: Tone::Plain },
    Line { n: 89, text: "    let body = col().gap(6.0);", tone: Tone::Plain },
    Line { n: 89, text: "    let body = col().gap(12.0).padding(4.0);", tone: Tone::Del },
    Line { n: 90, text: "    let head = row().h(32.0);", tone: Tone::Del },
    Line { n: 90, text: "    let panel = col().radius(k.radius.md);", tone: Tone::Add },
    Line { n: 91, text: "        .border(1.0, k.c.border_weak)", tone: Tone::Add },
    Line { n: 92, text: "        .fill(k.c.layer_02);", tone: Tone::Add },
    Line { n: 93, text: "    panel.child(header).child(body)", tone: Tone::Plain },
];

struct Server {
    name: &'static str,
    /// How many tools the server registers, and their names: `tools/core`
    /// lists `read`, `write`, `edit`, `bash`, `skill` — five, in one server.
    tools: usize,
    lists: &'static str,
}

struct State {
    view: View,
    /// The public link lives in Settings, never on the board.
    link: Option<&'static str>,
    port: u16,
    sessions: usize,
    calls: Vec<Call>,
    servers: Vec<Server>,
    /// Which calls the user expanded. OpenCode's detail is closed by default.
    expanded: Vec<u32>,
}

impl Default for State {
    fn default() -> Self {
        State {
            view: View::Live,
            link: Some("kfgepc72im6k.opentunnel.xyz"),
            port: 8787,
            sessions: 2,
            calls: vec![
                Call {
                    id: 1,
                    icon: &theme::icons::TERMINAL,
                    subject: "Shell",
                    diff: None,
                    body: Body::Shell {
                        command: "cargo test -p bionichat-core",
                        out: "running 43 tests\n\ntest result: ok. 43 passed; 0 failed",
                    },
                    elapsed: "1.2s",
                    status: Status::Running,
                },
                Call {
                    id: 2,
                    icon: &DIFF,
                    subject: "docs/plans/agent-architecture-2026-11-27.md",
                    diff: Some((3, 2)),
                    body: Body::Code(EDIT_LINES),
                    elapsed: "0.4s",
                    status: Status::Running,
                },
            ],
            servers: vec![Server {
                name: "core",
                tools: 5,
                lists: "read · write · edit · bash · skill",
            }],
            expanded: Vec::new(),
        }
    }
}

fn status_color(k: &Kit, status: Status) -> Color {
    match status {
        Status::Running => k.c.info.icon,
        Status::Ok => k.c.success.icon,
        Status::Failed => k.c.danger.icon,
    }
}

/// The card's dot: a failure anywhere on the board outranks everything else.
fn hub_color(s: &State, k: &Kit) -> Color {
    if s.calls.iter().any(|c| c.status == Status::Failed) {
        status_color(k, Status::Failed)
    } else {
        status_color(k, Status::Ok)
    }
}

// ---------------------------------------------------------------- title bar

/// A caption button: 32 pt square, its glyph centred, no drag.
fn caption(
    glyph: &'static Icon,
    label: &'static str,
    hover: Color,
    k: &Kit,
    press: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    el()
        .size(32.0, 32.0)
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
fn titlebar(s: &State, k: &Kit) -> El {
    let place = match s.view {
        View::Live => "Live",
        View::Projects => "Projects",
        View::Settings => "Settings",
    };
    row()
        .key("titlebar")
        .w_full()
        .h(TITLEBAR)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .fill(k.c.bg_deep)
        .window_drag()
        .child(text("bionichat").font(k.ty.ui_medium).color(k.c.text_base))
        .child(text("/").font(k.ty.small).color(k.c.text_faint))
        .child(text(place).font(k.ty.small).color(k.c.text_muted))
        .child(el().grow(1.0))
        .child(caption(&theme::icons::MINUS, "Minimize", k.c.hover, k, |_, tx| {
            tx.minimize()
        }))
        .child(caption(&MAXIMIZE, "Maximize", k.c.hover, k, |_, tx| {
            tx.toggle_maximized()
        }))
        .child(caption(&theme::icons::CLOSE, "Close", k.c.hover, k, |_, tx| {
            tx.close_window()
        }))
}

// ------------------------------------------------------------------ sidebar

fn nav(s: &State, k: &Kit) -> El {
    let item = |view: View, name: &'static str, glyph: &'static Icon| {
        SidebarRow::new(name)
            .icon(glyph)
            .height(32.0)
            .selected(s.view == view)
            .on_select(move |s: &mut State, _: &mut Tx| s.view = view)
            .build(k)
    };

    // The section's action, as OpenCode's session list has: a 24 pt target,
    // quiet until hovered.
    let add = el()
        .size(24.0, 24.0)
        .center()
        .radius(k.radius.sm)
        .role("button")
        .label("Add server")
        .focusable(true)
        .hover(k.c.hover)
        .child(icon(&theme::icons::PLUS, 14.0).color(k.c.icon_muted));

    Sidebar::new()
        .child(
            col()
                .w_full()
                .px(8.0)
                .pt(10.0)
                .gap(1.0)
                .child(item(View::Live, "Live", &theme::icons::STATUS))
                .child(item(View::Projects, "Projects", &theme::icons::FOLDER))
                .child(item(View::Settings, "Settings", &theme::icons::SETTINGS_GEAR)),
        )
        .section(
            SidebarSection::new("Servers")
                .action(add)
                .rows(s.servers.iter().map(|server| {
                    SidebarRow::new(server.name)
                        .icon(&theme::icons::SERVER)
                        .subtitle(server.lists)
                        .height(44.0)
                        .detail(server.tools.to_string())
                        .select_only()
                        .build(k)
                })),
        )
        .footer(
            row()
                .w_full()
                .px(8.0)
                .py(6.0)
                .child(
                    text(env!("CARGO_PKG_VERSION"))
                        .font(k.ty.caption())
                        .color(k.c.text_faint),
                ),
        )
        .build(k)
}

// -------------------------------------------------------------- tool calls

fn tone_ink(k: &Kit, tone: Tone) -> Color {
    match tone {
        Tone::Plain => k.c.text_base,
        Tone::Add | Tone::Del => k.c.text_base,
    }
}

/// A tool call, drawn as OpenCode's `BasicTool` panel: a bordered header with
/// the subject and its diff stat, the body behind the chevron.
///
/// The header is 36 pt and the panel spans the column, so the click target is
/// the whole header — past WCAG 2.5.8's 24 pt floor.
fn tool_panel(call: &Call, open: bool, k: &Kit) -> El {
    let id = call.id;

    let mut head = row()
        .w_full()
        .h(36.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .role("button")
        .label(format!("{} {}", call.subject, call.elapsed))
        .focusable(true)
        .hover(k.c.hover)
        .on_press(move |s: &mut State| match s.expanded.iter().position(|x| *x == id) {
            Some(at) => {
                s.expanded.remove(at);
            }
            None => s.expanded.push(id),
        })
        .child(
            icon(call.icon, 14.0).color(if call.status == Status::Running {
                k.c.icon_muted
            } else {
                tone_ink(k, Tone::Plain)
            }),
        )
        .child(
            text(call.subject)
                .font(TextStyle::new(12.5, 400.0).mono().lh(16.0))
                .color(k.c.text_base)
                .truncate()
                .min_w(0.0),
        );

    if let Some((added, removed)) = call.diff {
        head = head.child(el().w(4.0));
        if added > 0 {
            head = head.child(
                text(format!("+{added}"))
                    .font(TextStyle::new(12.0, 400.0).mono().lh(16.0))
                    .color(k.c.success.icon),
            );
        }
        if removed > 0 {
            head = head.child(
                text(format!("-{removed}"))
                    .font(TextStyle::new(12.0, 400.0).mono().lh(16.0))
                    .color(k.c.danger.icon),
            );
        }
    }

    head = head.child(el().grow(1.0));
    head = head
        .child(
            text(call.elapsed)
                .font(TextStyle::new(11.0, 400.0).mono().lh(16.0))
                .color(k.c.text_muted),
        )
        .child(
            el()
                .size(16.0, 16.0)
                .center()
                .child(icon(&theme::icons::CHEVRON_GRABBER_VERTICAL, 14.0).color(k.c.text_faint)),
        );

    let mut panel = col()
        .key(format!("tool-{}", call.id))
        .w_full()
        .radius(k.radius.md)
        .border(1.0, k.c.border_weak)
        .fill(k.c.layer_02)
        .child(head);

    if open {
        let mut body = col().w_full().pb(6.0);
        let lines: &[Line] = match &call.body {
            Body::Shell { command, out } => {
                // No gutter: a shell call is two panes, not a file. The command
                // and the output get their own surface so the pair cannot run
                // together into one wall.
                return panel.child(
                    col()
                        .w_full()
                        .px(12.0)
                        .pt(2.0)
                        .pb(10.0)
                        .gap(6.0)
                        .child(shell_box(command, k.c.text_base, k))
                        .child(shell_box(out, k.c.text_muted, k)),
                );
            }
            Body::Code(lines) => lines,
        };
        for line in lines {
            let (tile, edge) = match line.tone {
                Tone::Add => (k.c.success.icon.alpha(0.08), k.c.success.icon),
                Tone::Del => (k.c.danger.icon.alpha(0.08), k.c.danger.icon),
                _ => (Color::TRANSPARENT, Color::TRANSPARENT),
            };
            body = body.child(
                row()
                    .w_full()
                    .h(20.0)
                    .center_y()
                    .fill(tile)
                    // the 2 pt edge marks a changed line even in a greyscale view
                    .child(el().w(2.0).h_full().fill(edge))
                    .child(
                        row()
                            .w(48.0)
                            .h_full()
                            .pr(10.0)
                            .center_y()
                            .child(
                                text(line.n.to_string())
                                    .font(TextStyle::new(11.0, 400.0).mono().lh(16.0))
                                    .color(k.c.text_muted)
                                    .align(Align::End)
                                    .w_full(),
                            ),
                    )
                    .child(el().w(1.0).h_full().fill(k.c.border_weak))
                    .child(
                        text(line.text)
                            .font(TextStyle::new(12.0, 400.0).mono().lh(18.0))
                            .color(tone_ink(k, line.tone))
                            .ml(10.0),
                    ),
            );
        }
        panel = panel.child(body);
    }
    panel
}

/// One pane of a shell call: monospace, wrapped, on its own surface.
fn shell_box(body: &'static str, ink: Color, k: &Kit) -> El {
    col()
        .w_full()
        .radius(k.radius.sm)
        .fill(k.c.layer_03)
        .padding(10.0)
        .child(
            text(body)
                .font(TextStyle::new(12.0, 400.0).mono().lh(18.0))
                .color(ink),
        )
}

/// The session card: a header naming what the board is watching, then the live
/// calls. Nothing here is history; finished calls leave the board.
fn live(s: &State, k: &Kit) -> El {
    let running: Vec<&Call> = s
        .calls
        .iter()
        .filter(|c| c.status == Status::Running)
        .collect();

    let mut body = col().w_full().gap(6.0).padding(10.0);
    if running.is_empty() {
        body = body.child(
            row()
                .h(36.0)
                .px(10.0)
                .center_y()
                .child(
                    text("No tool calls running.")
                        .font(k.ty.ui)
                        .color(k.c.text_muted),
                ),
        );
    } else {
        for call in running {
            body = body.child(tool_panel(call, s.expanded.contains(&call.id), k));
        }
    }

    let card = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .radius(k.radius.lg)
        .border(1.0, k.c.border_weak)
        .fill(k.c.layer_01)
        .child(
            row()
                .w_full()
                .h(44.0)
                .px(14.0)
                .gap(8.0)
                .center_y()
                .child(el().size(8.0, 8.0).radius(4.0).fill(hub_color(s, k)))
                .child(text("hub").font(k.ty.ui_medium).color(k.c.text_base))
                .child(text("/").font(k.ty.small).color(k.c.text_muted))
                .child(text("Live").font(k.ty.small).color(k.c.text_muted))
                .child(el().grow(1.0))
                .child(
                    text(s.port.to_string())
                        .font(TextStyle::new(12.0, 400.0).mono().lh(16.0))
                        .color(k.c.text_muted),
                ),
        )
        .child(el().w_full().h(1.0).fill(k.c.border_weak))
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(rune::ScrollSpec::default())
                .child(body),
        );

    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(16.0)
        .child(card)
}

// ----------------------------------------------------------------- settings

fn setting_row(label: &'static str, value: El, k: &Kit) -> El {
    row()
        .w_full()
        .min_h(32.0)
        .gap(12.0)
        .center_y()
        .child(
            text(label)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .w(120.0),
        )
        .child(value)
}

/// The public link lives here, not on the board: it is a credential for the
/// machine, and the Overview is a place other people see over a shoulder.
fn settings(s: &State, k: &Kit) -> El {
    let link = match s.link {
        Some(host) => row()
            .gap(8.0)
            .center_y()
            .child(el().size(8.0, 8.0).radius(4.0).fill(k.c.success.icon))
            .child(
                text(host)
                    .font(TextStyle::new(13.0, 400.0).mono().lh(20.0))
                    .color(k.c.text_base),
            ),
        None => row()
            .gap(8.0)
            .center_y()
            .child(el().size(8.0, 8.0).radius(4.0).fill(k.c.text_faint))
            .child(text("off").font(k.ty.ui).color(k.c.text_faint)),
    };

    col()
        .w(COLUMN)
        .grow(1.0)
        .min_h(0.0)
        .gap(8.0)
        .padding(24.0)
        .scroll(rune::ScrollSpec::default())
        .child(
            text("Public link")
                .font(TextStyle::new(11.0, 600.0).tracking(0.6).lh(16.0))
                .color(k.c.text_faint),
        )
        .child(
            col()
                .w_full()
                .gap(4.0)
                .padding(12.0)
                .radius(k.radius.lg)
                .fill(k.c.layer_01)
                .child(setting_row("Address", link, k))
                .child(setting_row(
                    "Port",
                    text(s.port.to_string())
                        .font(TextStyle::new(13.0, 400.0).mono().lh(20.0))
                        .color(k.c.text_base),
                    k,
                ))
                .child(setting_row(
                    "Sessions",
                    text(s.sessions.to_string())
                        .font(TextStyle::new(13.0, 400.0).mono().lh(20.0))
                        .color(k.c.text_base),
                    k,
                ))
                .child(
                    row()
                        .w_full()
                        .min_h(32.0)
                        .gap(8.0)
                        .center_y()
                        .child(el().grow(1.0))
                        .child(
                            rune_kit::Button::new("Copy link")
                                .control_size(rune_kit::ControlSize::Regular)
                                .build(k),
                        )
                        .child(
                            rune_kit::Button::new("Revoke")
                                .control_size(rune_kit::ControlSize::Large)
                                .build(k),
                        ),
                ),
        )
        .child(
            text("Anyone with this link can run tools on this machine.")
                .font(k.ty.caption())
                .color(k.c.text_faint),
        )
}

fn placeholder(title: &'static str, body: &'static str, k: &Kit) -> El {
    col()
        .w(COLUMN)
        .grow(1.0)
        .center()
        .gap(6.0)
        .child(text(title).font(k.ty.ui_medium).color(k.c.text_base))
        .child(text(body).font(k.ty.ui).color(k.c.text_muted))
}

// --------------------------------------------------------------------- view

/// Eight resize grips: a borderless window has no frame, so the edges must be
/// grabbable explicitly.
fn resize_grips() -> [El; 8] {
    let g = GRIP;
    [
        el().key("rz-n").pin(Some(g), Some(0.0), Some(g), None).h(g).window_resize(ResizeEdge::North),
        el().key("rz-s").pin(Some(g), None, Some(g), Some(0.0)).h(g).window_resize(ResizeEdge::South),
        el().key("rz-w").pin(Some(0.0), Some(g), None, Some(g)).w(g).window_resize(ResizeEdge::West),
        el().key("rz-e").pin(None, Some(g), Some(0.0), Some(g)).w(g).window_resize(ResizeEdge::East),
        el().key("rz-nw").pin(Some(0.0), Some(0.0), None, None).size(g, g).window_resize(ResizeEdge::NorthWest),
        el().key("rz-ne").pin(None, Some(0.0), Some(0.0), None).size(g, g).window_resize(ResizeEdge::NorthEast),
        el().key("rz-sw").pin(Some(0.0), None, None, Some(0.0)).size(g, g).window_resize(ResizeEdge::SouthWest),
        el().key("rz-se").pin(None, None, Some(0.0), Some(0.0)).size(g, g).window_resize(ResizeEdge::SouthEast),
    ]
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let k = theme::kit(cx.system_dark());
    let main = col()
        .grow(1.0)
        .h_full()
        .min_h(0.0)
        .fill(k.c.bg_base)
        .child(match s.view {
            View::Live => live(s, k),
            View::Projects => placeholder(
                "No projects yet",
                "Folders you add here become the file roots the agent works in.",
                k,
            ),
            View::Settings => settings(s, k),
        });

    let base = col()
        .w_full()
        .h_full()
        .fill(k.c.bg_base)
        .child(titlebar(s, k))
        .child(
            row()
                .grow(1.0)
                .w_full()
                .child(el().w(SIDEBAR).h_full().child(nav(s, k)))
                .child(el().grow(1.0).h_full().min_w(0.0).child(main)),
        )
        .children(resize_grips());

    rune_kit::root(base, [])
}

fn main() {
    rune::prewarm_gpu();
    App::new(AppSpec::<State> {
        scenes: &[
            ("live", |_| {}),
            ("idle", |s| {
                for call in &mut s.calls {
                    call.status = Status::Ok;
                }
            }),
            ("failed", |s| {
                if let Some(call) = s.calls.last_mut() {
                    call.status = Status::Failed;
                }
            }),
            ("empty", |s| {
                s.calls.clear();
                s.link = None;
                s.sessions = 0;
            }),
            ("open", |s| {
                s.expanded = s.calls.iter().map(|c| c.id).collect();
            }),
            ("settings", |s| s.view = View::Settings),
            ("projects", |s| s.view = View::Projects),
        ],
        fonts: theme::FONTS,
        families: theme::FAMILIES,
        ..AppSpec::new("bionichat", (1280.0, 720.0), State::default, view)
    })
    // A frameless window: the band above is the app's own, so no OS frame and
    // no OS caption buttons. `controls(false)` keeps Rune from drawing a second
    // set on Windows.
    .window_options(WindowOptions {
        borderless: true,
        ..Default::default()
    })
    .titlebar(Titlebar::new(TITLEBAR).controls(false))
    .run();
}
