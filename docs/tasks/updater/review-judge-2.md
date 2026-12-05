# Update system — judge review, pass 2

Date: 2026-12-02, 21:34 (Africa/Cairo). Independent judge; no file edited except
this one.

Snapshot (SHA-256, unchanged across the 21:28 → 21:34 read and every run below):

```
44323358f0618561559c82e222a3ca7d0acd9f1b213ecf7f666e52499b5d0e4c  crates/bionichat/src/main.rs
a8035c3dfbdbc46980aab3d93f9622de7ec6c68ef57c53645b273ecf37a47e7b  crates/bionichat/src/settings/about.rs
c8dd40b1457b455c28a2cf301f130e12e4b0bf4a4cf6212a38dd9b0af1cc1aac  crates/bionichat/src/state/update.rs
14b9167976602a4e301aeb6078c39a64eba71b28b5a829c97b38907a111b7b17  crates/bionichat-core/src/update/fetch_tests.rs
0cdd7120eb8f01277350ed5d6e09b4b70dbc72dfd019cc9b4d2dc4bc10f4dfb4  crates/bionichat-core/src/update/fetch.rs
ef34f9cb0ad95fdd22660ceba943f75a78eaa045433bc8f240c3b0a10bd9d099  crates/bionichat-core/src/update/apply.rs
8870a548083fffac8ad11048fae6b119108dd3424f048e2e65865fa8cef6b344  scripts/release.sh
32e30d723d7cd305498e03df742d7125ae4f34c6a65ac90a30987cbea11766c2  docs/tasks/updater/plan.md
51f6432687afd8bee7098e098263fdae3e83bcf6c89e447adf71997f5ed8ff9c  docs/tasks/updater/verify.md
```

Scope: the fifteen ids from `review-judge.md`. The update path, signature,
download, extraction and registry merge already passed and were not re-litigated.

**Verdict: FAIL — J-8 is still open and the fix for it breaks the release
script's exit code.** J-1, the only Major last round, is closed with real tests.
Two new findings: one Minor (the release gate row in `verify.md` records a
command that now exits 1), the rest nits.

---

## J-1 … J-15

| id | Status | Proof |
|---|---|---|
| J-1 | **CLOSED** | `cargo test -p bionichat-core update` → `28 passed; 0 failed … 152 filtered out`, including `a_body_that_is_not_json_is_a_feed_error_not_a_forgery`, `a_manifest_pointing_at_the_previous_build_is_refused`, `a_single_byte_of_tampering_is_refused`. Both call sites pass through `update::accept_version` (`state/update.rs:201-202`, `main.rs:235-236`). Every refusal named at `verify.md:66-74` exists in the suite. Residuals: J2-2 (one P0 phrase), J2-3 (counts), J2-5 (test strength). |
| J-2 | **CLOSED** | `grep -rn "Stage::Restart" --include=*.rs` → no match; the enum has the six documented variants (`update.rs:16-26`); `about.rs:114-151` has no such arm. `stamp()` still folds `update.stage.label()`, `detail`, `version` (`main.rs:186-191`). `Ready` + detail "Restarting into the new build…" (`update.rs:229`) is the painted state. |
| J-3 | **CLOSED** | Every arm acts or is disabled: `Checking` → disabled "Checking…" (`about.rs:117-120`), `Downloading` → disabled (`121-124`), `Available` → `install()` (`125-128`), `Ready` → `apply_and_restart()` (`129-147`), `Idle\|Failed` → `check()` (`148-151`). No reachable press no-ops. Residue J2-6. |
| J-4 | **CLOSED** | `apply.rs:72-83`: `create_dir_all` and `copy` both carry `?`, before `self_replace` (`:105`); the message names the path and says "Nothing was replaced." The swap cannot run without `previous/`. |
| J-5 | **CLOSED** | `apply.rs:156-163` matches `.__relocated__.exe`, `.new` **and** `.new.exe` on a `.bionichat` prefix; the pre-copy at `:87-95` ends `.new` (Unix) / `.new.exe` (Windows). Code-read only — no test creates the leftover, but the predicate is unambiguous. |
| J-6 | **CLOSED** | `update.rs:211-224`: `if inner.restart { return Ok(()) }` under the lock, before `staged` is read and before `replace_running` (`:226`). A second press cannot reach `previous/`. Code-read only; no test. |
| J-7 | **CLOSED** | `mkdir -p dist/0.1.0/windows-x64 && bash scripts/release.sh 0.1.0` → `EXIT=1`, `release: …/dist/0.1.0/windows-x64 has no bionichat-windows-x64.zip — collect that target first`. `dist/` removed afterwards. |
| J-8 | **STILL OPEN — Major** | The loop is correct at `release.sh:165`, but line 145 is an **unquoted** `<<EOF` under `set -u` (line 15), so the heredoc expands `"$asset"` and dies. See below. |
| J-9 | **CLOSED** | `bash scripts/release.sh v0.1.0` → `release: 'v0.1.0' carries a tag's v prefix; pass the bare version (0.2.0)`, `EXIT=1`; no `version#v` stripping remains in the script. |
| J-10 | **CLOSED** | ACC-5 now says "pass on the signing box … not reproducible from a clean tree" (`plan.md:143`), ACC-7 is a transcript with the `.bat` files named as uncommitted (`plan.md:145`), `verify.md:15` flags `dist/` as not kept. The new false row is J2-1, not the old claim. |
| J-11 | **STILL OPEN — Nit** | `verify.md:69` is reworded ("a changed manifest body and one flipped byte"), but `plan.md:30` still claims "A tampered manifest is refused 100% of the time (test, per byte class)". The suite has a 3-character version edit plus one middle-byte flip; no sha256/URL/whitespace class. |
| J-12 | **CLOSED** | `plan.md:115-116`: "*Policies* are untouched by construction: the function takes `&mut Vec<ServerSpec>`". Matches `registry/mod.rs`. |
| J-13 | **CLOSED** (discharged in docs) | `plan.md:161` records the trust boundary (a writer of the staging directory can already write the install directory). No apply-time re-hash and no code comment; that was the accepted "document it" option. |
| J-14 | **STILL OPEN — Nit** | UI path guarded: `update.rs:164-165` calls `staging_version` before `staging_dir`. The `--update` path does **not**: `main.rs:227` joins `release.manifest.version` directly into `staging_dir`, and `staging_version` is not imported there. |
| J-15 | **CLOSED** | Cause named and fixed: `--tree` skips `single_instance` (`main.rs:306-313`), so a parallel measuring run cannot exit 0 without writing the tree. Three consecutive `cargo test -p bionichat` runs today: `36 passed` + `1 passed`, exit 0 each. |

