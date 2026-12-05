# Update system — plan of record

Status: **built, judged PASS**
Round: 3 (41 findings from three lenses, then two judge passes; `review-judge-3.md` = PASS)
Owner: orchestrator
Date: 2026-12-02

## P0 — Frame

**Goal.** A user running the shipped `bionichat.exe` opens Settings → About,
presses *Check for updates*, and the next published build is installed and
running — without an installer, an admin prompt, or a second binary.

**Why now.** Every fix ships today by `tar | ssh` + `cargo build --release` +
Task Scheduler, to one machine. A stale copy is indistinguishable from a broken
one the moment anyone else runs it.

**Non-goals**
- Differential patches (revisit at 100+ MB artifacts or 10+ installs).
- A `beta` channel. `channel` is validated and must read `stable`; a second
  channel is data, not code.
- Authenticode (a purchase). Consequence named: SmartScreen on first run, and
  an endpoint security product can hold the exe `self-replace` writes.
- macOS. Target keys are `cfg!`-derived, so it is data.
- Downgrade. The manifest only moves forward (see Rollback).

**Success, as numbers**
- `--update` from 0.1.0 to 0.2.0 on the PC completes in < 60 s over loopback,
  exits 0, and `--version` then prints 0.2.0.
- A changed manifest body is refused (tests: a changed field, and one flipped byte).
- Zero network calls without a press: no check on launch.

**Kill criteria.** If a swap cannot be proven on Windows, stop and report. Do not
ship a hand-rolled second binary.

## P1 — Grounded facts (all re-checked 2026-12-02)

| Thing | Version | Proof | Note |
|---|---|---|---|
| `self-replace` | 1.5.1 | crates.io; **source read** | Windows: rename running exe aside → copy new → rename in. Failure after the rename leaves the path empty → we pre-copy and restore (see REQ-6). |
| `ed25519-dalek` | 3.0.0 | crates.io; docs | verify-only, `default-features = false, features = ["alloc"]` |
| `zip` | 9.9.0 | crates.io; compiled | `deflate` only |
| `openssl` | 3.5.5 on this box | round trip | `pkeyutl -sign -rawin` → 64 raw bytes; **base64 in the `.sig`** (a raw 64-byte file would fail verification) |
| feed | `https://raw.githubusercontent.com/youssefvdel/bionichat/update` | repo public | A **branch**, not `releases/latest`: that URL follows the newest tag, so one tag published without the manifest would break every install. |
| key | `~/.config/bionichat/release-key.pem` (0600, Linux only) | generated, pubkey `7af72f57…3e79` compiled in | `release.sh` refuses to sign when the key's public half ≠ the compiled constant |
| `rune` | rev `4918969f` | source | `single_instance(id)` and `AppHandle::relaunch()` — the framework's own handoff, which waits for the old process |

## P2 — The work

### REQ-1 Feed and check
`update::check(feed, current)` GETs `<feed>/latest.json` and `.sig`. Status is
checked, then the body is required to look like JSON (content type or a leading
`{`) — a proxy or captive portal is a `feed` error, not "forged release" — and
only then is the signature verified over the **exact bytes**, before any field
is read. Version compare is numeric, tolerates a `v` prefix, and refuses to move
on an unparseable version.

### REQ-2 Manifest
`{version, channel, published_at, notes_url, targets{<os-arch>:{url,size,sha256}}}`.
`channel` must be empty or `stable`. A release without this platform is named.

### REQ-3 Signature
Detached Ed25519 over the manifest bytes, **base64** in `latest.json.sig`.
`PUBLIC_KEY_HEX` is compiled in and is the real key — a test asserts it is not
the zero placeholder, and a checked-in `openssl`-made signature must verify with
it (this is what proves the release tool and the app agree; without it a key
mismatch ships silently and is unfixable by update).

### REQ-4 Download
Streams into `<state>/updates/<version>/bionichat.zip.part`, checks size and
SHA-256, `fsync`s, then renames. Any mismatch deletes the `.part`; the final
name only ever holds a verified file.

### REQ-5 Extract
The single entry `bionichat[.exe]` at the archive root; any entry with `..`, a
leading `/`, or a backslash is refused. Size capped at 4× the manifest's size.
Unix gets mode 0755 (an extracted build that cannot run is not installed).

