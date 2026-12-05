# Project directory picker

<!--
status:  draft
rounds:  0
reviewers: —
frozen:  —
tools-checked: 2026-11-27
-->

## P0 — Problem

**Goal.** Let the user choose any directory as a Bionichat project through an OpenCode-style folder picker, including the home directory, and run session tools in that exact directory.

**Non-goals.** Do not auto-create projects from folders under `~/Projects` or anywhere else. Do not change MCP transport, approvals, or client identity. Delete removes the session record and activity, never project files.

**Constraints.** Rust 1.99.1; Rune/Rune Kit pinned at `4918969f04dce020f63b34e024368a86e5e1857d`; keep current sidebar and session model; preserve existing saved sessions.

**Motivation.** The current implementation stores a project basename and silently resolves it under `~/Projects`. This makes every other directory impossible and misrepresents what a project is.

**Success criteria.**

| # | criterion | how it is checked |
|---|---|---|
| 1 | An unselected sibling folder never appears as a project. | Hub test creates two directories, adds one, asserts only the chosen path is listed. |
| 2 | Home and a directory outside `~/Projects` can be chosen as the default tool root. | Live UI selects both; MCP `bash pwd` returns each exact path. |
| 3 | The picker opens as a focused overlay and browses directories. | Live screenshot and clicks: home → folder → parent → filter → choose. |
| 4 | Selecting the current folder is the only action that adds a project. | Live test browses without choosing; project count stays unchanged. |
| 5 | Existing project assignments survive restart. | Migration test plus app restart with `~/Projects/Recon-decard`. |
| 6 | Relative file tools and `bash` default to the chosen absolute root; explicit agent paths still work. | Hub tests for `session_root` and scoped arguments; live `read Cargo.toml`/`bash pwd`. |
| 7 | Right-click Delete removes a session from memory, activity, and disk. | Hub delete test plus live right-click and restart check. |
| 8 | The hover X hides a session without deleting it. | Hub hide/unhide tests; live hover screenshot, click, and restart check. |
| 9 | Hidden sessions can be restored by name. | Settings lists each hidden title/project with Restore; unread state remains correct. |
| 10 | Hide and Delete work without a pointer. | Focus a session, use its keyboard menu or Delete key; picker and confirmation support Tab, arrows, Enter, Escape, and focus return. |
| 11 | Delete asks for confirmation and cannot return on the next client call. | Tombstone is written first, startup filters stale sessions, and the resolved request sid is rejected before dispatch. |

**Kill criteria.** If Rune cannot host a scrollable, keyboard-usable dialog without unsafe toolkit edits, stop and ask the user before changing to a native folder dialog. No silent fallback.

**Assumptions ledger.**

| # | assumption | verified? | cost if wrong |
|---|---|---|---|
| 1 | A project can be represented as an absolute path string in the existing `ChatSession.project` field. | yes | Schema change and larger migration. |
| 2 | Rune `Dialog`, `TextInput`, and scroll containers provide the needed overlay behavior. | yes | Fallback to native dialog. |
| 3 | opencode-rune has a reusable folder-picker pattern. | no | Implement from its documented interaction pattern rather than copying structure. |
| 4 | Rune `SidebarRow::on_close` supplies the required hover-only X. | yes | A custom hover layer would add input and accessibility risk. |
| 5 | Hidden sessions can persist as a boolean without changing their identity. | yes | A separate hidden store would complicate restore and unread tracking. |
| 6 | Deleted session ids need persistent tombstones to stop a still-connected client from recreating them. | yes | Without tombstones, Delete is undone by the next call. |
| 7 | `projects.json` can be an array of absolute path strings and will be attached by `app::prepare`. | no | A second schema or shell-only store would drift. |
| 8 | Unread state must be a persisted per-session boolean, not the volatile activity ring. | yes | Restart or ring eviction would lose the dot. |
| 9 | Non-UTF-8 directory names are shown but cannot be selected in V1. | yes | JSON path strings are UTF-8; the UI must say why instead of silently dropping them. |

