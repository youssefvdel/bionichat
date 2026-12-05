//! Every HTTP request that reaches the hub, one JSON object per line: method,
//! path, status, all headers and the body.
//!
//! Off unless a shell attaches a path. Credential values are redacted, their
//! names kept, so a line still proves a key was sent without storing it.

use std::{io::Write as _, path::PathBuf, sync::Arc};

use chrono::{Local, SecondsFormat};
use serde::Serialize;
use serde_json::{Map, Value};

use super::Hub;

/// Body kept per line. The true length is always reported.
const MAX_BODY: usize = 32 * 1024;
/// Rotate once the file passes this, so a long capture cannot fill the disk.
const MAX_FILE: u64 = 16 * 1024 * 1024;
/// Headers whose value is never stored. `referer` and `origin` join the
/// credential list because a browser sends the whole link, secret included.
const SECRET_HEADERS: [&str; 7] = [
    "authorization",
    "cookie",
    "set-cookie",
    "proxy-authorization",
    "x-goog-api-key",
    "referer",
    "origin",
];
/// What a redacted value is replaced with. The same mark in the path, the
/// headers and the body, so one `grep` finds every place a secret was cut.
const REDACTED: &str = "«redacted»";
/// Form fields that carry a credential the OAuth flow exchanges. A token or a
/// code posted to `/token` or `/revoke` must not survive in the capture.
const SECRET_FIELDS: [&str; 5] = [
    "refresh_token",
    "access_token",
    "token",
    "code",
    "code_verifier",
];

#[derive(Serialize)]
struct Record<'a> {
    ts: String,
    method: &'a str,
    path: String,
    status: u16,
    headers: Map<String, Value>,
    body: String,
    body_bytes: usize,
    truncated: bool,
}

/// Cut the secret out of a URL shape: the `/s/<segment>/` form and the
/// `token=<value>` query form a connector may append.
///
/// A shape rule is not enough on its own: a JSON-escaped body writes the slashes
/// as `\/`, and a percent-encoded referer writes them as `%2F`, so neither keeps
/// a `/s/` substring. [`redact_secret`] is what covers those.
pub(super) fn redact_path(text: &str) -> String {
    let marked = redact_after(text, "/s/", |c| c == '/');
    redact_after(&marked, "token=", |c| {
        matches!(c, '&' | ' ' | '"' | '\'' | '/' | '?' | '#' | '\\')
    })
}

/// Cut the live secret out of any text, in whatever encoding kept the hex
/// verbatim. Hex is unreserved, so `%2F` and `\/` change only the slashes
/// around it; one `replace` covers every such form.
pub(super) fn redact_secret(text: &str, secret: &str) -> String {
    if secret.is_empty() {
        return text.to_string();
    }
    text.replace(secret, REDACTED)
}

