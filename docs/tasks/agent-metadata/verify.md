# Agent-visible metadata — what was measured

Date: 2026-12-05. Machine: `youssef-pc` (Windows). Build folder
`C:\Users\youssefvdel\Projects\bionichat-oauth-test`.

## Local gates (Linux)

| check | command | result |
|---|---|---|
| fs: absolute paths, base, `..`, failed write/edit, doc readers | `cargo test -p fs` | **10 passed** |
| bash: default workdir | `cargo test -p bash` | **3 passed** |
| `system_info` fields and read-only hint | `cargo test -p bionichat-core system_info` | **2 passed** |
| base precedence (env → setting → home → cwd; relative ignored) | `cargo test -p bionichat-core base_is` | **2 passed** |
| whole core | `cargo test -p bionichat-core` | **189 passed**, on a `core` rebuilt from this tree |
| window + scene | `cargo test -p bionichat` | **36 + 1 passed** |
| lints / size | `cargo clippy --workspace --all-targets -- -D warnings`; `bash scripts/check-file-size.sh` | clean / 0 |

## Live on the PC, over the public tunnel

`settings.json` was set to `{"root": "C:\\Users\\youssefvdel"}` first, because
the scheduled task runs as `Administrator` and its home is **not** the user's.

`system_info`:

```json
{
  "arch": "x86_64",
  "base": "C:\\Users\\youssefvdel",
  "cwd": "C:\\Users\\youssefvdel\\Projects\\bionichat-oauth-test",
  "home": "C:\\Users\\Administrator",
  "os": "windows",
  "relative_paths": "Relative paths in read, write, edit and bash resolve against `base` (C:\\Users\\youssefvdel) unless the call passes an absolute path or its own workdir. In a chat attached to a project, the hub rewrites relative paths and bash's working directory to that project folder instead.",
  "shell": "cmd.exe /C",
  "state_dir": "C:\\Users\\Administrator\\AppData\\Local\\bionichat",
  "state_dir_visible": true,
  "version": "0.1.0"
}
```

The mismatch the diagnostic could not see is now visible in one call: the
account's home is `Administrator`, the base is the user's folder.

A relative write, read back with the same relative name, and `bash`:

```
write {"path":"bionichat-base-probe.md", …}
→ wrote 42 bytes to `C:\Users\youssefvdel\bionichat-base-probe.md`

read {"path":"bionichat-base-probe.md"}
→ C:\Users\youssefvdel\bionichat-base-probe.md (lines 1-2 of 2)
  1: # base probe
  2: written with a relative path

bash {"command":"cd"}
→ { "exit_code": 0, "stdout": "C:\\Users\\youssefvdel\r\n" }
```

Before this change the write landed in `…\target\release` and `bash` said
`C:\Users\Administrator`; the write answered only the string it was given.

## The machine, and the project's rules (added 2026-12-05)

`system_info`, live on the PC:

```json
{
  "os": "windows", "os_name": "Windows 11 Pro", "os_version": "11 (26300)",
  "kernel": "26300", "arch": "x86_64", "hostname": "Youssef-PC",
  "cpu_count": 12, "memory_total_gb": 16.8, "memory_used_gb": 9.8, "uptime_hours": 2.0,
  "base": "C:\\Users\\youssefvdel", "home": "C:\\Users\\Administrator",
  "shell": "cmd.exe /C",
  "drives": [
    {"mount": "C:\\", "name": "Windows 11",   "total_gb": 998.6, "free_gb": 533.3, "used_percent": 47},
    {"mount": "D:\\", "name": "YOUSSEF HDD", "total_gb": 500.1, "free_gb": 347.1, "used_percent": 31}
  ],
  "agents_md": {"path": "…\\bionichat-oauth-test\\AGENTS.md", "bytes": 382, "truncated": false}
}
```

The handshake a client actually reads (`initialize` → `result.instructions`)
now ends with the project's rules:

```
… Connected servers: core, context7.

Rules from `C:\Users\youssefvdel\Projects\bionichat-oauth-test\AGENTS.md`:

# bionichat test machine
- This box is the user's own Windows PC, running as the `Administrator` account…
- Never start a second `bionichat.exe`; one hub owns the port and the tunnel.
```

The rules are searched in the working directory, then the base directory; the
first `AGENTS.md` wins, and one larger than 12 KB is cut with a note saying so.
The hub sends them because it builds the `initialize` answer — the tool server's
own handshake never reaches a client.

## `git` took 15 s and timed out (found 2026-12-05, fixed, not yet deployed)

Reproduced through the tunnel against the running app:

| command | wall time | result |
|---|---|---|
| `where git` | 0.4 s | ok |
| `echo`, `cd`, `powershell -File …` | < 1 s | ok |
| `git --version` | **15.2 s / 10.9 s** | succeeded late, then timeout at 15 s |
| `git status --short` | 15.8 s | **timeout** |
| `git --version < NUL` | **0.9 s** | ok |
| `"…\Git\usr\bin\uname.exe" -a` | 40 s | **timeout** |

