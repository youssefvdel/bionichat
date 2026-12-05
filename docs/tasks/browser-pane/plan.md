# Browser pane in the session

Status: spike · 2026-12-05 · owner: local agent

## Goal

Every bionichat session is a split: the **web chat** on one side, the **tool
calls** on the other. The user watches the model type and the tools run in one
window, without a second browser and without a browser automation bridge.

## Why now

The MCP Events route needs a Work chat and pushes a webhook into the account.
The browser route needs the agent to post as the user. Neither shows the chat
and the tools together, which is what the user asked for. The reference app
(OpenCode Rune) already embeds a browser; the client for it compiles against
the same Rune rev this app can move to.

## Non-goals

- Not a general browser: one web chat per session, an address field, back and
  forward.
- Not automation: the agent does not type into the page in phase 1-3. Reading
  through CDP is phase 4, and only with the user's word.
- Not a replacement for the YAML handoff: the file channel is the durable
  record and stays.

## Verified facts (2026-12-05)

| fact | evidence |
|---|---|
| bionichat compiles on Rune `0fe180b4` (the rev OpenCode Rune uses) | `cargo check -p bionichat`: exit 0, 0 errors |
| the bump passes the whole suite | core 201, app 36+1, bash 8, fs 11, clippy clean, size 0 (2026-12-05) |
| `browser-pane` + `engine` resolves against bionichat | `cargo check -p bionichat`: exit 0, 0 errors (spike worktree) |
| bionichat's current pin is `4918969` | `Cargo.toml:27` |
| OpenCode Rune's pin is `0fe180b4` | `~/Projects/opencode-rune/Cargo.toml:79` |
| `browser-pane` is a pure-Rust Rune client for the CEF sidecar | `crates/browser-pane/src/lib.rs` |
| it renders into Rune's `NativeSurface`: D3D shared textures on Windows, dmabuf on Linux, IOSurface on macOS | `lib.rs:9-13` |
| input is forwarded: `embed_resize`, `embed_mouse_move/button/wheel`, `embed_key`, `embed_ime` | `crates/browser-pane/src/surface.rs` |
| the engine is already installed on the PC, 5 builds | `…\co.anomaly.opencode\browser-engine\156.0.26.{23,25,26,29,30}\OpenCode Browser Engine\` |
| engine fetch fallback exists | `source.rs`: `https://anoma.ly/release/opencode-rune/browser-engine/stable.json` |
| socket and profile can be redirected per app | `OPENCODE_BROWSER_SOCKET`, `OPENCODE_BROWSER_PROFILE` |
| usage loop is three calls | `examples/load_timing.rs`: `BrowserHost::new()`, `open_tab(url)`, `host.poll()` per frame |

## The engine installs itself

`%LOCALAPPDATA%\co.anomaly.opencode\browser-engine\<version>\` is a **shared
cache**, not a dependency on OpenCode (installer.rs:329: "shared by every app
that shows a browser pane"). A machine that never installed OpenCode starts
with an empty cache and `browser-pane` fetches the engine on demand: resumable,
sha256-checked, Authenticode-checked against the publisher, unpacked once per
version. The PC has it only because OpenCode Rune is installed here.

Measured today from the live index (`anoma.ly/release/opencode-rune/
browser-engine/stable.json`, engine `156.0.26-36`):

| platform | CEF archive | wrapper |
|---|---|---|
| **windows-x64** | **144.5 MB** | 3.5 MB |
| linux-x64 | 133.1 MB | 1.9 MB |
| macos-arm64 | 129.8 MB | 2.9 MB |

So first use on a clean machine downloads ~148 MB. That is a visible cost, not
a hidden one:

- the **Web** pane, on first open, shows `Downloading 42% · 61 MB of 145 MB`,
  then `Verifying`, then the page — with a Cancel;
- a prefetch after the window settles is allowed, but only after the user has
  opened a session once (no 148 MB pull on a first launch that never asks for a
  browser);
- `scripts/release.sh` bakes `OPENCODE_BROWSER_ENGINE_TRUST` and
  `OPENCODE_BROWSER_CEF_TRUST` to the `sha256:` of the archives it published,
  so a build trusts exact bytes, not whatever the CDN serves that day.

One shared cache means bionichat and OpenCode Rune can install different engine
versions side by side; the installer picks the newest usable one. That is the
intended behavior and it is why the folder is not app-private.

## Decision

**Adopt the newer Rune rev and depend on `browser-pane` (git, `engine`
feature).** The alternative — a second window, or driving Brave over CDP —
does not put the chat and the tools in one window, and reimplements input and
frame transport. Cost accepted: a CEF sidecar process (~150-300 MB) and a
Rune rev bump that compiles today with no changes.

## Steps

1. **Rev bump** in the main tree: `rune` → `0fe180b4`. Check: `cargo test -p
   bionichat`, `cargo test -p bionichat-core`, ergonomics, clippy, size.
2. **Dependency**: `browser-pane` at the same OpenCode rev, `engine` feature.
   Check: `cargo check -p bionichat` with 0 errors.
3. **Host in `State`**: one `BrowserHost`, `set_waker` wired to a repaint,
   `poll()` each frame. Socket and profile under the app's state dir. Check:
   a scene opens `about:blank` and reports `EngineStatus` in the pane.
4. **Pane**: `surface_el` inside a `col` that grows; when the engine is not
   `Ready`, draw a status card instead. Check: a scene draws `example.com`;
   screenshot differs from an empty frame.
5. **Split**: session view becomes two columns with a 1 pt divider and a drag
   handle; width persisted per session in `prefs.json`. Check: ergonomics test
   passes at 1280x720; the handle is at least 24 pt.
6. **Tab per session**: switching a session shows its tab; a closed session
   closes its tab; the URL is remembered. Check: two sessions, two URLs.
7. **ChatGPT**: the profile is the app's own; the user signs in once in the
   pane; cookies persist. Check: the pane shows the chat after a restart.
8. **Phase 4 (separate decision)**: CDP read of the page so an agent can read
   the chat without a browser tool.

## Risks

| risk | owner | check |
|---|---|---|
| Rune bump breaks the scene at runtime though it compiles | local agent | ergonomics + screenshots on the PC |
| engine socket collides with OpenCode's browser | local agent | set both env vars to the app's state dir in `main` |
| a second CEF is too heavy on 16 GB | local agent | measure RSS of thread + engine; report before enabling by default |
| Windows D3D path untested on Linux | local agent | prove on the PC, not only here |
| a page the user did not choose loads | local agent | the pane opens one URL per session, chosen by the user |

## Kill criteria

- The Rune bump fails tests or the scene that the ergonomics suite walks.
- The pane cannot receive keyboard input on Windows.
- Engine RSS pushes the machine under 1 GB free.
