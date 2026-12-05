# Access + revoke — build plan (v1: the credential only)

Scope decision, made after five review rounds: **v1 revokes the link, not the tunnel.** The
tunnel Stop is where every remaining blocker lived, and the measurements in `probe.md` show
it is not buildable as designed (`--revoke` collides with the app's helper lock; a
"successful" run left the identity and the hostname in place). It moves to P1 with its own
plan. Rotating the secret is the revoke the user asked for.

## 1. Facts (rooted, re-checked today)

| fact | path |
|---|---|
| `with_token`/`token_matches`, constant-time, **returns true when unarmed** | `crates/bionichat-core/src/hub/publish.rs:42-70` |
| guarded route `/s/{token}/mcp`, wrong secret → 404 | `crates/bionichat-core/src/hub/mod.rs:350`, `hub/http.rs:43-57` |
| router built once from an `armed` snapshot | `crates/bionichat-core/src/hub/mod.rs:344-362` |
| `wait_ready` posts a JSON ping to `{public}/mcp` | `crates/bionichat-core/src/tunnel.rs:358-371` |
| `write_atomic` = `fs::write` + rename (664 here) | `crates/bionichat-core/src/lib.rs:23-27` |
| only `mode(0600)`, create-only, unix-only | `crates/bionichat-core/src/hub/request_log.rs:118-122` |
| `referer=` printed verbatim | `crates/bionichat-core/src/hub/http.rs:125` |
| images are an in-memory ring with no clear | `crates/bionichat-core/src/hub/mod.rs:108`, `publish.rs:154-205` |
| `getrandom = "0.2"` already a direct dep | `crates/bionichat-core/Cargo.toml:12` |
| axum 0.8.9 parses a 64-hex segment (probe `/tmp/opencode/axumprobe`) | measured |
| tunnel `--revoke` lock + identity survival | `docs/tasks/access-revoke/probe.md` |

## 2. `access.json` and its only writer

```json
{ "version": 1, "secret": "<64 lowercase hex>", "created": "<rfc3339>" }
```

`pub(crate) fn write_atomic_private(path, text)` in `lib.rs`:

1. temp `path.with_extension("tmp")`, removed if present;
2. `OpenOptions::new().write(true).create_new(true)`, on unix `.mode(0o600)`;
3. write, `sync_all`, `rename` over the target.

Nothing fallible after the rename. A fresh inode is 0600 (measured under umask 002 and
022), and the rename replaces an older 0644 file whole.

`Access { secret, created }`: `load(dir)` (missing → mint+save; corrupt → one log line +
mint, never fail) and `save(dir)`.

## 3. Hub API — exact

```rust
pub fn token(&self) -> Option<String>                            // clone out, poisoned-safe
pub fn attach_access_store(self: &Arc<Self>, path: PathBuf)      // mirrors attach_request_log
pub fn clear_images(&self)                                       // images.lock().clear()
pub fn rotate_secret(self: &Arc<Self>) -> Result<String, String>
```

`rotate_secret`: mint 32 bytes → 64 lowercase hex → `save` **first** → on Err return Err and
change nothing → then set `token`, `clear_images`, return the new secret.

Lock order: `access_store` → `token` → `images`; no site holds them in reverse.

`token_matches` fails closed when a secret is expected but absent:

```rust
let Some(expected) = guard.as_deref() else { return self.public_url().is_none(); };
```

## 4. Wiring

| file | change |
|---|---|
| `crates/bionichat-core/src/app.rs` | load `Access`, `attach_access_store(state.join("access.json"))`, `let hub = hub.with_token(access.secret)` before `serve()` |
| `crates/bionichat-core/src/main.rs` | print `http://127.0.0.1:{port}/s/{secret}/mcp` **only when `BIONICHAT_PRINT_URL=1`** (bare path only when `token()` is None). The secret is the credential: printing it by default puts it in a terminal scrollback and a journal, which is exactly what REQ-06 forbids. Opt-in, and the window always shows it masked. |
| `crates/bionichat-core/src/hub/mod.rs` | `pub(crate) fn router(self: &Arc<Self>) -> axum::Router`; `serve()` = bind + `axum::serve(listener, self.router())`; **delete the `armed` snapshot** (`:344-348`) — `/mcp` binds to one dynamic handler, not a build-time choice; add `.route("/healthz", get(http::health))` |
| `crates/bionichat-core/src/hub/http.rs` | `pub(super) async fn health() -> &'static str { "ok" }`; new `post_mcp_bare(State(hub), headers, body)` = `if hub.token().is_some() \|\| hub.public_url().is_some() { hub.count_dead_secret(); return not_found().await; } post_mcp(...)`. `not_found()` stays argument-free for the guarded mismatch and the tombstoned-id path |
| `crates/bionichat-core/src/tunnel.rs` | `wait_ready` target `format!("{}/healthz", …)` and **`.get()` instead of `.post()`** (a POST to a get route answers 405, which stalls 60 s and kills the helper) |
| `crates/bionichat/src/state.rs` | `secret: Option<String>` and `wrong_secret: Option<String>` in `State` and `Polled`, filled from `hub.token()` and the counter; both appended to the repaint stamp built in `crates/bionichat/src/main.rs` |
| `crates/bionichat/src/settings/link.rs` | new Link card: mask, Reveal, Copy, New link, Dead-secret row |

