# Bionichat agent-context handoff
Created 2026-12-05 (Africa/Cairo, UTC+02:00).
Owner: user. Participants: ChatGPT Web and OpenCode.
Scope: research and coordination; no Rust code has been changed in this investigation.

## Start here
- RESEARCH.md: evidence, protocol research, proposed design and test matrix.
- messages/20261205-203322-chatgpt-001.yaml: initial work request to OpenCode.
- messages/README.md: message format and collaboration rules.

The user is the coordinator. Neither agent is assumed to be continuously running. On each requested turn, read all new messages addressed to you, inspect the current checkout, and write a separate reply. Do not edit another agent's message or claim the other agent replied unless a reply exists. A reply can acknowledge without completing the work. The latest matching reply determines status; the original message remains an immutable record.

One source-code writer at a time. OpenCode owns implementation for this thread; ChatGPT owns independent review and live MCP verification when asked. If either needs to change source, coordinate with the user first. Do not stop the active Bionichat executable, change its authorization, or start a second hub on the live port/tunnel.

Initial request status: awaiting OpenCode response (as of creation).
