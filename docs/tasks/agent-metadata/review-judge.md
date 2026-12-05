# Agent metadata — judge review

Target: `docs/tasks/agent-metadata/plan.md` (REQ-1..REQ-6, ACC-1..ACC-7)
Reviewed: 2026-12-05, Linux dev box
Verdict: **FAIL** — 1 Blocker, 1 Major, 6 Minor

The feature is built and the mechanism works end to end. The gate that matters is
red, and the report that says it is green was measured against a stale binary.

---

## Headline

`cargo test -p bionichat-core` fails **3 tests** once the tool server is actually
rebuilt. `verify.md` records "188 passed" because `target/debug/core` on this box
was from **2026-12-02 20:16**, three days before the work, and the hub tests spawn
that binary instead of building it.

Proof: with the stale binary, 188 passed. After `cargo build -p core`, 185 passed,
3 failed. CI on a clean runner has no stale binary — `demo_dir()` builds `core`
itself — so CI is red for the same three tests.

---

## Blocker

### B-1 The core suite is red on a current tool server; `verify.md` measured a stale one

Evidence, after `cargo build -p core`:

```
---- hub::tests::startup::bash_defaults_to_home_directory
panicked at crates/bionichat-core/src/hub/tests/startup.rs:59:5:
bash must run in $HOME without a workdir: ... "stdout": "/tmp/bionichat-tests\n" ...

---- hub::tests::tools_list::every_tool_is_known_after_one_listing
panicked at crates/bionichat-core/src/hub/tests/tools_list.rs:98:5:
  left: ["bash", "edit", "read", "skill", "system_info", "write"]
 right: ["bash", "edit", "read", "skill", "write"]

---- hub::tests::tools_list::tools_list_is_the_union_of_both_servers
panicked at crates/bionichat-core/src/hub/tests/tools_list.rs:25:5:
  left: ["read", "write", "edit", "bash", "skill", "system_info"]
 right: ["read", "write", "edit", "bash", "skill"]

test result: FAILED. 185 passed; 3 failed
```

Why it passed before: `crates/bionichat-core/src/hub/tests/mod.rs:64-74` only runs
`cargo build -p core` **when no ancestor answers `locate_demo`**. `target/debug/core`
existed (Dec 2), so the suite tested a server that predates `system_info` and still
defaulted bash to `$HOME`.

What must change:

1. `crates/bionichat-core/src/hub/tests/tools_list.rs:25` and `:98` — add
   `system_info` to both expected name lists (it is a real, advertised tool).
2. `crates/bionichat-core/src/hub/tests/startup.rs:33-64` — the assertion is now
   obsolete by design: the new rule is the base, not `$HOME`. Rename it
   (`bash_defaults_to_the_configured_base`) and assert `core_bash` prints the
   `test_hub` root (`/tmp/bionichat-tests`), which is exactly what the failing
   output shows. Deleting or weakening it is not acceptable: this test is the one
   that proves REQ-1 through the hub + child process.
3. `crates/bionichat-core/src/hub/tests/mod.rs:44-57` — `demo_dir()` must not
   accept a stale artifact. Build `-p core` unconditionally (a cached build is
   fast), or compare mtimes and rebuild. A gate that can silently test last
   week's server is the defect this find came from.
4. `docs/tasks/agent-metadata/verify.md:14` — "188 passed" is false on a current
   build; re-measure after the fix.

---

## Major

### M-1 In a project chat the base `system_info` reports is not the base a relative path uses

`crates/bionichat-core/src/hub/tools.rs:367-405` rewrites the arguments of
`read`/`write`/`edit` to `<project>/<path>` and inserts `workdir=<project>` for
`bash` whenever the visit has a project. The child server never sees the relative
path, so:

- `crates/bionichat-core/src/mcp_core.rs:53-57` — `relative_paths` says
  "resolve against `base` (…)"; false for that chat.
- `tools/fs/src/lib.rs:208, 221, 232` and `tools/bash/src/lib.rs:58` — same claim
  in four descriptions.

