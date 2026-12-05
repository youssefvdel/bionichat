# Probe prompt — send once per client (ChatGPT, Claude)

Paste the text in the block below into the client's chat **after** bionichat is
connected in that client's connector settings.

```text
Test the MCP server "bionichat" that is already connected to this chat.
Endpoint: https://kfgepc72im6k.opentunnel.xyz/mcp
Its tools are: read, write, edit, bash, skill.

Run every step in order and use a real tool call for each. Do not invent output.
If a tool returns an error, paste the error and continue with the next step.

1. bash:    echo "bionichat probe: <your name>"
2. write:   create /tmp/bionichat-probe/hello.txt containing "hello from <your name>"
3. read:    read /tmp/bionichat-probe/hello.txt
4. edit:    in that file, replace "hello" with "edited"
5. read:    read it again and confirm the change
6. skill:   list the available skills
7. bash:    collect the machine specs with exactly this command:
            uname -srm; head -3 /etc/os-release; nproc; free -h | head -2; df -h / | tail -1; ip -br a | head -5; uptime -p
8. bash:    ls -la /tmp/bionichat-probe

Then reply with three parts:
A) one line per step: step number, tool, ok or failed (with the error text if failed)
B) the raw output of step 7, unchanged
C) the exact tool names this server advertised

Do not call any tool that is not in the list above.
```

## What each step proves

| Step | Tool | Proves |
|---|---|---|
| 1 | bash | the call reaches the machine and returns stdout |
| 2 | write | a file is created at an absolute path |
| 3 | read | numbered lines come back |
| 4 | edit | a real replacement, not a rewrite |
| 5 | read | the edit landed |
| 6 | skill | the skill route answers |
| 7 | bash | system specs, identical shape from every client |
| 8 | bash | the files from steps 2–5 exist side by side |

## What I read from the log afterwards

`~/.local/share/bionichat/requests.jsonl`, one JSON object per request:

- `headers.user-agent` and the `initialize` body's `clientInfo` → who the client says it is;
- whether `headers.mcp-session-id` is present on the later calls → whether it keeps the session;
- whether one chat produced one `client/<name>` session or several → grouping is correct;
- `body` of each `tools/call` → which tool ran, with which arguments.

Claude is expected to send `user-agent: Claude-User` and `clientInfo.name` of
`Anthropic*`. ChatGPT is unmeasured: this probe is the first real evidence.
