# Implementation-readiness review — update system plan

Reviewer: independent (fresh context, no orchestrator history).
Artifact: `docs/tasks/updater/plan.md` (Status: draft → reviewed, Round 0, 2026-12-02).
Method: every version, signature and API claim re-checked against crates.io, docs.rs
for the **exact** version, the crate source, and probes run on this box
(`/tmp/opencode/{edprobe,zipprobe,ossl}`). Repo facts from `git status`,
`cargo tree`, and the files themselves at review time.

**State of the tree while reviewing (fact, not opinion).** The plan is no longer
greenfield. `crates/bionichat-core/src/update/` exists and gained files while this
review ran (`apply.rs` 20:34:35, `fetch.rs` 20:34:23, `fetch_tests.rs` 20:35:05,
2026-12-02). `bionichat-core/Cargo.toml` already carries `ed25519-dalek 3`,
`zip 9.9.0`, `self-replace 1.5`; `Cargo.lock` resolves all three. The planner must
plan against that code, not from zero, and must resolve R-17 (two different feed
URLs) before any ACC can pass.

---

## R-1 — ACC-5 runs two things that do not exist

**Severity: Blocker**
**Plan section:** ACC-5, Order of work.

ACC-5 is `bash scripts/release.sh 0.1.1 --dry-run && cargo run -q -p
bionichat-update-check -- verify dist/latest.json dist/latest.json.sig`.

Neither exists:

```
$ ls scripts          -> check-file-size.sh
$ ls crates           -> bionichat  bionichat-core
$ grep -rn "bionichat-update-check" --include=*.toml --include=*.sh .   -> (no hit)
```

`scripts/release.sh` is REQ-8's output, so ACC-5 depends on work in the same plan
(acceptable), but no task in *Order of work* creates a
`bionichat-update-check` crate, and nothing in the workspace names it. The gate is
unrunnable as written, so R-1 blocks the acceptance gate itself.

**Fix.** Either (a) add "new binary `crates/bionichat-update-check`" to REQ-8 and
to *Order of work*, or (b) delete the second half and assert verification through
a `#[test]` that calls `update::verify` with `PUBLIC_KEY_HEX` over
`dist/latest.json` — fewer moving parts, same evidence.

---

## R-2 — `releases/latest/download/latest.json` is a 404 today, and the plan never says the manifest is a release asset

**Severity: Major**
**Plan section:** P1 "GitHub feed URL", A2, REQ-8 step 5, REQ-1.

The P1 row presents the URL as a verified, stable feed. The URL *pattern* is
right; the asset behind it does not exist:

```
$ curl -sS -o /dev/null -w "%{http_code} %{redirect_url}\n" \
    https://github.com/youssefvdel/bionichat/releases/latest/download/latest.json
302 https://github.com/youssefvdel/bionichat/releases/download/v0.1.0/latest.json
$ curl -sSL https://github.com/youssefvdel/bionichat/releases/latest/download/latest.json
Not Found            (final status 404)
```

`v0.1.0` is a real, non-prerelease release, and its assets are:

```
bionichat-linux-x64-0.1.0.zip   382407579
bionichat-macos.zip              12853155
bionichat-win32-x64-0.1.0.zip   201941398
SHA256SUMS                            312
```

No `latest.json`, no `latest.json.sig`. REQ-8 writes both into `dist/` but never
says "upload them as assets of the same release", and step 5 only prints
`gh release create/upload` commands. An install that follows the plan ships a feed
that always 404s.

