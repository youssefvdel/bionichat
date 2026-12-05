# OAuth 2.1 — live end-to-end proof

Run 2026-12-02 15:48–15:49 on the server, real binary
(`target/debug/bionichat`, built 15:13 after the OAuth change), real HTTP over
loopback, an external client (`curl`) — no in-process test harness.

State: throwaway `HOME=/tmp/bionichat-e2e`, `oauth.json` pre-seeded with
`require_auth: true`, `BIONICHAT_PUBLIC_URL=http://127.0.0.1:8787` so no tunnel.

## Results

| # | Check | Command shape | Result |
|---|-------|---------------|--------|
| 1 | health | `GET /healthz` | 200 |
| 2 | protected-resource metadata | `GET /.well-known/oauth-protected-resource` | 200, 3 scopes, `resource` = `/mcp` |
| 3 | AS metadata | `GET /.well-known/oauth-authorization-server` | 200, S256 only, 6 endpoints |
| 4 | no token | `POST /mcp` | **401** + `WWW-Authenticate: Bearer realm="bionichat", resource_metadata=…` |
| 5 | dynamic registration | `POST /register` | 200 + `client_id` |
| 6 | authorize page | `GET /authorize?…PKCE…` | 200, consent form with per-scope checkboxes |
| 7 | approve | `POST /authorize decision=allow` | **303** → `?code=…&state=xyz123` |
| 8 | PKCE wrong verifier | `POST /token` | **400** `invalid_grant` |
| 9 | PKCE right verifier | `POST /token` | 200, access + refresh, `expires_in` 900 |
| 10 | code is single-use | re-exchange the same code | 400 (code consumed by step 8's attempt) |
| 11 | bearer call | `POST /mcp` + `Authorization: Bearer` | **200**, MCP `initialize` result |
| 12 | store at rest | `oauth.json` | mode `600`, SHA-256 `hash` + `family`, **no raw token** |
| 13 | revoke | `POST /revoke` | 200 |
| 14 | after revoke | `POST /mcp` same token | **401** `invalid_token` |
| 15 | garbage bearer | `POST /mcp` `Bearer deadbeef` | **401** |
| 16 | refresh rotation | `grant_type=refresh_token` | 200, new pair |
| 17 | refresh replay | reuse the old refresh token | 400, and the rotated access token then **401** (chain revoked) |
| 18 | scope enforcement | list-only token → `tools/call write` | **403** `insufficient_scope`, `scope="mcp:call:write"` |

## What this proves

- The discovery → register → PKCE authorize → token → bearer → revoke loop works
  against the running binary, not just in tests.
- Revocation is immediate and covers the refresh chain.
- Scope narrowing is enforced at the tool level, not only at the endpoint.
- Tokens are hashed at rest with the file at 0600.

## Not proven here

- The opentunnel public URL path (ran on loopback with the tunnel skipped).
- A real ChatGPT connector.
- The Settings UI: the token list and per-token Revoke button were not clicked;
  enforcement was enabled by seeding `oauth.json`.
- Windows: the release build on youssef-pc is a separate step.
