//! The built-in MCP server: `bash`, `read`, `write`, `edit`, `skill` and
//! `system_info` from one process.
//!
//! It runs as a child of the hub, spawned from the app's own executable with
//! `--mcp-core`, so a tool crash cannot take the window down and the install is
//! one file instead of two. The standalone `core` binary is a shim over this
//! same function, kept because the hub's tests spawn it.

use std::{path::PathBuf, sync::Arc};

use rmcp::{
    ErrorData as McpError, RoleServer, ServerHandler, ServiceExt,
    model::{
        CallToolRequestParams, CallToolResponse, Implementation, ListToolsResult,
        PaginatedRequestParams, ServerCapabilities, ServerConfig,
    },
    service::RequestContext,
    transport::stdio,
};

#[derive(Clone)]
struct Core {
    fs: fs::Fs,
    skill: skill::Skill,
    root: PathBuf,
    /// The project's `AGENTS.md`, read once when the server starts.
    agents: Option<crate::machine::Agents>,
}

impl Core {
    /// The facts a caller needs to stop guessing: what machine it reached, with
    /// what shell, and which directory a relative path means.
    fn system_info(&self) -> String {
        serde_json::to_string_pretty(&crate::machine::facts(&self.root, self.agents.as_ref()))
            .unwrap_or_else(|error| format!("cannot describe this machine: {error}"))
    }
}

impl ServerHandler for Core {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("core", env!("CARGO_PKG_VERSION")))
            .with_instructions(crate::machine::briefing(&self.root, self.agents.as_ref()))
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        let mut tools = fs::Fs::tools();
        tools.extend(bash::tools());
        tools.extend(skill::Skill::tools());
        tools.push(system_info_tool());
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let arguments = request.arguments.unwrap_or_default();
        let name = request.name.as_ref();
        match name {
            "system_info" => Ok(rmcp::model::CallToolResponse::from(
                rmcp::model::CallToolResult::success(vec![rmcp::model::ContentBlock::text(
                    self.system_info(),
                )]),
            )),
            "bash" => bash::call(&arguments).await.map(Into::into),
            "read" | "write" | "edit" => self.fs.call(name, &arguments).map(Into::into),
            "skill" => self.skill.call(name, &arguments).map(Into::into),
            other => Err(McpError::invalid_params(
                format!("unknown tool `{other}`"),
                None,
            )),
        }
    }
}

/// `serve <file-root> <skills-dir>`: the root bounds relative paths, the skills
/// directory is where project playbooks live.
pub async fn serve(root: PathBuf, skills: PathBuf) -> Result<(), String> {
    if !root.is_absolute() {
        return Err("core file root must be an absolute path".to_string());
    }
    // One base for the whole server: a relative path means the same directory
    // to `write` and to `bash`.
    bash::set_default_workdir(root.clone());
    // The project's rules travel with the handshake: an agent that never calls
    // a tool still learns how this machine wants to be worked on.
    let agents = crate::machine::agents_for(&root);
    let core = Core {
        fs: fs::Fs::new(root.clone()),
        skill: skill::Skill::new(skills),
        root,
        agents,
    };
    let _ = Arc::new(core.clone());
    let service = core
        .serve(stdio())
        .await
        .map_err(|error| format!("core handshake failed: {error}"))?;
    service
        .waiting()
        .await
        .map_err(|error| format!("core stopped: {error}"))?;
    Ok(())
}

/// The tool that answers "what machine is this?". Read-only, so it needs no
/// policy decision and a read-scope grant can call it.
fn system_info_tool() -> rmcp::model::Tool {
    rmcp::model::Tool::new(
        "system_info",
        "Report this server's machine: operating system and version, kernel, architecture, hostname, CPUs, memory, uptime, every drive with its size and free space, the shell, the home and base directories, the working directory, the state directory, and whether a project AGENTS.md is in force. Call it before guessing a path, a shell, or whether a drive has room.",
        serde_json::json!({ "type": "object", "properties": {}, "additionalProperties": false })
            .as_object()
            .cloned()
            .unwrap_or_default(),
    )
    .with_annotations(rmcp::model::ToolAnnotations::new().read_only(true))
}

/// The two paths `--mcp-core` takes, read the way the standalone binary read
/// them, so both entry points accept the same command line.
pub fn config_from(args: &[String]) -> Result<(PathBuf, PathBuf), String> {
    let root = args
        .first()
        .map(PathBuf::from)
        .or_else(|| std::env::var("BIONICHAT_FS_ROOT").ok().map(PathBuf::from))
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    if !root.is_absolute() {
        return Err("core file root must be an absolute path".to_string());
    }
    let skills = args
        .get(1)
        .map(PathBuf::from)
        .or_else(|| std::env::var("BIONICHAT_SKILLS_DIR").ok().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    Ok((root, skills))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_info_names_every_fact_the_agent_had_to_guess() {
        let facts = crate::machine::facts(std::path::Path::new("/data/base"), None);
        for key in [
            "os",
            "arch",
            "version",
            "shell",
            "home",
            "base",
            "cwd",
            "state_dir",
            "relative_paths",
        ] {
            assert!(facts.get(key).is_some(), "`{key}` is missing from {facts}");
        }
        assert_eq!(facts["base"], "/data/base");
        assert_eq!(facts["os"], std::env::consts::OS);
        assert_eq!(facts["version"], env!("CARGO_PKG_VERSION"));
        assert!(
            facts["relative_paths"]
                .as_str()
                .unwrap_or_default()
                .contains("/data/base"),
            "{facts}"
        );
    }

    #[test]
    fn system_info_is_read_only() {
        // A read-scope grant must be able to call it, and the Tools page must
        // not ask for a decision.
        assert!(system_info_tool().annotations.unwrap().read_only_hint.unwrap());
    }
}