The agent's model of the filesystem is wrong in precisely the mode the plan says
must not exist ("One base", REQ-1) and exactly what this feature was built to stop
(the agent guesses and guesses wrong). No data is lost — the write answer names the
real absolute path — but the new tool lies about the rule, and the hub-side rewrite
that causes it has **no test** (`rg scope_arguments crates/bionichat-core/src/hub/tests`
finds nothing).

Fix (cheap): qualify the sentence in `system_info`, the server instructions and the
four tool descriptions — "relative paths resolve against `base`, unless the chat was
moved into a project, in which case that project's folder is the base". Add one hub
test for `scope_arguments`: a visit with `project = Some(dir)` and `write {"path":"a.txt"}`
lands in `dir`, and `bash` with no `workdir` reports `dir`.

---

## Minor

### M-2 REQ-2's third sentence is not implemented: failures do not name the resolved path
`tools/fs/src/lib.rs:473-475` (`cannot create parent: {error}`), `:482` and `:515`
(bare `{error}`) drop the path, while `read` got it right (`:442-444`). An EACCES or
ENOSPC answer is unattributable. Fix: prefix `{requested}: {error}` in all three,
and add a failure test beside `a_missing_file_is_named_by_its_absolute_path`.

### M-3 ACC-4's command runs zero tests
`cargo test -p bionichat-core file_root` → `running 0 tests`, exit 0. The behaviour is
tested, under another name (`app::tests::the_base_is_env_then_setting_then_home_then_cwd`,
`crates/bionichat-core/src/app.rs:362-397`). `verify.md:13` runs `the_base_is` and
claims **2 passed**; the filter matches **1**. Fix: rename the test to contain
`file_root` (or change ACC-4), and correct the count.

### M-4 The base/skills split is correct but untested and undocumented, and the two entry points differ
`crates/bionichat/src/main.rs:45` now passes `cwd` as the skills dir — right, because
arg 2 is the skills root (`crates/bionichat-core/src/mcp_core.rs:124`, `registry/mod.rs:298-305`),
and skills belong to the launch/project folder. But: no test covers `feed()`'s choice,
and the headless entry still defaults skills to the **base**
(`crates/bionichat-core/src/main.rs:28-30`). With `settings.root` set, the window reads
skills from `<cwd>/skills` and headless from `<root>/skills` — the drift
`app.rs:3-4` says must not happen. Fix: extract `fn launch_paths(cwd) -> (root, skills)`,
test it, and use the same rule in both mains.

### M-5 `resolve`'s two safety rules are untested
Absolute pass-through and `..` rejection (`tools/fs/src/lib.rs:41-59`) have no test.
I probed both over real MCP stdio (see below); they work, but nothing stops a
regression. Fix: two unit tests, one absolute outside the base, one `../escape.md`.

### M-6 The headless `--root` is not validated
`crates/bionichat-core/src/main.rs:24-27` accepts a relative `--root`, writes it into
the registry, and the child dies in `config_from` (`mcp_core.rs:170-172`) — every tool
call fails with "core file root must be an absolute path". REQ-5's "ignored, not
guessed at" should apply to the flag too: reject at startup with one clear line.

### M-7 `system_info` with a read-scope grant is asserted, not proven
`crates/bionichat-core/src/mcp_core.rs:213-218` checks the annotation bit only. The
real gate is `hub/http.rs:252-266` → `hub/tools.rs:189-218`, which returns **false**
for an unknown name, i.e. it needs a warm catalogue. No test calls `system_info` over
the hub with a `Scope::Read` grant. Fix: one hub test, a read-only bearer and a warm
list. (A read scope already implies reading files, so the fields themselves are not a
leak: `home`/`base`/`cwd`/`state_dir` are paths the agent can already see, and the
access secret is never printed.)

---

## Requirement matrix

