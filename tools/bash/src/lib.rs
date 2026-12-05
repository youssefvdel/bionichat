//! bash: the shell tool. Runs a command via `sh -c` (or `cmd /C` on Windows)
//! and returns exit code, stdout and stderr. A call may run in the background:
//! it returns a job id immediately and the job's log and exit file can be read
//! later with `job`.
//!
//! Foreground calls are capped (default 30 s, max 120 s). Background jobs have
//! no cap; that is the point of them.

use std::{
    path::PathBuf,
    sync::{Arc, OnceLock},
    time::Duration,
};

use rmcp::{
    model::{CallToolResult, ContentBlock, Tool, ToolAnnotations},
    ErrorData as McpError,
};
use serde_json::{json, Map, Value};

const DEFAULT_TIMEOUT_MS: u64 = 30_000;
const MAX_TIMEOUT_MS: u64 = 120_000;
const OUTPUT_LIMIT: usize = 8 * 1024;

fn schema(properties: Value, required: &[&str]) -> Arc<Map<String, Value>> {
    let mut obj = json!({
        "type": "object",
        "properties": properties,
        "additionalProperties": false,
    });
    if !required.is_empty() {
        obj["required"] = json!(required);
    }
    Arc::new(obj.as_object().expect("object schema").clone())
}

fn truncate(text: &str) -> String {
    if text.len() <= OUTPUT_LIMIT {
        return text.to_string();
    }
    // Cut on a character boundary: a byte slice through a multi-byte character
    // panics, and a test name or a path can be Arabic.
    let mut end = OUTPUT_LIMIT;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…[truncated, {} bytes total]", &text[..end], text.len())
}

/// The end of a log, cut on a character boundary for the same reason.
fn tail(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_string();
    }
    let mut start = text.len() - limit;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    format!("…[earlier output omitted]\n{}", &text[start..])
}

/// The actual interpreter used by this tool, also advertised by the hub.
pub const fn shell_name() -> &'static str {
    if cfg!(windows) {
        "cmd.exe /C"
    } else {
        "sh -c"
    }
}

pub fn tools() -> Vec<Tool> {
    vec![Tool::new(
        "bash",
        format!(
            "Execution OS: {}. Shell: {}. {} Execute a shell command and return its output \
             (exit code, stdout and stderr). Quote paths containing spaces. Prefer read, write \
             and edit for file operations. Pass workdir instead of changing directories inside \
             the command. Commands still running after their timeout are stopped. Set \
             `background` true for a long command and use `job` to inspect its log and state.",
            std::env::consts::OS,
            shell_name(),
            if cfg!(windows) {
                "Use CMD syntax, not Bash or PowerShell syntax."
            } else {
                "Use POSIX shell syntax."
            }
        ),
        schema(
            json!({
                "command": {
                    "type": "string",
                    "description": "Shell command to run. Omit when reading or killing a job."
                },
                "workdir": {
                    "type": "string",
                    "description": "Working directory to execute the command in. Defaults to the server's base directory (`system_info` reports it) or the chat's project folder, the same directory `read`, `write` and `edit` resolve against. When possible, avoid changing directories in the command and set the working directory here instead."
                },
                "timeout_ms": {
                    "type": "integer",
                    "description": "Optional timeout in milliseconds (default 30000, max 120000). When it expires the command is killed. Ignored for background jobs."
                },
                "background": {
                    "type": "boolean",
                    "description": "Run detached and return a job id immediately. No timeout. Read the log with `job`."
                },
                "job": {
                    "type": "string",
                    "description": "Job id to inspect: returns its state (running or exit code), the log path, its size, and the tail of the output. Page through a long log with read on the returned path."
                },
                "kill": {
                    "type": "boolean",
                    "description": "With `job`: stop that job."
                }
            }),
            &[],
        ),
    )
    .with_annotations(ToolAnnotations::new().read_only(false))]
}

fn jobs_dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let base = std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
            .or_else(|| std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join(".cache")))
            .unwrap_or_else(|| PathBuf::from("."));
        let dir = base.join("bionichat/jobs");
        let _ = std::fs::create_dir_all(&dir);
        dir
    })
    .clone()
}

