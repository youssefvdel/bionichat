# bionichat

[![check](https://github.com/youssefvdel/bionichat/actions/workflows/check.yml/badge.svg)](https://github.com/youssefvdel/bionichat/actions/workflows/check.yml)
[![license](https://img.shields.io/badge/license-AGPL--3.0-4c9dff)](LICENSE)
[![version](https://img.shields.io/badge/version-0.1.0-4c9dff)](CHANGELOG.md)

Your own PC, from any chat. bionichat runs a small hub on your machine and
gives a web AI your files, your shell and your skills, over plain MCP. Nothing
is installed in the cloud: the chat calls a public link, the link reaches your
PC.

One Rust workspace, one UI toolkit — [Rune](https://github.com/anomalyco/rune),
the GPU renderer the OpenCode desktop app is built on. No browser runtime, no
web view, no JavaScript.

![Overview: the public link, running and recent calls, servers](docs/screenshot.png)

## Layout

| path | what |
|---|---|
| `crates/bionichat-core` | hub, MCP client, policy, registry, tunnel, settings — no windowing |
| `crates/bionichat` | the Rune window and the whole install (`bionichat.exe`; `--mcp-core` is its built-in tool server) |
| `tools/core` | the built-in MCP server as a standalone binary, for the hub's tests |
| `tools/fs`, `tools/bash`, `tools/skill` | libraries behind that server |
| `tools/tunnel` | an optional CLI to revoke the public link; the app runs the tunnel in-process |
| `vendor/opentunnel` | the tunnel library it links |
| `docs/` | specs, the handoff, and `UI-MATH.md` (the measured numbers) |

`bionichat-core` never links a window toolkit, which is why it tests in under a
second and runs on a bare CI runner.

## Build and run

Rust 1.95 or newer. Rune is pinned to one `dev` rev in `Cargo.toml`; bump it
deliberately.

```sh
cargo run -p bionichat          # the window (needs a display)
cargo test -p bionichat-core    # the hub, no GPU needed
cargo test -p bionichat         # the UI's measurable promises
```

### Headless — how the UI is checked

Every screen can render without a person, to a PNG or to the element tree. This
is the interface an agent uses to verify its own work.

```sh
cargo run -p bionichat -- --snap /tmp/overview.png --scene idle --size 1280x720
cargo run -p bionichat -- --tree /tmp/tree.json  --scene idle
cargo run -p bionichat -- --chrome --snap /tmp/chrome.png --scene idle   # titlebar check
cargo run -p bionichat -- --list-scenes
```

Scenes: `idle`, `failed`, `empty`, `projects`, `settings`, `many`.

`--tree` writes every element with its rect, role, focusability, fill, text
colour and text style. `crates/bionichat/tests/ergonomics.rs` asserts the
WCAG floors against it, so a regression fails `cargo test`.

## Where the state lives

| file | what |
|---|---|
| `~/.local/share/bionichat/registry.json` | servers, transports, per-tool policy |
| `…/settings.json` | tunnel autostart, headless |
| `…/projects.json` | folders the agent may work in |
| `~/.cache/bionichat/jobs/` | detached `core_bash` job logs |

The hub listens on `127.0.0.1:8787` (JSON-RPC over POST, no SSE).

## What works today

- One executable. `bionichat.exe` is the window, the built-in MCP tools
  (`--mcp-core` spawns itself) and the public link, which runs in-process.
- The hub: tool union across servers, per-tool Allow/Deny, the activity feed,
  OAuth 2.1 grants with a styled consent page and PKCE, the OpenTunnel link.
- Settings: Tools (add or remove a server, paste Anthropic-style JSON, see each
  server's tools), Connection (address, clients, revoke), Appearance (colour
  scheme, six themes, motion), Timeline, About.
- Updates: a signed manifest on the `update` branch, a verified download, an
  in-place swap with the previous build kept for a manual restore.
- `176` core tests, `36` window tests and a scene gate that measures every
  screen; `cargo clippy --workspace --all-targets -- -D warnings` is clean.

## What is not done

- No installer. Download the zip, keep the folder, run the exe — that folder is
  the install. Rune's bundler is the eventual answer.
- No Authenticode. Windows shows "Windows protected your PC" on first run;
  choose *More info* → *Run anyway*.
- macOS is untested. `beta` channel and binary deltas are deferred.

## Docs

| file | why read it |
|---|---|
| `docs/HANDOFF.md` | where the next session starts |
| `docs/specs/app-layer.md` | moving app state into core, then into the window |
| `docs/UI-MATH.md` | contrast, target sizes, Fitts, frame budget — measured |
| `docs/specs/core-tools.md` | the `core` server's tools and their contract |
| `PLAN.md` | phase history and decisions |

## Licence

AGPL-3.0-or-later. See `LICENSE` and `NOTICE`.
