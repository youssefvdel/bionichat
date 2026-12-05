# Updater plan — zoom-out review

Reviewer lens: **what does this miss entirely?** No loyalty to the author.
Reviewed: `docs/tasks/updater/plan.md` (168 lines, status `draft → reviewed`, round 0).
Date: 2026-12-02. Tree at `043bcf4`, tag `v0.1.0`.

I did not audit the plan's library versions (that is the source-auditor lens), but I
did spot-check two of them so nothing below rests on an unverified claim:
`self-replace` max stable **1.5.1**, `ed25519-dalek` **3.0.0** (crates.io API, today).
They match the plan.

---

## What I read, and what it proves

| # | Evidence | Proves |
|---|---|---|
| E1 | `README.md:81-88` — "No packaging: no installer, no zip. That returns with the Rune bundler." | The plan's second user ("anyone given the zip") has no zip and no path to one. |
| E2 | `ls scripts/` → `check-file-size.sh` only | `scripts/release.sh` (REQ-8) does not exist. Nothing in the plan's release step has ever run. |
| E3 | `gh release view v0.1.0 --json assets` → `bionichat-win32-x64-0.1.0.zip` **201 941 398 B**, `bionichat-linux-x64-0.1.0.zip` **382 407 579 B**, `bionichat-macos.zip`, `SHA256SUMS`. **No `latest.json`.** | The only published `0.1.0` is the deleted Tauri app, not this Rune binary. Same version string, two different programs. |
| E4 | `curl -L -o /dev/null -w '%{http_code} %{url_effective}' …/releases/latest/download/latest.json` → **`404 https://github.com/youssefvdel/bionichat/releases/download/v0.1.0/latest.json`** | The feed URL in P1 is dead today, and it resolves through `releases/latest`, which is "newest non-prerelease tag", not "the tag that carries the manifest". |
| E5 | `crates/bionichat-core/src/app.rs:175-186` — `Some(existing) if !existing.servers.is_empty() => existing`, then `registry::refresh_builtin(...)` | An update replaces the exe; the registry is loaded as-is. Only `transport` of *existing* built-in names is refreshed. |
| E6 | `crates/bionichat-core/src/registry/mod.rs:248-255` — `save` = `to_string_pretty(registry)` of the typed struct; `:264-276` `refresh_builtin` matches by name | Every start **reserializes** the registry. Unknown keys are dropped (same contract `prefs.rs:404` documents). |
| E7 | `crates/bionichat-core/src/app.rs:89-100` — `STATE_FILES` includes `registry.json`, `prefs.json` | State lives in `~/.local/share/bionichat` (Unix) / `%LOCALAPPDATA%\bionichat` (Windows). `README.md:66` still says `com.bionichat.app`. |
| E8 | `crates/bionichat/src/main.rs:37-41` — `let root = current_dir(); prepare(root.clone(), root, 8787, public)` | The file tool's root **and** the skills dir are the process working directory, written into `registry.json` on every launch. |
| E9 | `crates/bionichat/src/main.rs:16-18` — `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` | A release Windows build has no console. `eprintln!` at `main.rs:43` goes nowhere. |
| E10 | `grep -rn "single_instance\|relaunch" crates/ tools/` → **no hits** | bionichat calls neither. `docs/HANDOFF.md:45` ("two instances refuse to run") is **false**: a second launch today fights for port 8787 and shows "hub stopped". |
| E11 | Rune at the pinned rev `4918969f`, `crates/rune/src/app.rs:1436` `pub fn relaunch(&self)`; doc at `:1433` "Quit the app as AppHandle::quit does, then start it again with the same arguments once this process has exited"; `crates/rune/src/quit/relaunch.rs:1-18` (`RUNE_RELAUNCH_AFTER`, 10 s wait, waits before the instance claim) | A relaunch-with-wait mechanism already exists in the dependency. REQ-6 does not mention it. |
| E12 | `crates/bionichat-core/src/prefs.rs:231` `pub struct Prefs` (no serde derives), `:20` `const VERSION: u32 = 1`, `:466-490` `save` writes a separate `Stored` shape; `settings.rs:9-17` is a second, core-owned file (`settings.json`) | `prefs.json` is the *window's* file. A core update check cannot see it unless the window wrote it, and there is a second settings file that already exists for core-owned flags. |
| E13 | `CHANGELOG.md` has `## [Unreleased]` and no released section; `README.md:5` badge reads `version-0.1.0` | Nothing gates docs against the version the release script publishes. |

