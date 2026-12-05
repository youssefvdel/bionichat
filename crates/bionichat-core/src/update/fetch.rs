//! Fetching: the manifest and the build, with every step verified before the
//! next one runs.

use std::io::Read as _;
use std::path::{Path, PathBuf};

use sha2::{Digest as _, Sha256};

use super::Manifest;
use super::apply::staging_dir;

/// Where the manifest is published. A branch, not a release asset: GitHub's
/// `/releases/latest/download/` follows the newest tag, and one tag created
/// without the manifest would break every install at once. A file on a branch
/// only changes when it is pushed, and its history is the release history.
pub const DEFAULT_FEED: &str = "https://raw.githubusercontent.com/youssefvdel/bionichat/update";

const FETCH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// The release the feed offers, already verified.
#[derive(Debug, Clone)]
pub struct Release {
    pub manifest: Manifest,
    /// The build for this platform, straight out of the verified manifest.
    pub target: super::Target,
}

fn feed_url(feed: &str, name: &str) -> String {
    format!("{}/{name}", feed.trim_end_matches('/'))
}

/// The body and its content type. The type is kept because a proxy that
/// answers a login page, or a 200 with an HTML error, must be reported as an
/// unreachable feed — not as a forged release.
async fn get(client: &reqwest::Client, url: &str) -> Result<(String, Vec<u8>), String> {
    let response = client
        .get(url)
        .header("cache-control", "no-cache")
        .send()
        .await
        .map_err(|error| format!("feed: cannot reach {url}: {error}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("feed: {url} answered {status}"));
    }
    let kind = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let bytes = response
        .bytes()
        .await
        .map_err(|error| format!("feed: {url}: {error}"))?;
    Ok((kind, bytes.to_vec()))
}

/// Does this body look like the JSON document we asked for?
fn looks_like_json(kind: &str, bytes: &[u8]) -> bool {
    kind.contains("json") || bytes.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{')
}

/// Read `latest.json` and its signature, verify, and decide whether it is an
/// update for `current`.
///
/// The signature is checked over the exact bytes fetched, before the manifest
/// is parsed, so no field of an unsigned document can influence anything.
pub async fn check(feed: &str, current: &str) -> Result<Option<Release>, String> {
    check_with(feed, current, super::PUBLIC_KEY_HEX).await
}

/// The same check against a named key, so the whole path is testable without
/// the release machine's private key.
pub async fn check_with(
    feed: &str,
    current: &str,
    public_key_hex: &str,
) -> Result<Option<Release>, String> {
    let client = reqwest::Client::builder()
        .timeout(FETCH_TIMEOUT)
        .build()
        .map_err(|error| format!("feed: http client: {error}"))?;
    let (kind, bytes) = get(&client, &feed_url(feed, "latest.json")).await?;
    if !looks_like_json(&kind, &bytes) {
        return Err(format!(
            "feed: {} is not JSON (content-type `{kind}`) — a proxy or a captive portal is \
             answering, not the release host",
            feed_url(feed, "latest.json")
        ));
    }
    let (_, signature) = get(&client, &feed_url(feed, "latest.json.sig")).await?;
    let signature = String::from_utf8(signature)
        .map_err(|_| "signature: not text".to_string())?;

    super::verify(&bytes, &signature, public_key_hex)?;
    let manifest = super::parse(&bytes)?;
    if !manifest.channel.is_empty() && manifest.channel != "stable" {
        return Err(format!(
            "feed: this build follows the `stable` channel, the feed offers `{}`",
            manifest.channel
        ));
    }
    if !super::is_newer(&manifest.version, current) {
        return Ok(None);
    }
    let target = manifest.target()?.clone();
    Ok(Some(Release { manifest, target }))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Download the build for `release` into `dir`, then prove it is the bytes the
/// manifest named: size and SHA-256, both from the signed document.
///
/// A mismatch deletes the file. Nothing is ever extracted from an archive that
/// did not match, so a partial download or a swapped asset stops here.
pub async fn download(release: &Release, dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir)
        .map_err(|error| format!("download: cannot create {}: {error}", dir.display()))?;
    // Written under `.part` and renamed: a download killed half way must never
    // sit at the final name looking complete.
    let path = dir.join("bionichat.zip");
    let part = dir.join("bionichat.zip.part");

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(300))
        .build()
        .map_err(|error| format!("download: http client: {error}"))?;
    let mut response = client
        .get(&release.target.url)
        .send()
        .await
        .map_err(|error| format!("download: {}: {error}", release.target.url))?;
    if !response.status().is_success() {
        return Err(format!(
            "download: {} answered {}",
            release.target.url,
            response.status()
        ));
    }

    let mut file = std::fs::File::create(&part)
        .map_err(|error| format!("download: cannot write {}: {error}", part.display()))?;
    let mut hasher = Sha256::new();
    let mut size = 0_u64;
    loop {
        let chunk = response
            .chunk()
            .await
            .map_err(|error| format!("download: {error}"))?;
        let Some(chunk) = chunk else { break };
        size += chunk.len() as u64;
        hasher.update(&chunk);
        std::io::Write::write_all(&mut file, &chunk)
            .map_err(|error| format!("download: cannot write {}: {error}", part.display()))?;
        if size > release.target.size {
            let _ = std::fs::remove_file(&part);
            return Err(format!(
                "download: the file is larger than the manifest's {} bytes",
                release.target.size
            ));
        }
    }
    // Flush to disk before the rename, so a power loss cannot leave the final
    // name pointing at bytes that never reached the platter.
    let _ = file.sync_all();
    drop(file);

    if size != release.target.size {
        let _ = std::fs::remove_file(&part);
        return Err(format!(
            "download: got {size} bytes, the manifest says {}",
            release.target.size
        ));
    }
    let digest = hex(&hasher.finalize());
    if !digest.eq_ignore_ascii_case(release.target.sha256.trim()) {
        let _ = std::fs::remove_file(&part);
        return Err(format!(
            "download: sha256 {digest}, the manifest says {}",
            release.target.sha256
        ));
    }
    std::fs::rename(&part, &path)
        .map_err(|error| format!("download: cannot finish {}: {error}", path.display()))?;
    Ok(path)
}

/// A version that is safe to use as a directory name.
///
/// The manifest is signed, so only the key holder can put anything here — but a
/// path component that came off the network is still checked before it is
/// joined, because the check costs one line and the alternative is a bug that
/// only shows up on the day the key leaks.
pub fn staging_version(version: &str) -> Result<&str, String> {
    if version.is_empty()
        || version.contains('/')
        || version.contains('\\')
        || version.contains("..")
    {
        return Err(format!("manifest: `{version}` is not a version number"));
    }
    Ok(version)
}

/// The staged build must report the version the manifest promised. Everything
/// else can verify and still hold the previous archive — a manifest pointing at
/// the wrong zip passes the hash, the size and the signature.
pub fn accept_version(manifest: &str, reported: &str) -> Result<(), String> {
    if reported != manifest {
        return Err(format!(
            "the download reports {reported}, the release says {manifest}. Nothing was installed."
        ));
    }
    Ok(())
}

/// Fetch, extract and verify the build a release offers, into
/// `<state>/updates/<version>/`.
///
/// One function because both callers — the About button and `--update` — must
/// do exactly these steps in exactly this order, and a second copy of them is
/// where a check goes missing.
pub async fn stage(release: &Release, state: &Path) -> Result<PathBuf, String> {
    let dir = staging_dir(state, staging_version(&release.manifest.version)?);
    let archive = download(release, &dir).await?;
    let exe = extract(&archive, &dir, max_extract(release))?;
    let reported = version_of(&exe)?;
    accept_version(&release.manifest.version, &reported)?;
    Ok(exe)
}

/// How large the extracted executable may be. A release sizes its archive; a
/// build mistake that ships a 900 MB debug exe must stop here, not fill the
/// disk.
pub fn max_extract(release: &Release) -> u64 {
    release.target.size.saturating_mul(4).max(1 << 20)
}

/// The one file a build may carry; anything else in the archive is ignored on
/// purpose.
pub(crate) fn exe_name() -> &'static str {
    if cfg!(windows) {
        "bionichat.exe"
    } else {
        "bionichat"
    }
}