### REQ-6 Verify the build, then apply
1. Run the staged `bionichat --version`; it must print the manifest's version.
   This is the only check that catches a manifest pointing at the previous
   archive — everything else would verify.
2. Preflight the exe's own directory with the **same operations** the swap uses:
   create, rename, delete.
3. Copy the running exe to `<state>/updates/previous/` (the way back).
4. Copy the staged build beside the target and verify the bytes.
5. `self_replace` from that sibling. On error, if the launch path is now empty,
   copy the verified build there and report: the app still starts.
6. With a window: `AppHandle::relaunch()` from the poll loop. Rune starts the
   same path with the same arguments once this process has exited, so the new
   process never fights for the port, the tunnel identity, or the state files.
   Headless (`--update`): apply and exit 0.

### REQ-7 UI — Settings → About
`about(s, k)` gains an Updates section: one state line and one button —
*Check for updates* → *Download* → *Restart and update* (disabled while
`busy` is non-empty, with the reason) → *Restarting…*. Errors show in the same
row. Because a release build has no console, the page also shows the last
public-link failure.
State machine: `Idle | Checking | Available | Downloading | Ready | Failed`,
one value in one `static`, copied into `State` by the 400 ms poll and folded
into `stamp()` — which is the only thing that repaints. `Ready` becomes
"Restarting…" once the swap is done; there is no separate terminal state,
because the poll that would paint it is the one that relaunches.

### REQ-8 One window
`rune::single_instance("com.youssefvdel.bionichat")` before the window exists.
A second launch hands its arguments over and exits; a launch that arrives while
the app restarts starts it again instead of being lost.

### REQ-9 Built-ins merge on update
`registry::merge_builtins`: built-ins whose transport is stale are repointed at
the running exe, built-ins this build no longer ships are dropped, new ones are
added, and every non-builtin server is untouched (tested byte-for-byte).
*Policies* are untouched by construction: the function takes `&mut Vec<ServerSpec>`
and cannot reach the map.

### REQ-10 Release
`scripts/release.sh <bare version>`:
1. Refuses when `crates/bionichat/Cargo.toml` disagrees, when the key's public
   half ≠ `PUBLIC_KEY_HEX`, or when the version is not bare.
2. Builds the host target, zips `bionichat[.exe]` + `packaging/README.txt`.
3. Builds the manifest from `dist/<version>/*` **only** — a target left from an
   older version cannot be published under this one; a missing artifact is a
   hard error. `scripts/collect.sh` moves another machine's zip in.
4. Signs with openssl → base64.
5. Runs `verify-manifest` against the compiled key, then prints the publishing
   commands (`update` branch first, then `gh release create`). Uploading needs
   an authenticated `gh`, so it is never implicit.
`--dry-run` builds and prints, writes nothing.

### REQ-11 First run
The zip carries `README.txt` (keep the folder, SmartScreen's *Run anyway*, where
state lives, how updates work). No installer — that is Rune's bundler, deferred.

## ACC (runnable)
| # | Check | Command | Status |
|---|---|---|---|
| ACC-1 | 29 update tests: signature tamper, size/sha mismatch deletes, zip-slip, missing/oversized exe, wrong-version build refused, read-only dir, preflight, sweep keeps `previous`, version parsing, `openssl` signature verifies with the compiled key, non-zero key | `cargo test -p bionichat-core update` | **pass** |
| ACC-2 | built-in merge: add / drop / repoint / user server byte-identical | `cargo test -p bionichat-core registry` | **pass** |
| ACC-3 | window + scene gate, About row present | `cargo test -p bionichat` | **pass** |
| ACC-4 | lints + 600-line gate | `cargo clippy --workspace --all-targets -- -D warnings && bash scripts/check-file-size.sh` | **pass** |
| ACC-5 | release produces a manifest the app's own verifier accepts, with every target in `dist/<version>`; a target directory without its zip is refused | `bash scripts/release.sh 0.1.0` | **pass** on the signing box (2 targets). `dist/` is build output and is not committed, so it is not reproducible from a clean tree without rebuilding both targets. |
| ACC-6 | `--version` prints the crate's version | `cargo run -q -p bionichat -- --version` | pass |
| ACC-7 | E2E on the PC: 0.1.0 → 0.2.0 over loopback, `--version` shows 0.2.0, `previous/` kept, registry unchanged | run on `youssef-pc` | transcript in `verify.md`; the driving `.bat` files were throwaway and are not committed |