fn new_job_id() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    // Two calls in the same millisecond from one process is the normal case
    // under parallel tests, and a reused id means two jobs write one log.
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{nanos:x}{:04x}{n:03x}", std::process::id() & 0xffff)
}

/// A console application started by a window-subsystem process gets a console
/// of its own, and Windows shows it — one flash per tool call. This flag gives
/// the child no console window at all; its stdio is already a pipe, so nothing
/// about the command changes except the window that never appears.
///
/// The same constant is applied in `bionichat-core` (`hide_window`) to the
/// built-in server child; that crate cannot be reused here, because it depends
/// on this one.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(windows)]
fn no_window(cmd: &mut tokio::process::Command) {
    cmd.creation_flags(CREATE_NO_WINDOW);
}

/// The directory a command runs in when it names none.
///
/// One base for the whole install: the same directory `read`, `write` and
/// `edit` resolve against, set by the server that hosts this tool. Without it
/// a relative path means one thing to `write` and another to `bash`, which is
/// exactly the bug that made a written file impossible to find.
static DEFAULT_WORKDIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// Set once, by the process that serves these tools, before the first call.
pub fn set_default_workdir(dir: std::path::PathBuf) {
    let _ = DEFAULT_WORKDIR.set(dir);
}

fn shell(command: &str, workdir: Option<&str>) -> tokio::process::Command {
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt as _;
        let mut cmd = tokio::process::Command::new("cmd");
        cmd.arg("/C");
        cmd.as_std_mut().raw_arg(command);
        no_window(&mut cmd);
        cmd
    };
    #[cfg(not(windows))]
    let mut cmd = {
        let mut sh = tokio::process::Command::new("sh");
        sh.arg("-c").arg(command);
        sh
    };
    apply_workdir(&mut cmd, workdir);
    cmd
}

/// The directory rule for both a foreground call and a background job: the
/// call's own, else the install's base, else the account's home.
fn apply_workdir(cmd: &mut tokio::process::Command, workdir: Option<&str>) {
    if let Some(dir) = workdir {
        cmd.current_dir(dir);
    } else if let Some(base) = DEFAULT_WORKDIR.get() {
        cmd.current_dir(base);
    } else if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))
    {
        cmd.current_dir(home);
    }
}

fn report(exit: Option<i32>, stdout: &[u8], stderr: &[u8]) -> String {
    let report = json!({
        "exit_code": exit,
        "stdout": truncate(&String::from_utf8_lossy(stdout)),
        "stderr": truncate(&String::from_utf8_lossy(stderr)),
    });
    serde_json::to_string_pretty(&report).expect("report serializes")
}

/// The job's own script: the command, run as a child of the wrapper.
///
/// A file, not a `-c` string. `cmd /C` has no `{ }` grouping and no `$?`, and a
/// `%ERRORLEVEL%` inside a `/C` line is expanded before the command runs — the
/// old wrapper wrote the literal text `$?` on Windows and reported no exit
/// code. Written once and read once, quotes, `&` and newlines mean what they
/// mean to each shell.
fn job_body(command: &str, windows: bool) -> String {
    if windows {
        format!("@echo off\r\n{command}\r\n")
    } else {
        format!("{command}\n")
    }
}

/// The wrapper: run the body as a *child*, then record its exit code.
///
/// The child matters. A command that exits its shell (`exit 3`) would otherwise
/// end the job before the code was written, and the job would read `running`
/// forever. One level down, the wrapper survives the command.
fn job_wrapper(body: &std::path::Path, exit: &std::path::Path, windows: bool) -> String {
    if windows {
        format!(
            "@echo off\r\ncmd /C \"{}\"\r\necho %ERRORLEVEL% > \"{}\"\r\n",
            body.display(),
            exit.display()
        )
    } else {
        format!("sh '{}'\necho $? > '{}'\n", body.display(), exit.display())
    }
}

fn script_command(script: &std::path::Path) -> tokio::process::Command {
    #[cfg(windows)]
    {
        let mut cmd = tokio::process::Command::new("cmd");
        cmd.arg("/C").arg(script);
        no_window(&mut cmd);
        cmd
    }
    #[cfg(not(windows))]
    {
        let mut cmd = tokio::process::Command::new("sh");
        cmd.arg(script);
        // Its own process group, so `kill` reaches the command too — not only
        // the wrapper that started it.
        cmd.process_group(0);
        cmd
    }
}

