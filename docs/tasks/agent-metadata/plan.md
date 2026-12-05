# Agent-visible metadata and one path base — plan

Status: built, awaiting judge
Date: 2026-12-05

## P0 — Frame

A connector's diagnostic (2026-12-05) found three things that make this server
harder to use than it should be:

1. `write` answered `wrote 6306 bytes to 'bionichat-agent-metadata-…md'` — the
   string the caller passed, not where the file went. Finding it took a drive
   search.
2. **Two different bases.** `read`/`write`/`edit` resolve relative paths against
   the process working directory (`C:\…\target\release`); `bash` defaults to
   `%USERPROFILE%` (`C:\Users\Administrator`). Same relative name, two files.
3. The agent cannot see the OS, the shell, the version, or any of those paths,
   so it has to guess and it guessed wrong.

**Goal.** One documented base for every relative path, the resolved absolute
path in every mutating answer, and a read-only tool that states the facts the
agent is missing.

**Non-goals.**
- **Per-session roots inside the tool server.** The child process has no hub
  and no session. The hub already does this above it: `hub::scope_arguments`
  rewrites a relative `path` and `bash`'s `workdir` into the chat's project
  when the chat is attached to one. This work makes that visible (REQ-3) and
  supplies the fallback the hub leaves alone — it does not move the rewrite
  into the server.
- Detecting the *interactive* Windows user when the process runs as another
  account. The base can be configured (`BIONICHAT_ROOT`, `settings.json`), which
  covers that case without a fragile lookup.
- Structured MCP content for `read`. Its text is a numbered-lines contract;
  prefixing a header would corrupt it in every client. Reads name the absolute
  path in errors, and `system_info` shows the base.

**Success, as numbers.**
- `write("x.md")` returns a path that exists when opened: 1 command.
- `bash` `cd` and the fs base print the same directory: 1 comparison.
- `system_info` answers os, arch, version, shell, home, base, cwd, state: 8 fields.

## P1 — Grounded facts (checked 2026-12-05)

| Fact | Where | Note |
|---|---|---|
| fs base = `current_dir()` | `crates/bionichat/src/main.rs:37` → `prepare(root, root, …)` | the launch directory, which for a scheduled task is the exe's folder |
| bash base = `HOME`/`USERPROFILE` | `tools/bash/src/lib.rs:126-130` | a different directory, by design until now |
| `write` answers the request string | `tools/fs/src/lib.rs:470` | `wrote {n} bytes to \`{requested}\`` |
| MCP `read_only_hint` drives scope and policy | `hub/tools.rs:189`, `hub/http.rs:261` | a read-only tool needs no policy decision |
| `settings.json` is core-owned and tolerant of unknown keys | `crates/bionichat-core/src/settings.rs` | the right home for a `root` override |

## P2 — Requirements

### REQ-1 One base for relative paths
`bionichat-core::app::file_root(settings, cwd)` resolves, in order:
`BIONICHAT_ROOT` → `settings.root` → the user's home (`USERPROFILE`, then
`HOME`) → the working directory. A chat attached to a project is scoped by the
hub before the server sees the call (`hub::scope_arguments`), so that project
folder is the effective base for that chat. `prepare` hands it to the tool server as the
`--mcp-core` root, and `mcp_core::serve` gives the same directory to `bash` as
its default working directory. Absolute paths are untouched.

### REQ-2 Mutations name where they wrote
`write` → `wrote N bytes to <absolute path>`; `edit` → `replaced N occurrence(s)
in <absolute path>`. A failure that has a resolved path names it too.

### REQ-3 `system_info`
A read-only tool (no policy, `Scope::Read`) answering one JSON object:
`os`, `arch`, `version`, `shell`, `home`, `base`, `cwd`, `state_dir`,
`state_dir_visible`, plus one sentence saying that relative paths resolve
against `base`. The root server's instructions name the same facts, so a client
that shows instructions but never lists tools still sees them.

