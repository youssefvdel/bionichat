//! The public link.
//!
//! A chat app on the web cannot reach `127.0.0.1`, so the hub is published
//! through OpenTunnel. The `opentunnel` crate is linked straight in: the
//! upstream CLI refuses to build outside Unix (its background service speaks
//! over a Unix socket), but the library underneath is portable, so the app
//! runs the tunnel on its own tokio runtime.
//!
//! Running it here rather than in a helper process is what makes the install
//! one file: no `bionichat-tunnel.exe` to ship, to keep in version with the
//! app, or to leave behind holding the identity when the app dies.
//!
//! * start - provision the identity, open the tunnel, poll until the URL
//!   answers over TLS, then hold the handle
//! * stop - drop the handle; the hostname stays valid for next time
//! * revoke - delete the tunnel server-side, so the next start mints a new
//!   hostname and a leaked link is dead for good

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use opentunnel::{Client, ClientOptions, Route, Routes, Storage, Tunnel};
use serde::Serialize;

const READY_TIMEOUT: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_secs(2);
const START_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, Serialize)]
pub struct TunnelInfo {
    pub status: String,
    pub public_url: Option<String>,
    pub error: Option<String>,
    /// Which library serves the link; always `opentunnel` today.
    pub kind: Option<String>,
}

impl TunnelInfo {
    fn off() -> Self {
        Self {
            status: "off".into(),
            public_url: None,
            error: None,
            kind: None,
        }
    }

    fn failed(message: impl Into<String>) -> Self {
        Self {
            status: "error".into(),
            public_url: None,
            error: Some(message.into()),
            kind: None,
        }
    }
}

fn profile() -> String {
    std::env::var("BIONICHAT_TUNNEL_PROFILE").unwrap_or_else(|_| "default".to_string())
}

