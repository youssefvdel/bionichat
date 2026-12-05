//! What this machine is: the operating system, its memory, every disk and the
//! rules file that tells an agent how to behave here.
//!
//! All of it is for an agent that has to work on a box it has never seen. The
//! point is to stop it guessing: which shell, which directory a relative path
//! means, how much room is left on the drive it is about to write to.

use std::path::{Path, PathBuf};

use sysinfo::{Disks, System};

/// How much of `AGENTS.md` reaches the model. A rules file is a page or two;
/// one that is larger than this is prose, and the instructions field is not
/// the place for it.
pub const AGENTS_CAP: usize = 12 * 1024;

/// The rules file, as the server found it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agents {
    pub path: PathBuf,
    pub text: String,
    pub truncated: bool,
}

/// The first `AGENTS.md` under one of `dirs`, in order.
///
/// The working directory comes first because that is where the project's own
/// rules live; the base directory is the fallback for a machine-wide file.
pub fn agents_md(dirs: &[PathBuf]) -> Option<Agents> {
    for dir in dirs {
        let path = dir.join("AGENTS.md");
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let truncated = bytes.len() > AGENTS_CAP;
        let text = String::from_utf8_lossy(&bytes[..bytes.len().min(AGENTS_CAP)]).into_owned();
        return Some(Agents {
            path,
            text,
            truncated,
        });
    }
    None
}

/// sysinfo answers `Result` for every system string; empty is the right
/// answer for "this platform does not report it".
fn text(result: Result<String, sysinfo::Error>) -> Option<String> {
    result.ok().filter(|text| !text.trim().is_empty())
}

/// The rules file for this install: the working directory's, then the base's.
pub fn agents_for(root: &Path) -> Option<Agents> {
    let cwd = std::env::current_dir().unwrap_or_default();
    agents_md(&[cwd, root.to_path_buf()])
}

fn gb(bytes: u64) -> f64 {
    (bytes as f64 / 1_000_000_000.0 * 10.0).round() / 10.0
}

/// One JSON object describing the machine, the paths and the rules.
pub fn facts(root: &Path, agents: Option<&Agents>) -> serde_json::Value {
    // `None` when this platform cannot answer; the facts then say 0 rather
    // than fail — a description is not the place to throw.
    let system = System::new_all().ok();
    let disks = Disks::new_with_refreshed_list().ok();
    let mut drives: Vec<serde_json::Value> = disks
        .as_ref()
        .into_iter()
        .flatten()
        .filter(|disk| disk.total_space() > 0)
        .map(|disk| {
            let total = disk.total_space();
            let free = disk.available_space();
            serde_json::json!({
                "mount": disk.mount_point().display().to_string(),
                "name": disk.name().to_string_lossy(),
                "total_gb": gb(total),
                "free_gb": gb(free),
                "used_percent": if total == 0 { 0 } else {
                    (((total - free) as f64 / total as f64) * 100.0).round() as i64
                },
            })
        })
        .collect();
    drives.sort_by(|a, b| a["mount"].as_str().cmp(&b["mount"].as_str()));

    let home = home_dir();
    let cwd = std::env::current_dir().unwrap_or_default();
    let state = crate::app::state_dir().unwrap_or_default();
    let os_name = text(System::long_os_version())
        .or_else(|| text(System::name()))
        .unwrap_or_else(|| std::env::consts::OS.to_string());

    serde_json::json!({
        "os": std::env::consts::OS,
        "os_name": os_name,
        "os_version": text(System::os_version()).unwrap_or_default(),
        "kernel": text(System::kernel_version()).unwrap_or_default(),
        "arch": std::env::consts::ARCH,
        "hostname": text(System::host_name()).unwrap_or_default(),
        "cpu_count": system.as_ref().map(|system| system.cpus().len()).unwrap_or(0),
        "memory_total_gb": gb(system.as_ref().map(System::total_memory).unwrap_or(0)),
        "memory_used_gb": gb(system.as_ref().map(System::used_memory).unwrap_or(0)),
        "uptime_hours": (System::uptime().unwrap_or(0) as f64 / 360.0).round() / 10.0,
        "version": env!("CARGO_PKG_VERSION"),
        "shell": bash::shell_name(),
        "home": home.display().to_string(),
        "base": root.display().to_string(),
        "cwd": cwd.display().to_string(),
        "state_dir": state.display().to_string(),
        "state_dir_visible": !state.as_os_str().is_empty(),
        "drives": drives,
        "agents_md": match agents {
            Some(agents) => serde_json::json!({
                "path": agents.path.display().to_string(),
                "bytes": agents.text.len(),
                "truncated": agents.truncated,
            }),
            None => serde_json::Value::Null,
        },
        "relative_paths": format!(
            "Relative paths in read, write, edit and bash resolve against `base` ({}) unless the call passes an absolute path or its own workdir. In a chat attached to a project, the hub rewrites relative paths and bash's working directory to that project folder instead.",
            root.display()
        ),
    })
}