---

## Findings

### Z-1 — The plan updates an app nobody can obtain. There is no first run.
**Severity: Blocker**

**Gap.** Every requirement is "replace the exe that is already there". The plan's own
user list says "then anyone given the zip" — but there is no zip, no folder layout, no
`Programs` directory, no shortcut, no README section that says "download this, unzip
here, run it". `README:81-88` says packaging does not exist. E1, E2.

**Why it hurts within three months.** The updater works for exactly one machine: the one
where `cargo build --release` was run by hand. On any other machine, nothing runs, so
nothing can update. Every bug fixed in those three months reaches an audience of one.
Worse, the first person given a bare `bionichat.exe` lands in `main.rs:37`'s
`current_dir()` — double-clicked from Downloads, the file tool's root is `Downloads`
(E8). It "works", so nobody reports it.

**Addition (small, now).** One requirement: the release step emits a *publishable
first-run archive* — the exe, a `README.txt` with the 3 steps, and a note that the folder
is the install. Plus one line in `README.md` replacing "No packaging" with the actual
download-and-unzip instructions. Nothing more: no installer, no registry keys.
**Deferred (written down):** a real installer is the Rune bundler's job — see the cut
list at the bottom.

---

### Z-2 — `0.1.0` names two different programs, so every version comparison in the plan compares the wrong thing.
**Severity: Blocker**

**Gap.** The published `v0.1.0` asset is the deleted Tauri app (E3, and `HANDOFF.md:13`
says so). The `0.1.0` on the Windows PC is a hand-built Rune binary. Same string. The
plan's success criterion ("an update from v0.1.0 to v0.1.1"), its rollback rule ("publish
the previous version again with a higher patch"), and `update::check`'s `major.minor.patch`
comparison all treat the version as an identity. It is not one.

**Why it hurts.** A user holding the *published* `0.1.0` has no updater in the binary, so
they can never move; a user holding the *built* `0.1.0` moves fine. Two populations, one
version, opposite outcomes, and no field anywhere distinguishes them. When the first
real bug is fixed and `0.1.1` ships, the person who downloaded the Tauri zip has to be
told "delete it, download again" — the exact thing the plan exists to end.

**Addition.** Do not ship an update *from* `0.1.0`. Publish the first updater release as
**`0.2.0`** (or `0.1.1` with a manifest that records `min_from: "0.1.1"`), and put one
sentence in the manifest schema and in About: builds older than the first updater release
must be replaced by hand once. Then the plan's E2E starts from a version that means one
thing.

---

### Z-3 — The feed URL is a 404 today and is not a stable address for a manifest.
**Severity: Blocker**

**Gap.** P1 row "GitHub feed URL" is recorded as verified. It returns **404** (E4). The
verification covered "assets download unauthenticated" (A2, which is true) and not "this
URL resolves to a release that carries `latest.json`" (which is false). `releases/latest`
is the newest non-prerelease *tag*; it does not look for the asset. So:
- now: every install's first check fails with a `feed` error, and About will say
  "unreachable" forever until a release carrying the manifest exists;
- later: one release created without `latest.json` — `check.yml` already runs on
  `tags: ["v*"]`, so any tagged build that uploads assets itself would do it — and every
  install in the field is bricked for updates, silently, until that release is deleted.

**Addition.** Publish the manifest at an address the repo controls independently of the
newest tag: a raw file on an `update` branch, or a dedicated `channel-stable` release that
is never re-created. Add ACC: after each release, fetch the *published* URL and assert it
parses and its `version` equals the tag. That is a 3-line `curl | jq -e` in the release
script, and it is the only check that catches this class.

---

### Z-4 — `dist/latest.json` is the file that will lie: it is hand-assembled from two machines and nothing makes its per-target hashes belong to its version.
**Severity: Blocker** *(this is the answer to review question 2)*

