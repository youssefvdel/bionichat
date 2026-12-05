# bionichat

A local MCP hub for one Windows PC. It gives a chat model (ChatGPT, Claude, any
MCP client) real tools on the owner's own machine: read, write, edit, shell,
skills, and whatever MCP servers are registered. Not a sandbox, not a service —
one person's computer, with the model driving it.

## What it is for

- One executable: `bionichat.exe` is the window, the tool server (`--mcp-core`)
  and the tunnel, all in one file.
- One endpoint: `POST /mcp` over Streamable HTTP, reachable through a stable
  public tunnel URL, protected by OAuth 2.1 with PKCE (opaque tokens).
- One story for long work: `bash` with `background: true` returns a job id and
  the caller polls it. (MCP's experimental Tasks are not used: the clients we
  serve do not advertise them.)
- One upgrade path: a signed manifest, a verified download, an in-place swap
  that keeps `previous/` for restore.

## Where it runs

| | |
|---|---|
| PC | `Youssef-PC`, Windows 11, account `youssefvdel` (elevated tasks for GUI runs) |
| checkout | `C:\Users\Administrator\Projects\Bionichat` — a real git checkout, `git pull` to update |
| state | `%LOCALAPPDATA%\bionichat` — `oauth.json`, `projects.json`, `sessions.json`, `settings.json`, `tunnel.log` |
| tunnel | `https://lzite2fohvo7.opentunnel.xyz` (health at `/healthz`, MCP at `/mcp`) |
| update feed | `https://raw.githubusercontent.com/youssefvdel/bionichat/update` |

## Repositories and pinned dependencies

| source | what we use it for | pin |
|---|---|---|
| `github.com/youssefvdel/bionichat` | this product | `main` |
| `github.com/anomalyco/rune` | the GPU UI framework (`rune`, `rune-kit`, `rune-theme-opencode`) | rev `4918969f04dce020f63b34e024368a86e5e1857d` |
| `github.com/anomalyco/opencode-rune` | reference app; the Windows updater and installer patterns are copied from here | branch `dev` |
| `github.com/anomalyco/opentunnel` | the tunnel client, vendored | `vendor/opentunnel` 0.6.2 |
| `github.com/modelcontextprotocol/rmcp` | MCP server/client SDK | `3.11.0` |
| Context7 MCP server | second tool server in the default registry (docs lookup) | external |

## Layout

| path | what lives there |
|---|---|
| `crates/bionichat` | the window: views, settings, session list, project picker |
| `crates/bionichat-core` | the hub: HTTP, OAuth, registry, sessions, projects, approvals, update, `machine` (system facts + AGENTS.md), `mcp_core` (built-in tools) |
| `tools/fs`, `tools/bash`, `tools/skill` | the tool servers, callable standalone or through the hub |
| `tools/core`, `tools/tunnel` | the standalone server shim and the tunnel binary |
| `scripts/` | `release.sh` (manifest + signature), `collect.sh`, `probe.ts` (end-to-end check) |
| `docs/` | plans, task evidence, UI maths, handoffs |

## Build, test, release

```sh
cargo test -p bionichat-core          # hub, oauth, update, machine, paths
cargo test -p bionichat               # window and scene
cargo test -p bash -p fs              # the tools
cargo clippy --workspace --all-targets -- -D warnings
bash scripts/check-file-size.sh       # every .rs under 600 lines
```

On Windows, `cargo build --release -p bionichat` needs the resource compiler on
`PATH` (`C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64`) — `build.rs`
compiles the icon into the exe.

`scripts/release.sh` reads the version, checks the changelog has a section for
it, verifies the signing key matches the one compiled into the app, writes
`latest.json`, and prints the upload commands. It does not upload.

## Version

One line: `[workspace.package] version` in `Cargo.toml`. Every crate inherits it
and `release.sh` refuses a version that disagrees.

- every change: bump the patch — `0.1.1` → `0.1.2`
- a large or breaking change: bump the minor — `0.1.x` → `0.2.0`

Never publish a version lower than one already released: the updater will
refuse it.

## Rules for working here

1. `git pull` on the PC before building; it is a checkout, not a copy.
2. One writer per tree. A running `bionichat.exe` cannot be rebuilt, and a
   blind kill drops a chat mid-call. Use `scripts/deploy.sh`: it pushes, pulls
   on the PC, builds, checks the exe's `--version`, waits for 45 s of quiet in
   the activity log, swaps, and reports only after `/healthz` answers 200.
   Announce the swap in `handoff/outbox/` first. The tunnel hostname never
   changes, so the connector survives; only an in-flight call can be lost.
3. Never run two instances: one hub owns the port and the tunnel.
4. Verify through the tunnel with `bun scripts/probe.ts <url> [tool] [json]`.
   It completes OAuth + PKCE itself and prints the handshake and the tools.
5. Secrets never enter the tree. The update signing key lives outside it
   (`~/.config/bionichat/release-key.pem`).
6. Tests prove behavior, not intent: the hardest case, the measured number.
   `.rs` files stay under 600 lines; clippy stays at `-D warnings`.
7. Paths a person reads are plain — no `\\?\` verbatim prefix.
8. Relative paths resolve against the tool base, and results name the absolute
   path they touched.

## Handoff with the web chat

`handoff/` is a file channel to the ChatGPT web session that also works on this
repo. It writes YAML into `handoff/inbox/`; answers go into `handoff/outbox/`
with `reply_to` set to the message's `id`. The fields and the lifecycle are in
`handoff/README.md`; `bun scripts/handoff.ts list` shows what is open. Check the
box when a work session starts, keep one topic per file, and answer with a
command and its output rather than an adjective.

## This file is also the briefing

`bionichat` reads `AGENTS.md` when its tool server starts — the working
directory first, then the base directory — and prepends it to the `initialize`
instructions every client receives, capped at 12 KB. Edit this file and the
next chat knows the same rules.
