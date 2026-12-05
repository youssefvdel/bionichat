# Update system — judge review

Date: 2026-12-02, 21:18 (Africa/Cairo). Reviewer: independent judge; no code was
edited, only this file.

Snapshot reviewed (SHA-256, taken after the author's 21:08/21:10 edits — see
"Worktree moved during review"):

```
09886f1e19b7e5aa6f17139e4a3c44df010a1dd65def835f2b35408113b931b8  crates/bionichat/src/main.rs
d7a9504387b8658e69f60727205ea6710a22ba6194e63ab5af3330f962202cf2  crates/bionichat/src/settings/about.rs
632894940a8043fa67ab5c65d362ff2e88ed2409d87800448b520d57211d797f  crates/bionichat/src/state/update.rs
```

Inputs read: `plan.md` (round 1), `verify.md`, the three review files, the
update module, registry, example, the app's update state/About/poll, release
and collect scripts, `packaging/README.txt`, `CONSTRAINTS.md`, `CHANGELOG.md`.

**Verdict: FAIL — J-1 must close.** No Blocker. The update path itself is sound
and I proved the two behaviours that `verify.md` wrongly credits to tests. One
Major finding: the acceptance record claims test coverage that does not exist.

---

## Checks run (exact commands)

| # | Command | Exit | Result |
|---|---|---|---|
| 1 | `cargo test -p bionichat-core update` | 0 | `test result: ok. 24 passed; 0 failed … 152 filtered out` (23 are update tests; the filter also matches `registry::tests::an_update_adds_and_drops_builtins…`) |
| 2 | `cargo test -p bionichat` | 0 | 3 consecutive runs: `36 passed` (unit) + `1 passed` (`every_scene_meets_the_bar`). One earlier run failed at `ergonomics.rs:55` — see J-15 |
| 3 | `cargo clippy --workspace --all-targets -- -D warnings` | 0 | `Finished dev profile … in 0.63s`, no warnings |
| 4 | `bash scripts/check-file-size.sh` | 0 | `file size: every .rs under crates/ and tools/ is 600 lines or fewer` |
| 5 | `bash scripts/release.sh 0.1.0 --dry-run` | 0 | `release: 0.1.0 · linux-x64`; release build 23.46 s; `dry run — would write …/dist/0.1.0/linux-x64/bionichat-linux-x64.zip`; `the binary is 77149512 bytes`; `dist/` does not exist afterwards — it wrote nothing |
| 6a | `cargo run -q -p bionichat-core --example verify-manifest -- /tmp/opencode/judge/good.json /tmp/opencode/judge/good.sig 0.2.0` | 0 | `manifest verifies: /tmp/opencode/judge/good.json` (real key, `openssl pkeyutl -sign -rawin`) |
| 6b | same, with one character changed in the signed body | 1 | `manifest does not verify: signature: the manifest does not match the release key` |
| — | `cargo test -p bionichat-core` | 0 | `176 passed`, matching `verify.md:11` |
| — | `cargo run -q -p bionichat -- --version` | 0 | `bionichat 0.1.0`, matching ACC-6 |

Manifest fixtures used for 6a/6b: `/tmp/opencode/judge/good.json` (version
`0.2.0`, one `linux-x64` target) signed with
`~/.config/bionichat/release-key.pem`; the tampered copy differs only in
`"size": 1234` → `1235`.

Release-script refusals, run directly on the signing key:

```
$ bash scripts/release.sh 0.2.0 --dry-run
release: crates/bionichat/Cargo.toml says 0.1.0, not 0.2.0 — bump it first      [exit 1]

$ BIONICHAT_RELEASE_KEY=/tmp/opencode/judge/other.pem bash scripts/release.sh 0.1.0 --dry-run
release: the signing key is not the one the app trusts
  key:      54c97dcf181cb456a4f3484f599d6dae84aac8db540742b130f15bdbea47da58
  compiled: 7af72f57dae0aa4600a8abf2615c83b1e28854f56bfb35f72e809c2f9bbe3e79      [exit 1]

$ bash scripts/release.sh 0.1
release: '0.1' is not a bare version (0.2.0)                                      [exit 1]
```