/// Replace the value after `marker`, up to the first `stop` character, with the
/// redaction mark. The marker stays, so the line still shows the shape it had.
fn redact_after(text: &str, marker: &str, stop: fn(char) -> bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(marker) {
        let after = at + marker.len();
        out.push_str(&rest[..after]);
        rest = &rest[after..];
        let end = rest.find(stop).unwrap_or(rest.len());
        out.push_str(REDACTED);
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// Cut the credential fields out of an `application/x-www-form-urlencoded`
/// body. A key that is not on the list keeps its value verbatim.
pub(super) fn redact_form(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (index, part) in text.split('&').enumerate() {
        if index > 0 {
            out.push('&');
        }
        match part.split_once('=') {
            Some((key, _)) if SECRET_FIELDS.contains(&key) => {
                out.push_str(key);
                out.push('=');
                out.push_str(REDACTED);
            }
            _ => out.push_str(part),
        }
    }
    out
}

impl Hub {
    /// Start capturing every request into `path`.
    pub fn attach_request_log(self: &Arc<Self>, path: PathBuf) {
        *self
            .request_log
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(path);
    }

    /// Append one request. A logging failure is reported, never fatal.
    pub(super) fn log_http(
        &self,
        method: &str,
        path: &str,
        status: u16,
        headers: &axum::http::HeaderMap,
        body: &[u8],
    ) {
        let Some(target) = self
            .request_log
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
        else {
            return;
        };
        let secret = self.token().unwrap_or_default();
        let mut seen = Map::new();
        for (name, value) in headers {
            let value = if SECRET_HEADERS.contains(&name.as_str()) {
                format!("«redacted:{}»", value.as_bytes().len())
            } else {
                let raw = String::from_utf8_lossy(value.as_bytes());
                redact_secret(&redact_path(&raw), &secret)
            };
            let name = name.as_str().to_string();
            // A repeated header keeps every value instead of losing the last.
            match seen.get_mut(&name) {
                Some(Value::String(existing)) => existing.push_str(&format!(", {value}")),
                _ => {
                    seen.insert(name, Value::String(value));
                }
            }
        }
        let kept = body.len().min(MAX_BODY);
        let text = String::from_utf8_lossy(&body[..kept]).into_owned();
        let record = Record {
            ts: Local::now().to_rfc3339_opts(SecondsFormat::Millis, false),
            method,
            path: redact_secret(&redact_path(path), &secret),
            status,
            headers: seen,
            body: redact_secret(&redact_path(&redact_form(&text)), &secret),
            body_bytes: body.len(),
            truncated: body.len() > MAX_BODY,
        };
        let written = serde_json::to_string(&record)
            .map_err(|e| format!("cannot encode request: {e}"))
            .and_then(|line| {
                append(&target, &format!("{line}\n"))
                    .map_err(|e| format!("cannot append {}: {e}", target.display()))
            });
        if let Err(error) = written {
            eprintln!("hub: request log: {error}");
        }
    }
}

/// Rotate a grown file, then append one line.
fn append(path: &std::path::Path, line: &str) -> std::io::Result<()> {
    let grown = std::fs::metadata(path).map(|m| m.len() > MAX_FILE);
    if grown.unwrap_or(false) {
        let mut old = path.as_os_str().to_os_string();
        old.push(".1");
        std::fs::rename(path, old)?;
    }
    crate::open_append_private(path)?.write_all(line.as_bytes())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use axum::http::{HeaderMap, HeaderValue};
    use serde_json::Value;

    use super::Hub;

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "bionichat-request-log-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    fn hub_with_log(dir: &std::path::Path) -> std::sync::Arc<Hub> {
        let hub = Hub::new(dir.join("registry.json"), 0, None);
        hub.attach_request_log(dir.join("requests.jsonl"));
        hub
    }

    fn last_record(dir: &std::path::Path) -> Value {
        let text = std::fs::read_to_string(dir.join("requests.jsonl")).expect("read log");
        let line = text.lines().next_back().expect("one line");
        serde_json::from_str(line).expect("line is JSON")
    }

    #[test]
    fn keeps_normal_headers_and_redacts_credentials() {
        let dir = temp_dir("headers");
        let hub = hub_with_log(&dir);
        let mut headers = HeaderMap::new();
        headers.insert("host", HeaderValue::from_static("example.test"));
        headers.insert("authorization", HeaderValue::from_static("secret-token"));

        hub.log_http("POST", "/mcp", 200, &headers, b"{}");

        let record = last_record(&dir);
        assert_eq!(record["headers"]["host"], "example.test");
        assert_eq!(record["headers"]["authorization"], "«redacted:12»");
        let raw = std::fs::read_to_string(dir.join("requests.jsonl")).expect("read log");
        assert!(
            !raw.contains("secret-token"),
            "the token must not be stored"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn caps_a_large_body_and_reports_its_true_size() {
        let dir = temp_dir("body");
        let hub = hub_with_log(&dir);
        let body = vec![b'x'; 40 * 1024];

        hub.log_http("POST", "/mcp", 200, &HeaderMap::new(), &body);

        let record = last_record(&dir);
        assert_eq!(record["body_bytes"], 40960);
        assert_eq!(record["truncated"], true);
        assert_eq!(record["body"].as_str().expect("body").len(), 32 * 1024);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn oauth_token_fields_never_reach_the_log() {
        // The exchange posts the refresh token and the code in the body; the
        // capture must keep the shape and drop the value, like a header.
        let dir = temp_dir("oauth-form");
        let hub = hub_with_log(&dir);
        let body = b"grant_type=refresh_token&refresh_token=s3cret-value&client_id=abc";

        hub.log_http("POST", "/token", 200, &HeaderMap::new(), body);

        let raw = std::fs::read_to_string(dir.join("requests.jsonl")).expect("read log");
        assert!(
            !raw.contains("s3cret-value"),
            "the token must not be stored"
        );
        assert!(raw.contains("refresh_token="), "the field name stays");
        let record = last_record(&dir);
        assert_eq!(
            record["body"],
            "grant_type=refresh_token&refresh_token=«redacted»&client_id=abc"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn writes_one_parseable_record_with_every_field() {
        let dir = temp_dir("shape");
        let hub = hub_with_log(&dir);

        hub.log_http("GET", "/logo.svg", 404, &HeaderMap::new(), b"");

        let record = last_record(&dir);
        for field in [
            "ts",
            "method",
            "path",
            "status",
            "headers",
            "body",
            "body_bytes",
            "truncated",
        ] {
            assert!(record.get(field).is_some(), "missing {field}");
        }
        assert_eq!(record["method"], "GET");
        assert_eq!(record["path"], "/logo.svg");
        assert_eq!(record["status"], 404);
        assert_eq!(record["body_bytes"], 0);
        assert_eq!(record["truncated"], false);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