/// `$XDG_DATA_HOME/opentunnel`, with Windows' `USERPROFILE` standing in for
/// `HOME` — the library reads those variables itself, and a process started by
/// the Task Scheduler on Windows can have neither. Resolving the path here and
/// handing the library an explicit root keeps the machine's stable hostname.
fn data_root() -> PathBuf {
    let xdg = std::env::var_os("XDG_DATA_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    data_root_from(xdg, home)
}

/// The rule itself, without the environment, so the layout can be tested
/// without touching variables other tests read.
fn data_root_from(xdg: Option<PathBuf>, home: Option<PathBuf>) -> PathBuf {
    let base = xdg.unwrap_or_else(|| {
        home.unwrap_or_else(std::env::temp_dir)
            .join(".local")
            .join("share")
    });
    base.join("opentunnel")
}

fn client() -> Client {
    Client::new(ClientOptions {
        api: None,
        storage: Some(Storage::at(data_root())),
        ca_cert: None,
    })
}

pub struct TunnelManager {
    /// Dropping the handle shuts the tunnel down; it is the whole lifetime.
    tunnel: Mutex<Option<Tunnel>>,
    info: Mutex<TunnelInfo>,
    /// Where failures are appended, so a headless run leaves evidence.
    log: PathBuf,
}

impl TunnelManager {
    pub fn new(log: PathBuf) -> Self {
        Self {
            tunnel: Mutex::new(None),
            info: Mutex::new(TunnelInfo::off()),
            log,
        }
    }

    /// Append one line to the tunnel log; never fails the caller.
    fn note(&self, text: &str) {
        use std::io::Write as _;
        let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        if let Ok(mut file) = crate::open_append_private(&self.log) {
            let _ = writeln!(file, "[{stamp}] {text}");
        }
    }

    /// The tunnel lives in this process, so there is never one to adopt at
    /// launch. Kept for the API the app already calls.
    pub fn hydrate(&self) -> TunnelInfo {
        self.info()
    }

    pub fn info(&self) -> TunnelInfo {
        self.guard().clone()
    }

    fn guard(&self) -> std::sync::MutexGuard<'_, TunnelInfo> {
        self.info
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn set(&self, info: TunnelInfo) -> TunnelInfo {
        *self.guard() = info.clone();
        info
    }

    fn take_tunnel(&self) -> Option<Tunnel> {
        self.tunnel
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
    }

    /// Burn the hostname: delete the tunnel server-side, then stop. The next
    /// start provisions a fresh identity, so the old link is dead for good.
    pub async fn revoke(&self) -> TunnelInfo {
        self.stop().await;
        let profile = profile();
        match tokio::time::timeout(
            Duration::from_secs(30),
            client().remove(&profile),
        )
        .await
        {
            Ok(Ok(())) => {
                self.note(&format!("revoked profile `{profile}`"));
                self.set(TunnelInfo::off())
            }
            Ok(Err(error)) => self.set(TunnelInfo::failed(format!("revoke failed: {error}"))),
            Err(_) => self.set(TunnelInfo::failed(
                "the tunnel service did not answer within 30s while revoking",
            )),
        }
    }

    /// Drop the tunnel handle. The hostname survives, so starting again reuses
    /// it.
    pub async fn stop(&self) -> TunnelInfo {
        if let Some(tunnel) = self.take_tunnel() {
            // `close` awaits the supervisor's shutdown; dropping alone only
            // signals it, which would leave the socket open for a moment.
            let _ = tokio::time::timeout(Duration::from_secs(5), tunnel.close()).await;
        }
        self.set(TunnelInfo::off())
    }

    pub async fn start(&self, hub_port: u16) -> TunnelInfo {
        if self.info().status == "ready" {
            return self.info();
        }
        self.set(TunnelInfo {
            status: "starting".into(),
            public_url: None,
            error: None,
            kind: None,
        });

        let profile = profile();
        let client = client();

        // Provisioning talks to the API; without a deadline a hung network
        // leaves the Address row on "starting" forever.
        let identity = match tokio::time::timeout(START_TIMEOUT, client.ensure(&profile)).await {
            Ok(Ok(identity)) => identity,
            Ok(Err(error)) => {
                let message = format!("cannot provision the tunnel: {error}");
                self.note(&message);
                return self.set(TunnelInfo::failed(message));
            }
            Err(_) => {
                let message = format!(
                    "the tunnel service did not answer within {}s",
                    START_TIMEOUT.as_secs()
                );
                self.note(&message);
                return self.set(TunnelInfo::failed(message));
            }
        };

        let public_url = format!("https://{}", identity.hostname);
        self.note(&format!("public URL {public_url}"));

        let mut routes: Routes = BTreeMap::new();
        // `@` is the tunnel's root route: the bare hostname the app shows.
        routes.insert(
            "@".to_string(),
            Route::new(format!("127.0.0.1:{hub_port}")),
        );
        let tunnel = match client.connect(&profile, routes) {
            Ok(tunnel) => tunnel,
            Err(error) => {
                let message = format!("cannot open the tunnel: {error}");
                self.note(&message);
                return self.set(TunnelInfo::failed(message));
            }
        };
        *self
            .tunnel
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(tunnel);
        self.set(TunnelInfo {
            status: "starting".into(),
            public_url: Some(public_url.clone()),
            error: None,
            kind: Some("opentunnel".to_string()),
        });

        match self.wait_ready(&public_url).await {
            Ok(()) => self.set(TunnelInfo {
                status: "ready".into(),
                public_url: Some(public_url),
                error: None,
                kind: Some("opentunnel".to_string()),
            }),
            Err(message) => {
                self.note(&message);
                let info = TunnelInfo {
                    status: "error".into(),
                    public_url: Some(public_url),
                    error: Some(message),
                    kind: Some("opentunnel".to_string()),
                };
                self.stop().await;
                self.set(info)
            }
        }
    }

    /// Poll the public endpoint until TLS + HTTP answer.
    ///
    /// `/healthz` is a GET route. A POST would answer 405, which is not a
    /// success, so the probe would retry for a full minute and then declare a
    /// working tunnel dead.
    async fn wait_ready(&self, public_url: &str) -> Result<(), String> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .map_err(|error| format!("http client: {error}"))?;
        let target = format!("{public_url}/healthz");
        let mut last_error = String::from("no attempt made");
        let deadline = tokio::time::Instant::now() + READY_TIMEOUT;
        while tokio::time::Instant::now() < deadline {
            match client.get(&target).send().await {
                Ok(response) if response.status().is_success() => return Ok(()),
                Ok(response) => last_error = format!("HTTP {}", response.status()),
                Err(error) => last_error = error.to_string(),
            }
            tokio::time::sleep(POLL_INTERVAL).await;
        }
        Err(format!(
            "public URL did not answer within {}s: {last_error}",
            READY_TIMEOUT.as_secs()
        ))
    }
}