**Open readings.** The user chose an OpenCode-style overlay. The picker will not create a project by entering or highlighting a folder; only **Choose this folder** commits the choice.

## P1 — Facts

**Decision table.**

| choice | verified version | date checked | why it won | loser and why | source |
|---|---|---|---|---|---|
| Rust/Cargo | installed 1.99.1; workspace MSRV 1.95 | 2026-11-27 | Installed toolchain builds the workspace; MSRV is declared per crate. | — | `cargo --version`; `rustc --version`; crate `Cargo.toml` files |
| Rune/Rune Kit | git `4918969f04dce020f63b34e024368a86e5e1857d` | 2026-11-27 | Pinned by workspace; `Dialog` supplies modal focus/dismissal, `TextInput` supplies filter editing. | Custom X11 dialog would duplicate focus and accessibility behavior. | `Cargo.toml`; `crates/rune-kit/src/overlays/dialog.rs`; `crates/rune-kit/examples/tree.rs` |
| Project storage | design: absolute path strings in `projects.json` (`Vec<String>`) and existing session JSON | 2026-11-27 | Uses the documented filename; schema is new and supports empty projects. | Basenames under `~/Projects` cannot meet the request. | `README.md`; `docs/specs/app-layer.md`; current `Hub::projects`, `session_root`, `scope_arguments` |
| Deleted-session guard | persistent id tombstones in `deleted-sessions.json` | 2026-11-27 | Prevents a live client from undoing Delete on its next call. | No guard means Delete is not durable. | Review of `ensure_client_session` and `note()` |
| opencode-rune picker pattern | git `987d475` (`dev`) | 2026-11-27 | User-specified reference; supplies path input, breadcrumbs, recent folders, home root, directory-only listing, and select-root semantics. | Normal OpenCode TypeScript picker is the wrong codebase. | `/tmp/opencode/oc-rune/features/projects/src/remote_picker/mod.rs`; `view.rs` |

**Measurements.** Current `Hub::projects` reads only `$HOME/Projects`. Current `session_root` joins every stored project to `$HOME/Projects`. The Projects view is a placeholder with no add control.

**What I read.** `crates/bionichat/src/main.rs`; `crates/bionichat-core/src/hub.rs`; `crates/bionichat-core/src/app.rs`; `README.md`; `docs/specs/app-layer.md`; Rune `Dialog`, `TextInput`, `SidebarRow`; Rune tree filter example; workspace and crate `Cargo.toml`; opencode-rune `features/projects/src/remote_picker/mod.rs` and `view.rs` at commit `987d475`.

## P2 — Steps

| # | step | done when | touched |
|---|---|---|---|
| 1 | Add failing tests for explicit project storage, arbitrary/default roots, legacy migration (including missing paths), invalid paths, bare and namespaced tool scoping, hide/unhide, persisted unread, and delete. | New tests fail for the current hardcoded or missing behavior. | `hub.rs` tests |
| 2 | Store explicit canonical project paths in `projects.json`, attach it in `app::prepare`, migrate legacy basenames from the current `~/.local/share/bionichat` store with containment under `~/Projects`, and replace all three `~/Projects` joins. | Focused project tests pass; restart preserves choices; arbitrary roots work; `..` cannot escape migration. | `hub.rs`, `app.rs` |
| 3 | Persist hidden/unread state and delete tombstones; make `ChatSession.unread` authoritative and mark it seen on open/focus; load tombstones before sessions; filter tombstoned saved ids; write tombstone before removing a session; resolve the request sid once and reject it before `CHAT.scope`; purge UI sid state; include hidden/unread in the feed stamp; use atomic writes with visible errors. | Hide/unread survive restart; delete cannot be undone by a later call or crash; in-flight activity stays deleted. | `hub.rs`, `app.rs`, `main.rs` |
| 4 | Add picker state and directory scanning in the shell; inject a test home; filter before the 500-entry cap and disclose truncation. | Unit-tested scan/filter/label helpers compile and pass. | `main.rs` |
| 5 | Build the overlay: editable path, breadcrumbs, recent folders, parent/home, directory rows, cancel/choose, empty/error states, initial input focus, Tab trap, arrows, Enter, Escape, focus return, and accessible names. | App builds; live overlay works by mouse and keyboard. | `main.rs` |
| 6 | Wire Projects view, explicit sidebar groups, compact labels with full accessible paths, context menu, keyboard menu/Delete, hover X, delete confirmation (Cancel focused; Enter/Escape/focus return), named hidden restore with sid suffix, and optional Move-to-picker assignment. | All session/project interactions work end to end. | `main.rs` |
| 7 | Add `project-picker` and `delete-session` headless scenes and ergonomics checks; update stale README state path. | New overlays get target, bounds, contrast, and nav-count measurements. | `main.rs`, `ergonomics.rs`, `README.md` |
| 8 | Final verification: `cargo test -p bionichat-core`, `cargo test -p bionichat --test ergonomics`, `cargo build -p bionichat`, live overlay, two MCP root checks, hide/delete restart checks, screenshots. | All success criteria have command or screenshot evidence. | tests + live app |

