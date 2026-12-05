//! bionichat: the Rune window.
//!
//! This file is the entry point only: the module map, the hub handle the
//! panes share, the poll that fills the window from the hub, and the app
//! itself. The layout lives in `window`, the panes in `sidebar`,
//! `session_view`, `projects` and `settings`, and the state they read in
//! `state`.
//!
//! Colours, type and components come from `rune-theme-opencode` (which is
//! `@opencode/ui`'s token set as data) and `rune-kit`, so this window measures
//! like OpenCode Desktop. Nothing here is a hand-picked hex.

// A release build is a window, not a program: without this Windows opens a
// console behind the app. Debug keeps the console so its diagnostics stay
// visible.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

mod project_picker;
mod projects;
mod session_view;
mod settings;
mod sidebar;
mod state;
mod web;
mod window;
mod window_shape;

use rune::{App, AppHandle, AppSpec, Titlebar, WindowOptions};
use rune_theme_opencode as theme;

use crate::state::{HUB, RUNTIME, TUNNEL, State};

/// A poll is enough here: the eye cannot read faster than 400 ms, and a poll
/// cannot desynchronise the way an event queue can. The window is a client of
/// its own hub — a click on a session must reach the same store it reads.
fn feed(handle: AppHandle<State>) {
    // Two paths, on purpose: the working directory is where this launch's
    // project lives (and where skills are read from), the file root is the one
    // base every relative path in every tool resolves against.
    let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    let root = bionichat_core::app::file_root(&cwd);
    // The tunnel host changes every run, so it is an env var, not a literal:
    // without it the hub has no https URL to hang the logo on.
    let public = std::env::var("BIONICHAT_PUBLIC_URL").ok();
    let prepared = match bionichat_core::app::prepare(root.clone(), cwd, 8787, public) {
        Ok(prepared) => prepared,
        Err(error) => {
            eprintln!("bionichat: hub not started: {error}");
            return;
        }
    };
    let hub = prepared.hub.clone();
    let _ = HUB.set(hub.clone());
    let runtime = match tokio::runtime::Runtime::new() {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("bionichat: no tokio runtime: {error}");
            return;
        }
    };
    runtime.block_on(async move {
        // The Address row's toggle needs a handle to this runtime; a press runs
        // on the UI thread, which cannot await.
        let _ = RUNTIME.set(tokio::runtime::Handle::current());
        let serving = hub.clone();
        tokio::spawn(async move {
            if let Err(error) = serving.serve().await {
                eprintln!("bionichat: hub stopped: {error}");
            }
        });
        // Ask every server for its tools once, so Settings › Tools lists what a
        // server actually has instead of only the policies already written. The
        // listing is what the hub caches; without this it stays empty until a
        // client happens to call `tools/list`.
        let warming = hub.clone();
        tokio::spawn(async move {
            let _ = warming.tools_union().await;
        });
        // No link on the command line: mint one, once. The manager is owned by
        // the TUNNEL static from here on, so start and stop are both reachable
        // from Settings without a restart.
        if std::env::var_os("BIONICHAT_PUBLIC_URL").is_none() {
            match bionichat_core::app::tunnel_log() {
                Ok(log) => {
                    let manager =
                        std::sync::Arc::new(bionichat_core::tunnel::TunnelManager::new(log));
                    let _ = TUNNEL.set(manager.clone());
                    let hub = hub.clone();
                    tokio::spawn(async move {
                        let info = manager.start(8787).await;
                        match info.public_url {
                            Some(url) => hub.set_public_url(Some(url)),
                            None => eprintln!(
                                "bionichat: tunnel: {}",
                                info.error.as_deref().unwrap_or("no public URL")
                            ),
                        }
                    });
                }
                Err(error) => eprintln!("bionichat: tunnel: {error}"),
            }
        }
        // A finished update leaves its download behind; `previous/` stays, as
        // the way back.
        if let Ok(state) = bionichat_core::app::state_dir() {
            bionichat_core::update::sweep(&state);
        }
        let mut seen = String::new();
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
            // The swap is already on disk: this is the process exiting so the
            // new image can start. Rune's relaunch waits for this one to go,
            // so the new process never fights it for the port or the tunnel.
            if crate::state::update::restart_requested() {
                handle.relaunch();
                return;
            }
            // The window is the only thing that writes the dead-secret row: a
            // headless run keeps the count and writes nothing (REQ-07).
            hub.flush_wrong_secret();
            let polled = crate::state::Polled {
                entries: hub.activity(),
                visits: hub.visits(),
                projects: hub.projects(),
                project_error: hub.project_error(),
                busy: hub.busy_sessions(),
                link: hub.public_url(),
                servers: crate::state::ServerInfo::all(&hub),
                grants: hub.oauth_grants(),
                require_auth: hub.require_auth(),
                update: crate::state::update::view(),
            };
            let stamp = stamp(&polled);
            if stamp == seen {
                continue;
            }
            seen = stamp;
            handle.update(move |state, _| state.apply(polled));
        }
    });
}