/// Pull the first `https://` token out of a log line, trimming punctuation.
pub fn parse_public_url(line: &str) -> Option<String> {
    let is_url_char =
        |c: char| c.is_ascii_alphanumeric() || matches!(c, ':' | '/' | '.' | '-' | '_' | '~' | '%');
    line.split_whitespace()
        .map(|token| token.trim_matches(|c: char| !is_url_char(c)))
        .find(|token| token.starts_with("https://") && token.len() > "https://".len())
        .map(|token| token.trim_end_matches(['.', '/']).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_url_the_log_holds() {
        assert_eq!(
            parse_public_url("https://kfgepc72im6k.opentunnel.xyz").as_deref(),
            Some("https://kfgepc72im6k.opentunnel.xyz")
        );
        assert_eq!(
            parse_public_url("tunnel: serving 127.0.0.1:8787 as a.b.c").as_deref(),
            None
        );
    }

    #[test]
    fn trims_trailing_punctuation_and_paths() {
        assert_eq!(
            parse_public_url("see https://abc.opentunnel.xyz/mcp.").as_deref(),
            Some("https://abc.opentunnel.xyz/mcp")
        );
        assert_eq!(
            parse_public_url("(https://abc.opentunnel.xyz)").as_deref(),
            Some("https://abc.opentunnel.xyz")
        );
    }

    #[test]
    fn ignores_lines_without_a_url() {
        assert!(parse_public_url("INFO service started").is_none());
        assert!(parse_public_url("https://").is_none());
    }

    #[test]
    fn the_identity_root_matches_the_library_layout() {
        // The hostname is stable only while this path is the one the shipped
        // tunnel wrote to: `~/.local/share/opentunnel`.
        assert_eq!(
            data_root_from(None, Some(PathBuf::from("/home/tester"))),
            PathBuf::from("/home/tester/.local/share/opentunnel")
        );
        // An explicit XDG root wins, the way the library treats it.
        assert_eq!(
            data_root_from(
                Some(PathBuf::from("/data")),
                Some(PathBuf::from("/home/tester"))
            ),
            PathBuf::from("/data/opentunnel")
        );
    }

    /// A server that answers every request `200` and records its first line.
    /// The request line is the whole point: a GET to `/healthz` is the probe the
    /// hub's routes actually answer.
    async fn recording_server() -> (String, tokio::sync::mpsc::Receiver<String>) {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let (tx, rx) = tokio::sync::mpsc::channel(4);
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut buf = vec![0u8; 2048];
                let read = socket.read(&mut buf).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..read]).to_string();
                let _ = tx.send(request).await;
                let _ = socket
                    .write_all(
                        b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok",
                    )
                    .await;
            }
        });
        (format!("http://{addr}"), rx)
    }

    #[tokio::test]
    async fn readiness_asks_healthz_with_a_get() {
        // A POST would answer 405 on the real route and stall the 60 s deadline.
        let (base, mut seen) = recording_server().await;
        let manager = TunnelManager::new(std::env::temp_dir().join("bionichat-tunnel-ready.log"));

        manager.wait_ready(&base).await.expect("an answer is ready");

        let request = seen.recv().await.expect("one request");
        assert!(
            request.starts_with("GET /healthz "),
            "the probe must be a GET of /healthz: {request}"
        );
    }

    #[tokio::test]
    async fn stop_without_a_tunnel_is_off() {
        let manager = TunnelManager::new(std::env::temp_dir().join("bionichat-tunnel-off.log"));
        assert_eq!(manager.stop().await.status, "off");
        assert_eq!(manager.info().status, "off");
    }

    #[cfg(unix)]
    #[test]
    fn the_tunnel_log_is_private() {
        // It holds the public hostname. The file starts world-readable here, so
        // the test proves the repair as well as the first create.
        use std::os::unix::fs::PermissionsExt as _;

        let dir = std::env::temp_dir().join("bionichat-tunnel-mode");
        std::fs::create_dir_all(&dir).expect("temp dir");
        let log = dir.join("tunnel.log");
        std::fs::write(&log, "").expect("pre-existing log");
        std::fs::set_permissions(&log, std::fs::Permissions::from_mode(0o644)).expect("0644");

        TunnelManager::new(log.clone()).note("public URL https://example.test");

        let mode = std::fs::metadata(&log)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "the tunnel log is not private");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