/// Start a detached job. Returns the job id, or an internal error.
fn start_background(command: &str, workdir: Option<&str>) -> Result<String, McpError> {
    let id = new_job_id();
    let dir = jobs_dir();
    let windows = cfg!(windows);
    let ext = if windows { "cmd" } else { "sh" };
    let log_path = dir.join(format!("{id}.log"));
    let exit_path = dir.join(format!("{id}.exit"));
    let body_path = dir.join(format!("{id}.job.{ext}"));
    let script_path = dir.join(format!("{id}.{ext}"));
    let write = |path: &std::path::Path, text: String| {
        std::fs::write(path, text)
            .map_err(|e| McpError::internal_error(format!("cannot write job script: {e}"), None))
    };
    write(&body_path, job_body(command, windows))?;
    write(&script_path, job_wrapper(&body_path, &exit_path, windows))?;
    let log = std::fs::File::create(&log_path)
        .map_err(|e| McpError::internal_error(format!("cannot create job log: {e}"), None))?;
    let err = log
        .try_clone()
        .map_err(|e| McpError::internal_error(format!("cannot clone job log: {e}"), None))?;
    let mut cmd = script_command(&script_path);
    apply_workdir(&mut cmd, workdir);
    let child = cmd
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::from(log))
        .stderr(std::process::Stdio::from(err))
        .spawn()
        .map_err(|e| {
            for path in [&body_path, &script_path, &log_path] {
                let _ = std::fs::remove_file(path);
            }
            McpError::internal_error(format!("cannot spawn job: {e}"), None)
        })?;
    if let Some(pid) = child.id() {
        let _ = std::fs::write(dir.join(format!("{id}.pid")), pid.to_string());
    }
    // Detached: no wait, and the child is not killed when this handle drops.
    drop(child);
    Ok(id)
}

fn read_job(id: &str) -> Result<String, McpError> {
    let dir = jobs_dir();
    if !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(McpError::invalid_params("bash: bad job id", None));
    }
    let log = dir.join(format!("{id}.log"));
    let exit = dir.join(format!("{id}.exit"));
    if !log.exists() && !exit.exists() {
        return Err(McpError::invalid_params(
            format!("bash: no job `{id}`"),
            None,
        ));
    }
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    let killed = dir.join(format!("{id}.killed"));
    let state = match std::fs::read_to_string(&exit) {
        Ok(code) => json!({ "state": "done", "exit_code": code.trim().parse::<i32>().ok() }),
        // The wrapper was killed before it could write a code. Without this the
        // job would read `running` for as long as the files exist.
        Err(_) if killed.exists() => json!({ "state": "cancelled" }),
        Err(_) => json!({ "state": "running" }),
    };
    let mut report = state;
    report["job"] = json!(id);
    report["log"] = json!(log.display().to_string());
    report["output_bytes"] = json!(text.len());
    report["output_lines"] = json!(text.lines().count());
    report["output"] = json!(tail(&text, OUTPUT_LIMIT));
    if text.len() > OUTPUT_LIMIT {
        report["note"] = json!(
            "`output` is the end of the log. The whole log is at `log`: call read with that path and an offset to page through it."
        );
    }
    Ok(serde_json::to_string_pretty(&report).expect("job report serializes"))
}

fn kill_job(id: &str) -> Result<String, McpError> {
    let dir = jobs_dir();
    if !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(McpError::invalid_params("bash: bad job id", None));
    }
    let pid = std::fs::read_to_string(dir.join(format!("{id}.pid")))
        .map_err(|_| McpError::invalid_params(format!("bash: no job `{id}`"), None))?;
    let pid = pid.trim();
    if pid.is_empty() {
        return Err(McpError::invalid_params(
            format!("bash: job `{id}` has no pid"),
            None,
        ));
    }
    #[cfg(windows)]
    let status = {
        use std::os::windows::process::CommandExt as _;
        std::process::Command::new("taskkill")
            // The same reason as `shell`: no console window for the killer.
            .creation_flags(CREATE_NO_WINDOW)
            .args(["/PID", pid, "/T", "/F"])
            .status()
    };
    #[cfg(not(windows))]
    let status = std::process::Command::new("kill")
        // A negative pid is the whole group: the wrapper and the command it
        // started. `--` keeps the pid from being read as a signal name.
        .args(["-TERM", "--", &format!("-{pid}")])
        .status();
    let ok = status.map(|s| s.success()).unwrap_or(false);
    if ok {
        let _ = std::fs::write(dir.join(format!("{id}.killed")), "");
    }
    Ok(
        json!({ "job": id, "killed": ok, "state": if ok { "cancelled" } else { "running" } })
            .to_string(),
    )
}