No `TUNNEL` static and no async bridge in v1: rotation is synchronous.

## 5. New link (the old one dies)

`hub.rotate_secret()` → saved, swapped, images cleared. The old path 404s on its next
request; connected clients stop until they get the new URL. Irreversible: the old value is
never stored again. The card states this **before** the press.

**A failed rotation must be visible.** `rotate_secret` returns `Err` and leaves the old
secret live; the button stores that string in `Polled.rotate_error`, and the card renders
"New link failed: <message>" under the button. Without that row the only revoke control can
fail in silence while the user believes the old URL is dead — the exact lie `probe.md`
caught in the tunnel path.

**Why Stop is not here:** see `probe.md`. Short version — `TunnelManager::revoke()` runs the
helper without `--port`, so the child takes the default 8789 lock, which the app's own
helper holds; the probe's revoke exited 3 and its identity (with `tunnel.json` carrying the
hostname) survived, so `ensure()` would reuse the host on the next start. Building a button
on that would ship a lie.

## 6. Redaction — v1's sinks, and the two it does not cover

```rust
pub(super) fn redact_path(text: &str) -> String                  // /s/<seg>/ and token=<v>
pub(super) fn redact_secret(text: &str, secret: &str) -> String  // every occurrence of the live secret
```

Both rules run at every sink. A shape rule alone misses the encoded forms that actually
occur: a JSON-escaped body (`https:\/\/host\/s\/SECRET\/mcp`) has no `/s/…/` substring, and
a percent-encoded referer keeps the hex verbatim (hex is unreserved, only the slashes
change). One extra `contains` per sink is cheaper than the leak.

| sink | rules | where |
|---|---|---|
| request log: path | both | `request_log.rs:85` |
| request log: every header value, and the body | both | `request_log.rs:65-80`; body built at `:88` |
| the printed initialize line | both | `hub/http.rs:125` |
| activity `arguments` and the derived title | `redact_secret(value, hub.token())` | **`Hub::note`, `hub/activity.rs:100-113`** — before the entry is built, so the append, the in-memory feed and every later `save_activity` rewrite (`:73-97`) carry the redacted value |

`SECRET_HEADERS` (`request_log.rs:19-25`) gains `referer` and `origin`, so those never reach
`log_http` as raw strings.