### REQ-4 Descriptions state the rule
`read`, `write`, `edit` and `bash` each say that relative paths resolve against
the server's base directory and that `system_info` reports it.

### REQ-5 Configurable base
`settings.json` gains `root: Option<String>`; `BIONICHAT_ROOT` wins over it.
Empty or relative values are ignored, not guessed at.

### REQ-6 No silent behaviour change
A registry written before this change is repointed at the new base on the next
start (`merge_builtins` already rewrites the built-in transport), so the change
takes effect without touching the user's servers.

## Round 2 — judge findings closed
| id | Fix |
|---|---|
| **B-1 (Blocker)** | The suite was green only because `target/debug/core` was a **Dec-2 build** and the hub tests reuse whatever binary they find. The three tests now assert the new truth (6 tools incl. `system_info`; `bash` in the shared base), and `demo_dir` rebuilds when any source the demo server is made of is newer than the binary (`demo_is_stale`). Proven by deleting the binary: `188 passed` on a fresh build; the next run takes 0.09 s. |
| M-1 | `system_info` and the four tool descriptions now say that a chat attached to a project resolves inside that project (`hub::scope_arguments`), and the plan no longer calls per-session roots a non-goal. |
| M-2 | Every failed mutation names the path it tried: `cannot write \`<abs>\`: …`, `cannot create the parent of \`<abs>\``, `cannot read \`<abs>\`` when an edit cannot read. Two tests, one of them the OS refusing the write. |
| M-3 | ACC-4 ran a filter that matched nothing; it is `cargo test -p bionichat-core base_is` (2 tests). |
| M-4 | The headless entry's skills default is the working directory, not the base. |
| M-5 | `resolve` rules are tested: absolute passes through, `..` is refused, a failed write names its path. |
| M-6 | The headless entry refuses a relative `--root` before it starts a tool server that cannot serve. |
| M-7 | The hub scores `system_info` read-only under both names (`core_system_info`, `system_info`), with `core_write` as the control. |
| N-1 | `a_project_chat_rewrites_relative_paths_into_the_project` covers the path rewrite, `bash`'s workdir and a chat with no project (`scope_arguments` became `pub(crate)` for it). |
| N-2 | The rebuild cost is written down honestly: ~1 min of linking after a source change, 0.3 s of test time when nothing changed. |
| N-5, N-6 | `verify.md` no longer calls project roots uncovered and quotes the current `relative_paths`; the write test is named for the arm it exercises, with a second test for the OS refusing. |

## ACC (runnable)
| # | Check | Command |
|---|---|---|
| ACC-1 | relative write/edit answer with an absolute path that exists; absolute paths pass through; `..` is refused; a failed write names its path | `cargo test -p fs` (9 tests) |
| ACC-2 | bash answers the configured base for `cd`/`pwd` | `cargo test -p bash` |
| ACC-3 | `system_info` has every field and is read-only | `cargo test -p bionichat-core system_info` |
| ACC-4 | base precedence: env > settings > home > cwd, and a relative setting is ignored | `cargo test -p bionichat-core base_is` (2 tests) |
| ACC-5 | window + scene gates | `cargo test -p bionichat` |
| ACC-6 | lints and size | `cargo clippy --workspace --all-targets -- -D warnings && bash scripts/check-file-size.sh` |
| ACC-7 | live on the PC: `system_info` names the base; a relative write reports a path that reads back; `bash` `cd` equals the base | tunnel probe |

## Risks
| Risk | Mitigation |
|---|---|
| Changing the base moves where existing relative paths land | The base is named in every answer and in `system_info`; absolute paths are unchanged; `BIONICHAT_ROOT` pins the old behaviour if anyone needs it |
| A base of `%USERPROFILE%` when the app runs as another account | `settings.root` / `BIONICHAT_ROOT`; `system_info` shows which account's home it is |
| `system_info` leaks something private | os, arch, version, shell, home, base, cwd, state dir — the same facts the agent already learns from any path it reads; no usernames beyond what a path shows, no secrets |
