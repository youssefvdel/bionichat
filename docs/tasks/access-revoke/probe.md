# Revoke — measurements (orchestrator, 2026-12-01 19:52–20:19)

This file records what the experiments actually showed. The plan's §5 table must be
replaced with this, not the reverse.

## 1. The earlier probe (19:52–19:55) was invalid

Throwaway profile `probe`, port 18787, a 12-byte static file behind it.

| what was seen | value |
|---|---|
| host minted | `https://nd5vkrzt3tdc.opentunnel.xyz` |
| request before revoke | `200`, 12 bytes |
| `--revoke --profile probe` | **exit 0** (printed nothing captured) |
| requests after | curl said `000` at +10/+20/+30 s |
| python access log | **two** hits: 19:54:58 and 19:55:07 — the second is *after* the revoke |
| identity dir | `~/.local/share/opentunnel/probe/` **still exists**, holding `certificate.pem` |

So the host still forwarded at least one request after the "revoke", and the identity was
not fully deleted. The claim "reachability ends" was not supported by that run.

## 2. Why: the lock collides with the running app

`tools/tunnel/src/main.rs:29` — the default `--port` is **8787**.
`tools/tunnel/src/main.rs:76` — the helper locks `127.0.0.1:{port+2}`, so **8789**.

`TunnelManager::revoke()` (`crates/bionichat-core/src/tunnel.rs:182-192`) runs:
`bionichat-tunnel --revoke --profile <p>` **without `--port`**, so the child takes 8789.

The running app's own helper already holds 8789. A second probe at 20:18 reproduced it
exactly:

```
revoke at 20:18:40
another bionichat tunnel is already running for port 8787
revoke_exit=3
```

`revoke()` does call `stop()` first, which kills and waits for the child, so the lock
*should* be free by then — but nothing tests that, and when it is not, `revoke()` returns
`TunnelInfo::failed(...)` while a naive caller still clears the public URL (round-3 S3-02).

## 3. What the plan must say (pending round 5)

1. `revoke()` passes `--port` equal to the port the app gave its helper, so the lock and the
   child agree; a unit test asserts the argument list.
2. Stop checks the returned `TunnelInfo.status`: only `off` clears the public URL and the
   images. `failed` keeps the state and shows the message the helper printed (REQ-05).
3. Identity verification checks for `token` and `private-key.pem` in
   `~/.local/share/opentunnel/<profile>/`. `storage.rs:167` deletes the whole profile directory, so a **successful** revoke leaves
   nothing. The `certificate.pem` this probe saw was left by the **failed** run (exit 3 before
   `remove`), which is exactly the failure the check must catch.
4. The reachability claim is "the provider is asked to delete the tunnel and the credential
   files are gone"; a short window where the old host still answers is possible and is not
   claimed against. A test on the real provider is not part of CI.
5. Cleanup: the two throwaway profiles (`probe`, `probe2`) were removed from
   `~/.local/share/opentunnel/` after this measurement.
