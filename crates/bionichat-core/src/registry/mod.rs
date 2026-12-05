//! Registry: the on-disk list of MCP servers plus the Anthropic-format parser
//! used by the paste/import path.

use std::{collections::BTreeMap, fs, path::Path};

use serde::{Deserialize, Serialize};

mod parse;
pub use parse::parse_anthropic;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Transport {
    Stdio {
        command: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        env: BTreeMap<String, String>,
    },
    Http {
        url: String,
        #[serde(default)]
        headers: BTreeMap<String, String>,
    },
}

impl Transport {
    /// Human label for the server row. Never includes env values.
    pub fn label(&self) -> String {
        match self {
            Transport::Stdio { command, .. } => format!("stdio · {command}"),
            Transport::Http { url, .. } => format!("http · {url}"),
        }
    }

    /// Env/header *names* only: secrets stay out of the UI and the logs.
    pub fn secret_keys(&self) -> Vec<String> {
        match self {
            Transport::Stdio { env, .. } => env.keys().cloned().collect(),
            Transport::Http { headers, .. } => headers.keys().cloned().collect(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    Allow,
    Ask,
    Deny,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerSpec {
    pub name: String,
    /// The tool namespace this server advertises (`core_read`). Defaults to
    /// the server name, so a server called context7 gives `context7_query-docs`.
    /// Built-in tools share one namespace, `core`.
    #[serde(default)]
    pub namespace: Option<String>,
    /// Built-in servers ship with the app and cannot be removed from the UI.
    /// Their tools are the `core_*` set.
    #[serde(default)]
    pub builtin: bool,
    /// Restart the crashed server automatically (max 3 backoff attempts).
    #[serde(default)]
    pub autorestart: bool,
    #[serde(flatten)]
    pub transport: Transport,
}

impl ServerSpec {
    /// The namespace tools are advertised under.
    pub fn namespace(&self) -> &str {
        self.namespace.as_deref().unwrap_or(&self.name)
    }

    /// The advertised name for one of its tools, e.g. `core_bash`.
    pub fn advertised(&self, tool: &str) -> String {
        format!("{}_{tool}", self.namespace())
    }
}

impl Transport {
    /// One validation pass, shared by the form and the JSON importer so the two
    /// cannot disagree about what a usable server is.
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Transport::Stdio { command, .. } => {
                if command.trim().is_empty() {
                    return Err("the command cannot be empty".to_string());
                }
                Ok(())
            }
            Transport::Http { url, .. } => {
                let Some((scheme, rest)) = url.split_once("://") else {
                    return Err(format!("`{url}` is not a URL: expected http:// or https://"));
                };
                if !matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https") {
                    return Err(format!("`{scheme}` is not a transport: use http or https"));
                }
                if rest.split(['/', '?', '#']).next().unwrap_or("").is_empty() {
                    return Err(format!("`{url}` names no host"));
                }
                Ok(())
            }
        }
    }
}

impl Registry {
    /// Add one server, or say exactly why it cannot be added.
    ///
    /// The name is the identity (it keys the policy map and the session pool),
    /// and the namespace decides every advertised tool name, so both are
    /// checked here rather than in the form.
    pub fn add(&mut self, spec: ServerSpec) -> Result<(), String> {
        let name = spec.name.trim();
        if name.is_empty() {
            return Err("the name cannot be empty".to_string());
        }
        if name.len() > 64 {
            return Err("the name is longer than 64 characters".to_string());
        }
        if !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err("use letters, digits, `-` and `_` only".to_string());
        }
        if name.contains("__") {
            return Err("`__` is reserved for the policy key".to_string());
        }
        if self.servers.iter().any(|server| server.name == name) {
            return Err(format!("a server named `{name}` already exists"));
        }
        let namespace = spec.namespace().to_string();
        if self
            .servers
            .iter()
            .any(|server| server.namespace() == namespace)
        {
            return Err(format!(
                "`{namespace}` is already the namespace of another server"
            ));
        }
        spec.transport.validate()?;
        self.servers.push(ServerSpec {
            name: name.to_string(),
            namespace: Some(namespace),
            ..spec
        });
        Ok(())
    }

