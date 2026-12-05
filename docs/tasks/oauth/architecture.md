# OAuth 2.1 auth for the Bionichat MCP hub — architecture

Status: **draft** (2026-12-02). Docs only, no implementation.
Scope: the public tunnel endpoint `https://<id>.opentunnel.xyz/mcp`
(and `GET /files/*`). Loopback `127.0.0.1:8787` stays unauthenticated.

Normative base: OAuth 2.1 draft, MCP authorization spec (2025-06-18),
RFC 9728 (protected-resource metadata), RFC 8414 (authorization-server
metadata), RFC 7009 (revocation), RFC 8707 (resource indicators),
PKCE (RFC 7636, S256 required).

## 1. Roles

| role | what it is in Bionichat | notes |
|---|---|---|
| Authorization server | the hub itself, embedded in `bionichat-core` (same process that serves `/mcp`) | No external account. Approval happens in the local dashboard / system browser. Loopback redirect only. |
| Resource server | the hub's MCP surface: `POST /mcp` and `GET /files/{token}/{name}` behind the tunnel public URL | Validates the bearer on every call. Knows nothing about passwords, only token introspection against its own store. |
| Client | any remote MCP client: ChatGPT connector, phone agent, `curl` | Public client using authorization-code + PKCE. No client secret. |
| Resource owner | the user sitting at the Bionichat window | Approves scope grants, revokes per token, owns the kill switch. |

The authorization server and the resource server share a process and a
token store but are logically separate: the resource server never mints
tokens, the authorization server never calls tools.

## 2. Scopes

Three scopes, least-privilege by default. The dashboard approval screen
shows exactly these strings.

| scope | grants |
|---|---|
| `mcp:list` | `tools/list` and `ping` only. Safe to grant to any client. |
| `mcp:call:read` | `tools/call` on tools the policy marks read-only (`core_read`, `core_skill`, any server tool with `readOnlyHint: true`). |
| `mcp:call:write` | `tools/call` on mutating tools (`core_write`, `core_edit`, `core_bash`, plus Ask/Deny policy still applies on top). |

Rules:

- A token carries 1–3 scopes. The client requests what it needs; the
  user can narrow at approval time.
- Scope never overrides policy: `Deny` in the registry denies even with
  `mcp:call:write`; `Ask` still prompts in the dashboard.
- `GET /files/*` requires any token with at least `mcp:call:read`
  (image links handed out by a call stay fetchable by the caller).

## 3. From the current link-is-secret to bearer

Current state (verified 2026-12-02 in `hub.rs`, `tunnel.rs`,
`CHANGELOG.md` "Security"):

- The tunnel URL is **unlisted but not secret**: anyone holding
  `https://<id>.opentunnel.xyz/mcp` can call every tool; policy is the
  only gate.
- Published images use a **path-secret**: `GET /files/{token}/{name}`
  where `{token}` is a 128-bit random hex. Unlisted, no `Authorization`
  header, never expires until evicted (6-image ring).

Target state:

- Every request through the tunnel carries
  `Authorization: Bearer <access-token>`.
- Missing, malformed, expired, revoked, or under-scoped tokens get
  **HTTP 401** (never a JSON-RPC error inside 200), with:

```http
HTTP/1.1 401 Unauthorized
WWW-Authenticate: Bearer resource_metadata="https://<id>.opentunnel.xyz/.well-known/oauth-protected-resource",
  error="invalid_token", error_description="..."
```

- The path-secret does **not** survive: `/files/{token}/{name}` keeps
  its shape during migration only as a one-time capability URL, then
  requires the same `Authorization` bearer as `/mcp`. No new
  path-secrets are minted.
- Loopback stays open: `127.0.0.1:8787` without a bearer keeps working
  (local process, no network attacker). The tunnel entry point and the
  loopback entry point enforce different rules and log which one served.

### Metadata discovery (how clients find auth)

Same origin as the resource, per RFC 9728:

- `GET https://<id>.opentunnel.xyz/.well-known/oauth-protected-resource`
  returns `resource`, `authorization_servers`, `bearer_methods_supported`,
  `scopes_supported: ["mcp:list", "mcp:call:read", "mcp:call:write"]`.
