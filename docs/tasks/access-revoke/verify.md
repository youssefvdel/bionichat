# Access + revoke — live verification (orchestrator)

Run on the real app, 2026-12-01 21:46–21:47, `DISPLAY=:0`, debug binary, port 8787,
`BIONICHAT_LOG_REQUESTS=1`.

## Gates, my own run

| command | exit |
|---|---|
| `cargo test -p bionichat-core` | 0 — 116 passed |
| `cargo test -p bionichat` | 0 — 23 unit + 1 ergonomics (24 scenes) |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 |
| `cargo build -p bionichat` | 0 |

## The secret

```
access.json   -rw-------   600   150 bytes
secret        64 chars, lowercase hex, unique per mint
```

## The route (measured with curl, URL passed through a 600-mode curl config so it never
reaches argv)

| request | status |
|---|---|
| `POST /s/<secret>/mcp` (loopback) | **200** |
| `POST /mcp` (bare) | **404** |
| `POST /s//mcp` (empty segment) | **404** |
| `GET /healthz` | **200** |
| `POST https://kfgepc72im6k.opentunnel.xyz/s/<secret>/mcp` | **200** |
| `POST https://kfgepc72im6k.opentunnel.xyz/mcp` | **404** |

## Rotation, from the window

Pressed **New link (the old one dies)** on the Connection page.

| check | result |
|---|---|
| value changed, 64 hex | yes |
| old URL | **404** |
| new URL | **200** |
| bare route after rotation | **404** |

## Redaction, from the live log

`requests.jsonl` held **850 lines** at check time.

```
secret occurrences: 0
path sample:        "/s/«redacted»/mcp"
referer / origin:   «redacted:<n>»
```

Leak scan over the store, excluding `access.json`, `access.tmp` and `activity.jsonl`
(the three named in plan §9):

```
clean
```

## The counter

Two wrong-secret probes (one malformed segment, one after rotation) → the page showed
**"3 wrong secret attempts"** and the sentence *"Counts wrong secrets only — a holder of
the current link looks like you."*

## File modes — gap found here, then closed

First check, before the migration: `sessions.json`, `projects.json`,
`deleted-sessions.json`, `prefs.json` were **664** (created before this change, never
rewritten). Everything else was 600.

Migration added (`app::tighten_state_files`, best effort, unix only, called from
`prepare`). After one restart:

| file | mode |
|---|---|
| `access.json`, `registry.json`, `requests.jsonl`, `tunnel.log` | 600 |
| `activity.jsonl`, `sessions.json`, `projects.json`, `deleted-sessions.json`, `prefs.json` | 600 |

`find "$STORE" -maxdepth 1 ! -perm 600` prints nothing. The builder corrected the spec
here: `write_atomic_private`'s temp is `<name>.tmp` (`access.tmp`), not
`access.json.tmp`; the sweep covers every `*.tmp` too, because a killed write leaves the
credential in clear inside one.

Armed route after the restart: **200** — the secret persisted, clients keep their link
until the next rotation.

## Not verified here

- The tunnel Stop (out of v1; `probe.md` records why).
- Windows: no `mode` exists; the `%LOCALAPPDATA%\bionichat` ACL is the only protection.
- Tool **results** are stored verbatim (REQ-06's stated limit); a client that runs
  `cat access.json` writes the secret into its own transcript. Rotate; do not pretend.
