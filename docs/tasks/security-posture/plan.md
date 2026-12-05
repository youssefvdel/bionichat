# Security posture + refactor assessment — plan only (round 2)

Round 1 review corrections are folded in: the test count, the poisoned-lock framing, the
approval mechanism, the P1 order, the router-freeze defect, and the unverified claims.

Measured today:

| number | value | how |
|---|---|---|
| Rust lines | `bionichat` 5,790 in 23 files; `bionichat-core` 6,844 in 32; `tools` 1,294 in 5 | `find … | xargs wc -l` |
| largest files | `tools/fs` 575, `state.rs` 559, `hub/tools.rs` 544, `state/scenes.rs` 520, `projects.rs` 452, `tunnel.rs` 450, `registry.rs` 450 | `wc -l | sort -rn` |
| gates | clippy `-D warnings` 0; **150 tests** across 15 targets (core 98, app 23 unit, ergonomics 1 over 24 scenes, the rest in tools) | `cargo test --workspace` |
| unguarded | `Hub::with_token` has no caller; `/mcp` open while the tunnel is up | `rg with_token` |
| poisoned locks | `hub/sessions.rs` 19 `.expect("<name> lock")`, none in test code, while the rest of the crate recovers with `unwrap_or_else` | `rg` |

## 1. Threat model

The public URL is a **remote shell as Youssef**: `core` advertises `bash`, `write`, `edit`,
and the policy defaults allow all three because no approval prompt exists.

| attacker position | what they get today |
|---|---|
| sees the URL once | full exec/read/write on this machine, indefinitely, until revoke exists |
| guesses a subdomain | impractical; the hostname is random, but nothing lets the owner rotate it |
| holds the connector vendor's copy | same as above, silently |
| MITM | TLS terminates at the provider; that trust is unexamined here |

**Blast radius = the machine.** That is the number that orders everything below.

## 2. Controls: exist / missing

| control | state | evidence |
|---|---|---|
| path secret, constant-time compare | built, **never armed** | `hub/publish.rs:42-70` |
| bare `/mcp` closed when armed | built | `hub/mod.rs:356-362` |
| rotate / revoke | in plan `access-revoke` | — |
| rate limiting | **removed from the plan**: global, fail-closed, one peer = kill switch | design D-01 |
| secret redaction across logs | in plan `access-revoke` §6 | — |
| per-tool policy | built; Servers page edits it | `registry.rs`, `settings/servers.rs` |
| approval prompt | missing. `hub/approval.rs:89-108` parks a oneshot in `pending`, waits `ASK_TIMEOUT` = 60 s (`mod.rs:63`); `Hub::resolve` has **no caller outside tests** | `rg 'resolve\\('` |
| request log | built, opt-in, 32 KiB body cap, value redaction | `hub/request_log.rs` |
| activity audit | built, but `664` | `hub/activity.rs` |
| bind | `127.0.0.1` only | `hub/mod.rs:341` |

## 3. Roadmap

### P0 — this change set

1. Arm the secret, persist it 0600, rotate it. (`docs/tasks/access-revoke/`)
2. Redact the secret in every sink v1 owns, not only the request log.
3. Clear published images on rotate.

**Not P0:** "Stop the tunnel" is P1.1. `probe.md` measured it unbuildable as written — the
helper's `--revoke` collides with the app's own lock (exit 3) and the identity survived, so
`ensure()` would reuse the hostname.

### OPEN-1 — the owner's decision

**Write `Decision::Deny` for `core__bash`, `core__write`, `core__edit` until P1.2 ships.**

Not a default change: `default_policies` uses `or_insert(Allow)` and this machine's
`registry.json` already says `core__bash: "allow"`, so changing the default is a no-op
here (design D2-01, zoom-out Z-15). The real action is an explicit write of `deny` for the
three keys — from the Servers page, or a one-shot migration — and it is reversible there.
(`Decision` has no `Block` variant: it is `Allow | Ask | Deny`; the Servers page labels
`Deny` as "Block".)

**What it actually buys, quoted precisely:** with the three denied, the remaining allowed
defaults are `read`, `glob`, `grep` with **no path bound**, and the credential deny-list is
P1.3 — cut from v1. So a leaked link still reads `~/.ssh/id_*`, `~/.env` and the state dir,
and a private key or token is a shell. OPEN-1 raises the number of steps to a shell; it
does not remove the path. Take it only together with P1.3, or accept that `~/.ssh` is
readable by whoever holds the link.

Cost, written where the owner will see it: their MCP clients cannot run shell or edit until
they re-allow; the handshake still says "The user granted full permission"
(`hub/mod.rs:267`), so a denied `bash` reads as a broken promise until that sentence is
made conditional (P1.5).

Recommendation: take it **with** P1.3, not before.

**Second freeze this exposes (zoom-out Z-16):** the promises sent at `initialize`
(`hub/mod.rs:315`) are frozen for the session while authorization is re-read per call
(`hub/tools.rs:411`). Changing a policy mid-session takes effect but the client was told
otherwise. Either re-send the promise on change, or document that the list is advisory.

