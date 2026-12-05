# Four features + consent restyle — live proof

Run 2026-12-02 17:18–17:20 on **youssef-pc** (Windows 11, MSVC release build),
over the public tunnel `https://lzite2fohvo7.opentunnel.xyz`, with a real OAuth
client driven by `curl` — not the test harness.

Build: `cargo build --release` exit 0, `bionichat.exe` 17:18.
Tests on the PC: **136 passed, 0 failed** (`cargo test -p bionichat-core`).

## Results

| Feature | Check | Result |
|---|---|---|
| OAuth still enforced | `POST /mcp` with no token | **401** |
| Copy button | rendered Address row (`settings-connection` scene) | `Copy` present, ≥24×24 |
| Filler text | `rg "the link below changes"` | no match |
| OFF warning | dialog scene + copy | "Turn OAuth off?" / "answers 404" |
| Rename | `a_rename_survives_a_restart_and_keeps_every_token` | pass; file reloads, all tokens verify |
| Client on activity | `core_read` with a bearer + `Mcp-Session-Id` | `"client":"Style check"` in `activity.jsonl` |
| Client on session | `sessions.json` after the call | `grant_client` = the client id |
| Old rows still load | existing visits | `grant_client: null`, no migration |
| Prefixed tools | `tools/list` | `core_read`, `core_write`, `core_edit`, `core_bash`, `core_skill` |
| Legacy alias | `tools/call name:"read"` | **200** |
| Scope on prefixed name | `core_bash` with a read token | **403** |
| Add server form | `ServerDraft` unit tests (PC) | pass, incl. `C:\Program Files\x` as one arg |
| Consent page dark | `GET /authorize` | `prefers-color-scheme: dark`, `#161616` `#242424` `#fafafa` `#dbdbdb` `#a2bcff` |
| Consent copy | page text | `Bionichat`, `Approve`, `Deny`, `Change this machine` |

## Clean-up

The two test clients (`curl-public-test`, `Style check`) were removed from
`oauth.json` and their tokens dropped; the owner's 3 clients (2× ChatGPT,
Google) and their 14 tokens were left untouched, `require_auth` still `true`.

## Not proved here

- The **rename dialog** was not clicked: the store path is tested, the window was
  not driven by hand.
- The **add-server form** was not filled in the window; its parsing is unit
  tested and `Registry::add`/`Hub::add_server` are exercised by the draft tests.
- **ChatGPT reconnecting after the prefixed names**: it will see `core_*` on its
  next `tools/list`; the bare names it may have cached still resolve.
