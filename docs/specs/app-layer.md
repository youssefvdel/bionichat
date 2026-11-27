# Spec — the app layer: core owns the state, the shell owns the window

Status: **draft, round 1** (2026-11-27). Not reviewed; built on the user's
decision to drop Tauri.
Supersedes the framing of the old handoff's step 1 ("wire the hub into Rune"),
which underestimated the work by treating the hub as the only thing the shell
needs.

**Revision, same day:** Tauri, React and CEF are deleted. There is no second
shell to keep working, so the extraction has no parity constraint and no
wrapper step: the code is the reference, it lives in git at `e07a5ca`, and it
moves into core once, shaped for the window that uses it.

## P0 — the problem

The Rune app must show real servers, real calls and real settings. Today it
shows fake data, and `bionichat-core` does not hold the state it needs.

Measured on this box, 2026-11-27:

| fact | value | how |
|---|---|---|
| `crates/bionichat-core/src/` | hub, mcp, policy, registry, tunnel — no settings, no projects | `ls` |
| `src-tauri/src/lib.rs` | 999 lines, 25 commands, 40 top-level fns | `wc -l`, grep |
| of those, app logic (not windowing) | ≈600 lines, by line range 47–470 and 531–736 | fn line map |
| Tauri-only lines | ≈120 (builder 769–781, `window_*` 471–530, sandbox 737–768) | same |
| duplicated function | `hide_window` exists in **both** core `lib.rs` and shell `lib.rs:158` | grep |

So the shell is the owner of settings, projects, server rows, policy mutations,
registry hydration and the supervisor. A Rune shell that "just starts the hub"
would duplicate ≈600 lines, and the two copies would drift on day one — the
duplicate `hide_window` is that drift, already shipped.

**Goal.** One owner for state, two shells. `bionichat-core` gains an `app`
module that any shell drives; the Tauri shell becomes thin wrappers; the Rune
shell becomes the real UI. Deleting the Tauri shell later then costs nothing.

**Non-goals.** No visual redesign. No changes to the MCP wire protocol, the
tool set, the tunnel helper, or the release process. No new persistence format:
same `registry.json`, `settings.json`, `projects.json`, same data dir.

**Kill criteria.** If moving the state into core cannot keep the shipped Tauri
app behaviourally identical (its 25 commands still answer the same shapes), stop
and reconsider the boundary instead of shipping two state owners.

## P1 — verified facts

Each row was run today, not recalled.

| fact | verified value | source |
|---|---|---|
| `bionichat-core` as a path dep of the Rune workspace | **works** — `cargo check` inside `apps/desktop` compiled the whole core dep tree in 63 s | probe on 2026-11-27, reverted, tree clean |
| core dep style | `workspace = true` ×5, resolves from the root workspace across the boundary | `crates/bionichat-core/Cargo.toml` |
| Rune background-thread contract | `AppHandle::wake()` — "for a background thread that queued work for `poll` to drain" | `rune-src/crates/rune/src/app.rs:1365` |
| shipped pattern | `examples/background` — `std::thread::spawn` + `handle.update(..)` before `app.run()` | `rune-src/examples/background/src/main.rs` |
| shipped live-value pattern | `examples/live-values` — `AppSpec::setup(&mut S, Waker)` + `poll(&mut S, f64, &mut Tx) -> bool` | `rune-src/examples/live-values/src/main.rs` |
| `EventSink` | `fn emit(&self, event: &str, payload: Value)`, sync, called from hub threads | `crates/bionichat-core/src/hub.rs:113` |
| hub events | `approval-requested`, `tool-start`, `tool-activity` (3 sites) | `hub.rs:480,577,697` |
| hub API for the UI | `activity()`, `pending()`, `tools_union()`, `registry()`, `port()`, `url()`, `session_count()`, `resolve()`, `set_public_url()` | `hub.rs` |
| real data dir | `~/.local/share/com.bionichat.app` (identifier `com.bionichat.app`) | on disk + `tauri.conf.json` |
| registry on disk today | 3 stale built-ins `fs`, `bash`, `skill` — pre-`core` shape | `registry.json` |
| migration to 1 `core` | exists, but lives in the **shell** (`lib.rs:808–879`), not in core | grep |
| headless runs | `--snap` / `--tree` run the same binary; snapshots must not bind a port | `main.rs:368`, live-values guard |
| `dirs` latest stable | 7.0.0, 2026-09-05 | crates.io API, checked 2026-11-27 |
| core tests | 38 passed, 0 failed, 0.16 s | `cargo test -p bionichat-core` |

## P2 — the plan

Two passes. Pass 1 touches core + Tauri only and keeps the shipped app working;
no Rune code changes. Pass 2 is the smallest slice that puts real data in the
Rune window.

### Pass 1 — move the state (core + Tauri shell)

Split by concern, one commit each. Each step moves code **with** its behaviour;
the Tauri command bodies shrink to calls into core.