### P1 — next

1. **Stop the tunnel.** Cut from the access change after `probe.md` showed the helper's
   `--revoke` takes the default 8789 lock (which the app's own helper holds, exit 3) and left
   the identity — including `tunnel.json` with the hostname — on disk, so `ensure()` would
   reuse the host on restart. Before a button: pass `--port` matching the helper, treat any
   status but `off` as failure, verify the profile directory is **gone** — `storage.rs:167`
   is `remove_dir_all`, so a successful revoke leaves nothing, and a surviving
   `certificate.pem` is the signature of a failed run — and re-measure whether the old host
   stops answering.
2. **Approval prompt.** The mechanism already exists (park + 60 s wait); it needs a caller
   for `Hub::resolve`, a card in the window, and a default of `ask` for mutating tools.
   This is the only control that changes the blast radius.
3. **Credential deny-list** for `read`: `~/.ssh`, `~/.env`, `~/.config/opencode`, the state
   dir. It does not stop `bash`, it stops the one-click case.
4. **Redact tool output that contains the credential**: `activity.jsonl` rows and the
   background job logs at `~/.cache/bionichat/jobs/<id>.log` (`tools/bash`, `background:true`,
   stdout+stderr, never cleaned) are the two sinks v1 of `access-revoke` explicitly leaves
   alone. Both need the live secret scrubbed at write time.
5. **Poisoned-lock hardening**: replace the 19 `.expect("<name> lock")` in
   `hub/sessions.rs` with the crate's own `unwrap_or_else(|p| p.into_inner())` pattern, and
   add a test that feeds malformed `initialize` / `tools/call` bodies through the HTTP edge
   and asserts a response rather than a dead process.
6. Per-device secrets (deferred from the access contract), last-used time per secret.

### P1.5 — advertised tools must match the policy

Dropped from the access change (contract REQ-09) because it cannot be half-built: hiding a
`Deny` tool at the top of `tools_union` also removes its route (`hub/tools.rs:242` vs `:245`),
so the bare name `bash` answers `-32602 unknown tool` while `initialize` promises
`-32001 denied` (`hub/mod.rs:272`). The full change:

- filter for *advertisement* after `routes.insert`, so routing still resolves;
- rewrite the briefing (`hub/mod.rs:267-270`: "The user granted full permission", the tool
  paragraph) from the same filter, so it never names a tool that is refused;
- set `capabilities.tools.listChanged` (`:304-320`) and emit the notification on a policy
  change, or state that the list is a session snapshot;
- a test: with `core__bash` denied, `tools/list` omits `bash`, and a call to `bash` answers
  `-32001` — plus the existing `core_bash` test still green.

### P2

5. OAuth 2.1 resource server, if the machine ever serves more than one person.
6. Session separation per chat (Claude/Gemini merge today).
7. Opt-in response bodies in the request log.

## 4. Refactor: verdict with evidence

No full refactor. 12.6k lines in the two crates, no file over 575, clippy clean, 150 tests
across 15 targets including the 24-scene ergonomics gate that already caught real contrast
and overflow bugs.
A refactor earns budget only when it removes a named risk.

| item | evidence | risk it removes |
|---|---|---|
| `hub/sessions.rs` 19 poisoned-lock expects | `rg` count, no `cfg(test)` | one panicking thread turns every later request into a panic |
| **the public surface is three sibling mutexes on a 22-mutex `Hub`** | `hub/mod.rs`: `token`, `images`, `public_url` are separate locks; `armed-ness` is snapshotted into the router at `serve()` (`:344-362`) and `token_matches` returns **true** when unarmed | security state cannot be reasoned about as a unit: no single value says "this hub is protected", and the next control (approvals, per-device secrets) inherits the same shape. The access plan flips the default to fail closed; the shape stays a trap |
| `hub/tools.rs` 544 lines | file size | routing + policy + storage in one file; P1.2 touches the policy half |
| `state.rs` 559 lines | file size | window state and the poll share a file; the secret and the tunnel both need it now |
| `tools/fs` 575 lines | file size | read/write/edit + path policy; P1.3 lands here |
| request log has no response bodies | `request_log.rs` doc | diagnosing a client's bad call is guesswork |

## 5. Kill criteria

- If arming cannot keep a working client working with one Copy, stop and rethink the URL shape.
- No rate limiter at all: one that can lock the owner out for more than a moment is worse
  than none (design D-01).
- If the approval prompt needs a new process or a network hop, defer P1.2 rather than ship a
  half-prompt; keep `ask` unoffered.
- If OPEN-1 is taken, it must be reversed the day the prompt lands, or the owner loses the
  shell they use daily.

## 6. Not verified (do not claim)

- The provider's DNS behaviour after `DELETE /api/tunnel/{id}` (experiment in the access plan §10).
- Whether Claude / Gemini / ChatGPT connectors accept a URL whose path carries the secret.
- Anything about the Windows build: `README:87` says it is untested, and `mode 0600` does
  not exist there.
- Nothing here audits the tunnel provider, its TLS termination or its logs.
