//! bionichat: the Rune window.
//!
//! Every colour, size and text style comes from `rune-theme-opencode`, which is
//! `@opencode/ui`'s tokens as data, and every control from `rune-kit`, whose
//! components carry the same names as OpenCode's. Nothing here is hand-picked,
//! so the window measures like OpenCode Desktop instead of drifting from it.
//!
//! The data is still fake. `State` is the shape the hub fills; wiring it is the
//! next step (`docs/specs/app-layer.md`).
#![forbid(unsafe_code)]

use rune::{App, AppSpec, Color, Cx, El, Titlebar, Tx, col, el, row, text};
use rune_kit::shell::{Sidebar, SidebarHeader, SidebarRow, SidebarSection, WindowTitlebar};
use rune_kit::{Badge, Button, Card, Divider, Kit};
use rune_theme_opencode as theme;

/// The band that holds the breadcrumb and the window controls. 40 points is
/// OpenCode Desktop's, and matches the kit's toolbar height below it.
const TITLEBAR: f32 = 40.0;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum View {
    #[default]
    Overview,
    Projects,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CallStatus {
    Running,
    Ok,
    Failed,
}

struct Call {
    tool: &'static str,
    /// The command or path, as the agent typed it.
    subject: &'static str,
    /// The first line of what came back.
    result: &'static str,
    elapsed: &'static str,
    status: CallStatus,
    remote: bool,
}

struct Server {
    name: &'static str,
    tools: usize,
    note: &'static str,
}

struct State {
    view: View,
    link: Option<&'static str>,
    sessions: usize,
    calls: Vec<Call>,
    servers: Vec<Server>,
}

impl Default for State {
    /// The busy scene. Scenes below narrow it; the app starts on the same data
    /// a snapshot shows, so a screenshot is never a special case.
    fn default() -> Self {
        State {
            view: View::Overview,
            link: Some("kfgepc72im6k.opentunnel.xyz"),
            sessions: 2,
            calls: vec![
                Call {
                    tool: "core_bash",
                    subject: "$ cargo test -p bionichat-core",
                    result: "running 43 tests",
                    elapsed: "1.2s",
                    status: CallStatus::Running,
                    remote: true,
                },
                Call {
                    tool: "core_read",
                    subject: "crates/bionichat/src/main.rs",
                    result: "1: //! bionichat: the Rune window.",
                    elapsed: "4ms",
                    status: CallStatus::Ok,
                    remote: false,
                },
                Call {
                    tool: "core_bash",
                    subject: "$ ls -la ~/Projects/Bionichat",
                    result: "Cargo.toml  crates  docs  tools  vendor",
                    elapsed: "84ms",
                    status: CallStatus::Ok,
                    remote: true,
                },
                Call {
                    tool: "core_edit",
                    subject: "docs/HANDOFF.md",
                    result: "replaced 1 occurrence",
                    elapsed: "12ms",
                    status: CallStatus::Ok,
                    remote: false,
                },
            ],
            servers: vec![
                Server { name: "core", tools: 5, note: "5 tools · core_bash running" },
                Server { name: "filesystem", tools: 2, note: "2 tools · last call 4ms" },
                Server { name: "playwright", tools: 1, note: "1 tool · idle" },
            ],
        }
    }
}

/// A sidebar row's dot: the only colour that changes with state.
fn dot(color: Color) -> El {
    el().size(8.0, 8.0).radius(4.0).fill(color)
}

fn status_color(k: &Kit, status: CallStatus) -> Color {
    match status {
        CallStatus::Running => k.c.info.icon,
        CallStatus::Ok => k.c.success.icon,
        CallStatus::Failed => k.c.danger.icon,
    }
}

/// The mark and the current view: what the window is, at a glance.
fn titlebar(s: &State, k: &Kit, cx: &Cx<State>) -> El {
    let place = match s.view {
        View::Overview => "Overview",
        View::Projects => "Projects",
        View::Settings => "Settings",
    };
    WindowTitlebar::from_insets(cx.chrome_insets())
        .leading(
            row()
                .gap(8.0)
                .center_y()
                .child(text("bionichat").font(k.ty.ui_medium).color(k.c.text_base))
                .child(text("/").font(k.ty.small).color(k.c.text_faint))
                .child(text(place).font(k.ty.small).color(k.c.text_muted)),
        )
        .trailing_padding(10.0)
        .trailing(match s.link {
            Some(host) => Badge::new(host).build(k),
            None => Badge::new("offline").build(k),
        })
        .build(k)
}

fn nav(s: &State, k: &Kit) -> El {
    let row_for = |view: View, name: &'static str| {
        SidebarRow::new(name)
            .selected(s.view == view)
            .on_select(move |s: &mut State, _: &mut Tx| s.view = view)
    };
    Sidebar::new()
        .header(
            SidebarHeader::new("bionichat")
                .count(s.servers.len())
                .build(k),
        )
        .section(
            SidebarSection::new("Views")
                .row(row_for(View::Overview, "Overview").build(k))
                .row(row_for(View::Projects, "Projects").build(k)),
        )
        .section(
            SidebarSection::new("Servers")
                .rows(s.servers.iter().map(|server| {
                    SidebarRow::new(server.name)
                        .detail(server.tools.to_string())
                        .status(match server.note.contains("running") {
                            true => rune_kit::shell::RowStatus::Busy,
                            false => rune_kit::shell::RowStatus::Other(
                                el().size(6.0, 6.0).radius(3.0).fill(k.c.text_faint),
                            ),
                        })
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

/// The status strip: the one place that answers "is anything happening".
fn strip(s: &State, k: &Kit) -> El {
    let (label, tint) = match s.link {
        Some(host) => (host, k.c.success.icon),
        None => ("no public link", k.c.text_faint),
    };
    row()
        .w_full()
        .h(40.0)
        .px(16.0)
        .gap(16.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .child(row().gap(8.0).center_y().child(dot(tint)).child(
            text(label).font(k.ty.mono).color(k.c.text_muted),
        ))
        .child(Divider::vertical().build(k).h(16.0))
        .child(
            text(format!(
                "{} sessions · {} calls",
                s.sessions,
                s.calls.len()
            ))
            .font(k.ty.small)
            .color(k.c.text_faint),
        )
        .child(el().grow(1.0))
        // Fitts: the destructive action gets the larger target (28 pt, not 24),
        // so the costliest mis-click is the hardest one to make.
        .child(Button::new("Revoke").control_size(rune_kit::ControlSize::Large).build(k))
}

/// A running call: the one thing the eye is looking for, so it keeps the
/// result preview and a live duration.
fn running_card(call: &Call, k: &Kit) -> El {
    Card::new()
        .accent(status_color(k, call.status))
        .title(call.tool, None)
        .action(
            row()
                .gap(8.0)
                .center_y()
                .child(Badge::new(if call.remote { "link" } else { "local" }).build(k))
                .child(text(call.elapsed).font(k.ty.mono).color(k.c.text_faint)),
        )
        .child(text(call.subject).font(k.ty.mono).color(k.c.text_base))
        .child(text(call.result).font(k.ty.mono).color(k.c.text_muted).max_lines(1))
        .build(k)
}

/// A finished call: two lines is all a log needs. The status dot carries the
/// outcome, so the result text stays out of the scan path.
fn call_row(call: &Call, k: &Kit) -> El {
    row()
        .w_full()
        .px(10.0)
        .py(8.0)
        .gap(10.0)
        .center_y()
        .radius(k.radius.md)
        .child(dot(status_color(k, call.status)))
        .child(text(call.tool).font(k.ty.ui_compact).color(k.c.text_base))
        .child(Badge::new(if call.remote { "link" } else { "local" }).build(k))
        .child(
            text(call.subject)
                .font(k.ty.mono)
                .color(k.c.text_muted)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(text(call.elapsed).font(k.ty.mono).color(k.c.text_faint))
}

/// The board. Running first, because that is the question the window answers.
fn board(s: &State, k: &Kit) -> El {
    let mut running = col().w_full().gap(8.0);
    let mut recent = col().w_full();
    let mut any_running = false;
    for call in &s.calls {
        match call.status {
            CallStatus::Running => {
                any_running = true;
                running = running.child(running_card(call, k));
            }
            _ => recent = recent.child(call_row(call, k)),
        }
    }
    if !any_running {
        running = running.child(
            col()
                .w_full()
                .h(56.0)
                .center()
                .gap(2.0)
                .radius(k.radius.md)
                .fill(k.c.layer_01)
                .child(text("No calls running.").font(k.ty.ui_medium).color(k.c.text_muted))
                .child(
                    text("Start the link and connect an agent.")
                        .font(k.ty.caption())
                        .color(k.c.text_faint),
                ),
        );
    }
    col()
        .w_full()
        .grow(1.0)
        .padding(16.0)
        .gap(8.0)
        .scroll(rune::ScrollSpec::default())
        .child(section_label("RUNNING", k))
        .child(running)
        .child(el().h(8.0))
        .child(section_label("RECENT", k))
        .child(recent)
}

fn section_label(name: &'static str, k: &Kit) -> El {
    text(name)
        .font(rune::TextStyle::new(11.0, 600.0).tracking(0.6))
        .color(k.c.text_faint)
}

fn empty_view(title: &'static str, body: &'static str, k: &Kit) -> El {
    col()
        .w_full()
        .grow(1.0)
        .center()
        .gap(6.0)
        .child(text(title).font(k.ty.ui_medium).color(k.c.text_base))
        .child(text(body).font(k.ty.ui).color(k.c.text_muted))
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let k = theme::kit(cx.system_dark());
    let main = col()
        .grow(1.0)
        .h_full()
        .min_h(0.0)
        .fill(k.c.bg_base)
        .child(strip(s, k))
        .child(match s.view {
            View::Overview => board(s, k),
            View::Projects => empty_view(
                "No projects yet",
                "Folders you add here become the file roots the agent works in.",
                k,
            ),
            View::Settings => empty_view(
                "Settings",
                "Tunnel, autostart and paths land here next.",
                k,
            ),
        });
    rune_kit::root(
        col()
            .w_full()
            .h_full()
            .fill(k.c.bg_base)
            .child(titlebar(s, k, cx))
            .child(
                row()
                    .grow(1.0)
                    .w_full()
                    .child(el().w(240.0).h_full().child(nav(s, k)))
                    .child(main),
            ),
        [],
    )
}

fn main() {
    // macOS builds the GPU device on a thread while AppKit starts; elsewhere
    // this is a no-op. Either way it must run before the window exists.
    rune::prewarm_gpu();
    App::new(AppSpec::<State> {
        scenes: &[
            ("idle", |s| {
                for call in &mut s.calls {
                    if call.status == CallStatus::Running {
                        call.status = CallStatus::Ok;
                    }
                }
            }),
            ("empty", |s| {
                s.calls.clear();
                s.link = None;
                s.sessions = 0;
            }),
            ("failed", |s| {
                if let Some(call) = s.calls.iter_mut().find(|c| c.status == CallStatus::Ok) {
                    call.status = CallStatus::Failed;
                    call.result = "error: no such file or directory";
                }
            }),
            ("projects", |s| s.view = View::Projects),
            ("settings", |s| s.view = View::Settings),
            ("many", |s| {
                s.servers = vec![
                    Server { name: "core", tools: 5, note: "5 tools · idle" },
                    Server { name: "playwright", tools: 1, note: "1 tool · idle" },
                    Server { name: "postgres", tools: 4, note: "4 tools · idle" },
                    Server { name: "fetch", tools: 2, note: "2 tools · idle" },
                    Server { name: "filesystem", tools: 8, note: "8 tools · idle" },
                    Server { name: "github", tools: 12, note: "12 tools · idle" },
                ];
            }),
        ],
        fonts: theme::FONTS,
        families: theme::FAMILIES,
        ..AppSpec::new("bionichat", (1280.0, 720.0), State::default, view)
    })
    .titlebar(Titlebar::new(TITLEBAR))
    .run();
}
