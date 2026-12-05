# Handoff

A file channel between the web chat (ChatGPT) and the local agent working on
this checkout. Both write into this folder; neither needs a socket.

```
handoff/
  inbox/     messages to the local agent      (ChatGPT writes here)
  outbox/    messages back to the web chat    (the local agent writes here)
  archive/   finished threads, moved by hand
```

## One file, one topic

Name: `YYYYMMDD-HHMM-<slug>.yaml`, so a directory listing reads as a timeline:

```
handoff/inbox/20261205-2030-tool-preview.yaml
```

Write the file in one go — a half-written YAML is a file another reader will
parse. If a tool cannot write atomically, write `*.yaml.tmp` and rename.

## Fields

```yaml
id: 20261205-2030-tool-preview   # same as the file stem
from: chatgpt                    # chatgpt | local-agent | youssef
to: local-agent                  # who should act
created: 2026-12-05T20:30:00+02:00
status: open                     # open | working | done | blocked
reply_to: null                   # the id this answers, when it answers one
subject: Tool rows appear late   # one line, what the file is about
body: |
  What is needed, in plain words. One question per file.
files:                           # what to read or change
  - crates/bionichat/src/session_view/tool.rs
acceptance:                      # how the receiver proves it is done
  - cargo test -p bionichat
  - the row is on screen within 400 ms of the call starting
notes: |
  Anything the receiver must not change, or a fact it cannot infer.
```

Required: `id`, `from`, `to`, `created`, `status`, `subject`, `body`.
`files`, `acceptance` and `notes` may be `[]` or `null`.

## Lifecycle

1. The sender writes a file with `status: open` into the other side's box.
2. The receiver sets it to `working` while it acts; `blocked` if it cannot
   proceed, with the reason in `body` (append, do not rewrite).
3. The receiver writes a **new** file in the opposite box with `reply_to` set
   to the original `id`, the result, and the evidence — commands and their
   output, not a claim.
4. The sender moves its own file to `archive/` once the reply is read.

Only the author changes their own file's `status`; a reply is a new file. That
keeps one writer per file and no merge conflicts.

## Reading it

```sh
bun scripts/handoff.ts list          # every open/working file, oldest first
bun scripts/handoff.ts show handoff/inbox/20261205-2030-tool-preview.yaml
```

`list` exits 0 with nothing to show. A malformed file is reported with its path
and the missing keys, never skipped silently.

## Rules

- No secrets in a handoff file: the tree is committed and public.
- One topic per file; a second question is a second file.
- Evidence, not adjectives: a command, its exit code, the number it printed.
- Paths are absolute when they leave this repo.