pub async fn call(arguments: &Map<String, Value>) -> Result<CallToolResult, McpError> {
    if let Some(id) = arguments.get("job").and_then(Value::as_str) {
        if arguments
            .get("kill")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return Ok(CallToolResult::success(vec![ContentBlock::text(kill_job(
                id,
            )?)]));
        }
        return Ok(CallToolResult::success(vec![ContentBlock::text(read_job(
            id,
        )?)]));
    }
    let command = arguments
        .get("command")
        .and_then(Value::as_str)
        .ok_or_else(|| McpError::invalid_params("bash requires a string `command`", None))?;
    if command.trim().is_empty() {
        return Err(McpError::invalid_params("bash: empty command", None));
    }
    let workdir = arguments.get("workdir").and_then(Value::as_str);
    if arguments
        .get("background")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        let id = start_background(command, workdir)?;
        let dir = jobs_dir();
        let body = json!({
            "job": id,
            "state": "running",
            "log": dir.join(format!("{id}.log")).display().to_string(),
            "note": "Call bash with {\"job\": \"<id>\"} for output and state, {\"job\": \"<id>\", \"kill\": true} to stop it.",
        });
        return Ok(CallToolResult::success(vec![ContentBlock::text(
            serde_json::to_string_pretty(&body).expect("job body serializes"),
        )]));
    }
    let timeout_ms = arguments
        .get("timeout_ms")
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_TIMEOUT_MS)
        .clamp(1_000, MAX_TIMEOUT_MS);
    // `stdin` null, like a background job: the server's own stdin is the MCP
    // pipe, and a program that reads it waits for a request that never comes —
    // `git --version` took 15 s and timed out, `< NUL` took 0.9 s. Nothing the
    // tool runs is interactive, so the child gets no stdin at all.
    let mut child = shell(command, workdir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| McpError::internal_error(format!("cannot spawn shell: {e}"), None))?;
    let mut out_pipe = child.stdout.take().expect("piped stdout");
    let mut err_pipe = child.stderr.take().expect("piped stderr");
    let mut out = Vec::new();
    let mut err = Vec::new();
    let mut deadline = Box::pin(tokio::time::sleep(Duration::from_millis(timeout_ms)));
    let collected = {
        use tokio::io::AsyncReadExt as _;
        let reading = async {
            let (a, b) = tokio::join!(
                out_pipe.read_to_end(&mut out),
                err_pipe.read_to_end(&mut err),
            );
            let status = child.wait().await;
            (a, b, status)
        };
        tokio::pin!(reading);
        tokio::select! {
            _ = &mut deadline => None,
            (a, b, status) = &mut reading => Some((a, b, status)),
        }
    };
    let Some((read_out, read_err, status)) = collected else {
        // Kill *and* reap: a killed child nobody waits on stays a zombie for as
        // long as this server runs.
        let _ = child.start_kill();
        let _ = child.wait().await;
        return Err(McpError::internal_error(
            "bash timed out — the command was stopped",
            None,
        ));
    };
    read_out
        .map_err(|e| McpError::internal_error(format!("bash: cannot read stdout: {e}"), None))?;
    read_err
        .map_err(|e| McpError::internal_error(format!("bash: cannot read stderr: {e}"), None))?;
    let status = status.map_err(|e| McpError::internal_error(format!("bash failed: {e}"), None))?;
    Ok(CallToolResult::success(vec![ContentBlock::text(report(
        status.code(),
        &out,
        &err,
    ))]))
}

#[cfg(test)]
mod tests;