/// Everything a repaint depends on. The secret enters as a fingerprint, never as
/// itself: a rotation has to repaint the masked row, and a stamp must stay safe
/// to print.
fn stamp(polled: &crate::state::Polled) -> String {
    use crate::state::Polled;
    let Polled {
        entries,
        visits,
        projects,
        project_error,
        busy,
        link,
        servers,
        grants,
        require_auth,
        update,
    } = polled;
    format!(
        "{}:{}:{}:{}:{}:{}:{:?}:{}:{}:{}:{}",
        entries.len(),
        entries.first().map(|e| e.time.clone()).unwrap_or_default(),
        entries.first().map(|e| e.duration_ms).unwrap_or_default(),
        visits
            .iter()
            .map(|v| format!("{}:{}:{:?}:{}", v.sid, v.calls, v.project, v.hidden))
            .collect::<Vec<_>>()
            .join(","),
        // The paths themselves, not their count: an add and a remove that leave
        // the same number must still repaint the list.
        projects.join(","),
        project_error.as_deref().unwrap_or_default(),
        busy.join(","),
        link.as_deref().unwrap_or_default(),
        // Every server, its transport, its tools and their decisions: a policy
        // written in Settings must reach the page that wrote it.
        servers
            .iter()
            .map(crate::state::ServerInfo::stamp)
            .collect::<Vec<_>>()
            .join("|"),
        // A revoke or a grant issue has to reach the list that drew it.
        grants
            .iter()
            .map(|grant| format!("{}:{}:{}", grant.family, grant.client, grant.scopes.len()))
            .collect::<Vec<_>>()
            .join(","),
        require_auth,
    ) + &format!(
        ":{}:{}:{}",
        update.stage.label(),
        update.detail,
        update.version
    )
}

/// Exit code 0 only when this build **is** the feed's version afterwards.
fn update_from_cli(feed: Option<&str>) -> i32 {
    let feed = feed
        .map(str::to_string)
        .or_else(|| std::env::var("BIONICHAT_UPDATE_FEED").ok())
        .unwrap_or_else(|| bionichat_core::update::DEFAULT_FEED.to_string());
    let current = env!("CARGO_PKG_VERSION");
    let runtime = match tokio::runtime::Runtime::new() {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("update: no runtime: {error}");
            return 1;
        }
    };
    let release = match runtime.block_on(bionichat_core::update::check(&feed, current)) {
        Ok(Some(release)) => release,
        Ok(None) => {
            println!("update: {current} is the newest build");
            return 0;
        }
        Err(error) => {
            eprintln!("update: {error}");
            return 1;
        }
    };
    println!("update: {} is available", release.manifest.version);
    let state = match bionichat_core::app::state_dir() {
        Ok(state) => state,
        Err(error) => {
            eprintln!("update: {error}");
            return 1;
        }
    };
    let staged = match runtime.block_on(bionichat_core::update::stage(&release, &state)) {
        Ok(exe) => exe,
        Err(error) => {
            eprintln!("update: {error}");
            return 1;
        }
    };
    match bionichat_core::update::replace_running(&staged, &state) {
        Ok(()) => {
            println!(
                "update: {} is in place — start the app again",
                release.manifest.version
            );
            0
        }
        Err(error) => {
            eprintln!("update: {error}");
            1
        }
    }
}