## Round 3 — second judge pass
| id | Fix |
|---|---|
| J-8 (Major) | The publish block is a heredoc, so `$asset` was expanded when the script ran, not when it is pasted — `set -u` killed the run after "manifest verifies". Escaped. Verified: `bash scripts/release.sh 0.1.0` with both targets present exits 0 and prints the block. |
| J2-1 | `verify.md`'s release row is a passing gate again (exit 0, re-run). |
| J-14 | Fixed properly: `update::stage(release, state)` is now the **only** path — it calls `staging_version` before joining, and both the About button and `--update` call it. Duplicate download/extract/verify code deleted. |
| J2-5 | The version-mismatch test now goes through `stage`, so a dropped check in the shared function turns it red. |
| J-11 | Plan's tamper line reworded; the suite has a changed field and one flipped byte. |
| J2-3 | Test counts corrected in both documents (29 `update::` tests; the filter also matches one registry test). |
| J2-4 | Unused-import, `let _ =` silencing and the dead `_unused` helper removed from `fetch_tests.rs`. |
| J2-6 | The view carries `restarting`, so the Ready button is disabled from the moment the swap lands. |

## Round 2 — judge findings closed
| id | Fix |
|---|---|
| J-1 (Major) | The two claims now have tests: `a_body_that_is_not_json_is_a_feed_error_not_a_forgery` and `a_manifest_pointing_at_the_previous_build_is_refused`, plus `a_single_byte_of_tampering_is_refused`. The comparison moved into `update::accept_version` so the library owns it and both call sites go through `update::stage`. 29 `update::` tests pass. |
| J-2 | `Stage::Restart` deleted — the poll that would paint it is the one that relaunches. `Ready` + detail "Restarting…" instead. |
| J-3 | Explicit arms: `Checking` → disabled "Checking…", `Downloading` → disabled "Downloading…". No press can do nothing silently. |
| J-4 | The rollback copy is now fatal: no copy at `updates/previous/`, no swap, and the message names the path. |
| J-5 | `sweep` matches `.new` and `.new.exe`, so a Unix leftover is removed too. |
| J-6 | `apply_and_restart` returns early when `restart` is already set, and clears `staged` — a second press cannot overwrite `previous/`. |
| J-7 | A target directory without its zip is a hard error (`… has no bionichat-windows-x64.zip — collect that target first`, verified). |
| J-8 | The printed steps create the release once and upload every `dist/<version>/*/*.zip`. |
| J-9 | A `v` prefix is refused, not stripped. |
| J-14 | `update::staging_version` refuses `/`, `\\` and `..` before the version becomes a path. |
| J-10, J-11, J-12 | Documentation corrected above: ACC-5 is marked reproducible only on the signing box, ACC-7 is a transcript, the tamper claim is "a changed body and one flipped byte", and policies are "untouched by construction". |
| J-13, J-15 | Trust boundary noted (a writer of the staging directory can already write the install directory); the scene-gate flake was the parallel test binaries meeting `single_instance`, now skipped for `--tree` — three consecutive green runs. |