/// Pull the executable out of the archive.
///
/// The name must be exactly the executable's, with no directory: an entry like
/// `../bionichat.exe` or `/etc/bionichat` is refused rather than sanitised, so
/// a hostile archive cannot write outside `dir`.
pub fn extract(archive: &Path, dir: &Path, max_bytes: u64) -> Result<PathBuf, String> {
    let file = std::fs::File::open(archive)
        .map_err(|error| format!("extract: cannot read {}: {error}", archive.display()))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|error| format!("extract: {error}"))?;

    let wanted = exe_name();
    let mut found = None;
    for index in 0..zip.len() {
        let entry = zip
            .by_index(index)
            .map_err(|error| format!("extract: entry {index}: {error}"))?;
        let name = entry
            .name()
            .map_err(|error| format!("extract: entry {index}: {error}"))?
            .to_string();
        if name == wanted {
            found = Some(index);
            break;
        }
        if name.contains("..") || name.starts_with('/') || name.contains('\\') {
            return Err(format!("extract: refusing an archive with `{name}`"));
        }
    }
    let Some(index) = found else {
        return Err(format!(
            "extract: the archive holds no `{wanted}` — it is not a bionichat build"
        ));
    };

    let mut entry = zip
        .by_index(index)
        .map_err(|error| format!("extract: {wanted}: {error}"))?;
    if entry.size() > max_bytes {
        return Err(format!(
            "extract: `{wanted}` is {} bytes, more than the {} this release allows",
            entry.size(),
            max_bytes
        ));
    }
    let out = dir.join(wanted);
    let mut bytes = Vec::with_capacity(entry.size() as usize);
    entry
        .read_to_end(&mut bytes)
        .map_err(|error| format!("extract: {wanted}: {error}"))?;
    std::fs::write(&out, &bytes)
        .map_err(|error| format!("extract: cannot write {}: {error}", out.display()))?;
    // The archive does not have to carry unix permissions, and a file without
    // the executable bit cannot be run — which is how the staged build is
    // checked, and how the new build starts.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&out, std::fs::Permissions::from_mode(0o755))
            .map_err(|error| format!("extract: cannot mark {} executable: {error}", out.display()))?;
    }
    Ok(out)
}

/// Run the staged build's `--version` and require it to name the version the
/// manifest claims.
///
/// This is the check that catches a manifest pointing at the previous build's
/// archive: the bytes and hash would agree with the manifest, the download
/// would succeed, and the "update" would install the version already running.
pub fn version_of(exe: &Path) -> Result<String, String> {
    let output = std::process::Command::new(exe)
        .arg("--version")
        .output()
        .map_err(|error| format!("verify: cannot run {}: {error}", exe.display()))?;
    if !output.status.success() {
        return Err(format!(
            "verify: {} --version answered {}",
            exe.display(),
            output.status
        ));
    }
    parse_version_output(&String::from_utf8_lossy(&output.stdout))
}

/// `bionichat 0.2.0` → `0.2.0`. A build that prints nothing is named, not
/// guessed at.
pub fn parse_version_output(text: &str) -> Result<String, String> {
    text.split_whitespace()
        .last()
        .map(str::to_string)
        .ok_or_else(|| "verify: the staged build printed no version".to_string())
}
