# Update system — judge review, pass 3

Date: 2026-12-02, 21:44 (Africa/Cairo). Independent judge; no file edited except
this one. `dist/` was created for the release probe and removed after it.

Snapshot (SHA-256, read once at 21:39 and not re-read):

```
16eed164fb0dcf5f425a4e3bddfac4d87e6a70e3e5e5dac71650e8ffc65fd90b  scripts/release.sh
861e7420a9f758da361a7988db5230e508739aa3747318f4ca05f5d8d9f84e92  crates/bionichat/src/main.rs
95b3a60720cf47cc0b786acc984ee93b592e917328cb1d6f72863b71376d9f50  crates/bionichat/src/state/update.rs
04ae28eb71bcaeb45c32dad572c6a7dedf739fa65cbaa0de294e2fe4760448f3  crates/bionichat-core/src/update/fetch.rs
b77b9327c8a8bf582ee830ee7d42c8fdf4aa0d8025b2bd8ec26e97a55a7d78b0  crates/bionichat-core/src/update/fetch_tests.rs
67e6dd17f78529aeecfd2f4070ef5058433d4cd688549a3744905957ae0ff332  docs/tasks/updater/plan.md
4c83fa9ca4036ff764ce3c5fd0671e113d39db5b908fe83b7328472c8c3b7465  docs/tasks/updater/verify.md
```

Scope: only the ids pass 2 left open (J-8 Major, J-14 Nit) and the five Nits
named in the dispatch (J2-5, J2-6, J2-4, J2-3, J2-1) plus J-11.

---

## One line per id

| id | Status | Command and output that proves it |
|---|---|---|
| J-8 | **CLOSED** | `bash scripts/release.sh 0.1.0` twice with a real `dist/0.1.0/windows-x64/bionichat-windows-x64.zip` (root holds `bionichat.exe`): run 1 `exit=0`, run 2 `exit=0`; each log has `manifest verifies: …/dist/0.1.0/latest.json` ×1, `grep -c 'upload v0.1.0 "$asset" --clobber'` → `1`, `grep -c 'upload v0.1.0 ""'` → `0`, `grep -c 'unbound variable'` → `0`. Source: `release.sh:167` writes `"\$asset"` inside the unquoted `<<EOF` at `:145`, so the heredoc emits a literal `$asset`; `$version`/`$REPO` still expand on purpose. Manifest named both targets, `.sig` decodes to 64 bytes. `dist/` removed; `git status` shows no `dist/` or `.release/`. |
| J-14 | **CLOSED** | `grep -n "staging_dir\|staging_version\|update::stage" main.rs state/update.rs update/fetch.rs` → `staging_dir` has exactly one caller, `fetch.rs:228`, and it is `staging_dir(state, staging_version(&release.manifest.version)?)`. Both UI and CLI call `update::stage` (`main.rs:227`, `state/update.rs:182`); `main.rs` has no version→path join left (only display `join(",")` at `:165-184`). |
| J2-5 | **CLOSED** | `stage()` is the only download→extract→version-check implementation (`fetch.rs:227-234`); `download`/`extract` have no callers outside it. Mutation probe: copied the tree to `/tmp/opencode/mut`, deleted `accept_version(...)?` from `stage`, ran `CARGO_TARGET_DIR=<repo>/target cargo test -p bionichat-core update::fetch_tests::` → `staging_refuses_a_build_that_reports_the_wrong_version ... FAILED` (`unwrap_err()` on `Ok`, path `/tmp/bionichat-tests/update-stage/updates/9.9.9/bionichat`), `17 passed; 1 failed` — and only that one test went red. Copy deleted; worktree untouched. |
| J2-6 | **CLOSED** | `grep -rn restarting crates/bionichat/src` → `state/update.rs:50` field, `:93` copies `inner.restart`, `about.rs:132` `let blocked = !s.busy.is_empty() || view.restarting;` feeds `.disabled(blocked)` on the `Ready` arm, so the button is disabled the moment the swap lands. |
| J2-4 | **CLOSED** | `grep -n "let _ =\|_unused\|let _ = &mut" fetch_tests.rs` → no `_unused`, no `let _ = archive`, no `let _ = &mut manifest`; `release_files(version, digest, size)` no longer takes an unused archive; the `Path` import is gone (only `PathBuf`). Three `let _ =` remain and are legitimate discards, not warning-silencing: `:29` `remove_dir_all` in `scratch()` teardown, `:95` `socket.write_all` in the test server, `:316` discarding the extracted path. `-D warnings` is clean (below). |
| J2-3 | **CLOSED** | `cargo test -p bionichat-core update -- --list` → `30` matched, `29` under `update::`, the extra is `registry::tests::an_update_adds_and_drops_builtins_and_keeps_the_users_servers` — exactly `verify.md:11` ("182 passed … 29 in `update::`; the filter also matches one registry test") and `verify.md:74` ("**29 tests**"). `plan.md:139` says "29 update tests". `cargo test -p bionichat` → `36 passed` + `1 passed`, matching `verify.md:12`. Residual nit: `plan.md:3-4` still reads "round 1 → built, awaiting judge / Round: 1" above a Round 3 section. |
| J2-1 | **CLOSED** | `verify.md:15`'s three observations are all true and the command now succeeds: `bash scripts/release.sh 0.1.0` → `exit=0`, `manifest verifies`, 2 targets, measured twice. Residual nit: the row still does not print a literal `exit 0`. |
| J-11 | **CLOSED** | `plan.md:30` now reads "A changed manifest body is refused (tests: a changed field, and one flipped byte)." The tests back exactly that: `a_tampered_manifest_is_refused_before_it_is_read` (changed version field) and `a_single_byte_of_tampering_is_refused` (`bytes[len/2] ^= 0x01`); no claim of a sha256/URL/whitespace class remains. |

