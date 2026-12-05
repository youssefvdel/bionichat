//! Settings › About: what this build is, and how it becomes the next one.
//!
//! Name, version and licence come from the crate's own manifest, and the build
//! target from the compiler that produced this binary, so none of it can say
//! something the build does not. The version row is what the measurement run
//! compares against `cargo pkgid`.
//!
//! The update rows are the only place the app talks to the network on its own,
//! and only on a press: no check on launch, no download without asking.

use rune::{El, col, row, text};
use rune_kit::{Button, ControlSize, Kit};

use super::value;
use super::widgets;
use crate::state::update::{self, Stage};
use crate::state::State;

/// The repository this build came from, as the manifest records it.
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

pub(crate) fn about(s: &State, k: &Kit) -> El {
    let rows = vec![
        widgets::setting(k, "name", "Name", "", value(k, "bionichat")),
        widgets::setting(
            k,
            "version",
            "Version",
            "",
            value(k, env!("CARGO_PKG_VERSION")).key("about-version"),
        ),
        widgets::setting(
            k,
            "build",
            "Build target",
            "",
            value(
                k,
                format!("{} · {}", std::env::consts::OS, std::env::consts::ARCH),
            ),
        ),
        widgets::setting(
            k,
            "license",
            "Licence",
            "",
            value(k, env!("CARGO_PKG_LICENSE")),
        ),
        widgets::setting(
            k,
            "repository",
            "Repository",
            "",
            value(k, REPOSITORY)
                .key("about-repository")
                .role("link")
                .label(REPOSITORY)
                .focusable(true)
                .padding(2.0)
                .href(REPOSITORY),
        ),
    ];
    let mut page = col()
        .w_full()
        .gap(24.0)
        .child(widgets::section(
            k,
            "about-section",
            "About",
            widgets::list(k, "about-list", rows),
        ))
        .child(widgets::section(
            k,
            "update-section",
            "Updates",
            widgets::list(k, "update-list", update_rows(s, k)),
        ));
    // A release build has no console, so a failure here is the only place the
    // user can read why the link or the tools are not working.
    if let Some(error) = &s.tunnel_error {
        page = page.child(widgets::section(
            k,
            "problem-section",
            "Last problem",
            widgets::list(
                k,
                "problem-list",
                vec![widgets::setting(
                    k,
                    "tunnel-error",
                    "Public link",
                    error,
                    value(k, "—"),
                )],
            ),
        ));
    }
    page
}

/// The update card: what the feed said, and the one button that can act on it.
fn update_rows(s: &State, k: &Kit) -> Vec<El> {
    let view = &s.update;
    let detail = if view.detail.is_empty() {
        format!("This build is {}.", update::current())
    } else {
        view.detail.clone()
    };

    let control = row()
        .key("update-actions")
        .gap(8.0)
        .justify_end()
        .child(match view.stage {
            // A press that cannot do anything is not offered as a button: the
            // row says what it is doing instead.
            Stage::Checking => Button::new("Checking…")
                .control_size(ControlSize::Regular)
                .disabled(true)
                .build(k),
            Stage::Downloading => Button::new("Downloading…")
                .control_size(ControlSize::Regular)
                .disabled(true)
                .build(k),
            Stage::Available => Button::new("Download")
                .control_size(ControlSize::Regular)
                .on_press(|_: &mut State| update::install())
                .build(k),
            Stage::Ready => {
                // A tool call in flight is a file being written or a shell
                // running; a restart kills it. The button says why instead.
                let blocked = !s.busy.is_empty() || view.restarting;
                Button::new("Restart and update")
                    .control_size(ControlSize::Regular)
                    .disabled(blocked)
                    .help(if blocked {
                        "A session is running a tool call. Wait for it to finish, then restart."
                    } else {
                        "Replace this build and start it again"
                    })
                    .on_press(|_: &mut State| {
                        if let Err(error) = update::apply_and_restart() {
                            update::fail(error);
                        }
                    })
                    .build(k)
            }
            Stage::Idle | Stage::Failed => Button::new("Check for updates")
                .control_size(ControlSize::Regular)
                .on_press(|_: &mut State| update::check())
                .build(k),
        });

    let mut rows = vec![widgets::setting(
        k,
        "update",
        "Version check",
        &detail,
        control,
    )];
    if !s.busy.is_empty() && view.stage == Stage::Ready {
        rows.push(widgets::setting(
            k,
            "update-busy",
            "Wait for the tools",
            &format!("{} session(s) running a tool call.", s.busy.len()),
            text("").key("update-busy-spacer"),
        ));
    }
    rows
}