**Gap.** REQ-8 step 2 builds the **host** target. On this box that is `linux-x64` only. The
Windows zip can only be produced on `youssef-pc`, while the signing key lives at
`~/.config/bionichat/release-key.pem` on Linux (REQ-8's own text). So a release is: build
+ zip + hash on Windows → copy something to Linux → `release.sh` on Linux merges. Step 3
says "merge into `dist/latest.json` (keeps other targets)". Nothing checks that a
*retained* target belongs to `<version>`.

Consequence, exactly: `release.sh 0.1.2` on Linux writes `"version": "0.1.2"` and keeps
the `windows-x64` entry left over from 0.1.1 — URL, size and sha256 all pointing at the
old zip. The manifest is signed, so it verifies perfectly. Every Windows install
downloads 0.1.1's binary, the sha matches the manifest, and About still reads `0.1.1`
after the restart because the exe really is 0.1.1. The user presses Check again, gets
`0.1.2 available`, repeats forever. Nobody can diagnose it, because every check passes.

**Addition (this replaces hand-merging).** Make the disk layout the manifest:
`dist/<version>/<target>/{artifact, size, sha256}`, and have `release.sh` build
`latest.json` **only** from the one `<version>` directory. Then a missing Windows artifact
is a hard error ("no windows-x64 for 0.1.2 — copy it from the PC first"), not a stale
entry. Add a `scripts/collect.sh` (or a documented `scp`) that moves the Windows artifact
into `dist/<version>/windows-x64/`, and one ACC: manifest target count equals expected,
each target's `version` field equals the manifest's.

**Second liar, same class (Minor).** `release.sh` never touches `CHANGELOG.md` or
`README.md:5`. It will happily publish `0.1.1` while the changelog says `[Unreleased]` and
the badge says `0.1.0` (E13). Add one refusal: a `## [<version>]` section must exist, or
the script stops. Also fix `README.md:66`'s `com.bionichat.app` path, which already
disagrees with `app.rs` (E7).

---

### Z-5 — An update replaces the binary and never changes what the app can do. New built-ins are invisible to existing installs.
**Severity: Major**

**Gap.** `prepare` keeps any non-empty registry (E5), and `refresh_builtin` only rewrites
`transport` for built-in specs whose **name already matches** a current built-in. So a
built-in added in the next version is never inserted, and a built-in removed is never
dropped. `Registry.version` is `1` with no migration hook anywhere.

**Why it hurts.** This is the failure that reads as "the update didn't work". You ship a
tool, update your own machine, and it is not there — because your `registry.json` predates
it. You then debug the updater, which is fine. It also makes `docs/specs/app-layer.md`'s
3→1 fold (mentioned in `HANDOFF.md:83-86`) a permanent one-shot: the real registry on this
box still holds `fs`, `bash`, `skill` as separate servers, and `refresh_builtin` will never
remove them because they are not `builtin`.

**Addition.** One requirement: `prepare` merges built-ins by name — add missing, drop
built-ins no longer shipped, refresh transport — and leaves every non-builtin untouched.
One ACC: load a registry fixture written in the previous shape *plus* a planted extra
built-in, run `prepare`, assert the extra is gone and a new built-in appears. Then a
`version` bump in `registry.json` becomes a real migration point rather than decoration.

---

### Z-6 — The documented rollback deletes state: every start reserializes the registry and drops unknown fields.
**Severity: Major**

**Gap.** Rollback is "publish the old binary with a higher patch". That binary runs
`prepare` → `registry::save`, which serializes the typed struct (E6). Any key a newer
version wrote is gone the first time the older build starts. Unknown keys are skipped, and
then permanently lost on write. `prefs.rs:404` states the read half of this contract
("unknown keys are skipped"); nobody noticed the write half.

**Why it hurts.** A rollback is exactly when you can least afford a second, silent
mutation. If 0.1.2 adds a field (per-server `autorestart` reasons, an `update_feed`, a
policy scope) and you roll back to 0.1.1, that data is erased — and re-upgrading to 0.1.3
does not bring it back. "Publish the previous version again" then means "and lose settings
for everyone who installed 0.1.2".

**Addition.** Either preserve unknown keys (load into `serde_json::Value`, patch known
fields, write back — same idea `prefs.rs` uses for forward compat) or write the rollback
paragraph as it truly is: *state written by a newer version is not downgrade-safe; keep a
copy of the state dir before rolling back.* The second is one sentence and is honest.

---

### Z-7 — Rune already ships the relaunch the plan hand-rolls, and the guard the plan assumes does not exist.
**Severity: Major**

**Gap.** REQ-6 invents: preflight → `self_replace` → spawn detached → exit, plus a
"10 s `AddrInUse` retry" to cover the overlap. Rune at the pinned rev has
`AppHandle::relaunch()` that quits, then starts the same exe with the same arguments and
working folder **once this process has exited**, with `RUNE_RELAUNCH_AFTER` and
`wait_for_previous` (E11). Meanwhile bionichat calls neither `relaunch` nor
`single_instance` (E10), so `HANDOFF.md:45`'s claim that two instances refuse to run is
wrong — there is no guard.

**Why it hurts.** Two live windows is not a cosmetic problem now that each one writes
`registry.json`, `prefs.json` and `sessions.json` on start. The plan's spawn-before-exit
ordering guarantees the overlap it then patches with a retry loop. And the retry design
has a hole the plan does not name: with no instance guard, a user who simply double-clicks
the exe gets a window that hangs 10 s and then shows "hub stopped" — `main.rs:64` — which
is a worse double-launch than today's instant error.

**Addition.** Use `AppHandle::relaunch()` after `self_replace` instead of spawn+exit, and
state in the plan that the new process waits for the old one. If a hand-rolled spawn stays
for a reason, the plan must say why, set the child's working directory explicitly (Z-8),
and name the double-launch behaviour the retry produces. Calling `single_instance` is a
separate, small fix — it is the reason the retry exists.

---

### Z-8 — The tool root is the working directory, so the relaunched app's root depends on how it was launched.
**Severity: Major**

**Gap.** `main.rs:37` sets `root = current_dir()` and passes it as both the fs root and the
skills dir; `refresh_builtin` then writes that path into `registry.json` on every start
(E8). Rune's own relaunch deliberately keeps "its working folder" (E11). So the root is
inherited from: the shortcut's "Start in", Task Scheduler's working directory, the folder
the user double-clicked, or whatever the updater used.

**Why it hurts.** The plan's ACC-7 checks PID and exe mtime after an update and nothing
else — so it would pass while the file tool silently repoints from the user's projects
folder to `Downloads` or `C:\Windows\System32`. It is invisible until the first `read` on
a path that used to work, which is weeks later and reads as "the update broke everything".

**Addition.** Make the root explicit — the exe's parent, or a documented
`BIONICHAT_ROOT` — and add it to the E2E: assert the fs root in `registry.json` is
identical before and after the update. One line of assertion, and it closes a whole class.

---

### Z-9 — On Windows a release build has no console and no log, so every failure the updater can produce is invisible.
**Severity: Major**

**Gap.** `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` (E9) means
`eprintln!` — used for "hub not started" (`main.rs:43`), "no tokio runtime" (`:47`),
"hub stopped" (`:64`) — writes nowhere. REQ-6 says the read-only case "must be a sentence,
not a silent failure", but the only sentence channel is About, which requires the window to
have opened. Apply failures happen *after* the new exe starts.

**Why it hurts.** `self_replace` runs as the process exits, so a failure leaves either the
old exe or a half-swapped one, and the next launch either works or shows a bare window. The
plan's own kill criterion ("stop and report") has no channel to report on. Three months of
this becomes: "it opens but nothing works" with no artifact to read.

**Addition.** A log file in the state dir (`bionichat.log`, already the pattern used by
`tunnel_log()` in `app.rs:84`) that receives every startup and update `eprintln!`, plus a
row on About showing the last update error and the last startup error. `--no-such-flag`
style debugging on a user's machine then costs one file copy instead of a screen share.

---

### Z-10 — Added servers (`context7`) survive an update by luck, and no check says so.
**Severity: Major**

**Gap.** It works today for a good reason: `registry.json` lives in the state dir, the
update only touches the exe, and `prepare` keeps any non-empty registry (E5). `refresh_builtin`
filters on `spec.builtin`, so a user server is untouched. But nothing *states* that, no
test covers it, and three nearby things can break it without anyone noticing: Z-5's merge,
a future schema bump, and the env/header secrets a user server carries
(`registry/mod.rs:38-43` keeps them out of the UI but in the file).

**Why it hurts.** This is the single most valuable thing in the user's state — the
servers they added, their namespaces, and their Allow/Ask/Deny decisions. If one update
loses them, the product has deleted work the user did, and it will be noticed at the worst
moment: right after an update.

**Addition.** One ACC, cheap and permanent: a fixture registry with `core` + `context7`
(HTTP, one header) + one `Ask` policy; run the full check → apply path; assert after it
that the server list, the namespace, the header name, and the policy map are *identical*
and the order is unchanged. Name it "user state outlives an update". That test is the
contract; the implementation already satisfies it.

---

### Z-11 — About is a read-only facts page; making it the only update surface means nobody ever learns an update exists.
**Severity: Major** *(answer to review question 3)*

**Gap.** REQ-7 puts every control and every state line in Settings → About. About today
takes `&Kit` only — no state, no interaction (`settings/about.rs:17`); it is the page you
open to copy the version number into a bug report. The plan's "zero silent network calls"
then guarantees that nothing happens unless the user remembers to press a button on the
page they have no reason to open.

**Why it hurts.** The whole point ("a stale copy is indistinguishable from a broken one",
P0) is not solved by a page nobody visits. The three-month outcome is the current one:
fixes ship, the running copy stays behind, and the gap is invisible from inside the app.

**Addition (no new network traffic).** Surface the *result* of the last press passively:
a row in the existing status strip (or Overview) reading `Up to date · checked 2 days ago`
or `0.1.3 available`, fed from state already in memory plus a `last_update_check` stamp in
`settings.json`. Zero requests when nobody pressed. Keep About as the place with the
button and the detail.
**Deferred, written down:** an opt-in "check on launch" flag (default off), so the
"zero silent calls" property survives until the user asks for it.

---

### Z-12 — The accept list has no row for the four failures most likely to happen in the field.
**Severity: Major** *(answer to review question 4)*

**Gap.** ACC-1..7 cover: manifest parse and tamper, release round-trip, window gates,
lints, script output, About text, and one manual Windows E2E. Missing:
1. **Read-only exe dir.** REQ-6 preflight is described; no ACC row runs it. This is the
   `Program Files` case the plan says must be a sentence.
2. **Zip-slip and a zip without the exe.** REQ-5 says "refuse"; the ACC table never
   mentions it. Path traversal is the one thing you assert with a crafted fixture, always.
3. **Two consecutive updates.** `0.1.0 → 0.1.1 → 0.1.2`. The second one replaces an exe
   that `self-replace` itself placed. That is the state every real user is in after the
   first update, and nothing tests it.
4. **The real feed, timed.** Success says "< 60 s on the loopback feed" — loopback measures
   the code, not the product. One run against the published URL gives the number that
   matters.

**Addition.** Four ACC rows, three of them unit-level and cheap (a fixture zip with `..`,
a fixture dir with mode 0555, a chained apply twice). ACC-7 stays manual but must paste the
actual output: PID before/after, `registry.json` root before/after (Z-8), About text, and
the elapsed seconds — otherwise it is a claim, not a measurement.

Also missing evidence a sceptic will ask for: **no artifact is ever tested from a clean
extract.** The release-truth rule is a zip taken from the published URL, unzipped into an
empty folder, run, one tool call made. The plan tests `cargo build` output instead.

---

### Z-13 — Staged updates and `.old` files accumulate forever.
**Severity: Minor**

**Gap.** REQ-4 writes `<state>/updates/<version>/`, REQ-5 extracts there, and nothing
deletes it — on success, on failure, or for an older version. Rollback's paragraph says the
previous exe sits beside the running one as `bionichat.<random>.old` "until `self-replace`
cleans it"; that cleanup is not asserted anywhere.

**Why it hurts.** Small, boring, and it is what a user sees first when they wonder where
their disk went: tens of MB per update in `LOCALAPPDATA`, invisible, never reclaimed.

**Addition.** One line in the plan: after a successful start, delete every
`<state>/updates/*` except the current version, and sweep `*.old` beside the exe. Two
lines of code, no design.

---

### Z-14 — `update_feed` belongs in `settings.json`, not `prefs.json`.
**Severity: Minor**

**Gap.** REQ-9 puts the override in `prefs.json`. `prefs.json` is written by the window
only, through a bespoke `Stored` shape with its own `VERSION` (E12). `settings.json` is
already the core-owned file, already shared by the window and the headless path, already
"unknown fields ignored". If the headless build ever checks for an update, it cannot read
`prefs.json` without dragging the window's whole file shape into core.

**Addition.** Put `update_feed` in `settings.json`. Say in the plan that the override is
honoured unconditionally, and why that is safe: a feed you can point at does not help you
unless you also hold the signing key.

---

### Z-15 — The unsigned-exe consequence is real and written down nowhere.
**Severity: Minor** *(explicit deferral, but the sentence is owed)*

**Gap.** Authenticode is a non-goal, correctly. But the first thing a new user on Windows
sees from an unsigned, freshly-downloaded exe is SmartScreen: "Windows protected your PC",
with the safe-looking button being *Don't run*.

**Addition.** Not code. One line in `README.md` and in the release notes: "Windows will
warn — More info → Run anyway; the file is the one whose SHA-256 matches this page." With
the shas already published (`SHA256SUMS` exists on v0.1.0), that is a verifiable
instruction rather than a plea.

---

## Deliberately cut now, written down so it is not lost

These are *not* argued against — they are right to defer. Each needs one line in the plan
so a later reader does not have to rediscover it.

| Cut | Why it can wait | The note to leave |
|---|---|---|
| Installer, Start-menu entry, `Programs` directory | Rune's bundler owns it; the exe-plus-folder install works today | Z-1: first run is "unzip into any folder"; the folder *is* the install |
| Launch-time / background update check | breaks "zero silent network calls" until a flag exists | Z-11: opt-in flag, default off, after the passive status row proves useful |
| In-app downgrade / "restore previous version" | the manifest only moves forward | Z-6: rollback is "publish a higher patch"; keep a state-dir copy, because state is not downgrade-safe |
| Binary deltas | hundreds of MB, hundreds of users | already a non-goal; the line to add is "revisit at 100+ MB artifacts or 10+ installs" |
| arm64 Windows, macOS | no such machine runs it | already a non-goal; state that `cfg!` target keys make them data, not code |
| Authenticode | a purchase, not a change | Z-15: SmartScreen text + published SHA-256 until then |
| Feed hosting move (own domain / CDN) | REQ-9's override covers an emergency | Z-3: the manifest URL is the *first* thing to move if GitHub's `latest` semantics bite |
| Multi-channel (`beta`) | one channel, one person | already deferred in P0; keeps the manifest schema honest |

---

## OPEN — checks that would settle these

| # | Question | Probe |
|---|---|---|
| O-1 | Does the release Windows build need a VC++ runtime, or does it link statically? A fresh PC without it will not start, and no console exists (Z-9). | On `youssef-pc`: `dumpbin /dependents bionichat.exe` (or `Dependencies.exe`), and run it in a clean VM. |
| O-2 | Does `AppHandle::relaunch()` survive a `self_replace` that swapped the file under it? It calls `current_exe()` — is that the old path or the new file's path on Windows? | Read `relaunch.rs::start` at the pin on Windows semantics; then one experiment on the PC: replace, relaunch, assert the new version boots. |
| O-3 | Does wgpu find an adapter on a bare Windows VM (no vendor driver)? If not, the window never opens and there is no log. | Run the release exe in a fresh Windows VM; if it fails, Z-9's log becomes a Blocker. |
| O-4 | What is the real size of the release Rune exe? `HANDOFF:48` measures the **debug** binary at 816 MB; success criteria assume a 20 MB zip. | `cargo build --release -p bionichat` on the PC, `du -b`, and compare with the manifest's `size`. |
| O-5 | Does OpenTunnel's route survive an exe swap, or does the public URL change? The relaunch keeps the identity file, so it should — unproven. | After ACC-7, compare the public URL before and after; `docs/tasks` has no measurement of this. |

---

## Answer map

1. **What it misses in three months** → **Z-1** (no doorway), **Z-2** (version is not an
   identity), **Z-5** (updates that change nothing), **Z-8** (root drifts), **Z-9** (no
   evidence when it fails), **Z-10** (user servers survive by luck), **Z-13** (disk).
   The "machine that never ran it" case is Z-1, Z-9 and O-1/O-3.
   `context7`-style servers: Z-10. Windows build + Linux key: **Z-4**.
2. **Drift between the documented process and the artifact** → **Z-4**, the file is
   `dist/latest.json`; the second liar is `CHANGELOG.md` / `README.md:5`.
3. **Is About the right home** → **Z-11**: right home for the button, wrong home for the
   only signal.
4. **Evidence a sceptic demands** → **Z-12** and **Z-4**'s published-URL ACC.
5. **Cut now, write down** → the deferral table above.
