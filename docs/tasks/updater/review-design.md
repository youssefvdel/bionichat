# Design review — updater plan

Reviewer: design critic (fresh context, read-only).
Artifact: `docs/tasks/updater/plan.md` (round 0, "draft → reviewed").
Date: 2026-12-02.

Verdict: **not ready to build.** The problem is right and the trust chain is
sound, but REQ-6 hand-rolls a process handoff the pinned `rune` already
provides, the rollback section describes a file that is deleted one second after
the update, and the compiled verify key is currently 64 zeros with nothing
checking it. Those three are fix-first.

Note on tree state: `crates/bionichat-core/src/update/{mod.rs,tests.rs}` exist
(mtime 20:25 today) and implement REQ-1..3 partially. This review judges the
plan, and cites the tree only where the plan and the tree disagree.

---

## Q1 — Right problem, smallest solution

### D-1 · Blocker · REQ-6 steps 3–4 and the `AddrInUse` retry

**What the plan says.** "Spawn the exe at the running path, detached. Exit the
process." Plus "The new process may race the old one for the hub port, so
`Hub::serve` retries `AddrInUse` for up to 10 s".

**What the framework already does.** The pinned Rune rev
(`Cargo.toml:22`, `rev = 4918969f…`) ships both halves:

- `AppHandle::relaunch()` — `~/.cargo/git/checkouts/rune-c9b805e9ed8a3730/4918969/crates/rune/src/app.rs:1436`:
  "Quit the app as `AppHandle::quit` does, then start it again with the same
  arguments once this process has exited ([`Tx::relaunch`])."
  `Tx::relaunch` is `crates/rune/src/el/tx.rs:523`, callable from a press
  handler, which is exactly where the About button lives.
- `rune::single_instance(id)` — `crates/rune/src/open_url/instance.rs:64`, re-exported at
  `crates/rune/src/lib.rs:240`. Doc: "A launch that reaches the first while it
  quits (its windows closing) starts the app again once that process has
  exited, as `Tx::relaunch` does, instead of being lost with it." Changelog
  `changelog/unreleased/2026-11-10-relaunch.md`: "The new process waits for the
  old one to exit before `single_instance` or its first window, so it finds the
  app's claim and files free."