/// The facts at the start of every client-facing briefing: which machine this
/// is, and which shell its commands are written for. A model that assumes bash
/// on Windows writes commands that fail, and it cannot see the box it is on.
pub fn environment_summary() -> String {
    format!(
        "Execution host: {} ({}) · shell {} · {}.",
        std::env::consts::OS,
        std::env::consts::ARCH,
        bash::shell_name(),
        if cfg!(windows) {
            "use CMD syntax, not Bash or PowerShell"
        } else {
            "use POSIX shell syntax"
        },
    )
}

/// The one-paragraph briefing that travels with every handshake.
pub fn briefing(root: &Path, agents: Option<&Agents>) -> String {
    let mut text = format!(
        "{} Relative paths in read, write, edit and bash resolve against `{}` \
         unless a chat has an assigned project. Tool calls remain subject to authorization and policy. \
         `system_info` reports additional machine facts.",
        environment_summary(),
        root.display(),
    );
    if let Some(agents) = agents {
        text.push_str(&format!(
            "\n\nThe project's rules, from `{}`{}:\n\n{}",
            agents.path.display(),
            if agents.truncated {
                format!(" (truncated at {} KB)", AGENTS_CAP / 1024)
            } else {
                String::new()
            },
            agents.text.trim()
        ));
    }
    text
}

/// `USERPROFILE` first: on Windows that is the account's home, and a scheduled
/// task can run without `HOME` at all.
fn home_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join("bionichat-tests")
            .join(format!("machine-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch");
        dir
    }

    #[test]
    fn the_first_directory_with_a_file_wins() {
        let cwd = scratch("agents-cwd");
        let base = scratch("agents-base");
        std::fs::write(base.join("AGENTS.md"), "# machine rules").unwrap();
        let found = agents_md(&[cwd.clone(), base.clone()]).expect("the base file");
        assert_eq!(found.path, base.join("AGENTS.md"));
        assert_eq!(found.text, "# machine rules");

        std::fs::write(cwd.join("AGENTS.md"), "# project rules").unwrap();
        let found = agents_md(&[cwd.clone(), base]).expect("the project file");
        assert_eq!(found.text, "# project rules", "the project wins over the base");
        let _ = std::fs::remove_dir_all(&cwd);
    }

    #[test]
    fn no_file_is_not_an_error() {
        let empty = scratch("agents-none");
        assert!(agents_md(std::slice::from_ref(&empty)).is_none());
        let _ = std::fs::remove_dir_all(&empty);
    }

    #[test]
    fn a_huge_rules_file_is_cut_and_says_so() {
        let dir = scratch("agents-big");
        std::fs::write(dir.join("AGENTS.md"), "x".repeat(AGENTS_CAP + 500)).unwrap();
        let found = agents_md(std::slice::from_ref(&dir)).expect("the file");
        assert!(found.truncated);
        assert_eq!(found.text.len(), AGENTS_CAP);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_facts_name_the_machine_and_its_disks() {
        let facts = facts(Path::new("/data/base"), None);
        for key in [
            "os", "os_name", "arch", "hostname", "cpu_count", "memory_total_gb", "uptime_hours",
            "home", "base", "cwd", "drives", "relative_paths",
        ] {
            assert!(facts.get(key).is_some(), "`{key}` is missing: {facts}");
        }
        assert_eq!(facts["base"], "/data/base");
        assert!(
            facts["memory_total_gb"].as_f64().unwrap_or(0.0) > 0.0,
            "a machine has memory: {facts}"
        );
        let drives = facts["drives"].as_array().expect("drives array");
        assert!(!drives.is_empty(), "a machine has at least one disk: {facts}");
        assert!(drives[0].get("free_gb").is_some(), "{}", drives[0]);
    }

    #[test]
    fn the_briefing_carries_the_rules() {
        let agents = Agents {
            path: PathBuf::from("/p/AGENTS.md"),
            text: "Use the plan file.".into(),
            truncated: false,
        };
        let text = briefing(Path::new("/p"), Some(&agents));
        assert!(text.contains("Use the plan file."), "{text}");
        assert!(text.contains("/p/AGENTS.md"), "{text}");
    }
}