- `GET <auth-server>/.well-known/oauth-authorization-server` (same
  host, served by the hub) returns `issuer`, `authorization_endpoint`,
  `token_endpoint`, `revocation_endpoint`, `code_challenge_methods_supported:
  ["S256"]`, `grant_types_supported: ["authorization_code",
  "refresh_token"]`.

A client that gets 401 reads `resource_metadata`, fetches both
documents, and starts authorization-code + PKCE. No out-of-band
registration: dynamic client metadata (or `client_id = public-client`
with PKCE) is accepted because the resource owner approves in person.

Token shape: opaque 256-bit access tokens (15 min TTL) + rotating
refresh tokens (30 day TTL, single use, bound to `resource` via RFC 8707
audience). Validation is a constant-time store lookup, not JWT parsing,
so revoke is immediate.

## 4. Revocation

Two levels; both ship together.

### 4a. Per-token revoke (RFC 7009)

- `POST {auth-server}/revoke` with `token` + `token_type_hint`
  revokes one access/refresh pair immediately. Subsequent use returns
  the 401 above with `error="invalid_token"`.
- The dashboard lists every live grant: client name, scopes, issued
  time, last used, and a **Revoke** button per token. Revoking there
  calls the same endpoint internally.
- Refresh-token reuse is treated as compromise: the whole grant chain
  is revoked, not just the presented token.

### 4b. Settings kill switch (global)

- Settings gains one switch: **Require auth on the public link /
  revoke all**. Flipping it off-to-on or pressing "Revoke all" wipes
  the token store, rejects every bearer with 401, and keeps the tunnel
  hostname alive (clients reconnect through a fresh grant, no new link
  to paste).
- The existing tunnel **revoke** (burn the hostname server-side, next
  start mints a fresh `https://<new>.opentunnel.xyz`) is retained as
  the nuclear option for a leaked link. Token revoke kills the grant;
  tunnel revoke kills the address.

## 5. ChatGPT reconnect flow, end to end

How a ChatGPT MCP connector goes from "no access" to "calling tools"
and back through revoke, with no manual token pasting:

1. User pastes `https://<id>.opentunnel.xyz/mcp` into ChatGPT
   (Settings → Connectors / MCP).
2. ChatGPT `POST`s a probe (`initialize` or `tools/list`) with no
   bearer and receives **401** + `WWW-Authenticate: Bearer
   resource_metadata=".../.well-known/oauth-protected-resource"`.
3. ChatGPT fetches the protected-resource metadata, then the
   authorization-server metadata, and learns the authorization,
   token, and revocation endpoints plus `mcp:list`,
   `mcp:call:read`, `mcp:call:write`.
4. ChatGPT starts authorization-code + PKCE (S256, `resource` =
   the tunnel origin) and opens the hub's authorization endpoint in
   the user's browser.
5. The user approves in Bionichat (system browser on the PC or the
   local dashboard): picks scopes (default: all three, narrowable),
   confirms the client name. Loopback redirect returns `code` to the
   client.
6. ChatGPT exchanges `code` + `code_verifier` at the token endpoint
   and receives a short-lived access token + refresh token.
7. ChatGPT retries `POST /mcp` with `Authorization: Bearer
   <access-token>` and gets `tools/list`, then `tools/call` within
   the granted scopes. Under-scoped calls get 401/403 with
   `insufficient_scope`, never a tool error.
8. Before expiry ChatGPT uses the refresh token to rotate the pair
   with no user action. Reuse of an old refresh token revokes the
   chain (see 4a) and ChatGPT restarts at step 4.
9. User presses **Revoke** next to "ChatGPT" in the dashboard (or the
   Settings kill switch): the next ChatGPT call gets 401
   `invalid_token`, ChatGPT shows "reconnect", and the flow restarts
   at step 4 with a fresh approval. The tunnel URL never changes
   unless the user also burns the hostname.

## 6. Deliberately out of scope

- No external identity provider, no signup, no per-user accounts:
  one human owns the machine and approves in person.
- No change to the MCP wire protocol, the tool set, the approval
  policy, or the registry format.
- No new dependencies and no implementation in this doc change.

## 7. Checks before any implementation

1. `test -f docs/tasks/oauth/architecture.md`.
2. `Authorization` appears (the bearer header + 401 shape above).
3. `revoke` appears (per-token endpoint + kill switch).
4. `ChatGPT` appears (the end-to-end flow in §5).
5. `cargo test --workspace` passes with zero code changes.
