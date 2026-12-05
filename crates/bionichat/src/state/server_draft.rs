//! The add-server form's draft: what the user typed, and what it becomes.
//!
//! Kept out of `settings/servers.rs` so the parsing is testable without a
//! window: every field is text, and `build` is the one place it turns into a
//! `ServerSpec` or an error a person can act on.

use bionichat_core::registry::{ServerSpec, Transport};
use rune::TextEdit;

/// Which side of the form is live. A server is either a process to spawn or a
/// URL to call; the two halves of the form are not both meaningful at once.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Mode {
    #[default]
    Stdio,
    Http,
    /// Paste a map of servers — bare, or wrapped in `mcpServers` the way other
    /// clients write it — so a server the user already has somewhere else does
    /// not have to be retyped field by field.
    Paste,
}

pub(crate) struct ServerDraft {
    pub(crate) name: TextEdit,
    pub(crate) mode: Mode,
    pub(crate) command: TextEdit,
    pub(crate) args: TextEdit,
    pub(crate) url: TextEdit,
    pub(crate) headers: TextEdit,
    pub(crate) paste: TextEdit,
    pub(crate) error: Option<String>,
}

impl Default for ServerDraft {
    fn default() -> Self {
        Self {
            name: TextEdit::new(""),
            mode: Mode::Stdio,
            command: TextEdit::new(""),
            args: TextEdit::new("[]"),
            url: TextEdit::new(""),
            headers: TextEdit::new("{}"),
            paste: TextEdit::new(""),
            error: None,
        }
    }
}

/// A JSON array of strings, or the reason it is not one.
///
/// Arguments are a list, not a whitespace-separated line: `C:\Program Files\x`
/// is one argument, and splitting it is how a working server stops working.
pub(crate) fn parse_args(text: &str) -> Result<Vec<String>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(Vec::new());
    }
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|error| format!("arguments: {error}"))?;
    let array = value
        .as_array()
        .ok_or_else(|| "arguments: expected a JSON array of strings".to_string())?;
    array
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_string)
                .ok_or_else(|| "arguments: every item must be a string".to_string())
        })
        .collect()
}

/// A JSON object of string headers, or the reason it is not one.
pub(crate) fn parse_headers(text: &str) -> Result<std::collections::BTreeMap<String, String>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|error| format!("headers: {error}"))?;
    let object = value
        .as_object()
        .ok_or_else(|| "headers: expected a JSON object".to_string())?;
    let mut out = std::collections::BTreeMap::new();
    for (key, item) in object {
        let value = item
            .as_str()
            .ok_or_else(|| format!("headers: `{key}` must be a string"))?;
        out.insert(key.clone(), value.to_string());
    }
    Ok(out)
}

impl ServerDraft {
    /// What the paste box holds, as servers to add. One bad entry fails the
    /// whole paste: a half-applied import leaves the user guessing which of six
    /// servers landed.
    pub(crate) fn paste_specs(&self) -> Result<Vec<ServerSpec>, String> {
        crate::state::servers_parse_anthropic(&self.paste.text)
    }

    /// The syntax problem in the field the user is typing in, if any.
    ///
    /// This is the "is my JSON right" answer, live: the message names the line
    /// and column serde reported, so a missing comma is fixable without
    /// pressing Add and guessing.
    pub(crate) fn live_error(&self) -> Option<String> {
        match self.mode {
            Mode::Stdio => parse_args(&self.args.text).err(),
            Mode::Http => parse_headers(&self.headers.text).err(),
            Mode::Paste => {
                let text = self.paste.text.trim();
                if text.is_empty() {
                    return None;
                }
                crate::state::servers_parse_anthropic(text).err()
            }
        }
    }

    /// The spec the form describes, or the first thing wrong with it.
    pub(crate) fn build(&self) -> Result<ServerSpec, String> {
        let name = self.name.text.trim().to_string();
        if name.is_empty() {
            return Err("the name cannot be empty".to_string());
        }
        let transport = match self.mode {
            Mode::Stdio => Transport::Stdio {
                command: self.command.text.trim().to_string(),
                args: parse_args(&self.args.text)?,
                env: Default::default(),
            },
            Mode::Http => Transport::Http {
                url: self.url.text.trim().to_string(),
                headers: parse_headers(&self.headers.text)?,
            },
            Mode::Paste => return Err("a paste adds its servers as a group".to_string()),
        };
        transport.validate()?;
        Ok(ServerSpec {
            name,
            namespace: None,
            builtin: false,
            autorestart: true,
            transport,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(name: &str, mode: Mode) -> ServerDraft {
        ServerDraft {
            name: TextEdit::new(name),
            mode,
            ..Default::default()
        }
    }

    #[test]
    fn arguments_round_trip_a_windows_path_as_one_item() {
        let args = parse_args(r#"["-y","@scope/pkg","C:\\Program Files\\x"]"#).expect("args");
        assert_eq!(args.len(), 3);
        assert_eq!(args[2], r"C:\Program Files\x");
    }

    #[test]
    fn a_broken_argument_list_names_the_field() {
        let error = parse_args("[\"a\"").expect_err("half an array");
        assert!(error.starts_with("arguments:"), "{error}");
    }

    #[test]
    fn headers_parse_to_pairs() {
        let headers = parse_headers(r#"{"Authorization":"Bearer x"}"#).expect("headers");
        assert_eq!(headers.get("Authorization").map(String::as_str), Some("Bearer x"));
    }

    #[test]
    fn an_empty_command_is_refused_before_it_reaches_the_registry() {
        let error = draft("notes", Mode::Stdio).build().expect_err("no command");
        assert!(error.contains("command"), "{error}");
    }

    #[test]
    fn an_http_server_needs_a_scheme() {
        let mut d = draft("notes", Mode::Http);
        d.url = TextEdit::new("example.com/mcp");
        let error = d.build().expect_err("no scheme");
        assert!(error.contains("http"), "{error}");
    }

    #[test]
    fn a_paste_imports_every_server_it_names() {
        let mut d = draft("", Mode::Paste);
        d.paste = TextEdit::new(
            r#"{"notes":{"command":"npx","args":["-y","notes"]},
                "docs":{"url":"https://docs.example.com/mcp"}}"#,
        );
        let specs = d.paste_specs().expect("two servers");
        assert_eq!(specs.len(), 2);
        assert!(specs.iter().any(|spec| spec.name == "notes"));
        assert!(specs.iter().any(|spec| spec.name == "docs"));
        assert!(d.live_error().is_none());
    }

    #[test]
    fn a_broken_paste_names_the_line_and_column() {
        let mut d = draft("", Mode::Paste);
        d.paste = TextEdit::new("{\n  \"notes\": {\"command\": \"npx\"\n}");
        let error = d.live_error().expect("syntax error");
        assert!(error.contains("line"), "{error}");
    }

    #[test]
    fn a_usable_stdio_server_builds() {
        let mut d = draft("notes", Mode::Stdio);
        d.command = TextEdit::new("npx");
        d.args = TextEdit::new(r#"["-y","notes-mcp"]"#);
        let spec = d.build().expect("a spec");
        assert_eq!(spec.name, "notes");
        assert_eq!(spec.namespace(), "notes");
        assert_eq!(spec.advertised("read"), "notes_read");
    }
}