fn main() {
    // `--mcp-core` makes this executable the built-in tool server. The hub
    // spawns it as a child with this flag, so one file serves both the window
    // and the tools — no `core.exe` beside it to drift out of date.
    let argv: Vec<String> = std::env::args().skip(1).collect();
    // One line, machine-read: the updater runs the staged build and requires
    // the version it names to equal the manifest's, so a release that ships the
    // wrong archive is caught before it is installed.
    if argv.first().map(String::as_str) == Some("--version") {
        println!("bionichat {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    // `--update [feed]`: the same three steps the About button runs, without a
    // window — check, download and verify, then swap the running build. Useful
    // on a machine nobody is sitting at, and it is how the update path is
    // proven end to end without a click.
    if argv.first().map(String::as_str) == Some("--update") {
        std::process::exit(update_from_cli(argv.get(1).map(String::as_str)));
    }
    if argv.first().map(String::as_str) == Some("--mcp-core") {
        let code = match bionichat_core::mcp_core::config_from(&argv[1..]) {
            Ok((root, skills)) => match tokio::runtime::Runtime::new() {
                Ok(runtime) => match runtime.block_on(bionichat_core::mcp_core::serve(root, skills)) {
                    Ok(()) => 0,
                    Err(error) => {
                        eprintln!("bionichat: {error}");
                        1
                    }
                },
                Err(error) => {
                    eprintln!("bionichat: no runtime for --mcp-core: {error}");
                    1
                }
            },
            Err(error) => {
                eprintln!("bionichat: {error}");
                1
            }
        };
        std::process::exit(code);
    }
    // A `--tree` render measures one scene: the fixed picture `AppSpec` built.
    // Starting the hub there would let the operator's live sessions overwrite
    // it mid-run, so the same layout check passed or failed on how many visits
    // the machine happened to have. The live window still starts the hub, and
    // opens with the prefs it remembers; a scene keeps the shipped defaults.
    let measuring = std::env::args().any(|arg| arg == "--tree");
    // One window, one hub, one set of state files. A second launch hands its
    // arguments to the first and exits; a launch that arrives while the app is
    // restarting starts it again instead of being lost. Not for `--tree`: a
    // measuring render draws no window and takes no claim, so the scene gates
    // can run beside the app instead of being shut out by it — which is what
    // the suites' parallel binaries would do to each other.
    if !measuring && !rune::single_instance("com.youssefvdel.bionichat") {
        return;
    }
    // The app's own icon: the taskbar's on Windows, the title bar's and switcher's on Linux.
    // A window without an icon is still a window, so a failure here is dropped rather than
    // allowed to stop one.
    let _ = rune::set_app_icon(include_bytes!("../../../assets/logo/bionichat-256.png").to_vec());
    rune::prewarm_gpu();
    let opening: fn() -> State = if measuring {
        State::default
    } else {
        state::startup
    };
    let app = App::new(AppSpec::<State> {
        scenes: state::scenes(),
        fonts: theme::FONTS,
        families: theme::FAMILIES,
        // The web pane's host is made on the Web toggle's first press; this
        // only hands the frame loop its wake and drain, so no engine exists at
        // launch.
        setup: Some(web::setup),
        poll: Some(web::poll),
        ..AppSpec::new("bionichat", (1280.0, 720.0), opening, window::view)
    })
    // A frameless window: the band above is the app's own, so no OS frame and
    // no OS caption buttons. `controls(false)` keeps Rune from drawing a second
    // set on Windows. Transparency is what lets the base surface's rounded
    // corners show the desktop through them instead of a square cut-out.
    .window_options(WindowOptions {
        borderless: true,
        transparent: true,
        ..Default::default()
    })
    .titlebar(Titlebar::new(state::TITLEBAR).controls(false));
    // A rounded window on Linux, where the transparent path can be unavailable:
    // the same radius `window::view` rounds the base surface to.
    window_shape::follow_corners(8);
    let handle = app.handle();
    if !measuring {
        std::thread::spawn(move || feed(handle));
    }
    app.run();
}
