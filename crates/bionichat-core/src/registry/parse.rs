//! The paste/import parser: Anthropic-style config into `ServerSpec`s.
//!
//! Split from `mod.rs` so each file stays under the 600-line gate and the
//! parser's error messages — one exact JSON path per line — sit together.

use std::collections::BTreeMap;

use serde_json::Value;

use super::{ServerSpec, Transport};

/// Parse Anthropic-style config:
/// `{ "mcpServers": { "name": { "command": ..., "args": [...], "env": {...} }
///                                 | { "url": ..., "headers": {...} } } }`.
///
/// Every failure names the exact JSON path so the dashboard can print one line.
pub fn parse_anthropic(input: &str) -> Result<Vec<ServerSpec>, String> {
    let root: Value = serde_json::from_str(input).map_err(|e| {
        format!(
            "invalid JSON at line {} column {}: {}",
            e.line(),
            e.column(),
            e
        )
    })?;

    // Two shapes, one parser: the config other clients write, and the bare
    // map of servers the user usually wants to paste. The wrapper is checked
    // first so `mcpServers` can never be read as a server named that.
    let servers = match root.get("mcpServers") {
        Some(value) => value
            .as_object()
            .ok_or("mcpServers: expected an object")?,
        None => {
            let object = root
                .as_object()
                .ok_or("expected an object of servers, or one wrapped in `mcpServers`")?;
            // A single server pasted without its name is not a map: every
            // top-level key would become a server called `command`/`url`.
            if object.contains_key("command") || object.contains_key("url") {
                return Err(
                    "that is one server without a name: wrap it as `{\"name\": {\"command\": …}}`"
                        .to_string(),
                );
            }
            object
        }
    };

    if servers.is_empty() {
        return Err("no servers defined".into());
    }

    let mut specs = Vec::with_capacity(servers.len());
    for (name, entry) in servers {
        let name = name.trim();
        if name.is_empty() {
            return Err("mcpServers: server name cannot be empty".into());
        }
        let at = format!("mcpServers.{name}");
        let entry = entry
            .as_object()
            .ok_or_else(|| format!("{at}: expected an object"))?;

        let transport = match (entry.get("command"), entry.get("url")) {
            (Some(command), None) => {
                let command = command
                    .as_str()
                    .ok_or_else(|| format!("{at}.command: expected a string"))?
                    .trim()
                    .to_string();
                if command.is_empty() {
                    return Err(format!("{at}.command: cannot be empty"));
                }
                Transport::Stdio {
                    command,
                    args: string_list(entry.get("args"), &format!("{at}.args"))?,
                    env: string_map(entry.get("env"), &format!("{at}.env"))?,
                }
            }
            (None, Some(url)) => {
                let url = url
                    .as_str()
                    .ok_or_else(|| format!("{at}.url: expected a string"))?;
                if !(url.starts_with("http://") || url.starts_with("https://")) {
                    return Err(format!("{at}.url: must start with http:// or https://"));
                }
                Transport::Http {
                    url: url.to_string(),
                    headers: string_map(entry.get("headers"), &format!("{at}.headers"))?,
                }
            }
            (Some(_), Some(_)) => {
                return Err(format!("{at}: has both `command` and `url`, pick one"));
            }
            (None, None) => {
                return Err(format!("{at}: needs `command` (stdio) or `url` (http)"));
            }
        };

        specs.push(ServerSpec {
            name: name.to_string(),
            namespace: None,
            builtin: false,
            autorestart: false,
            transport,
        });
    }

    let mut seen: Vec<&str> = specs.iter().map(|s| s.name.as_str()).collect();
    seen.sort_unstable();
    if let Some(dup) = seen.windows(2).find(|w| w[0] == w[1]) {
        return Err(format!("mcpServers.{}: defined twice", dup[0]));
    }

    Ok(specs)
}

fn string_list(value: Option<&Value>, at: &str) -> Result<Vec<String>, String> {
    let Some(value) = value else {
        return Ok(vec![]);
    };
    if value.is_null() {
        return Ok(vec![]);
    }
    let array = value
        .as_array()
        .ok_or_else(|| format!("{at}: expected an array of strings"))?;
    array
        .iter()
        .enumerate()
        .map(|(i, item)| {
            item.as_str()
                .map(str::to_string)
                .ok_or_else(|| format!("{at}[{i}]: expected a string"))
        })
        .collect()
}

fn string_map(value: Option<&Value>, at: &str) -> Result<BTreeMap<String, String>, String> {
    let Some(value) = value else {
        return Ok(BTreeMap::new());
    };
    if value.is_null() {
        return Ok(BTreeMap::new());
    }
    let map = value
        .as_object()
        .ok_or_else(|| format!("{at}: expected an object of strings"))?;
    map.iter()
        .map(|(k, v)| {
            v.as_str()
                .map(|v| (k.clone(), v.to_string()))
                .ok_or_else(|| format!("{at}.{k}: expected a string"))
        })
        .collect()
}
