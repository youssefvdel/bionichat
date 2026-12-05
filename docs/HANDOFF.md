# Handoff — 2026-11-27

Written after the shell switch. Everything below was verified on this box on
2026-11-27. The tree was clean and remote-synced at `e07a5ca` before that
switch; the switch is the next commit.

## What this is

bionichat is a local MCP hub for one person's own machine: it merges every MCP
server into one endpoint, shows what the agent is doing live, and can publish
the endpoint through a public tunnel so a remote client (Windows PC, phone
agent) can drive the same machine. Public repo `github.com/youssefvdel/bionichat`,
AGPL-3.0-or-later, release `v0.1.0` exists (built from the old Tauri app).

**Tauri, React, Vite and CEF are gone as of this commit.** One Rust workspace,
one UI: Rune, pinned at `4918969f04dce020f63b34e024368a86e5e1857d`. There is no
JS build, no `node_modules`, no `dist/`.

## Layout

| path | what |
|---|---|
| `crates/bionichat-core/` | hub, mcp, policy, registry, tunnel, settings — no windowing |
| `crates/bionichat-core/src/hub.rs` | MCP JSON-RPC, tool union, approvals, activity feed, images |
| `crates/bionichat-core/src/settings.rs` | the settings file, shared with the window |
| `crates/bionichat/src/main.rs` | the whole Rune window |
| `crates/bionichat/tests/ergonomics.rs` | the UI's measured promises |
| `tools/core/` | the built-in MCP server as a standalone binary (tests spawn it) |
| `crates/bionichat-core/src/update/` | signed self-update: check, download, verify, swap |
| `scripts/release.sh`, `scripts/collect.sh` | build + sign + manifest, and moving another machine's artifact in |
| `tools/tunnel/` | optional CLI to revoke the link; the app tunnels in-process |
| `docs/UI-MATH.md` | contrast, target sizes, Fitts, frame budget — measured |
| `docs/specs/app-layer.md` | the plan of record for the next step |

Rune's own source for reading its API: `/tmp/opencode/rune-src` at the pinned
rev (may be gone; clone at the pin). Its `examples/background`,
`examples/live-values` and `examples/settings` are the patterns this app uses.

## Verified state

- `cargo test -p bionichat-core` → **43 passed, 0 failed, ~0.2 s**.
- `cargo test -p bionichat` → **1 passed** (the ergonomics test, 5 scenes).
- `cargo build -p bionichat` clean, one dead-code warning (`CallStatus::Failed`
  is drawn but never produced until failures are real).
- Headless: `--snap` and `--tree` work, 128 elements, first frame 7.78 ms
  against a 16.67 ms budget.
- The single-instance guard in Rune's app: two instances refuse to run, so a
  headless run takes the same slot as a live window. Tests spawn scenes
  sequentially for that reason.
- Debug binary is **816 MB**. Release size is not measured yet.

## The window, honestly

Real: the OpenCode theme (`rune-theme-opencode`), kit components (`rune-kit`),
fonts (Inter + IBM Plex Mono, embedded), the title bar band, the sidebar with
keyboard navigation, the status strip, the Overview board, and the empty
Projects/Settings views.

Fake: **all data**. `State` in `main.rs` holds sample calls and servers. The
hub is not started from the window, and nothing in the window calls the hub.

Deliberately absent: approvals UI, tunnel controls, scrolling into a 50-entry
log (`virtual_rows`), packaging.

## Next step — read this before writing code

`docs/specs/app-layer.md` is the plan. The short version:

1. Move app state out of the deleted shell into `bionichat-core` — settings is
   done; server rows, dashboard, registry hydration (the 3→1 `core` fold) and
   the supervisor remain.
2. Then start the hub in the window: a tokio thread, an `EventSink` that queues
   and calls `AppHandle::wake()`, `poll` draining the queue, and the hub started
   **only when windowed** so `--snap` stays hermetic.

Verified facts that decide that design:

- `bionichat-core` builds as a normal path dependency of the Rune crate, even
  though it belongs to the same workspace now.
- `AppHandle::wake()` is documented for exactly this: a background thread that
  queued work for `poll` to drain (`rune/src/app.rs`).
- The hub emits three events: `approval-requested`, `tool-start`, `tool-activity`.
- `Hub::new(registry_path, port, Some(sink))` returns `Arc<Hub>`; `serve()`
  consumes the `Arc`.
- The real registry at `~/.local/share/bionichat/registry.json` still
  holds the **old three built-ins** (`fs`, `bash`, `skill`). The 3→1 fold exists
  but lives inside the code that was deleted — re-implement it in core before
  the window loads that file, or it will show ghosts.
- Port 8787: a second instance must show the bind error, never retry-loop.

## Traps that cost time

- `target/debug/bionichat` was the **Tauri** binary for a while after
  `src-tauri/` was deleted; it printed "bionichat is already running" and exited
  0. Check the mtime before trusting a headless run.
- Never `pkill -f bionichat`: the pattern matches your own shell. Use
  `ps -eo pid=,comm= | awk '$2 ~ /^bionichat/'`.
- A day-old CEF instance held port 8787. It is gone; check with
  `ss -ltn | grep 8787` before blaming the new app.
- `Sidebar` and other kit shell parts expect to sit in a `SplitView` pane: give
  them an explicit width or they take the whole window.
- `Card` is a **row**; its children stack in an inner column. It is dense at
  ~124 pt tall — fine for one running call, wrong for a log of finished ones.
- Vertical scrolling is `.scroll(ScrollSpec::default())`; every `grow()` column
  between the bounded ancestor and the viewport needs `.min_h(0.0)`, or the
  content grows and nothing scrolls.
- `El` has `.padding(..)`, not `.p(..)`. `Button::size(..)` takes the legacy
  `ButtonSize` enum.
- GUI needs `DISPLAY=:0` and
  `XAUTHORITY=$(ls -d /run/user/1000/selkies-session-*/Xauthority | head -1)`.
- `cargo check` is not enough to believe a headless run: it never links the
  binary. Build, then run.

## Style — where the values come from

Nothing is invented. `rune_theme_opencode::kit(dark)` resolves `@opencode/ui`'s
tokens out of `theme.json`, so the window matches OpenCode Desktop and follows
it when the pin moves. Text is 13/16 (`ui_compact`) and 13/20 (`ui`), captions
11, mono 12. `text-faint` (`#808080`) is the contrast floor at 4.58 : 1 — do not
go fainter for anything read. Panels separate by 1.17 : 1, so they are told
apart by position and spacing, not by edges.