**Fix.** Make REQ-8 step 5 explicit: `gh release create v<ver> --draft
dist/latest.json dist/latest.json.sig dist/<zip>` then publish; add ACC-5b
`curl -fsSL <feed>/latest.json > /dev/null` after publish. Note that `--draft`
matters: `releases/latest` moves the moment a non-draft release exists, so a
non-draft release created before its assets upload serves a 404 window (safe — no
update — but the plan's success test would fail confusingly).

---

## R-3 — Risk table's first mitigation is false on Windows: a failed copy leaves the exe path empty

**Severity: Blocker**
**Plan section:** Risks row 1, REQ-6 step 2, REQ-6 preflight.

The plan claims: "`self-replace` moves the old file aside first; on failure the
path still holds a runnable exe."

The Windows implementation (self-replace 1.5.1, `src/windows.rs`) does exactly the
opposite of that guarantee:

```rust
pub fn self_replace(new_executable: &Path) -> Result<(), io::Error> {
    let exe = env::current_exe()?.canonicalize()?;
    let old_exe = get_temp_executable_name(get_directory_of(&exe)?, RELOCATED_SUFFIX);
    fs::rename(&exe, &old_exe)?;                 // path now EMPTY
    schedule_self_deletion_on_shutdown(&old_exe, None)?;
    let temp_exe = get_temp_executable_name(get_directory_of(&exe)?, TEMP_SUFFIX);
    fs::copy(new_executable, &temp_exe)?;         // disk-full here => path stays empty
    fs::rename(&temp_exe, &exe)?;
    Ok(())
}
```

If `fs::copy` fails (disk full, AV lock, permission change mid-flight), the
function returns `Err` and the app's own path holds nothing. The old binary is at
`.<stem>.<32 random>.__relocated__.exe` — or already moved to `%TEMP%` by
`schedule_self_deletion_on_shutdown` — so the next launch from the normal path
finds nothing. The user's app is gone until they find and rename that file.

This is not theoretical at this size: the shipped Windows zip is 201,941,398 bytes
(~193 MiB), and REQ-6's preflight writes a 5-byte probe.

**Fix.**
1. Preflight must check free space in the exe directory ≥ `target.size` + margin
   (`fs2`/`sysinfo`, or `GetDiskFreeSpaceExW` on Windows), not just writability.
2. On `self_replace` error: attempt recovery — find `.<stem>.*.__relocated__.exe`
   in the exe dir, rename the newest back to the exe path, and report both paths.
3. Rewrite the risk row to say the truth: "a failed copy can leave the exe path
   empty; recovery is a rename of the relocated file, implemented in (2)."

---

## R-4 — REQ-8 step 4 produces a raw signature; REQ-3 and `update::verify` expect base64

**Severity: Blocker**
**Plan section:** REQ-3, REQ-8 step 4, ACC-5.

REQ-3: "Detached Ed25519 … base64 in `latest.json.sig`". REQ-8 step 4:
"`openssl pkeyutl -sign -rawin` → `dist/latest.json.sig`". OpenSSL writes raw
bytes:

```
$ openssl pkeyutl -sign -rawin -inkey key.pem -in msg.bin -out sig.bin
$ wc -c < sig.bin
64
```

64 raw bytes, not base64 text. The in-flight verifier proves which one the app
expects — `update/mod.rs::verify` does
`base64::engine::general_purpose::STANDARD.decode(signature_b64.trim())`. Raw
bytes pasted into that file fail `signature: not base64` on every update, 100% of
the time.

**Fix.** Step 4 becomes
`openssl pkeyutl -sign -rawin -inkey … -in dist/latest.json | base64 -w0 > dist/latest.json.sig`.
And REQ-8 should print `wc -c dist/latest.json.sig` (expect 88 chars + newline) as
a self-check, since this is the one artifact whose format silently breaks the
whole feature.

---

## R-5 — No step turns the generated PEM into `PUBLIC_KEY_HEX`, and no ACC catches the placeholder

**Severity: Blocker**
**Plan section:** REQ-3, REQ-8, ACC-1/ACC-2/ACC-5.

REQ-3 compiles in a 32-byte key; REQ-8 generates `release-key.pem` and says "its
public half is the constant in REQ-3". No step says how to derive 32 bytes from
that PEM, and no acceptance check compares the compiled constant with the
signing key. The repo value today is the placeholder:

```
crates/bionichat-core/src/update/mod.rs
pub const PUBLIC_KEY_HEX: &str = "0000…0000";
```

Proven consequence on this box (`ed25519-dalek 3.0.0`, `/tmp/opencode/edprobe`):

```
zero_key_parsed=true weak=true verify_strict_err=Some("signature error")
```

All zeros parse as a valid but weak point, so `verify_strict` rejects every
signature. The feature fails closed forever, and ACC-1/2 pass because they use a
test key — the gap ships green.

The extraction is not obvious: OpenSSL emits SPKI DER, 44 bytes, and the raw key
is the last 32:

```
$ openssl pkey -in key.pem -pubout -outform DER | wc -c
44
$ openssl pkey -in key.pem -pubout -outform DER | tail -c 32 | xxd -p -c 32
1291bd8f6a4b51efb6dd39715c9dacbfb2a73fb64b1eec33c6faf1a9c43cc7a2
```

**Fix.** Add to REQ-8: "print `PUBLIC_KEY_HEX` with `tail -c 32 | xxd -p -c 32`;
paste it, rebuild". Add an ACC that signs `dist/latest.json` with the release key
and asserts `update::verify(bytes, sig, PUBLIC_KEY_HEX)` is `Ok` — i.e. the
compiled key equals the release key — and that a one-byte change is refused.
Without that test, R-5 recurs on every rotation.

---

## R-6 — Sampling the relaunch path after `self_replace` is unsafe; the plan does not pin the order

**Severity: Major**
**Plan section:** REQ-6 steps 2–3.

`self_replace` renames the running executable (Windows: `fs::rename(&exe,
&old_exe)`; Unix: `fs::rename(temp, exe)`). "Spawn the exe at the running path" is
therefore only safe if the path was captured **before** step 2. The plan does not
say, and the natural implementation (`self_replace(...); Command::new(current_exe())`)
reads the path after the rename. On Windows the running module has been renamed to
`.<stem>.<rand>.__relocated__.exe`, so a late `current_exe()` may point at the
file the crate is about to delete.

The in-flight `apply.rs::replace_running` does capture `current_exe()` before
calling `self_replace` and leaves relaunch to the caller — correct, but the plan
does not state it, so a rewrite can undo it.

**Fix.** REQ-6 becomes: "1. Resolve `exe = current_exe()` **once**, before
anything. 2. Preflight `exe`'s directory. 3. `self_replace(&staged)`. 4. Spawn
`exe` (the captured path), detached. 5. Exit." Add a code comment forbidding
`current_exe()` after step 3.

---

## R-7 — Rollback section names the wrong file, in the wrong place

**Severity: Major**
**Plan section:** Rollback.

Plan: "The previous exe stays beside the running one as `bionichat.<random>.old`
until `self-replace` cleans it, so a manual restore is a rename."

Three errors, all from the crate source:

- Name: `get_temp_executable_name` builds `.<stem>.<32 lowercase random>` +
  suffix. The suffixes are `.__relocated__.exe` and `.__selfdelete__.exe`, not
  `.old`.
- Location: `schedule_self_deletion_on_shutdown` tries `env::temp_dir()` **first**
  and renames the old exe there; it stays beside the exe only when that rename
  fails (cross-volume or unwritable temp).
- Guarantee: the crate's own docs say "the location of those temporary files
  placed is left undefined… not recommended to run automatic cleanup on startup".

So the documented restore is a rename of a file whose name and directory the plan
gets wrong, in the one situation where the app is already broken.

**Fix.** Rollback text: "locate `%TEMP%\.bionichat.*.__relocated__.exe`, else
`<install dir>\.bionichat.*.__relocated__.exe`; rename it back to `bionichat.exe`."
Also decide deliberately whether startup cleanup of those files is safe — the
crate advises against it, and the in-flight `apply.rs::sweep()` does it anyway,
only in the install dir (so it both contradicts the docs and misses `%TEMP%`).

---

## R-8 — Kill criteria fires on the crate's normal behaviour

**Severity: Major**
**Plan section:** P0 "Kill criteria".

Plan: "If `self-replace` cannot swap the running exe on Windows without a helper
process, stop and report."

The crate always uses a helper process on Windows: it copies itself to
`.__selfdelete__.exe`, opens it `FILE_FLAG_DELETE_ON_CLOSE`, spawns it, and that
helper additionally spawns `cmd.exe /c exit` to release the handle. Read
literally, the gate fires on day one and kills a viable plan.

**Fix.** "If `self-replace` cannot swap the running exe on Windows **without
shipping a second binary of ours**, stop. The crate's internal
`.__selfdelete__.exe` helper and its `cmd.exe` are expected and not a second
binary."

---

## R-9 — `zip` features are unspecified; both defaults and none are wrong

**Severity: Major**
**Plan section:** REQ-5, P1 "zip".

`zip` 9.9.0 defaults are `aes-crypto, bzip2, deflate, deflate64, lzma, ppmd, time,
xz, zstd` — most of them C backends, which changes the Windows release build
(MSVC cost/failure surface). With `default-features = false` and no feature, a
Deflated entry fails with "Compression method not supported" (the crate's own
fuzzing section shows that error for a missing codec).

The needed set is one line, proven by probe in `/tmp/opencode/zipprobe` with
`zip = { version = "9.9.0", default-features = false, features = ["deflate"] }`:

```
entries=1 names=[Ok("bionichat")]
read_bytes=18 enclosed=Some("bionichat") declared_size=18
missing=Some("specified file not found in archive")
```

**Fix.** Put the exact dependency line in REQ-5 (the in-flight `Cargo.toml` already
has it: `zip = { version = "9", default-features = false, features = ["deflate"] }`),
and state that `deflate` is the only feature the updater needs.

---

## R-10 — ACC-5's flag contradicts REQ-8; the plan cannot be executed as written

**Severity: Major**
**Plan section:** REQ-8 signature line vs ACC-5.

REQ-8: `scripts/release.sh <version> [--no-sign]`. ACC-5:
`bash scripts/release.sh 0.1.1 --dry-run`. `--dry-run` is defined nowhere, and
`--no-sign` is never exercised by a check. Since ACC-5 also needs the signature to
verify, `--dry-run` is probably meant to skip *upload*, not signing — a third
concept.

**Fix.** Define the CLI once in REQ-8: `<version> [--dry-run] [--no-sign]`, say
what each suppresses (dry-run: no `gh`, no publish; no-sign: reuse an existing
sig), and make ACC-5 use the flags that exist.

---

## R-11 — The feed URL in the code contradicts the plan, and the code's feed 404s

**Severity: Major**
**Plan section:** P1 "GitHub feed URL", REQ-1, REQ-9.

The plan's feed is `https://github.com/youssefvdel/bionichat/releases/latest/download`.
The in-flight code's default is

```rust
// crates/bionichat-core/src/update/fetch.rs
pub const DEFAULT_FEED: &str =
    "https://raw.githubusercontent.com/youssefvdel/bionichat/update";
```

That branch does not exist:

```
$ curl -sS -o /dev/null -w "%{http_code}\n" \
    https://raw.githubusercontent.com/youssefvdel/bionichat/update/latest.json
404
$ curl -sS .../branches -> [dependabot/…, main]     (no `update`)
```

Two feeds, one of which (the plan's) has no asset and the other of which (the
code's) has no branch. The code's comment gives a real reason to prefer a branch
(a tag without the manifest breaks every install until the next release). That is
a design decision the plan must take, not something a builder should settle by
accident.

**Fix.** Pick one, write it in P1 and REQ-1, and make the release script create or
update the same source. If the branch is chosen, A2 changes from
"releases/latest/download" to "raw.githubusercontent on a public repo" and needs
its own 404-window analysis.

---

## R-12 — REQ-9 is an edit to an existing page and an existing prefs struct, not a new page

**Severity: Minor**
**Plan section:** REQ-7, REQ-9.

- `crates/bionichat/src/settings/about.rs:17` is `pub(crate) fn about(k: &Kit) -> El`.
  The page already renders `Version` from `env!("CARGO_PKG_VERSION")` under
  `key("about-version")`, and `Page::About` is already in the rail. So REQ-7 adds
  two controls to an existing page — but `about(k)` takes no state, so the plan
  must say it becomes `about(s: &State, k: &Kit)` (plus a `layer` if it opens a
  panel), or the builder will fight the signature.
- `Prefs`/`Stored` (`crates/bionichat-core/src/prefs.rs:360-380`) have no
  `update_feed`; adding it touches `Stored`, `Prefs`, `load`, `save` — small, as
  the plan says. Validate it (absolute https, or http on loopback for the test),
  because an unvalidated string in `prefs.json` is a URL the app will fetch.

**Fix.** Reword REQ-7 as "extend Settings › About", and name the four prefs touch
points plus the validation rule.

---

## R-13 — Target key claim is unverifiable, and existing asset names disagree

**Severity: Minor**
**Plan section:** REQ-2.

"Target key is `<os>-<arch>` from `cfg!` — the same string the release script
uses." The script does not exist (R-1), and the published assets are named
`bionichat-win32-x64-0.1.0.zip` while `update::platform_key()` returns
`windows-x64`. Not a bug — the manifest key and the filename are independent — but
"the same string the release script uses" is a claim about a file nobody has
written.

**Fix.** "The manifest key is `platform_key()`; filename is free. REQ-8 uses
`bionichat-$(platform_key)` so they cannot drift."

---

## R-14 — Sizes in the plan are off by ~10×, which changes the delta-patch judgement

**Severity: Minor**
**Plan section:** P0 non-goals, REQ-2 example, REQ-4.

The manifest example uses `"size": 20000000` (20 MB) and the non-goal says delta
patches "pay off only at hundreds of MB". The shipped v0.1.0 Windows asset is
**201,941,398 bytes (~193 MiB)** — already at the threshold the plan uses to defer
deltas. Also, a 193 MiB copy is why R-3's free-space preflight and a visible
progress line matter.

**Fix.** Quote the real size in REQ-2/REQ-4, and either justify deferring deltas
at that size or drop the size argument and keep "not now".

---

## R-15 — REQ-5 hand-rolls traversal checks the crate already provides

**Severity: Minor**
**Plan section:** REQ-5.

`zip::read::ZipFile::enclosed_name()` returns `Option<PathBuf>` with the path
sanitized (probe above: `enclosed=Some("bionichat")`), and `ZipArchive::extract`
documents that it sanitizes every path with it. "Reject any entry whose path has
`..` or a root" is a second, weaker implementation of the same rule; the crate
also offers `validate_header_consistency()` for the local-vs-central-header
mismatch class.

**Fix.** "Use `entry.enclosed_name()`; `None` is the refusal. Do not re-implement
path sanitising."

---

## R-16 — REQ-1's connect timeout does not exist in the code

**Severity: Micro (Nit)**
**Plan section:** REQ-1.

Plan: "5 s connect / 30 s total". In-flight `fetch.rs` builds one
`reqwest::Client::builder().timeout(30s)` — a total timeout only; `connect_timeout`
is unset. Harmless, but the plan states a number nothing implements, so the ACC
cannot distinguish "done" from "not started".

**Fix.** Either drop "5 s connect" or add `.connect_timeout(Duration::from_secs(5))`.

---

## OPEN — cannot be settled from this Linux box

**O-1. What `std::env::current_exe()` returns on Windows after the running exe is
renamed.** Decides how bad R-6 is. Probe on `youssef-pc`: a 10-line Rust binary
that (1) prints `current_exe()`, (2) `fs::rename`s itself to `x.tmp`, (3) prints
`current_exe()` again.

**O-2. Volume layout on the PC.** Whether `%TEMP%` and the install directory are
on the same volume decides whether the old exe lands in `%TEMP%` (R-7 first branch)
or stays beside the install (fallback branch). Probe: `echo %TEMP%` and
`wmic logicaldisk get name` beside the install path.

**O-3. Free space at the install directory.** 193 MiB must be written twice
(staged zip + relocated copy). Probe: `fsutil volume diskfree C:` before ACC-7.

**O-4. Whether `pkeyutl -sign` on the release machine's OpenSSL build matches
this box.** This box is 3.5.5; the PC's `openssl version` was not checked. Same
Ed25519 raw format is expected, but the release key is generated on whichever
machine runs REQ-8 — pin it.

---

## Verified correct (checked this session, with the proof)

| # | Claim in the plan | Evidence |
|---|---|---|
| V-1 | `self-replace` 1.5.1, 2026-10-26, current max | crates.io API: `1.5.1 2026-10-26 yanked=False`, `max=1.5.1` |
| V-2 | Signature is `self_replace(new_exe) -> Result<(), io::Error>` and it "moves the running file aside and places the new one at the old path, Windows included" | docs.rs 1.5.1 fn page + `src/windows.rs` / `src/unix.rs` |
| V-3 | Unix: executable bit survives; no same-volume requirement for the staged file | `unix.rs`: `fs::copy(new, tmp)` into `exe.parent()`, `set_permissions(tmp, old_permissions)`, `fs::rename(tmp, exe)` |
| V-4 | Windows: a helper *process* is used, not a second shipped binary | `windows.rs`: `.__selfdelete__.exe` copy + `cmd.exe /c exit` |
| V-5 | `ed25519-dalek` 3.0.0, 2026-07-06, current max | crates.io API: `3.0.0 2026-07-06`, `max=3.0.0` |
| V-6 | Verify API: `VerifyingKey::from_bytes(&[u8;32]) -> Result<_, SignatureError>`, `Signature::from_bytes(&[u8;64])`, `verify_strict(&[u8], &Signature)` | docs.rs 3.0.0 `VerifyingKey`; probe compiled and printed `verify_strict_ok=true` and `from_bytes_ok=…` |
| V-7 | `verify_strict` is still the right call in 3.0 | inherent method, docs: performs both malleability checks and denies weak keys; probe: all-zero key → `weak=true`, `verify_strict` → `"signature error"` |
| V-8 | Verify-only needs no `rand_core` | `Cargo.toml.orig`: `rand_core` is `optional`, default = `fast, zeroize`; probe built with `default-features = false` and **no features** |
| V-9 | `zip` 9.9.0, 2026-11-28, current max | crates.io API: `9.9.0 2026-11-28`, `max=9.9.0` |
| V-10 | Zip read API: `ZipArchive::new(File)`, `by_name(&mut self, &str)`, `enclosed_name()` | docs.rs 9.9.0 `ZipArchive`; probe: `entries=1`, `read_bytes=18`, `enclosed=Some("bionichat")` |
| V-11 | OpenSSL 3.5.5 (27 Jan 2026) on this box; `ED25519` + `pkeyutl -sign -rawin` yields 64 raw bytes that `ed25519-dalek` accepts; a one-byte change is refused | `openssl version` → 3.5.5; `wc -c sig.bin` → 64; dalek: `dalek_accepts_openssl_sig=true`, `dalek_rejects_tampered=true` |
| V-12 | Public key is the last 32 bytes of SPKI DER (44 bytes) | `asn1parse`: `BIT STRING` at offset 9; `tail -c 32` → 32-byte hex |
| V-13 | `bionichat-core` already depends on `sha2` (so REQ-4 adds no dependency) | `crates/bionichat-core/Cargo.toml` `sha2 = "0.10"`; used at `update/fetch.rs:6` |
| V-14 | `Hub::serve` binds directly, so a 10 s `AddrInUse` retry has a place to go | `crates/bionichat-core/src/hub/mod.rs:452` `TcpListener::bind(("127.0.0.1", self.port))` with `?`; `DEFAULT_PORT = 8787` at line 56 |
| V-15 | `state_dir()` exists for staging | `crates/bionichat-core/src/app.rs:25` `pub fn state_dir() -> Result<PathBuf, String>`, creates the dir; `update/apply.rs` already has `staging_dir(state, version)` |
| V-16 | The UI already reads/writes `prefs.json`, so REQ-9 is small | `crates/bionichat/src/state.rs:188-206` (`prefs_path`, `load_prefs`, `save_prefs`), `bionichat-core/src/prefs.rs:406,466` |
| V-17 | Settings › About exists with a version row; a `settings-about` scene exists in the ergonomics gate | `crates/bionichat/src/settings/about.rs` (`key("about-version")`, `CARGO_PKG_VERSION`), `Page::About` in `settings/mod.rs`, `"settings-about"` in `tests/ergonomics.rs:219` |
| V-18 | Current version is `0.1.0`, the one source of truth | `crates/bionichat/Cargo.toml:3`; `about.rs` uses `env!("CARGO_PKG_VERSION")` |
| V-19 | The repo is public, so unauthenticated asset fetches work | `api.github.com/repos/youssefvdel/bionichat` → `private: false`, `visibility: public`, `default_branch: main` |
| V-20 | `zipinfo`, `zip`, `gh`, `sha256sum`, `base64`, `openssl` are installed on this box | `command -v` on each |
| V-21 | The `600`-line gate named in ACC-4 exists | `scripts/check-file-size.sh`, `LIMIT=600` |

---

## Verdict

Not ready to build as written: **4 Blockers** (R-1 missing gate targets, R-3 false
data-loss mitigation, R-4 signature format, R-5 key-extraction gap) and **7
Majors**. Three of them (R-1, R-4, R-5) are one-line fixes; R-3 and R-7 need the
plan to describe the failure honestly; R-11 needs a decision only the owner can
make. Every version claim in P1 is correct and current, so the research layer is
sound — the gaps are in the apply/rollback contract and in the acceptance path.