---

## Gates re-run (exit codes)

| # | Command | Exit | Result |
|---|---|---|---|
| 1 | `cargo test -p bionichat-core update` | 0 | `30 passed; 0 failed … 152 filtered out` (29 `update::` + 1 registry) |
| 2 | `cargo test -p bionichat-core` | 0 | `182 passed; 0 failed` (re-run after the mutation probe: still 182) |
| 3 | `cargo test -p bionichat` | 0 | `36 passed` + `1 passed` (scene gate, 6.5 s) |
| 4 | `cargo clippy --workspace --all-targets -- -D warnings` | 0 | `Finished dev profile`, no `warning`/`error` lines (fully cached, 0.63 s) |
| 5 | `bash scripts/check-file-size.sh` | 0 | `every .rs under crates/ and tools/ is 600 lines or fewer` |
| 6 | `bash scripts/release.sh 0.1.0` (both targets present) | **0** | run 1 and run 2: `manifest verifies`, publish block printed with literal `$asset` |
| 7 | `bash scripts/release.sh 0.1.0` then `rm -rf dist` | 0 | `no dist/.release in git status` |

Release probe detail: the Windows target was a zip built from the Linux
artifact (`target/release/bionichat` written as `bionichat.exe` at the archive
root, 27 258 746 B). The manifest listed `linux-x64` and `windows-x64` with
sizes and sha256, and `latest.json.sig` decoded to 64 bytes.

## Residual nits (not blocking)

- `plan.md:3-4` header still says "round 1 → built, awaiting judge" with a Round 3
  section below it.
- `plan.md:162` (Round 2 history row) says "28 update tests pass" — true when
  written, stale against today's 29.
- `verify.md:15` describes the release round trip but does not write `exit 0`.
- `fetch_tests.rs:316` keeps a needless `let _ =` on a non-`must_use` expression.

## Verdict

Both open ids are closed with commands, not reading. J-8 was the only Major: the
script now exits 0 on a two-target release and prints `for asset in
dist/0.1.0/*/*.zip; do gh release upload v0.1.0 "$asset" --clobber; done` —
literal, unexpanded, and no longer fatal under `set -u`. J-14 is closed at the
source: one function, one call site, `staging_version` before the join. J2-5 is
proven by mutation — dropping `accept_version` from `stage` turns exactly one
test red. Everything else re-runs green.

PASS — no Blocker and no Major remains. Four documentation/cleanup nits above.