---

## J-8 — Major — the release script dies in its own publish block

**Where:** `scripts/release.sh:145` (`cat <<EOF`), `:165`
(`for asset in …; do gh release upload v$version "$asset" …`), `:15`
(`set -euo pipefail`).

**What is wrong:** the J-8 fix added `"$asset"` to a heredoc that the shell
expands. `asset` is not a shell variable, and `set -u` turns that into a fatal
error. The script writes the artifact, writes and verifies the manifest — then
aborts, exit 1, having printed none of the publishing instructions.

**Evidence** (two runs, valid tree, `dist/0.1.0/{linux-x64,windows-x64}/*.zip`
present; `bash scripts/release.sh 0.1.0`):

```
wrote …/dist/0.1.0/linux-x64/bionichat-linux-x64.zip
wrote …/dist/0.1.0/latest.json with linux-x64, windows-x64
manifest verifies: …/dist/0.1.0/latest.json
scripts/release.sh: line 145: asset: unbound variable            [exit 1]
```

`grep -c "Publish, in this order"` on that log → `0`. REQ-10 step 5 ("prints the
publishing commands") and ACC-5's command both fail. With `set -u` removed it
would print `gh release upload v0.1.0 "" --clobber` — wrong instructions either
way.

**Fix:** do not let the heredoc expand the loop variable. Quote the heredoc
(`<<'EOF'`) and interpolate `$version`/`$REPO` explicitly, or escape it:
`for asset in dist/$version/*/*.zip; do gh release upload v$version "\$asset"
--clobber; done`. Then rerun the full command and record the exit code.

**Why the previous pass missed it:** the earlier review only ran `--dry-run`,
which exits at line 81 before the heredoc; J-7's probe exits in the manifest
step at line 112. The success path is the only path that reaches line 145.

---

## New findings (this pass)

### J2-1 — Minor — `verify.md` records a release gate that now exits 1

**Where:** `docs/tasks/updater/verify.md:15`.

The row says `bash scripts/release.sh 0.1.0` → "manifest written, **manifest
verifies** …, 2 targets". All three observations are true, but the command now
ends `exit 1` with `asset: unbound variable` and prints nothing. An acceptance
row must carry the exit code it was measured with.

**Fix:** after J-8, rerun and record `exit 0` plus the printed block; until then
mark the row failed.

### J2-2 — Nit — `plan.md:30` still overclaims tamper coverage

Covered above (J-11). Either add a table-driven test over field classes or say
"a changed body and one flipped byte".

### J2-3 — Nit — the test counts disagree with the suite

`cargo test -p bionichat-core update -- --list` → `28 tests`, of which **27** are
`update::`; the 28th is
`registry::tests::an_update_adds_and_drops_builtins_and_keeps_the_users_servers`,
matched by the `update` substring. `verify.md:11` says "28 of them in `update`";
`plan.md:139` still says "23 update tests" and `plan.md:3` still reads
"round 1 → built, awaiting judge" with a Round 2 section below it.

### J2-4 — Nit — warning-silencing in `fetch_tests.rs`

Three constructs exist only to keep `-D warnings` quiet instead of deleting
dead code: `let _ = archive;` (`:125`, for an unused `release_files` parameter),
`let _ = &mut manifest;` (`:294`, after an unnecessary `mut`), and
`fn _unused(_: &Path) {}` (`:396`), which exists so the `Path` import (`:5`)
survives. Remove the parameter, the `mut`, the helper and the import.

### J2-5 — Nit — the previous-build test does not prove the call site

`a_manifest_pointing_at_the_previous_build_is_refused` (`fetch_tests.rs:307-327`)
downloads and extracts, then asserts `accept_version("9.9.9", "8.8.8")` — a
literal, not `version_of(&exe)`. Delete `accept_version` from `stage_build` and
from `--update` and the test stays green. The wiring is correct by inspection
(`update.rs:202`, `main.rs:236`) and `verify.md` parenthesises "(`accept_version`)",
so the record is honest; the test is one level below its name.

### J2-6 — Nit — `Ready` stays pressable for one tick after the swap

After `apply_and_restart` succeeds, `about.rs:129-147` still draws an **enabled**
"Restart and update" until the 400 ms poll relaunches; a press calls the J-6
guard and returns `Ok(())` with no visible change. Guarded, not harmful, but it
is the only remaining arm whose press does nothing.

---

## Gates re-run (exit codes)

| # | Command | Exit | Result |
|---|---|---|---|
| 1 | `cargo test -p bionichat-core update` | 0 | 28 matched, 0 failed (27 `update::` + 1 registry) |
| 2 | `cargo test -p bionichat-core` | 0 | `180 passed; 0 failed` |
| 3 | `cargo test -p bionichat` ×3 | 0 | `36 passed` + `1 passed` each run |
| 4 | `cargo clippy --workspace --all-targets -- -D warnings` | 0 | `Finished dev profile`, no warnings |
| 5 | `bash scripts/check-file-size.sh` | 0 | every `.rs` ≤ 600 lines |
| 6 | `bash scripts/release.sh v0.1.0` | 1 | v-prefix refusal, as required |
| 7 | `mkdir -p dist/0.1.0/windows-x64 && bash scripts/release.sh 0.1.0` | 1 | "has no bionichat-windows-x64.zip — collect that target first" |
| 8 | `bash scripts/release.sh 0.1.0` (both zips present) | **1** | manifest written **and verifies**, then `asset: unbound variable`; publish block never printed |
| 9 | `bash scripts/release.sh 0.1.0 --dry-run` | 0 | writes nothing; `dist/` absent afterwards |

Multi-target manifest from run 8, before the abort:
`{"version": "0.1.0", "targets": ["linux-x64", "windows-x64"]}`, `.sig` decodes
to 64 bytes, `manifest verifies` against the compiled key. `dist/` removed;
`git status` shows no `dist/` or `.release/`.

---

## Verdict

J-1 (last round's only Major) is genuinely closed: the three tests exist, pass,
and the docs no longer credit coverage that is absent. J-2 … J-7 and J-9 … J-13,
J-15 are closed as claimed, mostly by code that was read and, where a command
exists, run.

The release script is now worse than when it was reviewed: the J-8 fix cannot
print, and `bash scripts/release.sh 0.1.0` — ACC-5's own command — exits 1 on a
successful release. That is a Major, and `verify.md:15` certifies it as clean.
J-14 is half-applied (UI guarded, `--update` not) and J-11's P0 sentence still
overclaims; both are nits.

FAIL — open: **J-8 (Major)**, J2-1 (Minor); nits J-11, J-14, J2-2, J2-3, J2-4,
J2-5, J2-6.