    /// Remove a server and every policy written for it.
    pub fn remove(&mut self, name: &str) -> bool {
        let before = self.servers.len();
        self.servers.retain(|server| server.name != name);
        let prefix = format!("{name}__");
        self.policies.retain(|key, _| !key.starts_with(&prefix));
        self.servers.len() != before
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Registry {
    #[serde(default = "one")]
    pub version: u32,
    #[serde(default)]
    pub servers: Vec<ServerSpec>,
    /// `server__tool` -> decision. Absent keys fall back to the defaults in
    /// `policy::decision` (read-only tools allow, everything else ask).
    #[serde(default)]
    pub policies: BTreeMap<String, Decision>,
}

fn one() -> u32 {
    1
}

impl Default for Registry {
    fn default() -> Self {
        Self {
            version: 1,
            servers: Vec::new(),
            policies: BTreeMap::new(),
        }
    }
}

impl Registry {
    pub fn set_policy(&mut self, server: &str, tool: &str, decision: Decision) {
        self.policies.insert(format!("{server}__{tool}"), decision);
    }

    pub fn server(&self, name: &str) -> Option<&ServerSpec> {
        self.servers.iter().find(|spec| spec.name == name)
    }

    pub fn server_mut(&mut self, name: &str) -> Option<&mut ServerSpec> {
        self.servers.iter_mut().find(|spec| spec.name == name)
    }
}

pub fn load(path: &Path) -> Option<Registry> {
    let text = fs::read_to_string(path).ok()?;
    match serde_json::from_str(&text) {
        Ok(registry) => Some(registry),
        Err(error) => {
            // Never lose a user's servers to a bad edit: keep the broken file
            // beside the original and say so, instead of silently reseeding.
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or_default();
            let backup = path.with_extension(format!("json.bad-{stamp}"));
            let _ = fs::copy(path, &backup);
            eprintln!(
                "registry: {} is not valid JSON ({error}); kept a copy at {}",
                path.display(),
                backup.display()
            );
            None
        }
    }
}

/// Take a server out of the registry. The built-ins are not the user's to
/// remove: their tools are the only guaranteed way to touch the machine.
pub fn remove(registry: &mut Registry, name: &str) -> Result<(), String> {
    let Some(spec) = registry.servers.iter().find(|spec| spec.name == name) else {
        return Err(format!("no registered server `{name}`"));
    };
    if spec.builtin {
        return Err(format!(
            "`{name}` is a built-in server: its core_* tools ship with the app and cannot be removed"
        ));
    }
    registry.servers.retain(|spec| spec.name != name);
    registry
        .policies
        .retain(|key, _| !key.starts_with(&format!("{name}__")));
    Ok(())
}

pub fn save(path: &Path, registry: &Registry) -> Result<(), String> {
    let text = serde_json::to_string_pretty(registry).map_err(|e| e.to_string())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    crate::write_atomic_private(path, &text)
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Make the built-in servers match what this build ships.
///
/// Three things at once, because they are one rule: a built-in whose transport
/// is stale (an older install wrote `core.exe` beside the app) is repointed at
/// the program that serves it now; a built-in this build no longer ships is
/// dropped; a built-in it added appears. The user's own servers, their order,
/// and every policy decision are untouched — that state is the most valuable
/// thing in the file, and an update must not be able to lose it.
pub fn merge_builtins(
    servers: &mut Vec<ServerSpec>,
    core_program: &Path,
    file_root: &Path,
    skills_dir: &Path,
) {
    let shipped = default_specs(core_program, file_root, skills_dir);
    servers.retain(|spec| !spec.builtin || shipped.iter().any(|fresh| fresh.name == spec.name));
    for fresh in shipped {
        match servers
            .iter_mut()
            .find(|existing| existing.builtin && existing.name == fresh.name)
        {
            Some(existing) => existing.transport = fresh.transport,
            // A built-in this version adds goes first: it is the one server
            // that ships with the app.
            None => servers.insert(0, fresh),
        }
    }
}

/// The one seeded server: `core` advertises bash, read, write, edit and skill
/// from a single process.
///
/// `core_program` is the executable that serves those tools. The app passes its
/// own path and `--mcp-core` puts it in server mode, so the install is one file;
/// the tests pass the standalone `core` binary, which accepts the same flag.
pub fn default_specs(core_program: &Path, file_root: &Path, skills_dir: &Path) -> Vec<ServerSpec> {
    vec![ServerSpec {
        name: "core".into(),
        namespace: Some("core".into()),
        builtin: true,
        autorestart: false,
        transport: Transport::Stdio {
            command: core_program.display().to_string(),
            args: vec![
                "--mcp-core".to_string(),
                file_root.display().to_string(),
                skills_dir.display().to_string(),
            ],
            env: BTreeMap::new(),
        },
    }]
}

#[cfg(test)]
mod tests {

    fn registry_with_builtin() -> Registry {
        Registry {
            servers: vec![
                ServerSpec {
                    name: "core".into(),
                    namespace: Some("core".into()),
                    builtin: true,
                    autorestart: false,
                    transport: Transport::Stdio {
                        command: "/bin/true".into(),
                        args: Vec::new(),
                        env: BTreeMap::new(),
                    },
                },
                ServerSpec {
                    name: "notes".into(),
                    namespace: None,
                    builtin: false,
                    autorestart: false,
                    transport: Transport::Stdio {
                        command: "/bin/true".into(),
                        args: Vec::new(),
                        env: BTreeMap::new(),
                    },
                },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn built_in_servers_cannot_be_removed() {
        let mut registry = registry_with_builtin();
        let error = remove(&mut registry, "core").expect_err("built-ins must refuse");
        assert!(
            error.contains("built-in"),
            "the refusal must say why: {error}"
        );
        assert_eq!(registry.servers.len(), 2, "nothing may be dropped");
    }

    #[test]
    fn user_servers_are_removable_with_their_policies() {
        let mut registry = registry_with_builtin();
        registry
            .policies
            .insert("notes__read".into(), Decision::Allow);
        remove(&mut registry, "notes").expect("user server removes");
        assert_eq!(registry.servers.len(), 1);
        assert!(registry.policies.is_empty(), "its policies go too");
    }

    #[test]
    fn removing_an_unknown_server_is_an_error() {
        let mut registry = registry_with_builtin();
        assert!(remove(&mut registry, "ghost").is_err());
    }

    use super::*;

    #[test]
    fn one_builtin_server_named_core() {
        let specs = default_specs(
            Path::new("/opt/bionichat/bionichat"),
            Path::new("/data/fs-root"),
            Path::new("/data/.agents"),
        );
        assert_eq!(specs.len(), 1, "one process, not three");
        let core = &specs[0];
        assert_eq!(core.name, "core");
        assert_eq!(core.namespace(), "core");
        assert!(core.builtin, "core ships with the app");
        match &core.transport {
            Transport::Stdio { command, args, .. } => {
                // The program that serves is the app itself, in `--mcp-core`
                // mode: one executable in the install, not a second binary.
                assert_eq!(command, "/opt/bionichat/bionichat");
                assert_eq!(
                    args,
                    &["--mcp-core", "/data/fs-root", "/data/.agents"]
                );
            }
            other => panic!("core must be stdio, got {other:?}"),
        }
    }

    #[test]
    fn an_update_adds_and_drops_builtins_and_keeps_the_users_servers() {
        let mut servers = vec![
            ServerSpec {
                name: "old-core".into(),
                namespace: Some("core".into()),
                builtin: true,
                autorestart: false,
                transport: Transport::Stdio {
                    command: "C:\\gone\\core.exe".into(),
                    args: vec![],
                    env: BTreeMap::new(),
                },
            },
            ServerSpec {
                name: "context7".into(),
                namespace: None,
                builtin: false,
                autorestart: true,
                transport: Transport::Http {
                    url: "https://mcp.context7.com/mcp".into(),
                    headers: BTreeMap::from([("X-Context7-API-Key".to_string(), "k".to_string())]),
                },
            },
        ];
        merge_builtins(
            &mut servers,
            Path::new("/opt/bionichat/bionichat"),
            Path::new("/data"),
            Path::new("/data/.agents"),
        );
        assert_eq!(
            servers.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            vec!["core", "context7"],
            "the built-in this build does not ship is gone, the shipped one is added"
        );
        assert!(servers[0].builtin, "core ships with the app");
        assert_eq!(servers[1].transport, Transport::Http {
            url: "https://mcp.context7.com/mcp".into(),
            headers: BTreeMap::from([("X-Context7-API-Key".to_string(), "k".to_string())]),
        }, "the user's server is byte-for-byte what it was");
        assert!(servers[1].autorestart, "and so is its policy");
    }

    #[test]
    fn a_stale_builtin_path_is_repointed_at_the_app() {
        // What the old install wrote: `core.exe` copied beside the download.
        let mut servers = vec![ServerSpec {
            name: "core".into(),
            namespace: Some("core".into()),
            builtin: true,
            autorestart: false,
            transport: Transport::Stdio {
                command: "C:\\Users\\Administrator\\Downloads\\bionichat-windows-x64\\core.exe"
                    .into(),
                args: vec!["C:\\data".into(), "C:\\skills".into()],
                env: BTreeMap::new(),
            },
        }];
        merge_builtins(
            &mut servers,
            Path::new("/opt/bionichat/bionichat"),
            Path::new("/data/fs-root"),
            Path::new("/data/.agents"),
        );
        match &servers[0].transport {
            Transport::Stdio { command, args, .. } => {
                assert_eq!(command, "/opt/bionichat/bionichat");
                assert_eq!(args, &["--mcp-core", "/data/fs-root", "/data/.agents"]);
            }
            other => panic!("core must stay stdio, got {other:?}"),
        }
    }

    #[test]
    fn parses_stdio_and_http() {
        let specs = parse_anthropic(
            r#"{"mcpServers":{
                "local":{"command":"bun","args":["x.ts"],"env":{"TOKEN":"secret"}},
                "remote":{"url":"https://example.com/mcp","headers":{"Authorization":"bearer x"}}
            }}"#,
        )
        .expect("valid config");
        assert_eq!(specs.len(), 2);
        let local = &specs[0];
        assert_eq!(local.name, "local");
        assert_eq!(local.transport.secret_keys(), vec!["TOKEN".to_string()]);
        match &specs[1].transport {
            Transport::Http { url, .. } => assert_eq!(url, "https://example.com/mcp"),
            other => panic!("expected http, got {other:?}"),
        }
    }

    #[test]
    fn rejects_without_mcp_servers() {
        let err = parse_anthropic(r#"{"servers":{}}"#).unwrap_err();
        assert!(err.contains("mcpServers"), "{err}");
    }

    #[test]
    fn accepts_a_bare_map_without_the_wrapper() {
        // What the user actually pastes: the servers, no `mcpServers` around
        // them. Requiring the wrapper is friction with no information in it.
        let specs = parse_anthropic(
            r#"{"notes":{"command":"npx","args":["-y","notes-mcp"]},
                "docs":{"url":"https://docs.example.com/mcp"}}"#,
        )
        .expect("bare map");
        assert_eq!(specs.len(), 2);
        assert!(specs.iter().any(|spec| spec.name == "notes"));
        assert!(specs.iter().any(|spec| spec.name == "docs"));
    }

    #[test]
    fn a_single_unnamed_server_says_what_is_missing() {
        let err = parse_anthropic(r#"{"command":"npx","args":["-y","x"]}"#).unwrap_err();
        assert!(err.contains("without a name"), "{err}");
    }

    #[test]
    fn the_wrapper_wins_over_a_server_called_mcp_servers() {
        let specs =
            parse_anthropic(r#"{"mcpServers":{"real":{"command":"npx"}}}"#).expect("wrapped");
        assert_eq!(specs[0].name, "real");
    }

    #[test]
    fn rejects_ambiguous_entry() {
        let err = parse_anthropic(r#"{"mcpServers":{"x":{"command":"a","url":"https://b"}}}"#)
            .unwrap_err();
        assert!(err.contains("both"), "{err}");
    }

    #[test]
    fn reports_bad_json_with_position() {
        let err = parse_anthropic("{oops}").unwrap_err();
        assert!(err.starts_with("invalid JSON at line 1"), "{err}");
    }
}