**Failure this causes.** The hand-rolled version has no single-instance claim:
`grep -rn "single_instance" crates/ tools/` returns **zero hits**, so the
comment at `crates/bionichat/tests/ergonomics.rs:382` ("the headless run takes
the app's single-instance slot") is a stale claim, not a fact. Consequences
today, and after the updater:

1. Spawn-then-exit gives a window where two processes own the same state files
   (`sessions.json`, `registry.json`, `prefs.json` — `app.rs:167-215`) with
   last-writer-wins. A session opened in that window can be lost.
2. The new process starts `TunnelManager::start(8787)` unconditionally
   (`main.rs:78-98`) while the old tunnel client is still registered — see D-9.
3. The plan's retry is a workaround for a race the framework removes, and it
   still leaves "two windows, one hub" possible for a second manual launch,
   which REQ-6 claims to fix ("also fixes double-launch today") but does not.

**Fix.** Call `rune::single_instance("com.youssefvdel.bionichat")` first in
`main`, returning from `main` when it is false (before the `--mcp-core` branch,
so a second `--mcp-core` child is unaffected — separate id or skip the call for
that mode). Replace REQ-6 steps 3–4 with `Tx::relaunch()` from the press
handler. Keep the `AddrInUse` retry only as crash recovery for a zombie
previous process, and say so — do not sell it as the update path.

### D-2 · Major · REQ-6 step 2, and the "Self-replace leaves a broken exe" risk row

**What the plan claims.** "`self-replace` moves the old file aside first; on
failure the path still holds a runnable exe."

**What the crate actually does** (`self-replace` 1.5.1, `src/windows.rs:282-291`,
read from the published crate today):

```rust
let exe = env::current_exe()?.canonicalize()?;
let old_exe = get_temp_executable_name(get_directory_of(&exe)?, RELOCATED_SUFFIX);
fs::rename(&exe, &old_exe)?;                      // launch path now EMPTY
schedule_self_deletion_on_shutdown(&old_exe, None)?;  // helper spawned, will DeleteFileW(old_exe)
let temp_exe = get_temp_executable_name(get_directory_of(&exe)?, TEMP_SUFFIX);
fs::copy(new_executable, &temp_exe)?;             // can fail: disk full, AV lock
fs::rename(&temp_exe, &exe)?;                     // can fail
```

**Failure.** Any error after line 285 (copy fails, AV quarantines the temp copy,
rename over the target denied) returns `Err` with **no executable at the launch
path**, and a helper process that deletes the relocated original the moment this
process exits. The user's shortcut is dead and the only copy is about to be
deleted. `spawn_tmp_exe_to_delete_parent` can also fail *after* the rename
(`windows.rs:286`), with the same result.

**Fix.** Treat `self_replace` as able to lose the install. On `Err`: stat the
launch path; if it is missing, `fs::copy(&staged, &launch_path)` from the
already-verified staged exe and keep running. Do not exit on error — report in
About (needs D-6). Then correct the risk row: the mitigation is a restore step,
not a property of the crate.

### D-3 · Major · Rollback

**What the plan says.** "The previous exe stays beside the running one as
`bionichat.<random>.old` until `self-replace` cleans it, so a manual restore is a
rename."

**Reality.** The real names are `.<stem>.<random>.__relocated__.exe` and
`.<stem>.<random>.__temp__.exe`, written **into the exe's own directory**
(`windows.rs:236-256, 284-289`). The relocated original is passed to a spawned
deleter that waits for this process to exit and then `DeleteFileW`s it
(`windows.rs:164-169`). One second after a successful update there is no
previous exe to rename.

**Failure.** An operator following the rollback section during an incident
hunts for a file that no longer exists, on the worst possible day.

**Fix.** Write the true rollback: re-download the previous signed manifest and
apply it (needs a downgrade path — today `is_newer` refuses), or keep the
applied artifact under `<state>/updates/<version>/` and copy it back. Say
plainly that the old exe is destroyed, and that the plan's "publish 0.1.2 with
the old binary" is the only supported direction.

### D-4 · Blocker · REQ-3 and REQ-8 (key handoff)

**What the tree has now.** `crates/bionichat-core/src/update/mod.rs:19`:
`pub const PUBLIC_KEY_HEX: &str = "0000…0000";` (64 zeros). No test asserts it
is not the placeholder; `scripts/release.sh` does not exist yet, so nothing
compares it against the signing key.

**Failure.** Ship 0.1.1 with that constant and every install rejects every
future manifest — and the failure is *unfixable by update*, because the very
mechanism being fixed is the one that is broken. Each install must be replaced
by hand. This is the one mistake in the design that has no remote recovery.

**Fix.** Two checks, both cheap:
1. A test: `PUBLIC_KEY_HEX != "0".repeat(64)` and
   `VerifyingKey::from_bytes(...)` succeeds.
2. In `release.sh`, before signing: `openssl pkey -in release-key.pem -pubout`
   → derive the 32 raw bytes → compare to `PUBLIC_KEY_HEX` **parsed out of
   `update/mod.rs`**; refuse on mismatch. (The derive was proven today: `tail -c
   32` of the DER `-pubout` gives the raw key, see Verified below.)

### D-5 · Major · REQ-4/REQ-6 (nothing checks that the zip holds *this* version)

The chain verifies who wrote the manifest and that the bytes are the zip the
manifest names. Nothing verifies that the exe **inside** the zip reports the
version the manifest names. A release built from a stale tree, or zipped before
the version bump, installs silently: About still shows the old version, the next
check offers the same update, and the user has an install loop with no error to
report.

**Fix.** Add `--version` to the binary (it has `--mcp-core` and `--tree` only,
`main.rs:180, 207`), run `staged --version` before `self_replace`, and refuse
with a named error when it disagrees with `manifest.version`. This also gives
ACC-7 a machine-checkable "the new build is running" fact.

### D-6 · Major · REQ-7 (no carrier for the update state)

`settings/about.rs:17` is `pub(crate) fn about(k: &Kit)` — it takes no state, and
it is drawn from a `match s.page` at `settings/mod.rs:122`. The window repaints
only when `stamp()` changes (`main.rs:116-121`), and `stamp()` hashes the fields
of `Polled` (`main.rs:129-173`). A background check whose result lives in a
local `OnceLock` or a task-local never reaches the paint: the row reads
"Checking…" forever, or the page never shows the result at all.

**Failure.** Silent: the press appears to do nothing, which is the exact failure
mode the plan's own success criteria are written against.

**Fix.** Name the carrier in REQ-7: a hub field (polled via `Polled` and folded
into `stamp`, like `link` and `servers`) or a `static` read at paint time, and
`about(s, k)`. State machine: `Idle | Checking | Available | Downloading |
Ready | Failed(String)`, one value, one owner.

### D-7 · Major · REQ-6 and the "A failed spawn is reported, not silent" claim

`main.rs:16`: `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`.
In the shipped build there is no console, so `eprintln!` at `main.rs:44`, `:64`,
`:89` and `:96` goes nowhere. Every failure the plan routes to "reported" is
invisible in the artifact a user actually runs.

**Failure.** Old process exits, new one cannot bind (10 s elapsed), and the user
gets a window with no hub, no link, no reason — or, with D-1 unfixed, no window
at all.

**Fix.** Surface hub/tunnel/update failures in the UI you are already building:
the About page gets a "Hub: cannot bind 127.0.0.1:8787 — another copy is
running" line, or Connection gets one. Add that to REQ-7's state line.

---

## Q2 — What fails in the real world

### D-8 · Major · REQ-6/REQ-7 ("apply on press, relaunch" with live sessions)

Covered at length under Q4; listed here because the user-visible failure is
"an agent's tool call dies mid-write". Fix in D-8's own section below.

### D-9 · Major · REQ-6 (the tunnel is not in the plan's race list)

`main.rs:78-98`: when `BIONICHAT_PUBLIC_URL` is unset, each process constructs a
`TunnelManager` from the stored identity and calls `start(8787)`. The plan's
retry covers `TcpListener::bind` only. During the overlap the old tunnel client
is still registered under the same stored identity, so the new start either
takes over, errors, or yields a different URL — and `set_public_url(None)`
blanks the Address row while clients still hold the old link.

**Fix.** With D-1 (`relaunch` waits for exit) this mostly disappears: say so.
If the hand-rolled path is kept, stop the tunnel before exit
(`TunnelManager` is already in a `OnceLock` with start/stop reachable from
Settings, `main.rs:76-97`) and wait for it before `process::exit`.

### D-10 · Minor · REQ-9 (`update_feed` in per-user prefs, shared by two installs)

`app::state_dir()` is per-user (`app.rs:25-43`), not per-install. Two copies of
the exe on one machine share `prefs.json`, `registry.json` and
`<state>/updates/`. A loopback feed set for ACC-7 on one install silently
redirects the other install's checks to a dead localhost — a "feed unreachable"
error with no user action that explains it. `registry.json` also stores the
absolute `--mcp-core` path of whichever process called `prepare` last
(`app.rs:173-185`), so the two installs hand each other's binary to the hub.

**Fix.** Scope the override to the test path: read `BIONICHAT_UPDATE_FEED` from
the environment for ACC-7 instead of persisting it, or key the pref by exe path.
Delete REQ-9's "hosting can move without a code change" justification — the
compile-time constant is the safer default for a URL that must be trustworthy.

### D-11 · Minor · REQ-4 (no `.part`, no atomic name)

"streams the zip into `<state>/updates/<version>/`, then checks `size` and
`sha256`". A laptop that suspends mid-download and is killed, or a process exit
during `apply`, leaves a truncated file **at the final name**. Nothing in the
plan says a later check re-downloads when the file exists.

**Fix.** Write to `<version>.zip.part`, `fsync`, `sha256` the part file, then
rename. Delete on any mismatch or error. Never trust an existing final file
without re-hashing it.

### D-12 · Minor · REQ-1 (a proxy or captive portal is reported as tampering)

Verification runs first over the raw bytes (correct), so an HTML login page
served with 200 fails as `signature: the manifest does not match the release
key` — the user is told the release is forged. Today's live feed actually
returns `404` with a 9-byte `text/plain "Not Found"` body (probed below), which
lands in the same misleading bucket.

**Fix.** Before verification: check status, `content-type` contains `json`, and
the first non-space byte is `{`; report those as a `feed` error with the status
code. Keep signature second. Never parse-and-act before verification.

### D-13 · Minor · REQ-6 step 1 (the preflight tests the wrong operation)

The probe creates and removes a file. `self_replace` does: **rename the running
exe**, create a copy in the same directory, **rename that copy over the target**.
Windows ACLs routinely allow `CreateFile` in a directory while denying
`DELETE`/rename on entries; a read-only attribute on the exe has the same
effect. A create+remove probe passes and step 2 fails — after which D-2 applies.

**Fix.** Probe the two operations actually used: create `probe.tmp`, rename it
to `probe2.tmp`, delete it, in the **exe's own directory**. Refuse with the same
`EXE_DIR_READ_ONLY` sentence when either fails.

### D-14 · Minor · REQ-5 (no size bound on extraction)

The zip is verified by hash, so this is not an attacker control — but a build
mistake (or a 20 MB zip carrying a 900 MB debug exe) fills the disk and the
staged copy is then rejected at a confusing point.

**Fix.** Cap the extracted entry at, say, 4× the manifest's `size` and refuse
otherwise, naming the entry.

### D-15 · Minor · REQ-7 (press re-entrancy)

"Check for updates" and "Restart and update" have no busy guard. Two presses
start two tasks; both write `<state>/updates/<version>/` and both may call
`self_replace`.

**Fix.** One state value behind a mutex (D-6's state machine), buttons disabled
unless the state allows them, and a test that a second `check` while
`Downloading` is a no-op.

### D-16 · Nit · REQ-8/release (argument form and `--dry-run`)

ACC-5 runs `release.sh 0.1.1 --dry-run` and then verifies `dist/latest.json`.
REQ-8 never defines `--dry-run`, and a dry run that writes a signed manifest is
not a dry run. Also: the tag is `v0.1.1` and the manifest `version` is `0.1.1`
(the tree already tolerates the `v`, `update/mod.rs:74`), so the script's
argument must be documented as the bare `0.1.1`, or it will reject the form
people type.

**Fix.** Define `--dry-run` as "build and print, write nothing", and give ACC-5
a non-dry run into a temp `dist/`. Say `scripts/release.sh 0.1.1`.

### D-17 · Nit · REQ-2 (`channel` is written and never read)

One channel is a non-goal, so the field is data nobody validates. Either the app
refuses a manifest whose `channel != "stable"` (one line, and it is the field the
plan says makes a second channel "data, not code") or delete it from REQ-2.

---

## Q3 — Trust model

Sound for what it claims: signature over the exact manifest bytes → `sha256` +
`size` over the zip → extract one named entry to a fixed path. A compromised
download host cannot forge a manifest, and cannot swap the zip because the hash
lives inside the signed document. The transport being plain HTTPS is not load
bearing; the `url` inside a signed manifest may even be `http://` without
weakening the guarantee. That reasoning is correct and should stay written down.

What it does not cover, and whether that is acceptable:

1. **Post-install integrity.** Anyone who can write the exe's directory can
   replace the binary; the signature is not re-checked at startup. Acceptable —
   that attacker already runs as the user. Worth one sentence so nobody thinks
   the signature protects the installed file.
2. **OS publisher identity (Authenticode).** A stated non-goal, so the design
   stands — but the plan must name the consequence: Defender or a managed
   endpoint may hold or quarantine a just-written exe, making `self_replace`
   fail with an access error. That failure needs a sentence in the UI (D-2,
   D-7), not a surprise.
3. **Key rotation.** `update/mod.rs:16-18` says a rotation ships one release
   signed with the old key. Fine, but it is not in the plan and the plan is what
   an operator reads. Add it under Rollback, next to the "losing the key means
   every install must be replaced by hand" line that is already there.
4. **Placeholder key.** D-4. This is the trust model's single point of failure
   and it is currently mis-set in the tree.
5. **Key file location.** `~/.config/bionichat/release-key.pem` is a Unix path;
   the release host in this plan is the Linux box, the target is Windows. Say
   which machine holds the key, because the plan's own threat surface is "one
   person, two machines".

---

## Q4 — "Apply on press, relaunch" with live MCP sessions

The press is right: no silent network, no silent restart. Unconditional relaunch
is not.

What actually survives a restart (verified in the tree): OAuth grants
(`oauth.json`), visits and tombstones (`sessions.json`), projects, prefs,
the access secret (`access.json`), and the tunnel **hostname**, which comes from
the stored identity rather than the process
(`app.rs:167-215`, `main.rs:76-98`). So a reconnecting client keeps its URL and
its grants.

What does not survive:
- every in-flight tool call — `write`/`edit` truncated mid-file, a `bash` call
  killed with its child (§`registry/mod.rs:284-300`: the built-in server is this
  exe spawned as a stdio child, so the children die with the window);
- the approval queue (`hub/approval.rs`);
- the connection itself: a client sees `ECONNREFUSED` for the restart window,
  and Claude Desktop and friends do not always retry — the user may be left
  with "server disconnected" and a manual reconnect.

**D-8 (own id).** The hub already knows: `Hub::busy_sessions()`
(`hub/sessions.rs:291`) reports visits with a call in flight, and it is already
polled into `State` (`main.rs:110`). The plan ignores a signal it gets for free.

**Fix.** Disable "Restart and update" while `busy` is non-empty and say why
("2 sessions running a tool call"), or offer "Restart when idle". For an app
that is a coding agent's hub, cutting a `write` in half is a data incident, not
an inconvenience. Keep the unconditional path for `busy.is_empty()` only, and
say in REQ-7 that a client may need to reconnect.

---

## Q5 — Unowned risk, silent steps

Silent-by-construction steps: D-4 (zero key), D-5 (wrong version, loop with no
error), D-6 (result never repaints), D-7 (`eprintln` in a windowless build),
D-15 (double press). Unowned risks: the tunnel overlap (D-9) is not in the risk
table at all; the two-process state-file window (D-1) is not either — the risk
table lists "Old process still holds the port" and stops at the port.

Two risk-table entries need an owner and a check, not a likelihood:

- **"Self-replace leaves a broken exe if the copy fails midway"** — the
  mitigation is factually wrong (D-2). Replace it with the restore step and a
  test that simulates a failing rename (a read-only target file in a temp dir).
- **"Two releases racing (upload mid-update)"** — "a partial asset 404s and is
  retried next press" is only true if the 404 is reported as `feed` (D-12) and
  if a failed check leaves the state at `Idle` rather than stuck in
  `Checking…`/`Downloading…`.

---

## Checked and correct — do not redo

| # | Claim | How it was checked |
|---|---|---|
| 1 | `self-replace` **1.5.1** is current | `crates.io/api/v1/crates/self-replace` → `max_stable_version: 1.5.1`, updated `2026-10-26` |
| 2 | `ed25519-dalek` **3.0.0** is current | same endpoint → `3.0.0`, updated `2026-07-06` |
| 3 | `zip` **9.9.0** is current | same endpoint → `9.9.0`, updated `2026-11-28` |
| 4 | A3: openssl raw Ed25519 is standard Ed25519 | `openssl version` → 3.5.5; `genpkey -algorithm ED25519`; `pkeyutl -sign -rawin` → **64 bytes**; `pkeyutl -verify -rawin` → "Signature Verified Successfully". RFC 8032 pure Ed25519, the scheme `verify_strict` checks. The remaining link is dalek accepting it — see OPEN-1 |
| 5 | A2: the feed URL works unauthenticated | `GET /repos/youssefvdel/bionichat` → `"private": false`; `releases/latest/download/latest.json` → 302 to `…/download/v0.1.0/latest.json`, then **404** today (asset not uploaded) |
| 6 | Version comparison is numeric and tolerates `v` | `update/mod.rs:73-93`; tests `update/tests.rs:90-99` cover `0.10.0 > 0.9.9`, `v0.1.1`, prerelease, garbage |
| 7 | Clock skew is a non-issue | nothing in `check`/`verify`/`parse` reads a clock; `published_at` is stored and unused. Say this in the plan so it is not "fixed" later |
| 8 | Sign-then-hash-then-extract order is right | manifest sig → `sha256` of zip → extract one fixed name. Correct chain; keep the comment that a bare sha256 would prove nothing |
| 9 | The 600-line gate is real and REQ-9 fits | `scripts/check-file-size.sh` `LIMIT=600`; `prefs.rs` is 501 lines, `hub/mod.rs` 541, `about.rs` 64 — headroom is fine |
| 10 | REQ-9 can be added without resetting prefs | `prefs.rs:406-430` loads via a `Stored` struct of `Option`s, so a new key is additive |
| 11 | The About page and its rail entry already exist | `settings/mod.rs:35-74` (`Page::About`, `icons::INFO`), `settings/about.rs` renders `about-version` from `CARGO_PKG_VERSION`. REQ-7 is an **extension** of this page, not a new page — reword it |
| 12 | The hub binds once, no retry today | `hub/mod.rs:451-455`: one `TcpListener::bind` then `axum::serve`; the plan's premise for REQ-6's retry is accurate |
| 13 | `Windows-subsystem` hides stderr | `main.rs:16` — basis for D-7, verified, not assumed |
| 14 | `state_dir()` survives an update | `app.rs:25-43`, per-user, under `%LOCALAPPDATA%`; an update does not touch it |

---

## OPEN — nothing below is decided

- **OPEN-1 · Does dalek 3.0.0 `verify_strict` accept an openssl-made
  signature?** The suite signs with a dalek `SigningKey` (`update/tests.rs:12-20`),
  so A3 is assumed, not proven. Probe: commit a fixture — `latest.json` bytes,
  and a `.sig` produced by the `release.sh` script — plus a test that verifies
  it with `PUBLIC_KEY_HEX`'s test key. That is the only way the release step and
  the app are proven to agree before the first real release.
- **OPEN-2 · Does `AppHandle::relaunch()` re-exec the swapped exe on Windows in
  this build?** The doc says "starts it again with the same arguments once this
  process has exited"; that is `current_exe()` at re-exec time, which should be
  the new file. Probe: ACC-7 with `Tx::relaunch` instead of a manual spawn, and
  assert the new PID's image path and version.
- **OPEN-3 · Do tool-call children outlive the window today?** No `Command::new`
  exists in `bionichat-core` outside tests, so the stdio child is spawned by the
  rmcp transport, not by this repo. Probe: `grep -rn "TokioChildProcess\|child"
  crates/bionichat-core/src/hub/` and check whether `kill_on_drop` is set. This
  decides how bad D-8 is.
- **OPEN-4 · Is there a `v0.1.0` release asset to update *from*?** The redirect
  resolves to `v0.1.0`, but `latest.json` 404s — so ACC-7's loopback feed is the
  only end-to-end path until a real asset is uploaded. Confirm the release
  exists and what it contains before quoting "v0.1.0 → v0.1.1" as the test.
- **OPEN-5 · `self-replace` brings `unsafe` code and a `.CRT$XCV` pre-main
  hook** (`windows.rs:114-116`) into a repo whose CONSTRAINTS rule 6 says
  "nothing else may use `unsafe`". Third-party crates are the documented
  exception (`vendor/opentunnel`), but this one runs **before `main`**. Probe:
  add it to CONSTRAINTS' exception list with the reason, and confirm the pinned
  `x86_64-pc-windows-msvc` toolchain honours the link section. Until then this
  is an unrecorded change to the bar.