| REQ | Satisfied? | The line that does it | Evidence |
|---|---|---|---|
| REQ-1 one base | yes, in the child | `app.rs:155-185` (`file_root`/`root_from`), `app.rs:221,227` → `registry/mod.rs:292-308`, `mcp_core.rs:130` (`set_default_workdir`), `bash/lib.rs:152-165` | e2e probe: `bash pwd` = `/tmp/probe-base` = `system_info.base`; M-1 caveat in project mode |
| REQ-2 mutations name the path | yes on success, **no** on failure | `fs/lib.rs:463,478-481` (write), `:512,529-533` (edit), `:293` (read) | `cargo test -p fs` 6/6; failure paths M-2 |
| REQ-3 `system_info` | yes | `mcp_core.rs:38-59` (9 fields + sentence), `:74-83` (instructions), `:150-160` (read-only tool), `:94` | `cargo test -p bionichat-core system_info` 2/2; probe below; M-7 |
| REQ-4 descriptions | yes | `fs/lib.rs:208,221,232`, `bash/lib.rs:56-59` | read in source |
| REQ-5 configurable base | yes | `settings.rs:19-22`, `app.rs:160-180` (env first, relative/empty ignored) | `the_base_is…` + `a_relative_or_empty_base_is_ignored…` pass; M-3 command typo, M-6 flag |
| REQ-6 no silent change | yes | `registry/mod.rs:265-284` rewrites the built-in transport every start | `a_stale_builtin_path_is_repointed_at_the_app` asserts `["--mcp-core", "/data/fs-root", "/data/.agents"]` |

`--mcp-core` arg order is correct: `default_specs` emits base then skills
(`registry/mod.rs:300-304`), `config_from` maps `args[0]` → root and `args[1]` → skills
(`mcp_core.rs:164-178`), and the registry test distinguishes the two paths
(`registry/mod.rs:390-393`).

## Acceptance results (run today)

| # | Command | Result |
|---|---|---|
| 1 | `cargo test -p fs` | 6 passed |
| 2 | `cargo test -p bash` | 3 passed |
| 3 | `cargo test -p bionichat-core system_info` | 2 passed |
| 4 | `cargo test -p bionichat-core` | **FAILED — 185 passed, 3 failed (B-1)** |
| 5 | `cargo test -p bionichat` | 36 + 1 passed |
| 6 | `cargo clippy --workspace --all-targets -- -D warnings` | clean, exit 0 |
| 7 | `bash scripts/check-file-size.sh` | exit 0 |
| 7b | `cargo test -p bionichat-core file_root` (plan ACC-4) | 0 tests, vacuous (M-3) |

## Mutation proof (write's answer)

Changed `let requested = path.display().to_string();` at `tools/fs/src/lib.rs:463`
to keep the caller's string, ran `cargo test -p fs`:

```
test tests::a_relative_write_answers_with_the_path_it_wrote ... FAILED
panicked at tools/fs/src/tests.rs:50:5:
the answer must name the absolute path: wrote 5 bytes to `notes/today.md`
test result: FAILED. 5 passed; 1 failed
```

Restored, re-ran: 6 passed. The test is real and dies on the regression.

## End-to-end probe (freshly built `core`, real MCP stdio)

```
initialize → instructions name os/arch/version and `/tmp/probe-base`
write {"path":"rel/note.md"}  → wrote 2 bytes to `/tmp/probe-base/rel/note.md`
write {"path":"../escape.md"} → `../escape.md` climbs above the base directory
write {"path":"/tmp/probe-abs.md"} → wrote 3 bytes to `/tmp/probe-abs.md`
bash  {"command":"pwd"}      → "/tmp/probe-base"
system_info → base=/tmp/probe-base, cwd=repo, home=/home/youssefvdel,
              state_dir=~/.local/share/bionichat, state_dir_visible=true
```

Confirms REQ-1, REQ-2 (success), REQ-3, absolute pass-through and `..` rejection for
the child server the hub actually spawns.

## Not re-runnable here

ACC-7's live Windows probe in `verify.md:18-59` is a transcript; I cannot re-run it.
Its shape matches the code (`wrote … to <absolute>` with backticks, `cd` = base), and
my Linux probe proves the same mechanism, so I accepted it as intent, not as proof
of the Windows scheduled-task path. Skills locations on that machine were not covered
by the probe at all (M-4).

## Verdict

FAIL. B-1 blocks: the acceptance check for the core suite is red on a current build
and the recorded green was a stale artifact. M-1 is the one design gap worth closing
in the same pass. Everything else is a one-line fix.
