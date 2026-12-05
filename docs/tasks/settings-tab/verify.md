# Settings tab — live verification (orchestrator)

Run on the live window, `DISPLAY=:0`, debug binary, 1280x720.

## Gates, my own run

| command | exit |
|---|---|
| `cargo test -p bionichat-core` | 0 — 98 passed |
| `cargo test -p bionichat` | 0 — 23 unit + 1 ergonomics (24 scenes) |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 |
| `cargo build -p bionichat` | 0 |

## Every page, on screen

| page | what the window shows |
|---|---|
| Timeline | rail item lit, 5 preset stops, active description, Shell / Edits / Other tools with Separate·Grouped·Hidden, expand switches on shell+edits, Wrap code blocks |
| Appearance | Reduce motion, Sidebar starts folded |
| Servers | `core` with path and `built-in`, one row per tool (`bash`, `edit`, `write`), Allow·Block, caption "Approval prompts are not built yet, so a call is either allowed or refused." |
| Connection | heading "Connection", address with green dot, port 8787, sessions 4, Copy link |
| About | Name, Version 0.1.0, Build target linux · x86_64, Licence AGPL-3.0-or-later, Repository |

Licence checked against the manifest: `crates/bionichat/Cargo.toml:6` says
`AGPL-3.0-or-later` and `LICENSE` exists. Not invented.

## Persistence, from the real UI

1. Toggled Reduce motion in the window → `prefs.json` appeared with
   `"reduce_motion": true`.
2. Picked **Messages only** on Timeline → `prefs.json` `detail: "text-only"`,
   every activity `hidden`; the session pane read
   "These calls are hidden by Timeline detail." with 22 calls still counted.
3. Picked **Everything** again → `detail: "everything"`, shell `separate` +
   `expanded: true`; the session pane drew every console and the file card again.

## The policy bug, proven fixed end to end

Before: `app::prepare` wrote `Allow` over `core__bash|write|edit` on every
launch, so Block reverted.

1. Clicked **Block** on `bash` →
   `registry.json: {"core__bash":"deny", ...}`.
2. Stopped and restarted `bionichat-dev`.
3. `registry.json` still `{"core__bash":"deny", ...}` and the window drew Block
   selected (crop `/tmp/opencode/servers-after-restart.png`).
4. Clicked Allow again → `{"core__bash":"allow", ...}`.

## Defects found after the builder's first round (all fixed)

1. Stored policy overwritten at launch.
2. Ergonomics Hick check counted `selected`, a field the tree never writes → the
   check could never fail. Now counts nav `role=tab` and each segmented
   control's `role=radio` stops, limit 7.
3. Servers page empty on a live machine while the registry already knew 3 tools.
4. Connection heading said "Public link".
5. Ask offered with no approval prompt to answer it → dropped, with a caption.

## Not verified here

- Windows: the zip on the PC predates the settings tab; it needs a rebuild and a
  real run on Windows.
- Preferences survive only in `prefs.json`; nothing migrates an older file
  because there was none.
