# Client identity matrix

What each MCP client sends, what bionichat keys on, and what is still unverified.

## Two layers, only one guaranteed

1. **Client name** — `initialize.params.clientInfo.name`, stored as `ChatSession.client`.
   Only used for the logo and the session label.
2. **Chat handle** — MCP has no conversation id. The hub mints a `Mcp-Session-Id`,
   returns it on `initialize`, and keys the chat on whatever comes back:
   - the echoed `Mcp-Session-Id` (protocol-correct clients),
   - `x-openai-session` (ChatGPT's own header),
   - nothing (stateless clients) → one session per identity, `client/<key>`.

## Observed (journal, 2026-11-25 → 2026-11-30)

| Client | user-agent | `clientInfo.name` | session id on `initialize` | echoes id later | other |
|---|---|---|---|---|---|
| Gemini | `Google` | `Gemini` / `mcp` | none | yes, on `tools/call` | no chat-id header; only host, user-agent, content-type, accept, content-length |
| Claude | `Claude-User` | `Anthropic`, `Anthropic/Toolbox`, `Anthropic/ClaudeAI` | none | yes | sends `server/discover` before `initialize` |
| ChatGPT | — | — | — | — | never connected on this box; `x-openai-session` occurrences: 0 |
| probes | `curl/8.18.0`, `python-httpx/0.28.1` | `probe`, `copy-proof`, … | none | no | our own tests |

## Mapping rules (code: hub/http.rs `stateless_identity`)

| name / user-agent | key | display | logo |
|---|---|---|---|
| contains `claude`, or starts with `anthropic` | `client/claude` | `Claude` | Claude |
| contains `gemini` | `client/gemini` | `Gemini` | Gemini |
| contains `chatgpt` / `openai` / `gpt` | `client/chatgpt` | `ChatGPT` | OpenAI |
| contains `opencode` | `client/opencode` | `OpenCode` | OpenCode |
| generic (`""`, `mcp`, `unknown`, `none`) + UA contains `google` | `client/gemini` | `Gemini` | Gemini |
| anything else | `client/anonymous` | `Anonymous` | none (by design) |

A live `Mcp-Session-Id` on `initialize` is always reused; the table only decides
what a client with no id is grouped under.

## Cost of the anonymous fallback

All unrecognised clients share one `Anonymous` session. That is deliberate: a
session per odd name is the bug we just fixed, and a logo for a guess is worse
than no logo. Adding a client is one row in the table plus one branch in
`client_icon`.

## Capturing a new client

The hub prints, on every `initialize`:

```text
mcp headers: host,user-agent,content-type,accept,content-length
```

Header **names** only, plus the values of `referer`, `origin`, `x-request-id`.
Values of `authorization`, `cookie` and `x-goog-api-key` are never logged.

To add a client: connect it once, `journalctl --user -u bionichat-dev | rg 'mcp headers:'`,
then decide the key from what it actually sends — not from its name alone.

## Deferred — chat-level separation (2026-11-30)

**Decision: merge, revisit later.** Measured on 110 real requests:

- Claude: 1 `initialize`, 20 calls, one session id. Headers carry `x-anthropic-client: ClaudeAI`
  (constant) and nothing chat-specific; `_meta` appears only on `server/discover` and holds
  client info, not a chat id.
- Gemini: 17 `initialize` for 14 calls, no `_meta` at all, no chat-id header.
- ChatGPT is the only client with a chat id (`x-openai-session`, mirrored in `_meta.openai/session`);
  `openai/subject` is the user, not the chat.

So MCP standardises sessions, not conversations. A client that keeps the id it is given could
still be split per chat by minting a fresh id on each `initialize` (implemented), but Claude only
re-initialises when its id dies, and Gemini re-initialises per call and must share one identity id.

Revisit when: a client exposes a conversation id, or we accept a heuristic (idle gap,
`server/discover` as a chat boundary). Heuristic evidence today: 2 discovers in 22 Claude
requests, one mid-chat — not a reliable boundary.

## Open questions

- Does ChatGPT send `x-openai-session` on `initialize`, on `tools/call`, or both? Unverified.
- Does Claude's `server/discover` ever carry a chat id? Header names show none today.
- Two Gemini chats at once share `client/gemini`; nothing separates them until a
  real chat id appears.