**Not sinks:** `tunnel.log` (no secret reaches it), tool **results** in `activity.jsonl`
(client output; REQ-06's stated limit), and `~/.cache/bionichat/jobs/*.log` (out of v1).

**Residue:** a row written before this version, holding a secret since rotated, cannot be
scrubbed by a live-secret rule.

Tests: (1) the secret in path, header, body and referer — plain **and** percent-encoded —
leaves no occurrence in the log line; (2) a title and an `arguments` map never contain it.

## 6a. Wrong-secret counter

```rust
struct WrongSecret { count: u32, reported: u32, since: Instant }
wrong_secret: Mutex<WrongSecret>,      // count is monotonic; reported is the watermark
```

- Incremented by the guarded handler on a wrong secret, and by `post_mcp_bare` on every
  bare `/mcp` request while a secret or a public URL exists (the build-time snapshot is
  gone, so this actually fires).
- **Owner:** `pub fn flush_wrong_secret(&self)` on `Hub`, the minute check inside it, called
  from the app's existing poll tick and from nothing else. A core test calls it directly.
- **Headless has no poll** (`crates/bionichat-core/src/main.rs` ends in `serve().await`), so
  `bionichat-core --port` keeps the count in memory and writes no row. Accepted and stated;
  REQ-07 says "the window's poll writes at most one row a minute".
- One activity row when due, using the existing shape (`hub/activity.rs:33-47`):
  `server: "hub"`, `tool: "link"`, `status: "error"`, `duration_ms: 0`,
  `result: Some("<count - reported> requests with a dead secret")`. No clock in the text:
  `since` is a monotonic `Instant` and cannot be rendered as wall time; the row's own
  `time` field carries that.
- `append_activity`/`note` change to `-> Result<(), String>` (`"no store attached"` = `Ok`).
  `reported = count` only on `Ok`; on `Err` the delta rides to the next tick. That is what
  makes "does not reset when the write fails" testable.
- Never refuses, never delays, never sees a correct secret.

**Blind spot, in code and UI:** it fires only on wrong secrets. A holder of the **current**
link is indistinguishable from the owner. Live-link detection needs per-visit last-used time
and a client fingerprint — security-posture P1.

## 7. UI (Connection page)

| row | content | state |
|---|---|---|
| Link | mask `…/s/••••••4f2a` (last 4 only), Reveal, **Copy copies `format!("{}/s/{secret}/mcp", public_url.trim_end_matches('/'))`** — `public_url` already carries the scheme (`connection.rs:39`), so prepending `https://` would double it; when `public_url` is `None`, Copy is disabled and the row reads "no public link" | `Polled.secret` + `Polled.link` (the public base URL; `public_url` is the core-side name) |
| New link (the old one dies) | button + one line: connected clients stop until they get the new URL. Irreversible. | — |
| Dead-secret attempts | `none` or `N wrong secret attempts` (no clock: `since` is an `Instant`), **with the sentence "counts wrong secrets only — a holder of the current link looks like you"** so `none` is never read as proof | `Polled.wrong_secret` |
| Note | "Revoking ends the credential, not the machine. A client that already ran commands is not undone." | — |

Fixtures use `"0"*64`, never the live secret.

## 8. Files

New: `crates/bionichat-core/src/access.rs`, `crates/bionichat/src/settings/link.rs`.

Changed: `crates/bionichat-core/src/{lib.rs,app.rs,main.rs}`, `hub/{mod,http,publish,request_log,activity,sessions}.rs`,
`tunnel.rs` (probe + its own test module), `crates/bionichat/src/{main.rs,state.rs}`,
`state/scenes.rs`, `settings/{connection,link,mod}.rs`, `tests/ergonomics.rs`,
`crates/bionichat-core/Cargo.toml` (dev-dep `tower` only if the router test needs it).

- `access.rs` opens with `#[cfg(test)] mod tests;` → `access/tests.rs`.
- **`hub/tests/mod.rs` gains `mod access; mod counter; mod redaction;`** — that file declares
  every module by hand (`mod approvals; mod bash; …`), so a new file without a line there is
  never compiled.
- The `wait_ready` probe does **not** live in `hub/tests/`: `wait_ready` is private to
  `tunnel.rs:358`. Its test goes in `tunnel.rs`'s own `#[cfg(test)] mod tests` (already there
  at `:398`), where `TunnelManager::new(PathBuf)` is reachable too.
- `note`/`append_activity` become `Result`, and the five production callers
  (`hub/tools.rs:401,468,482,496,534`) use `let _ = self.note(…)`: a failed activity write
  must never fail the tool call. The four `hub/tests/store.rs` callers get `.unwrap()`.

Tests: `access/tests.rs`, `hub/tests/access.rs` (router over a real listener + image 404
after rotate), `hub/tests/redaction.rs`, `hub/tests/counter.rs`, `tunnel.rs`'s unit module.

## 9. Acceptance — runnable, and able to fail