The key's public half derived by the script (`openssl pkey … | tail -c 32 |
xxd -p`) equals `PUBLIC_KEY_HEX` — the "key mismatch" refusal works and the real
key is the compiled one.

### Worktree moved during review

`about.rs` and `state/update.rs` changed at 21:08:33 and `main.rs` at 21:10:51,
after my first read. The change replaced the About press handler that wrote
`tunnel_error` with `update::fail(...)` (`about.rs:132-135`, `update.rs:101-105`),
which closes a defect I had recorded (an apply error was rendered under
"Last problem / Public link"). Everything below is against the hashes above,
and the hashes were unchanged across a 22-second re-run of gates 2–4.

---

## Requirement matrix (REQ-1 … REQ-11)

| REQ | Status | Evidence / finding |
|---|---|---|
| 1 feed and check | pass | `fetch.rs:68-108`: status → content-type/`{` → signature over exact bytes → parse → channel → numeric version. Tests: `a_tampered_manifest_is_refused_before_it_is_read`, `an_unreachable_feed_is_one_named_error`. My probe: a `text/html` body → `update: feed: … is not JSON (content-type text/html) …`, exit 1 |
| 2 manifest | pass | `mod.rs:41-61`; `channel` check at `fetch.rs:97-102`; `target()` names the missing platform; test `a_release_without_this_platform_is_named` |
| 3 signature | pass | `PUBLIC_KEY_HEX` is the real key (`openssl` derivation matches); `key_tests.rs` checks non-zero, an openssl-made signature, and that a foreign key fails |
| 4 download | pass | `fetch.rs:119-189`: `.part`, streaming size cap, `sync_all`, rename; both mismatches delete the file; test `a_size_or_hash_mismatch_deletes_the_download` |
| 5 extract | pass | `fetch.rs:213-269`: exactly `dir.join("bionichat[.exe]")` is written; `..`/leading `/`/`\` refused; 4× cap; Unix 0755. Tests cover slip, oversize, missing |
| 6 verify then apply | partial | version probe + preflight + pre-copy + restore are present and ordered (`apply.rs:55-119`); rollback copy failure is swallowed (J-4); double press can overwrite `previous/` (J-6) |
| 7 About UI | partial | row/button/states present; `Restart` never reaches `State` (J-2); the disabled predicate is dead and `Downloading` shows an enabled no-op button (J-3); errors now reach the update row (fixed mid-review) |
| 8 one window | pass (code) | `main.rs:311` calls `rune::single_instance` before the window, after `--mcp-core`; the relaunch handoff is acknowledged unmeasured (OPEN-2) |
| 9 built-ins merge | pass | called for every start in `app.rs:185`; add/drop/repoint and user-server equality tested (`registry/mod.rs:400-471`). "Policies untouched **and tested**" is imprecise — see J-12 |
| 10 release | partial | version and key refusals work (above); a missing artifact is **not** a hard error (J-7); the printed commands cannot publish two targets (J-8); a `v` prefix is accepted although the claim says bare (J-9) |
| 11 first run | pass | `release.sh:96-99` zips `packaging/README.txt` as `README.txt`; the README names SmartScreen, the folder, and state |

---

## Adversarial answers

- **Can a manifest without a valid signature reach the download step?** No.
  `Release` is constructed in exactly one place (`fetch.rs:107`) after
  `super::verify` at `fetch.rs:95`; the app calls only `update::check`
  (`main.rs:208`, `state/update.rs:137`). A manifest signed by the wrong key is
  refused before parse (`tests.rs:70-75`, and my 6b run).
- **Can a download that fails its hash ever be extracted?** No. `download`
  deletes the `.part` and returns `Err` before the final name exists; `extract`
  is only called after `download` returns `Ok` (`state/update.rs:198-199`,
  `main.rs:228-234`), and the final name is only written after size+sha match
  (`fetch.rs:171-188`).
- **Can an archive write outside its directory?** No. The only write is
  `dir.join(exe_name())` (`fetch.rs:252-258`); names with `..`/leading `/`/`\`
  are refused (`232-234`). Entries *after* the executable are not inspected,
  but they are never written either.
- **Can the swap leave no executable at the launch path?** Mitigated. The build
  is copied beside the target and read back before `self_replace`
  (`apply.rs:79-95`), and if the crate fails after its rename the verified copy
  is put at the launch path (`99-118`). Residual: if that restore copy also
  fails, the path stays empty and only the error is reported (`114-116`);
  inherent, and reported.
- **Can two presses race?** `check` is guarded against `Checking|Downloading`
  (`update.rs:122`) and `install` against everything but `Available`
  (`update.rs:161-164`). `apply_and_restart` has **no** guard — J-6.
- **Is the About state machine reachable in every state?** No: `Idle`,
  `Checking`, `Available`, `Downloading`, `Ready`, `Failed` are reachable;
  `Stage::Restart` is set (`update.rs:229`) but the poll relaunches before it
  copies the view (J-2). `stamp()` does include stage, detail and version
  (`main.rs:186-191`).
- **Does `release.sh` refuse the three claimed cases?** Version: yes. Key: yes.
  Stale/absent target: only "no targets at all"; a target directory with no zip
  is skipped (J-7). Staleness across versions is prevented by using only
  `dist/<version>/`.

---

## Findings

### J-1 — Major — `verify.md` credits two refusals to tests that do not exist

**Where:** `docs/tasks/updater/verify.md:66-73`, `docs/tasks/updater/plan.md:135`
(ACC-1); the code under test: `crates/bionichat/src/state/update.rs:197-209`
(version mismatch) and `crates/bionichat-core/src/update/fetch.rs:84-90`
(non-JSON body).

**What is wrong:** `verify.md` says the refusals are "proven by test rather than
by hand" and lists "a staged build whose `--version` disagrees" and "a non-JSON
body (`feed: … is not JSON`)". ACC-1 lists "wrong-version build refused". No
such tests exist. The suite has `version_output_is_read_not_guessed`
(parser only) and `an_unreachable_feed_is_one_named_error` (404 only).

**Evidence:**

```
$ cargo test -p bionichat-core update
…
test update::fetch_tests::version_output_is_read_not_guessed ... ok
test update::fetch_tests::an_unreachable_feed_is_one_named_error ... ok
test result: ok. 24 passed; 0 failed; …
```

`grep -rn "not JSON\|the release says\|Nothing was installed" --include=*.rs .`
matches only production strings (`fetch.rs`, `state/update.rs`, `main.rs`) and
one unrelated comment in `hub/tools.rs`; no test.

The **code** is right — my probes, run against a copy of the binary so the
build was never at risk:

```
# signed feed declaring 0.2.0 whose zip holds a build that prints 0.1.0
update: 0.2.0 is available
update: the download reports 0.1.0, the release says 0.2.0            [exit 1]

# feed answering <html> with content-type text/html
update: feed: http://127.0.0.1:8903/latest.json is not JSON (content-type `text/html`) — a proxy or a captive portal is answering, not the release host
                                                                      [exit 1]
```

So the defect is false evidence, not a broken guard: the one check that catches
"manifest points at the previous archive" has no regression test, and the
verification record says it does.

**Fix:** add both tests. The non-JSON test belongs in `fetch_tests.rs`
(serve a body with a non-JSON content type; assert the message). The version
mismatch currently lives in the app crate (`stage_build`), so either move the
comparison into `bionichat-core` (e.g. `accept_version(manifest, reported)`) and
test it there, or add an app-side test. Then leave `verify.md` alone.

### J-2 — Minor — the `Restarting…` state is unreachable in the window

**Where:** `crates/bionichat/src/main.rs:106-127`, `crates/bionichat/src/state/update.rs:229`,
`crates/bionichat/src/settings/about.rs:139-141`.

**What is wrong:** REQ-7's state machine ends in `Restart` → "Restarting…". The
poll checks `restart_requested()` at `main.rs:110` and returns after
`handle.relaunch()`; the `Polled` that carries `update::view()` is built only at
`main.rs:117`, after that early return. The static holds `Stage::Restart`, but
it is never copied into `State`, so the label and the disabled button arm can
never be drawn.

**Evidence:** code order at `main.rs:110-117`; `stamp()` does include the update
fields (`main.rs:186-191`), and no test asserts the Restart row.

**Fix:** publish one poll before relaunching (apply the view to `State`, then
call relaunch), or drop `Restart` from the claimed machine.

### J-3 — Minor — dead disabled predicate; `Checking`/`Downloading` show an enabled button that does nothing

**Where:** `crates/bionichat/src/settings/about.rs:104,142-146`; guard at
`crates/bionichat/src/state/update.rs:122`.

**What is wrong:** `resting = Idle | Failed`, so
`.disabled(resting && view.stage == Stage::Checking)` is always false. The `_`
arm matches `Checking` and `Downloading`, so during a check/download the row
shows an enabled *Check for updates*; pressing it is a silent no-op because
`check()` returns early. REQ-7's intended progression has no such state.

**Evidence:** `about.rs:104` and `:145`; `update.rs:122`.

**Fix:** match explicitly: `Checking` → disabled "Checking…", `Downloading` →
disabled "Downloading…" (or a disabled *Check for updates*).

### J-4 — Minor — the rollback copy can fail silently

**Where:** `crates/bionichat-core/src/update/apply.rs:71-75`.

**What is wrong:** `let _ = std::fs::copy(&exe, &previous);` is the only copy of
the running build; `previous/` is the documented way back (REQ-6 step 3,
`packaging/README.txt`). If the state directory is unwritable, the swap proceeds
and the app afterwards has no rollback build, with nothing said. It contradicts
`CONSTRAINTS.md` rule 11 ("errors … never swallowed").

**Evidence:** the line; `writable()` probes the *install* directory, not the
state directory.

**Fix:** propagate the `create_dir_all`/`copy` failure and abort before the
swap, with the path in the message.

### J-5 — Minor — `sweep` never removes the Unix sibling copy

**Where:** `crates/bionichat-core/src/update/apply.rs:79-87` vs `:150-152`.

**What is wrong:** the pre-copy is named `…new` on Unix (`cfg!(windows)` selects
`.exe` only on Windows), while `sweep` matches only `.__relocated__.exe` and
`.new.exe`. A process killed between the copy and `self_replace` leaves a
full-size build in the install directory forever.

**Evidence:** the two format strings; no test covers the non-Windows leftover.

**Fix:** match `.new` (and the crate's Unix relocated name) on every platform.

### J-6 — Minor — a second press of *Restart and update* overwrites `previous/`

**Where:** `crates/bionichat/src/state/update.rs:218-233`,
`crates/bionichat/src/settings/about.rs:120-137`,
`crates/bionichat-core/src/update/apply.rs:55-75`.

**What is wrong:** `apply_and_restart` has no guard. The window's copy stays
`Ready` until the poll runs (400 ms), and the poll relaunches on its first tick.
Two press events inside that window both call `replace_running`; on the second
call `current_exe()` is already the new build, so `previous/bionichat[.exe]` is
overwritten with the new build — the documented restore point is lost. The same
second call is reachable without a double click if `relaunch` does not actually
start a process (OPEN-2): the poll loop has returned, the UI still shows `Ready`,
and the next press runs the swap again.

**Evidence:** no `restart` check in `apply_and_restart`; `about.rs` leaves the
button enabled until a poll applies `Stage::Restart`, which never happens (J-2).

**Fix:** under the state lock, `if inner.restart { return Ok(()) }`, and/or set
`Stage::Restart` in `State` at press time.

### J-7 — Minor — `release.sh` does not refuse a missing artifact

**Where:** `scripts/release.sh:105-117`.

**What is wrong:** REQ-10 says a missing artifact is a hard error. The manifest
builder `continue`s when `dist/<version>/<target>/bionichat-<target>.zip` is
absent and errors only when *no* target exists. A `windows-x64/` directory with
no zip silently drops Windows from the signed manifest.

**Evidence:**

```python
for directory in sorted(p for p in root.iterdir() if p.is_dir()):
    artifact = directory / f"bionichat-{directory.name}.zip"
    if not artifact.is_file():
        continue
…
if not targets:
    sys.exit("release: no artifact under …")
```

**Fix:** error on any target directory with no zip; keep the "no targets at
all" and "empty artifact" checks.

### J-8 — Minor — the printed publish steps cannot publish a multi-target release

**Where:** `scripts/release.sh:157-162`.

**What is wrong:** only `gh release create v$version "$artifact"` is printed.
With two targets the second asset is never uploaded, and re-running the same
command fails because the release exists. ACC-5's "2 targets" release therefore
cannot be published by following the instructions.

**Evidence:** the heredoc; `gh release upload` never appears in the script.

**Fix:** print a loop that creates the release once (or tolerates "already
exists") and uploads every `dist/<version>/*/*.zip`.

### J-9 — Nit — a `v` prefix is accepted although the version is documented as bare

**Where:** `scripts/release.sh:29`; `docs/tasks/updater/plan.md:117`.

**What is wrong:** `version="${version#v}"` strips the prefix before the bare
check, so `v0.1.0` would be accepted; only `0.1` is refused.

**Evidence:** the line; `bash scripts/release.sh 0.1` → "not a bare version".

**Fix:** refuse a leading `v` (or change the documented rule).

### J-10 — Minor — ACC-5 / ACC-7 and the end-to-end transcript are not reproducible from the tree

**Where:** `docs/tasks/updater/verify.md:17-64,84-89`;
`docs/tasks/updater/plan.md:139-141`.

**What is wrong:** ACC-5 is marked "pass (2 targets)" but `dist/` does not exist
on this box, so the two-target manifest cannot be re-verified; a fresh run
produces the host target only (my dry run). ACC-7's E2E transcript is pasted
output with no script and no log in `scripts/`; the "< 60 s" success number is
explicitly unmeasured in `verify.md`. `verify.md` is honest in "Not measured",
but the acceptance table is not.

**Evidence:**

```
$ ls -la dist
ls: cannot access 'dist': No such file or directory
$ ls scripts/
check-file-size.sh  collect.sh  release.sh
```

**Fix:** commit the E2E script and its log (or a CI job), or mark ACC-5/ACC-7
"not reproducible here" the way "Not measured" already does.

### J-11 — Nit — "one-byte manifest change" / "per byte class" is a 3-character edit

**Where:** `docs/tasks/updater/verify.md:69`; `tests.rs:58-67`;
`fetch_tests.rs:205-218`.

**What is wrong:** both tamper tests replace a 3-character version string
(`0.1.1`→`0.1.2`, `9.9.9`→`6.6.6`); no test flips a single byte, and no test
tampers with a sha256/URL/whitespace byte class. The success criterion "per byte
class" is not covered.

**Evidence:** the two test bodies; the test names.

**Fix:** reword to "a changed body", or add a table-driven test over several
field classes.

### J-12 — Nit — "policy untouched (tested)" is not tested

**Where:** `docs/tasks/updater/plan.md` REQ-9; `registry/mod.rs:265-284,400-441`.

**What is wrong:** `merge_builtins` takes `&mut Vec<ServerSpec>`, so the policy
map literally cannot be reached; the test asserts servers only. The property
holds by construction, not by a test.

**Evidence:** the signature; the test asserts `servers` and one `autorestart`
flag, not `Registry.policies`.

**Fix:** say "untouched by construction", or test through `Registry`.

### J-13 — Nit — the staged build is not re-hashed at apply time

**Where:** `crates/bionichat-core/src/update/apply.rs:88-95`.

**What is wrong:** the copy beside the target is compared byte-for-byte with the
staged file, not with `release.target.sha256`. Anyone who can write the staging
directory can swap the executable between `Ready` and the press. That same user
can already write the install directory (the preflight proves it), so there is
no privilege gain; noted as defence in depth, not an exploit.

**Evidence:** the read-back comparison; no hash at apply.

**Fix:** re-hash the staged file against the manifest at apply, or document the
trust boundary.

### J-14 — Nit — the manifest `version` is used as a path component unvalidated

**Where:** `crates/bionichat/src/state/update.rs:166-167`;
`crates/bionichat-core/src/update/apply.rs:160-163`.

**What is wrong:** `staging_dir(state, version)` joins the signed string;
`parse_version` splits at `-`/`+`, so `9.9.9-../../x` is "newer" and becomes a
directory path. Only the release key holder controls it, and `release.sh`
validates bare versions, so this is key-bounded.

**Evidence:** `parse_version` (`mod.rs:84-95`) accepts the suffix;
`staging_dir` joins without a guard.

**Fix:** reject `/`, `\` and `..` in a version before joining.

### J-15 — Nit — the scene gate failed once, unexplained

**Where:** `crates/bionichat/tests/ergonomics.rs:55`.

**What is wrong:** the first `cargo test -p bionichat` in this review failed:

```
thread 'every_scene_meets_the_bar' panicked at crates/bionichat/tests/ergonomics.rs:55:46:
tree json: Os { code: 2, kind: NotFound, message: "No such file or directory" }
test result: FAILED. 0 passed; 1 failed
```

The app had exited successfully (line 54 passed), then the JSON was absent.
Three full reruns and three direct `--tree` runs passed; the crate's files were
edited at 21:08 and 21:10, so a stale/relinked binary is the likely cause. Not
proved, so recorded rather than counted as a defect.

**Fix:** if it recurs, keep the failing scene's stdout (the test currently drops
it) and the binary's `--version` in the panic message.

---

## What is left unowned or silent

- **Relaunch** (`AppHandle::relaunch`) is still unmeasured (OPEN-2). The plan
  says a failure is visible because the swap already happened; the poll returns
  after calling it, so if it fails the window may stay with no poll loop. Worth
  a first-press check on the PC.
- **A published release** does not exist; the default feed is a 404 until the
  `update` branch is pushed (`verify.md` says so).
- **Timing:** the `< 60 s` success criterion was never approached (LAN, 19.9 MB)
  and says nothing about a slow link.
- **No startup log** (D-7) and no `BIONICHAT_ROOT` (Z-8) — acknowledged.
- **`previous/` holds one build only**; J-6 is the path that can silently
  replace it.
- **`notes_url`** is parsed and never shown; not required by REQ-2.
- **Traceability of the plan's round-1 answers:** `plan.md:143` opens a table
  titled "every finding answered" with 36 rows for the 48 headings in the three
  reviews, and the status line says 41. R-2, R-6…R-10, R-12…R-16 and Z-9 are not
  named. Spot-checking the body shows most are answered there (branch feed,
  relaunch order, `previous/`, deflate-only, `--dry-run`, merge, timeout); this
  is a bookkeeping gap, not a code defect, but the claim "every finding answered"
  cannot be traced from the table.

---

## Verdict

J-1 is the only Major: `verify.md` and ACC-1 certify two refusal tests that do
not exist, including the only guard that stops a manifest pointing at the
previous archive (the code is correct; the evidence is not). Everything else is
Minor or Nit. The update path, signature, download, extraction and release
signing were all exercised and behave as the plan says; the version and key
refusals work, while the "absent target" claim does not (J-7).

VERDICT: FAIL — must close: J-1.