## Round 1 — every finding answered
| id | Answer |
|---|---|
| D-1, Z-7 | Fixed: `single_instance` + `AppHandle::relaunch()`. The `AddrInUse` retry is gone; there is no overlapping pair to retry for. |
| D-2, R-3 | Fixed: pre-copy beside the target, verify bytes, restore the launch path if the crate fails after its rename. Risk row corrected. |
| D-3 | Fixed: `<state>/updates/previous/` holds the build that was running; `sweep` never touches it. The plan no longer claims a `.old` file survives. |
| D-4, R-5 | Fixed: real key generated, public half compiled in, `release.sh` refuses a mismatch, `verify-manifest` runs inside the release, tests assert non-zero and verify an openssl-made signature. |
| D-5 | Fixed: `--version` + the staged build is executed and compared before any swap. |
| D-6 | Fixed: `state/update.rs` owns one value; `Polled` carries it; `stamp()` includes it. |
| D-7 | Partly: About shows the last public-link error and every update error. Deferred: a general log file. |
| D-8 | Fixed: *Restart and update* is disabled while a session has a tool call in flight, and says why. |
| D-9 | Fixed by D-1: the relaunch waits for exit, so one tunnel client at a time. |
| D-10, Z-14 | Fixed: the feed override is `BIONICHAT_UPDATE_FEED`, not a saved pref; two installs sharing a state dir cannot redirect each other. |
| D-11 | Fixed: `.part` + fsync + rename. |
| D-12 | Fixed: status, content type and a leading `{` are checked before verification. |
| D-13 | Fixed: the probe renames and deletes, in the exe's directory. |
| D-14 | Fixed: 4× cap on the extracted entry. |
| D-15 | Fixed: `check`/`install` return early unless the state allows them; one state value. |
| D-16 | Fixed: `--dry-run` writes nothing; the version argument is bare and documented. |
| D-17 | Fixed: a manifest whose `channel` is neither empty nor `stable` is refused. |
| R-1 | Fixed: no extra crate or binary; the release check is `cargo run --example verify-manifest`. |
| R-4 | Fixed: the signature is base64 in the `.sig`; the fixture proves the format. |
| R-11 | Fixed: one feed, the `update` branch; the Plan and the code agree. |
| Z-1 | Fixed: the archive carries `README.txt` and `packaging/README.txt` is the source. |
| Z-2 | Fixed: the first updater release is **0.2.0**. 0.1.0 names two different programs (the old Tauri build and this one), so it is not a version anyone can update *from* except by hand. |
| Z-3 | Fixed: the feed is a branch, and `release.sh` prints the check that the published URL parses. |
| Z-4 | Fixed: the manifest is built from `dist/<version>/` alone, per-target hash computed there; a chained update test covers "replace an exe `self-replace` itself placed". |
| Z-5 | Fixed: REQ-9. |
| Z-6 | Documented: state written by a newer build is not downgrade-safe; the rollback paragraph says so and says to copy the state dir first. |
| Z-8 | Deferred with a reason: the root stays `current_dir`, which the relaunch preserves; the E2E asserts it is identical before and after. Named `BIONICHAT_ROOT` is not added — one more knob with no user. |
| Z-10 | Fixed: `merge_builtins` test asserts a user server's transport, headers and flags are byte-identical. |
| Z-11 | Deferred, written down: an opt-in check on launch. About stays the only surface until someone asks. |
| Z-12 | Fixed: read-only dir, zip-slip, chained apply, and the published-URL check are ACC rows. "Clean extract" remains the operator's step (no artifact is published yet). |
| Z-13 | Fixed: `sweep` at startup, `previous/` kept. |
| Z-15 | Fixed: SmartScreen sentence in `packaging/README.txt`. |
| OPEN-1 | Closed: `key_tests.rs` verifies a checked-in openssl signature with the compiled key. |
| OPEN-2 | Open: `relaunch` is Rune's, waits for exit, and is not yet exercised by a machine. The first press proves it; a failure is visible because the swap already happened. |
| OPEN-5 | Recorded: `self-replace` is the documented third-party exception for `unsafe`; note added to `CONSTRAINTS.md`. |

## Risks
| Risk | Likelihood | Mitigation, implemented |
|---|---|---|
| The crate fails after its rename | low | pre-copy + restore the launch path; the app still starts |
| AV holds the just-written exe | medium on Windows | named error in About; the old build is untouched until the rename |
| Endpoint policy blocks a signed-out binary | medium | SmartScreen instructions in `README.txt` |
| Feed branch deleted or renamed | low | the default is a constant; a release prints the URL check |
| Two releases racing | low | the manifest is built from one version dir; a partial asset fails the hash |
| User state lost by an update | very low | `merge_builtins` leaves non-builtins untouched; update touches only the exe |

## Rollback
The manifest only moves forward. To go back: copy
`<state>/updates/previous/bionichat[.exe]` over the running one and start it.
State written by a newer build is **not** downgrade-safe (the registry is
reserialized on every start), so take a copy of the state dir first — that is
the honest instruction, not "just publish the old binary".
Key rotation: ship one release signed with the old key, carrying the new key in
the binary; every install must accept it before the old key is retired.

## Deferred, written down
- Installer / Start-menu entry → Rune's bundler.
- Check on launch (opt-in, default off) and a status-strip row (Z-11).
- A general startup log file (D-7).
- `BIONICHAT_ROOT` (Z-8).
- Binary deltas.