```sh
set -euo pipefail

cargo test -p bionichat-core
cargo test -p bionichat
cargo clippy --workspace --all-targets -- -D warnings
cargo build -p bionichat

STORE=~/.local/share/bionichat
read_secret() { python3 -c 'import json,os;print(json.load(open(os.path.expanduser("~/.local/share/bionichat/access.json")))["secret"])' 2>/dev/null; }
SECRET=$(read_secret) || { echo "FAIL: cannot read access.json"; exit 1; }
[ -n "$SECRET" ] || { echo "FAIL: access.json holds no secret"; exit 1; }
BASE=http://127.0.0.1:8787
# The URL carries the secret, so it must never be an argv string (`ps` shows it).
# It goes through curl's config file, mode 600, deleted at the end.
CFG=$(mktemp); chmod 600 "$CFG"
trap 'rm -f "$CFG"' EXIT
call() {
  printf 'url = "%s"\n' "$1" > "$CFG"
  curl -s -o /dev/null -w '%{http_code}' --max-time 8 --config "$CFG" \
    -H 'content-type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"tools/list"}'
}

# The request log is the only evidence for the leak scan, and a file left over
# from an earlier run would pass a bare "exists" test. Its size is recorded
# first and must grow because of a request this block makes.
REQ="$STORE/requests.jsonl"
BEFORE=$(stat -c %s "$REQ" 2>/dev/null || echo 0)

# The URL a connector gets, built the way Copy builds it.
PUB=$(rg -o 'https://[a-z0-9]+\.opentunnel\.xyz' "$STORE/tunnel.log" | tail -1)
[ -n "$PUB" ] || { echo "FAIL: no public URL in tunnel.log"; exit 1; }
[ "$(call "$PUB/s/$SECRET/mcp")" = 200 ] || { echo "FAIL copied (tunnelled) URL"; exit 1; }

AFTER=$(stat -c %s "$REQ" 2>/dev/null || echo 0)
[ "$AFTER" -gt "$BEFORE" ] || { echo "FAIL: no request captured this run — start the app with BIONICHAT_LOG_REQUESTS=1"; exit 1; }

[ "$(call "$BASE/s/$SECRET/mcp")" = 200 ] || { echo "FAIL armed URL"; exit 1; }
[ "$(call "$BASE/mcp")" = 404 ]           || { echo "FAIL bare route"; exit 1; }
[ "$(curl -s -o /dev/null -w '%{http_code}' "$BASE/healthz")" = 200 ] || { echo "FAIL healthz"; exit 1; }

# Press "New link" in the window NOW. The block waits up to 60 s for the file
# to change, so a human press and an unattended run both work.
deadline=$((SECONDS + 60))
while [ "$(read_secret)" = "$SECRET" ] && [ $SECONDS -lt "$deadline" ]; do sleep 0.5; done
NEW=$(read_secret)
[ "$NEW" != "$SECRET" ] || { echo "FAIL: no rotation within 60 s (press New link)"; exit 1; }
[ "$(call "$BASE/s/$SECRET/mcp")" = 404 ] || { echo "FAIL old URL still answers"; exit 1; }
[ "$(call "$BASE/s/$NEW/mcp")" = 200 ]    || { echo "FAIL new URL"; exit 1; }

[ "$(stat -c '%a' "$STORE/access.json")" = 600 ] || { echo "FAIL mode"; exit 1; }

# Leak scan. rg exits 1 for "no match" (the pass) and 2 for an error (a failure),
# so the code is captured rather than left to `set -e`.
leak() {
  local code=0
  # Excluded, each for a reason the plan states:
  #   access.json / access.tmp — the credential store itself
  #   activity.jsonl           — tool RESULTS are verbatim in v1 (REQ-06's limit);
  #                              the args/title redaction is asserted by the unit
  #                              test `hub/tests/redaction.rs`, not by this scan
  rg -lF --glob '!access.json' --glob '!access.tmp' --glob '!activity.jsonl' \
    -- "$1" "${@:2}" >/tmp/leak.txt || code=$?
  [ "$code" -le 1 ] || { echo "FAIL: rg error $code"; exit 1; }
  if [ -s /tmp/leak.txt ]; then echo "FAIL: $1 in:"; cat /tmp/leak.txt; exit 1; fi
}
leak "$SECRET" "$STORE"
leak "$NEW" "$STORE/requests.jsonl"
```

The image check is a core test (`rotate clears images`), not a live one: it needs a tool
result with a picture, and the unit test is stronger.

## 10. Open experiments (P1, not v1)

1. Hostname after `DELETE /api/tunnel/{id}` — the first probe was contaminated by the lock
   collision; redo with `--port` matching, recording identity files before/after.
2. Connectors accept a path secret — paste into Claude / Gemini / ChatGPT and record.
3. Ergonomics gate without `$DISPLAY` — measured: passes, 24 headless renders.

## 11. Skips

OAuth 2.1, per-device secrets, rotation history, approvals, tool-output redaction, tunnel
Stop (P1), `tools/list` filtering (P1.5 in security-posture — it needs the briefing and
`listChanged` changed together).

## 12. Residual risk, stated once

The vendors store the URL as configuration. Rotation ends the **credential**; nothing here
ends reachability, because that is the tunnel Stop (P1). A leaked **current** link produces
no local signal. A client that already ran `bash` before a rotate stays reached.
