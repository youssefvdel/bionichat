//! The shell tool's tests: exit codes, timeouts that really kill, the
//! background job files, and the truncation that must not split a character.

use super::*;

fn text_of(out: &CallToolResult) -> String {
    serde_json::to_value(out).unwrap()["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

#[tokio::test]
async fn runs_and_reports_exit_code() {
    let mut args = Map::new();
    args.insert("command".into(), json!("printf hi; exit 3"));
    let text = text_of(&call(&args).await.unwrap());
    assert!(text.contains("\"exit_code\": 3"), "{text}");
    assert!(text.contains("hi"), "{text}");
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_timeout_really_kills_the_process() {
    // The error says "process killed"; before `kill_on_drop` that was a
    // promise nothing kept.
    let pid_file = std::env::temp_dir().join(format!("bash-kill-{}", std::process::id()));
    let _ = std::fs::remove_file(&pid_file);
    let mut args = Map::new();
    args.insert(
        "command".into(),
        json!(format!("echo $$ > '{}'; sleep 30", pid_file.display())),
    );
    args.insert("timeout_ms".into(), json!(800));
    assert!(
        call(&args).await.is_err(),
        "a command past its timeout fails"
    );

    let pid: i32 = std::fs::read_to_string(&pid_file)
        .expect("the shell wrote its pid")
        .trim()
        .parse()
        .expect("a pid");
    // A killed child that was never waited on lingers as a zombie; the
    // call must both kill it and reap it, so /proc goes away entirely.
    let gone = (0..40).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(50));
        !std::path::Path::new(&format!("/proc/{pid}")).exists()
    });
    let _ = std::fs::remove_file(&pid_file);
    assert!(gone, "pid {pid} outlived the timeout");
}

#[tokio::test]
async fn the_default_workdir_is_the_configured_base() {
    let base = std::env::temp_dir().join(format!("bionichat-bash-base-{}", std::process::id()));
    std::fs::create_dir_all(&base).expect("scratch base");
    set_default_workdir(base.clone());

    let mut args = Map::new();
    args.insert(
        "command".into(),
        json!(if cfg!(windows) { "cd" } else { "pwd" }),
    );
    let text = text_of(&call(&args).await.unwrap());

    let base = DEFAULT_WORKDIR
        .get()
        .expect("set above")
        .display()
        .to_string();
    assert!(
        text.to_lowercase().contains(&base.to_lowercase()),
        "a command with no workdir must run in the base `{base}`: {text}"
    );
}

#[test]
fn truncation_cuts_on_a_character_boundary() {
    // Three bytes per arrow: 8192 falls inside one, and a byte slice there
    // panics. Both helpers must walk to the next boundary instead.
    let text = "→".repeat(4_000); // 12 000 bytes
    let cut = truncate(&text);
    assert!(cut.contains("truncated, 12000 bytes total"), "{cut}");
    let end = tail(&text, OUTPUT_LIMIT);
    assert!(end.starts_with("…[earlier output omitted]"), "{end}");
}

#[test]
fn the_job_wrapper_runs_the_body_and_records_the_code() {
    // The same two lines the old wrapper got wrong on Windows: `{ }` and
    // `$?` are not cmd syntax, and `%ERRORLEVEL%` on a `/C` line expands
    // before the command runs.
    let body = std::path::Path::new("/j/1.job.sh");
    let exit = std::path::Path::new("/j/1.exit");
    let sh = job_wrapper(body, exit, false);
    assert!(sh.starts_with("sh '/j/1.job.sh'"), "{sh}");
    assert!(sh.contains("echo $? > '/j/1.exit'"), "{sh}");

    let body = std::path::Path::new("C:\\j\\1.job.cmd");
    let exit = std::path::Path::new("C:\\j\\1.exit");
    let win = job_wrapper(body, exit, true);
    assert!(win.contains("cmd /C \"C:\\j\\1.job.cmd\""), "{win}");
    assert!(
        win.contains("echo %ERRORLEVEL% > \"C:\\j\\1.exit\""),
        "{win}"
    );
}

#[tokio::test]
async fn a_job_that_exits_its_shell_still_reports_its_code() {
    // `exit 3` ends the script it runs in. The wrapper survives it and
    // records 3; a wrapper that ran the command directly would hang.
    let mut args = Map::new();
    args.insert("command".into(), json!("exit 3"));
    args.insert("background".into(), json!(true));
    let started = text_of(&call(&args).await.unwrap());
    let id = started
        .split("\"job\": \"")
        .nth(1)
        .and_then(|s| s.split('"').next())
        .expect("job id");
    let mut inspect = Map::new();
    inspect.insert("job".into(), json!(id));
    let mut text = String::new();
    for _ in 0..50 {
        text = text_of(&call(&inspect).await.unwrap());
        if text.contains("\"state\": \"done\"") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(text.contains("\"state\": \"done\""), "{text}");
    assert!(text.contains("\"exit_code\": 3"), "{text}");
}

#[tokio::test]
async fn a_killed_job_reports_cancelled() {
    let mut args = Map::new();
    args.insert(
        "command".into(),
        json!(if cfg!(windows) {
            "ping -n 30 127.0.0.1"
        } else {
            "sleep 30"
        }),
    );
    args.insert("background".into(), json!(true));
    let started = text_of(&call(&args).await.unwrap());
    let id = started
        .split("\"job\": \"")
        .nth(1)
        .and_then(|s| s.split('"').next())
        .expect("job id");
    tokio::time::sleep(Duration::from_millis(300)).await;
    let mut stop = Map::new();
    stop.insert("job".into(), json!(id));
    stop.insert("kill".into(), json!(true));
    let killed = text_of(&call(&stop).await.unwrap());
    // `kill_job` answers compact JSON; `read_job` answers pretty JSON.
    assert!(killed.contains("\"killed\":true"), "{killed}");
    let mut inspect = Map::new();
    inspect.insert("job".into(), json!(id));
    let text = text_of(&call(&inspect).await.unwrap());
    assert!(text.contains("\"state\": \"cancelled\""), "{text}");
}

#[tokio::test]
async fn background_job_reports_running_then_done() {
    let mut args = Map::new();
    args.insert("command".into(), json!("sleep 0.2; echo bg-ok"));
    args.insert("background".into(), json!(true));
    let started = text_of(&call(&args).await.unwrap());
    let id = started
        .split("\"job\": \"")
        .nth(1)
        .and_then(|s| s.split('"').next())
        .expect("job id");
    tokio::time::sleep(Duration::from_millis(700)).await;
    let mut inspect = Map::new();
    inspect.insert("job".into(), json!(id));
    let text = text_of(&call(&inspect).await.unwrap());
    assert!(text.contains("\"state\": \"done\""), "{text}");
    assert!(text.contains("bg-ok"), "{text}");
}
