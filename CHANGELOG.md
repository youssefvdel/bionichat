# Changelog

## [0.1.4] - 2026-12-05

### Changed

- The Web toggle now carries its state in its accessible name (`Web pane, on` /
  `Web pane, off`), not only in the button's fill, so a reader who cannot see the
  colour still knows whether the pane is open.

### Fixed

- Deleting a session drops its web pane: the tab closes and its remembered page
  leaves `prefs.json`. The pane map is now rebuilt from the live sessions on
  every save instead of merged into, so no entry can outlive the session.
- Tests now cover every engine status the pane can show — `Unchecked`,
  `Installed`, `Connecting`, `Verifying`, `Paused` (with its reason) and
  `Unsupported` — plus the pane removal that a deleted session owes. Two
  mutations (Verifying drawn as Starting; the removal deleted) were run against
  them and both went red before the code was restored.


Every user-visible change, newest first. Format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow
[Semantic Versioning](https://semver.org/).

## [0.1.3] - 2026-12-05

### Added

- A session can open a **web pane** beside its tool calls. The Web toggle in the
  session header opens one tab at `https://chatgpt.com/` (the URL is remembered
  per session) and draws it with the OpenCode Browser Engine through
  `browser-pane` on a Rune `NativeSurface`. Web starts closed, so the layout is
  the one that shipped until it is asked for.
- The pane draws the engine's own lifecycle instead of a blank box: download
  progress with a Dismiss that releases the card (the download keeps going), a
  verifying card, the download size before it starts, and a failure with the
  engine's reason and a Retry. The engine is fetched only when Web is first
  opened; nothing of it runs at launch.

## [0.1.2] - 2026-12-05

### Added

- A call is on screen **while it runs**. The hub puts a `running` row in the
  feed the moment the call starts; the window polls every 400 ms and draws the
  row with its command or path and a muted `running`. The finished result
  replaces that row and keeps its id, so the card does not jump.
- `handoff/`: a YAML channel between the web chat and the local agent —
  `inbox/`, `outbox/`, one topic per file, read with `bun scripts/handoff.ts`.

## [0.1.1] - 2026-12-05

A patch bump for every change; a minor bump when the change is large or
breaking (`0.1.x` → `0.2.0`). The version lives once, in
`[workspace.package]` of `Cargo.toml`, and every crate inherits it.

### Added

- `system_info` describes the machine: OS and version, kernel, hostname, CPUs,
  memory, uptime, and every drive with its size, free space and used percent.
- The hub's `initialize` instructions open with that machine summary and carry
  the project's `AGENTS.md`, capped at 12 KB.
- Background jobs: `bash` with `background: true` returns a job id at once;
  `{"job": id}` reports state, exit code, log path, size and the output tail;
  `{"job": id, "kill": true}` cancels it. A long log is read with `read`.

### Changed

- **The app is Rune now.** Tauri, the CEF runtime, React, Vite and the whole
  JavaScript build are gone. One Rust workspace, one shell: `crates/bionichat`
  draws with Rune on the GPU and takes its colours, components and fonts from
  `rune-theme-opencode`, which is `@opencode/ui`'s own token set.
- `apps/desktop` became `crates/bionichat` and joined the main workspace, so
  there is one `Cargo.lock` and one `target/`.
- Settings moved into `bionichat-core`, so a window and a headless run read the
  same file.
- CI builds and tests Rust only (`check.yml`); the Tauri workflow is gone.
- Every user-visible path is plain: the `\\?\` verbatim prefix from
  `canonicalize()` is stripped in the projects list, the folder picker and each
  session's project, and stored files are repaired on load.

### Added

- `docs/UI-MATH.md`: contrast, target sizes, Fitts and the frame budget, all
  measured, with the commands that reproduce them.
- `crates/bionichat/tests/ergonomics.rs`: fails `cargo test` when a rendered
  target is under 24 × 24 pt or a text colour drops below its WCAG ratio.

### Fixed

- `bash` handed the tool server's own stdin (the MCP pipe) to the child. A
  program that reads stdin never saw end-of-file: `git --version` took 15 s and
  timed out. The child now gets a null stdin.
- A call past its timeout is killed **and** reaped; the old message said
  "process killed" while the process kept running.
- Background jobs on Windows never ran: the wrapper used `{ }` and `$?`, which
  `cmd.exe` does not have, and the exit file held the literal `$?`. The command
  now lives in a script file and a wrapper records `%ERRORLEVEL%`.
- Job ids could repeat within one millisecond, so two jobs shared a log.
- Output truncation past 8 KB panicked on a multi-byte character (an Arabic
  path or test name).

### Removed

- `src-tauri/`, `src/`, `dist/`, `scripts/*.mjs`, `package.json`, `bun.lock`,
  `vite.config.ts`, `tsconfig.json`, and the Tauri platform notes.

## [0.1.0] - 2026-11-25

First release. Linux and Windows 11 proven; macOS builds in CI but is untested
by hand.

### Added

- Local MCP hub over `POST /mcp`, one endpoint for every connected chat:
  `initialize` with a server description that names the user's own PC, tool
  listing, tool calls, sessions, and `-32602` for unknown tools.
- Built-in tools: `core_read` (numbered text, images as image blocks,
  PDF/docx/xlsx as text, 8 MB image and 32 MB document limits), `core_write`,
  `core_edit` (exact match, `replaceAll`), `core_bash` (real shell, `cmd /C`
  on Windows, `$HOME` default), `core_skill` (`.agents/skills/<name>/SKILL.md`).
- Any extra MCP server can be added in Anthropic's `mcpServers` JSON shape and
  removed again; tools are namespaced `<server>_<tool>` and listings are
  cached so a slow server never stalls a chat.
- Public link without an account: bundled OpenTunnel helper (vendored, MIT)
  gives a stable `https://<id>.opentunnel.xyz/mcp` per machine; Start, Copy,
  Stop and Revoke from the app, and the helper dies with the app.
- Dashboard: Overview with a live map (hub → server → tool, lit while a call
  runs) and a live calls rail; Projects as folder cards with an in-app folder
  picker; Settings for the link, servers, per-tool Allow/Ask/Deny, and the
  files the app keeps.
- Every tool result ends with a `[server time …]` stamp in local time and UTC
  so the model knows when it acted.
- Full tool-result previews in the rail: shell commands with output, reads with
  numbered lines, writes and edits with their path.
- One-folder packages: `bun run package` builds a zip that carries the app,
  the tool servers, the tunnel helper and Chromium's runtime. Unzip and run.

### Fixed

- Windows shell: quoted commands reached `cmd.exe` mangled; the raw command is
  now passed through, and the conformance suite asserts exit codes.
- The public endpoint is shown and copied with `/mcp`, not the bare host.
- Embedded frontend: the UI is compiled into the binary, so release builds
  touch the Tauri build script after a UI change instead of shipping the
  previous screen.
- Package script: a CEF runtime directory is matched by name, never by a stray
  `libcef.dll` inside cargo's build tree; staging moved out of `dist/`.
- Built-in tool servers follow the binary beside the running app, so a fresh
  unzip cannot spawn an older `fs.exe`.
- `.docx` tables keep their tabs (`<w:tab/>` is an empty XML element).
- Excel workbooks stop at the text clamp instead of materialising every cell.
- The packaged Linux app aborted on first launch ("SUID sandbox helper binary
  was found, but is not configured correctly"): a zip cannot carry a setuid
  helper, so the app now detects that and starts Chromium with `--no-sandbox`,
  logging one warning. `SECURITY.md` says how to restore the sandbox.

### Security

- The public link is the trust boundary: anyone holding it can call the tools.
  Deny per tool, Revoke the link, or Stop the tunnel from Settings. The link is
  unlisted but not secret, and stopping the app closes the door.
