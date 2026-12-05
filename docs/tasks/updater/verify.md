# Update system — what was measured

Date: 2026-12-02. Machine: `youssef-pc` (Windows, Administrator), build folder
`C:\Users\youssefvdel\Projects\bionichat-oauth-test`, state
`C:\Users\Administrator\AppData\Local\bionichat`.

## Local gates (Linux)

| check | command | result |
|---|---|---|
| core tests | `cargo test -p bionichat-core` | **182 passed**, 0 failed (29 in `update::`; the filter `update` also matches one registry test) |
| window tests | `cargo test -p bionichat` | **36 passed** + scene gate |
| lints | `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| file size | `bash scripts/check-file-size.sh` | every `.rs` ≤ 600 lines |
| release round trip | `bash scripts/release.sh 0.1.0` | **exit 0**, manifest written, **`manifest verifies`** against the compiled key, 2 targets (the second was a `collect.sh` input; `dist/` is not kept) |

## End to end on the PC

Feed served over the LAN from this box on `192.168.100.2:8899`
(`latest.json`, `latest.json.sig`, `bionichat.zip`), signed with the real
release key. The PC runs `bionichat.exe --update <feed>` — the same three calls
the About button makes (check → download+verify → swap).

### First update: 0.1.0 → 0.2.0

```
--- BEFORE ---
bionichat 0.1.0
8863b30a3523c2ce248848d4e8cd3e19a055ee1916f72e6e839da94646cddf2f
--- UPDATE ---
update: 0.2.0 is available
update: 0.2.0 is in place — start the app again
update_exit=0
--- AFTER ---
bionichat 0.2.0
35167647b21e2e8fdcaf377082403f23fff607816871bd511a182dcb6cd00979
--- PREVIOUS KEPT ---
bionichat.exe
```

- `previous/bionichat.exe` is 0.1.0, hash `8863b30a…` — the restore path is real.
- `registry.json` after: `core` still `…\target\release\bionichat.exe` with
  `--mcp-core`, `context7` still HTTP with its headers, policies unchanged.
- App restarted as 0.2.0: tunnel `https://lzite2fohvo7.opentunnel.xyz`
  (same hostname — the identity survived the swap), `healthz=200`, `/mcp=401`.
- `updates/` after the start holds only `previous` — the staged 0.2.0 directory
  was swept.

### Second update: 0.2.0 → 0.2.1 (replacing an exe the updater itself placed)

```
--- BEFORE ---
bionichat 0.2.0
35167647b21e2e8fdcaf377082403f23fff607816871bd511a182dcb6cd00979
--- UPDATE ---
update: 0.2.1 is available
update: 0.2.1 is in place — start the app again
update_exit=0
--- AFTER ---
bionichat 0.2.1
c6b81195743826d0f3407030a3afba695a918f81963d99ec5e0f1e4de7451e23
--- PREVIOUS KEPT ---
bionichat.exe        (0.2.0)
```

### Refusals, proven by test rather than by hand

`cargo test -p bionichat-core update` covers, with a local server and the test
key: a changed manifest body and one flipped byte (`signature`), a signature from another key, a
size mismatch (file deleted), a sha256 mismatch (file deleted), `../evil.exe`
(`refusing`), an archive with no executable, a 4 KB executable against a 1 KB
cap, a staged build whose `--version` disagrees with the manifest
(`accept_version`), a version string that is a path, a read-only install
directory, a version that is a path, and a non-JSON body (`feed: … is not JSON`). **29 tests.**

## Not measured

- **The button.** The About row is drawn and asserted by the scene gate; the
  press is the same three functions `--update` exercises. A human has to press
  it once.
- **`AppHandle::relaunch()`.** Rune starts the same path with the same arguments
  after the process exits (10 s ceiling). The swap that precedes it is proven;
  the relaunch is not, because no click was sent. If it ever failed, the new
  build is already on disk and starting the app by hand finishes the job.
- **Timing.** The 0.2.0 download over the LAN took under a second (19.9 MB); the
  < 60 s success criterion was never approached, so it says nothing about a slow
  link.
- **A published release.** Nothing was uploaded to GitHub: `gh` is not
  authenticated here, and publishing is the owner's step. The `update` branch
  does not exist yet, so the default feed is a 404 until the first release.