So it is not git: any child that touches stdin blocks. The tool spawned the
shell with **stdout/stderr piped but stdin inherited** — and the tool server's
own stdin is the MCP pipe, which never reaches end-of-file. `git` reads it (the
Git for Windows wrapper does), waits for a request that cannot come, and the
30 s cap fires on a command that would take 20 ms. Redirecting from `NUL`
inside the command is the proof: same binary, 17× faster.

Fixed in `tools/bash`:
- `.stdin(Stdio::null())` — the same treatment background jobs already had.
  Nothing the tool runs is interactive.
- the child is now **killed and reaped** on timeout (`start_kill` + `wait`).
  The old message said "process killed" while the process kept running: a test
  starts `sh -c 'echo $$ > f; sleep 30'`, times out at 800 ms, and asserts
  `/proc/<pid>` is gone — it fails with the kill removed.
- stdout and stderr are read to completion alongside the wait, so a command
  that fills a pipe cannot deadlock.

Local: `cargo test -p bash` 4 passed, core 199, fs 11, clippy clean, size 0.
**Not deployed**: the PC is running the previous build on purpose while an agent
tests the public handshake there.

## The public handshake is the one clients read (2026-12-05)

`environment_summary()` was added to the **tool server's** briefing, which a
client never sees: the hub builds its own `initialize` answer. The new test
`public_handshake_leads_with_machine_context` was red until the summary was
prepended to `Hub::briefing`, and the hard-coded `sh -c` there (wrong on
Windows) became "through the local shell". Red, then green:

```
test hub::tests::rpc::public_handshake_leads_with_machine_context ... FAILED
"You are connected to bionichat ... `bash` runs any shell command via `sh -c` ..."
test hub::tests::rpc::public_handshake_leads_with_machine_context ... ok
```

The live text now starts:

```
Execution host: windows (x86_64) · shell cmd.exe /C · use CMD syntax, not Bash or PowerShell.
You are connected to bionichat, which runs tools on the user's own PC. ...
```

## Background jobs were POSIX-only (found and fixed 2026-12-05)

The job wrapper was a `-c` string with `{ command }` grouping and `echo $?`.
`cmd.exe` has neither. On the PC, the exact shape:

| wrapper | result |
|---|---|
| old (`{ … } > log 2>&1; echo $? > exit`) | **`'{' is not recognized`** — the command never ran, no log, no exit file |
| new (`cmd /C body.cmd` then `echo %ERRORLEVEL% > exit`) | exit file contains **`3`** for a body that exits 3 |

The fix, in `tools/bash`:
- the command goes into its own **script file** (`.cmd` / `.sh`), written once
  and read once — quotes, `&` and newlines survive both shells;
- a wrapper runs that file as a **child** and records the code. A command that
  exits its shell (`exit 3`) no longer ends the job before the code is written;
- stdout and stderr go **straight to the log file**, so a long job streams and
  the log can be read while it runs;
- `job` returns `state`, `exit_code`, `log`, `output_bytes`, `output_lines` and
  the tail; the whole log is read with `read` on `log`;
- `kill` marks the job `cancelled` (it used to read `running` forever), and on
  Unix the job runs in its own process group so `kill` reaches the command;
- job ids are nanoseconds + pid + counter: two calls in the same millisecond
  used to share one id and one log;
- truncation cuts on a character boundary; byte slicing panicked on a
  multi-byte path past 8 KB.

Proved by `cargo test -p bash`: 8 tests, including `exit 3` in the background
returning `exit_code: 3` and a killed `sleep 30` reading `cancelled`.

## Why a job id and not MCP Tasks

The MCP spec 2025-11-25 defines experimental **Tasks**: a client may augment
`tools/call` with `task: {ttl}`, the server answers with `CreateTaskResult`, and
the client polls `tasks/get` / `tasks/result` / `tasks/cancel`. It is opt-in on
both sides (`capabilities.tasks`, `execution.taskSupport`), and `rmcp 3.11.0`
does model it.

OpenAI's hosted MCP guide documents only `tools/list` and `tools/call`; a call
comes back as one `mcp_call` output item with the tool's output inline. No task
augmentation is described. So for the client we actually serve, a long tool call
is a blocked turn. The tool-level job — return an id at once, poll with another
`bash` call — works on every client today, and MCP Tasks stays available as a
later upgrade once a client advertises it.

## Rebuild cost

The hub tests spawn `target/debug/core`, and they now rebuild it when any source
it is made of is newer than the binary (`demo_is_stale`). A run after a source
change pays a minute of debug linking; a run with nothing changed takes **0.3 s**
of test time and leaves the binary alone. That is deliberate: a stale `core`
made this suite report green against a server that no longer existed.

## Not covered

- **Per-session project roots inside the tool server.** The hub does it above
  the server (`scope_arguments`), and `a_project_chat_rewrites_relative_paths_into_the_project`
  covers the rewrite, the bash workdir and the no-project case.
- **A base of `%USERPROFILE%` when the app runs as another account** is not
  auto-detected. It is configured (`settings.json` `root` or `BIONICHAT_ROOT`)
  and `system_info` shows both, so the wrong one is visible immediately.
- **`read`'s content format** is unchanged except that its first line now names
  the absolute path (it already named a path before, just the relative one).
