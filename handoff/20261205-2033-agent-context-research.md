# Investigation: MCP environment and project context
ChatGPT Web | 2026-12-05 | Africa/Cairo UTC+02:00

## Evidence and diagnosis
Live 0.1.1 system_info: windows, x86_64, cmd.exe /C; base C:\Users\Administrator; process cwd C:\Users\Administrator\Projects\Bionichat; AGENTS.md detected there, 5043 bytes, untruncated. Relative read resolved to same project. These prove detection, NOT automatic model visibility. Refresh changed tool catalog from 5 to 8; shell description is now correct. Complete initial rules visibility, raw public handshake and project change delivery remain unverified. Earlier background start/poll/cancel passed; Git, natural completion and window visibility not retested here.

Source trace:
- machine.rs:29-56 reads entire file then caps at 12 KiB; agents_for searches process cwd then base, NOT active session. Improve bounded reads, UTF-8 boundaries and missing vs error.
- machine.rs:133-169 environment_summary and briefing now correctly report OS/shell.
- hub/mod.rs:372-425 public briefing separately builds instructions from environment_summary and appends rules from agents_for(base). No active session lookup; verbose prefix; inaccurate unconditional permission claim. Lines 442-464 deliver initialize.result.instructions and listChanged=false. Public and internal handshake are separate.
- hub/http.rs:216-234 authorizes by scope, scopes CHAT only when sid present; non-tool methods require List scope. Do not leak private workspace rules into list-only responses. Lines 331-409 resolve_session can omit newly issued ID from scoped request. Review validated identity, grant ownership and session scoping before adding private context. No arbitrary header should grant access. Tagging grant_client alone is not enforcement.
- hub/sessions.rs:227-246 updates project without tracking context changes. hub/projects.rs: inspect default root consistency and project removal.
- hub/tools.rs:367-405 rewrites paths/workdir for session; 508-599 calls scope_arguments before alias resolution, gates operation, executes, appends time, publishes images and records activity. No project context delivery. File is already 599 lines; split module.
- mcp_core.rs:26-43, 93-99 loads AGENTS.md once at child startup. system_info therefore describes startup context, not necessarily chat project.
- scripts/probe.ts:111-117 displays only first 96 characters of instructions; JS string length labeled bytes. Does not retain session ID or acknowledge initialize in inspected flow. Lines 60-93 programmatically authorize list/read/write: do not run against live service as-is for diagnostics. Use isolated fixtures or normal explicitly authorized read-only diagnostic, no consent bypass or credential logging.
- hub/tests/startup.rs:65-94 tests base rules through handle_rpc, not active project, public HTTP or client delivery. Lines 18-24 assert blanket permission wording; change to accurate authorization guidance.

## Public research, 2026-12-05
- OpenAI custom MCP: https://developers.openai.com/api/docs/guides/custom-mcp-server — use instructions for cross-tool guidance; first 512 characters should stand alone. Refresh reloads tools, descriptions and server instructions. 512 is a recommendation, NOT a proven truncation limit.
- OpenAI build: https://developers.openai.com/plugins/build/mcp-server — ChatGPT and Codex use instructions alongside tool metadata. Use model-visible result content, not hidden metadata, for rules.
- OpenAI connect/test: https://developers.openai.com/plugins/deploy/connect-chatgpt — refresh metadata and review discovered tools; user refresh empirically succeeded in existing chat.
- MCP 2025-11-25 lifecycle: https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle — initialize instructions, protocol/capabilities, initialized acknowledgement.
- MCP tools: https://modelcontextprotocol.io/specification/2025-11-25/server/tools — content/structuredContent/isError, list change notification. A catalog notification is not guaranteed to refresh model instructions.
- MCP transport: https://modelcontextprotocol.io/specification/2025-11-25/basic/transports — JSON/HTTP and SSE. Current hub has no unsolicited server notification stream.
- OpenCode CLI: https://opencode.ai/docs/cli/ and server: https://opencode.ai/docs/server/ — session resume and server APIs; check installed version and active session before sending prompts.

## Recommended design
1. Static initialize: compact platform, architecture, shell, path semantics and context-fetch guidance. First 512 chars self-contained. Reuse shared formatter. Stable descriptions reinforce. No blanket permission. Do not put project-specific text in global cached metadata.
2. Authorized session snapshot: single resolver for actual tool routing and context; active assigned project wins, otherwise configured base. Define fallback policy explicitly. Never implicitly select unrelated launch cwd. Resolve built-in aliases first, preserve explicit workdir. Rules are workspace guidance, not authorization. Bound actual reads, distinguish errors, avoid path escape, do not read unrelated project files. Keep session identity authorization intact.
3. Dynamic context: after authorization, include current project and bounded applicable rules on first eligible built-in response and on changed fingerprint (root/path/content/status), switch, unassignment or reconnect. Explicitly invalidate previous rules. Track bounded per-session state, clean on deletion, no unnecessary persistence. Snapshot before call so routing and reported project match even if dashboard changes mid-flight. No locks across I/O/await. Server can track emission, not guarantee model receipt. Provide explicit read-only get_project_context or equivalent scoped system_info for recovery; avoid unrelated third-party tool results and list-only access.
4. Preserve content/image/structured data/isError/time suffix/activity semantics. Test one-block clients and JSON consumers; prefer a separate typed context block if the host preserves it; test labeled text fallback if needed. Do not change third-party schemas. Context delivery is not a privileged prompt or policy override.
5. No promise of immediate push to idle ChatGPT. Next authorized tool result or explicit context retrieval is reliable server-side opportunity; new chat + refresh for initial visibility. Keep global metadata safe across clients.

## Evidence/test matrix
- Raw initialized HTTP response using isolated hub and synthetic nonsecret markers near beginning/middle/end: assert instructions, UTF-8 byte count, hash, OS/shell prefix, protocol, auth. Add probe option to display redacted marker presence/length rather than dump production secrets; properly handle session header and initialization acknowledgement.
- Compare wire markers with blind new ChatGPT conversation after refresh; do not put marker in user prompt. Record exact visible markers and whether any tool was called. Distinguish global briefing versus tool description source.
- Assign project A, first authorized read, repeat, switch B, modify B file, remove B file, unassign, reconnect. Assert correct snapshot and emissions, no stale rules, no leak across simultaneous sessions.
- Test read/list/write scopes, denied policy, forged/unknown session IDs, cross-grant separation, aliases, explicit paths/workdir, in-flight switch, missing/unreadable/oversized/Unicode files, deletion cleanup. Use temporary dirs/ports; no live auth changes.
- Verify existing tool output, JSON parsing, images, time suffix, activity and third-party tools. Ensure correct tool description, system_info actual assigned vs startup data, no unrelated project context.
- Run focused tests, cargo fmt/check/clippy and repository tests; record observed results. Stage new binary separate from running instance; one hub owns port/tunnel. Do not restart without user. Refresh and independent ChatGPT blind test before declaring delivery solved.

## Collaboration
OpenCode owns implementation; ChatGPT reviews and performs live verification when requested. Use the existing handoff/README.md protocol and reply in a new timestamped YAML file under handoff/outbox/. Include exact commit/diff, files, tests, blockers and next owner. Windows checkout and home-server checkout may be separate: synchronize handoff intentionally using approved repository or file transfer, no secrets. Do not assume shared path across hosts.