| # | move | from → to | check |
|---|---|---|---|
| 1 | `Settings`, `load_settings`, `store_settings` | shell 139–172 → `core/src/settings.rs` | roundtrip test: missing file → default; bad JSON → default; write then read equal |
| 2 | `ProjectRow`, `DirRow`, `BrowseView`, `home_dir`, load/save/add/remove, `browse` | shell 246–331 → `core/src/projects.rs` | add → save → load returns the row; `~` expands; a non-dir path is rejected |
| 3 | `ToolRow`, `ServerRow`, `HubRow`, `Dashboard`, `dashboard_of`, `probe_all`, `store_rows`, `find_row` | shell 47–127, 186–265 → `core/src/app.rs` | `probe_all` on a registry with one dead server marks it offline and does not hang past its timeout |
| 4 | `hydrate_registry` (the 3→1 fold, namespace fill, binary repoint) | shell 808–879 → `core/src/registry.rs` | **the real file**: load today's 3-server `registry.json` copy, hydrate, assert 1 server named `core` with 5 tools |
| 5 | supervisor loop | shell 628–736 → `core/src/app.rs`, emitting through `EventSink` | kill a server twice; it restarts, and a third failure marks it failed without looping forever |
| 6 | mutations: `add_servers`, `remove_server`, `set_policy`, `set_autorestart`, `restart_server` | shell 385–458, 541–592 → `core/src/app.rs` | a server added, its policy set to Ask, and a call then blocks for approval |

Not moved, and not rewritten: `TauriSink`, `window_*`, `sandbox_policy`,
`builder`, `run`. That was the deleted shell's job and has no place in core.
The Rune window owns its own windowing, so nothing replaces them.

### Pass 2 — the Rune shell shows reality

| # | step | check |
|---|---|---|
| 7 | deps: `bionichat-core` (path), `tokio` (`rt-multi-thread`, `time`, `net`), `dirs` 7 | `cargo check` in `apps/desktop` exit 0 |
| 8 | data dir: `dirs::data_dir().join("com.bionichat.app")` — same path Tauri uses on Linux, Windows and macOS | print it; `stat` the path equals the Tauri one |
| 9 | `struct Sink { queue: Mutex<Vec<(String, Value)>>, app: AppHandle<State> }` implementing `EventSink`; `emit` pushes and calls `app.wake()` — never blocks a hub thread | unit test: `emit` twice, queue length 2, no lock held across a wake |
| 10 | start the hub only when windowed: `std::thread::spawn` → `tokio::runtime::Builder::new_multi_thread().enable_all().build()` → `hub.serve()`; hydrate the registry first; on bind failure store `hub_error` instead of retrying | `--snap` leaves `ss -ltnp \| grep -c 8787` at 0 |
| 11 | `State` on real values: `servers`, `port`, `url`, `sessions`, `activity`, `pending`, `hub_error`; `poll` drains the queue and `tx.instant()` only when something structural changed | `--scene ready` tree contains `core` and `:8787`; no fake constants remain |
| 12 | Overview reads `activity()`; RUNNING ← `tool-start`, RECENT ← `tool-activity`; durations tick through `LiveText`, not rebuilds | a `tools/call` posted with `curl` shows RUNNING then RECENT |

### Proof that ends the pass

Run in this order, quote the output:

1. `cargo test -p bionichat-core` — ≥ 42 passed, 0 failed (38 + 4 new).
2. Copy the real `registry.json`, hydrate, assert 1 `core` server and 5 tool names.
3. `cargo run -- --snap /tmp/opencode/rune-real.png --scene ready` — PNG written, and `ss -ltn` shows 8787 never bound.
4. Live on `:0`: window lists `core` with 5 tools; `curl -s localhost:8787/mcp -d '{…tools/call…}'` makes a card appear and finish. Log the ms from HTTP 200 to the poll drain that consumed it; Doherty's 400 ms is the ceiling, the target is ≤ 100 ms.
5. The Tauri build still starts and lists the same registry, proving Pass 1 did not change behaviour.

## Risks

| risk | likelihood | mitigation (implemented, not aspirational) |
|---|---|---|
| moved code regresses silently now that no second shell exercises it | medium | every move lands with a test in core, run by `cargo test -p bionichat-core`; the shell's behaviour is pinned by those tests before its code is deleted from history |
| both shells run at once and fight for 8787 | medium | `hub_error` state in the UI naming the port; no retry loop; never kill the other process |
| tokio runtime missing `enable_all` stalls axum/reqwest | medium | explicit builder; the proof step calls a real tool, which fails loudly if the timer or net driver is off |
| snapshots stop being hermetic | high if unguarded | windowed guard in one place, checked by the `ss` assertion in step 10 |
| Rune `update` from a tokio thread deadlocks | low | `examples/background` does exactly this; if it stalls, fall back to the `Waker` from `setup` plus a queue |
| plan drift between this file and the code | medium | the Tauri line ranges above are the source of truth for step 6; update this file in the same commit as the move |

## Deliberately skipped

- Approvals UI (handoff step 4) — needs `approval-requested` in Rune, but it is
  worthless before real state lands. Next spec after this one.
- Tunnel controls, autostart, Projects and Settings views on real data.
- Deleting the Tauri crate. It stays until Rune reaches parity, and its registry
  hydration is the reference implementation the new test is built from.
- Any token change. `docs/specs/ui-rune.md` says ground `#0e1014`; `main.rs`
  uses `#161616` from OpenCode Desktop's real theme. That drift is real and is
  recorded here, not fixed here.

## Open decisions for the user

1. Does the extraction go into one `app.rs` or one module per concern
   (`settings.rs`, `projects.rs`, `app.rs`)? Recommend per-concern: three small
   files beat one 600-line file, and each has its own test.
2. Is the Tauri shell kept until parity, or frozen now so no new features land
   in a shell that is leaving? Recommend frozen: it costs a one-line note in
   `CONTRIBUTING.md` and stops double work.
