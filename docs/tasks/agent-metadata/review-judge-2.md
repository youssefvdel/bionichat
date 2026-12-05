# Agent metadata — judge review, round 2

Target: `docs/tasks/agent-metadata/plan.md` (Round 2) against round-1 findings
Reviewed: 2026-12-05, Linux dev box, `cargo 1.99.1 / rustc 1.99.1`
Verdict: **PASS** — 0 Blocker, 0 Major, 6 Minor (none blocks)

## Round-1 findings

| id | status | proof |
|---|---|---|
| **B-1** stale binary / 3 red hub tests | **CLOSED** | `rm target/debug/core` then `cargo test -p bionichat-core` → `188 passed; 0 failed` (the 3 formerly red tests pass); a marker injected into `tools/fs/src/lib.rs` appears in the `core` binary the hub tests spawn (`grep -ac JUDGE-PROBE-7f3a target/debug/core` = 1, mtime 18:16:17 → 18:21:49), so the staleness check really rebuilds; fresh run costs 0.30 s. |
| **M-1** base promised unconditionally in project chats | **CLOSED**, one gap → N-1 | `mcp_core.rs:56-58` now says a project-attached chat is rewritten, and `fs` read/write/edit (`:208,221,232`) + `bash` `workdir` (`lib.rs:56-59`) qualify the rule, so every surface an agent reads is true. The child's own handshake sentence (`mcp_core.rs:76-78`) is still unconditional, but no client receives it: the hub builds its own briefing (`hub/mod.rs:426`) and the standalone stdio path has no rewrite. |
| **M-2** failures do not name the resolved path | **STILL OPEN** (Minor) | `write`'s parent-create arm names it (`lib.rs:474-476`), but `write`'s `std::fs::write` arm (`lib.rs:482`) and `edit`'s `read_to_string` arm (`lib.rs:515`) are still bare `format!("{error}")`; the new test `a_failed_write_names_the_path_it_tried` only exercises the parent-create arm. REQ-2's "a failure that has a resolved path names it too" is met in 3 of 5 arms. |
| **M-3** ACC-4 matched 0 tests | **CLOSED** | `cargo test -p bionichat-core base_is` → `2 passed; 186 filtered out` (`the_base_is_env_then_setting_then_home_then_cwd`, `a_relative_or_empty_base_is_ignored_not_guessed`). |
| **M-4** skills default differs between entries | **CLOSED** behaviourally, test gap → N-4 | `crates/bionichat-core/src/main.rs:30-33` now defaults skills to `current_dir()`, the same value `crates/bionichat/src/main.rs:45` passes. No shared helper and no test. |
| **M-5** `resolve`'s safety rules untested | **CLOSED** | `cargo test -p fs` → 9 passed; new: `an_absolute_path_is_used_as_given`, `a_path_that_climbs_above_the_base_is_refused`, `a_failed_write_names_the_path_it_tried`. |
| **M-6** relative `--root` accepted | **CLOSED** | built binary: `./target/debug/bionichat-core --root relative --port 8791` → `Error: "--root must be an absolute path (got `relative`); the tool server refuses a relative base"`, exit 1. |
| **M-7** `system_info` read scope asserted, not proven | **CLOSED** | `tools_list.rs:86-98`: with the catalogue warmed by the preceding `tools/call`, `tool_is_read_only("core_system_info")` and `("system_info")` are both true; the same test asserts `core_write` false, so the function is not trivially true. `cargo test -p bionichat-core tools_list` → 3 passed. |

## New findings (all Minor)

- **N-1** No test drives `hub::scope_arguments`; the project rewrite (`hub/tools.rs:367-404`, called at `:513`) that the docs now promise has no failing case. `session_root_uses_absolute_project` tests only `session_root`.
- **N-2** The plan's "the next run takes 0.09 s" (`plan.md:91`) is not reproducible. Measured: 50.6 s and 42.9 s after a demo rebuild, 0.30 s steady. Cause is benign — the nested `cargo build -p core` uses a different feature graph, so the parent `cargo test` recompiles `ring…rmcp…bionichat-core` (~43 s) on the next invocation; the demo binary itself is not rebuilt.
- **N-3** `demo_is_stale`'s `walk` covers `crates/bionichat-core/src`, `tools/**/*.rs|Cargo.toml`, workspace `Cargo.toml`, `Cargo.lock`. Not covered: `crates/bionichat-core/Cargo.toml` and `vendor/opentunnel/**`, both inputs of the `core` binary, so a stale-server reuse is still possible after editing those.
- **N-4** The skills rule is duplicated in the two mains rather than extracted and tested; a future edit can drift again with nothing red.
- **N-5** `verify.md:32` quotes a `relative_paths` string the code no longer emits (the project sentence is appended), and `verify.md:63-64` still lists per-session project roots as "not covered … one configured base is what a session would get anyway", contradicting `scope_arguments` and the new wording.
- **N-6** `hub/tests/startup.rs:33` is still named `bash_defaults_to_home_directory` while its body asserts the shared base; the name now describes the bug it prevents, not the rule.

## Gates (run today)

| check | command | result |
|---|---|---|
| core suite | `cargo test -p bionichat-core` | 188 passed, 0 failed (1 integration test ignored: needs network) |
| window + scenes | `cargo test -p bionichat` | 36 passed + 1 passed |
| lints | `cargo clippy --workspace --all-targets -- -D warnings` | exit 0 |
| size | `bash scripts/check-file-size.sh` | exit 0, "600 lines or fewer" |
| fs | `cargo test -p fs` | 9 passed |
| bash | `cargo test -p bash` | 3 passed |
| ACC-3 | `cargo test -p bionichat-core system_info` | 2 passed |

ACC-7 (Windows tunnel transcript) is not re-runnable here; its shape matches the code and the Linux probe from round 1, so it is accepted as intent, not as proof of the Windows path.

## B-1 reproduction log

```
rm target/debug/core
cargo test -p bionichat-core            → 188 passed; 0 failed      (46.4 s wall)
cargo test -p bionichat-core (again)    → 188 passed; 0 failed      (50.6 s wall, suite 1.31 s;
                                                                     target/debug/core mtime unchanged)
cargo test -p bionichat-core (again)    → 188 passed; 0 failed      (2.77 s wall)
marker in tools/fs/src/lib.rs, cargo test -p bionichat-core hub::tests::tools_list
                                        → Compiling fs, bionichat-core, Finished 3.83 s
                                          target/debug/core mtime 18:16:17 → 18:21:49
                                          grep -ac JUDGE-PROBE-7f3a target/debug/core = 1
restore: sha256 e11368ee… == before, git diff --stat identical, marker count 0
steady-state run                         → 0.30 s, no Compiling line
```

## Verdict

B-1 is closed on evidence, not on a report: the binary the hub tests spawn is rebuilt from the
current source, and the suite is green on a fresh build. The docs no longer promise a base the
hub rewrites. M-2 remains partly unimplemented and the project rewrite is still untested; both
are recorded above and neither blocks this change.