**Deliberately skipped.** Project rename, project icons, remote filesystems, drag-and-drop project creation, automatic discovery, and selecting non-UTF-8 directory names in V1. Projects set a default root, not a security sandbox; explicit agent `workdir` and absolute paths remain allowed.

**Risks.**

| risk | likelihood | mitigation implemented |
|---|---|---|
| Legacy project names become ambiguous. | low | Resolve only relative legacy values under `~/Projects`; canonicalize and deduplicate before grouping. |
| A large directory stalls the UI. | medium | Non-recursive scan; filter first, cap at 500 entries, disclose truncation; move to background only if measured blocking appears. |
| Picker keyboard focus traps the user. | low | Use Rune `Dialog::on_close`; specify initial focus, Tab trap, arrows, Enter, Escape, and focus return; verify live. |
| A project path disappears. | medium | Canonicalize when possible; otherwise keep a cleaned absolute path and test missing legacy folders. |
| A deleted session returns on the next client call. | high | Load persistent tombstones before serving; reject tombstoned ids before dispatch and skip their activity. |
| Hidden sessions are lost at the client cap. | high | Remove the 64-client clear; user history is not disposable cache. |
| Hide, unread, or Delete is lost on a write failure. | medium | Atomic temp-file rename; store and surface the last persistence error in Settings. |

**When reality contradicts this plan.** If opencode-rune's picker requires recursive search or a different data model, preserve its interaction semantics but use a bounded non-recursive browser. Record the deviation in this plan.

## P3 — Review log

**Source auditor (tooling plans).** Pending fresh review of Rune version/API and opencode-rune source.

| round | reviewer lens | status | blockers | majors | nits |
|---|---|---|---|---|---|
| 1 | design critic | complete | 1 | 6 | 2 |
| 1 | implementation readiness | complete | 1 | 5 | 0 |
| 1 | zoom out | complete | 2 | 7 | 2 |
| 1 | source auditor | complete | 1 | 1 | 1 |

**Round 1 resolutions.** Removed the silent native-dialog fallback; added keyboard/touch paths, picker accessibility, delete confirmation, named hidden restore, compact project labels, persisted unread, atomic writes, tombstone startup enforcement, missing-path fallback, namespaced tool scoping, exact verification commands, and corrected source provenance. Non-UTF-8 selection is an explicit V1 limit with a visible reason. Hover-X/right-click behavior remains a live verification item.

**Rejected findings.** None yet.

**Converged when.** Two consecutive rounds with no open Blocker or Major and every reviewer recorded as run.

## P4 — Freeze

- Approved by: —
- Approved on: —
- Build plan / tracking: this file
- Plan updated in the same commit as the code: no
