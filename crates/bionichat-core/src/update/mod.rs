//! Self-update: read a signed manifest, fetch the build for this platform,
//! verify it, replace this executable.
//!
//! The manifest is the only thing fetched before the user has agreed to
//! anything, and it is the one document an attacker on the download host
//! controls. So it carries an Ed25519 signature, made with a key that never
//! leaves the release machine, checked against a public key compiled in here.
//! A SHA-256 alone would prove nothing: whoever can swap the zip can swap the
//! hash beside it.

use std::collections::BTreeMap;

use base64::Engine as _;
use serde::{Deserialize, Serialize};

mod apply;
mod fetch;
#[cfg(test)]
mod fetch_tests;

pub use apply::{previous_path, replace_running, staging_dir, sweep, writable};
pub use fetch::{
    DEFAULT_FEED, Release, accept_version, check, check_with, download, extract, max_extract,
    parse_version_output, stage, staging_version, version_of,
};

/// The release signing key's public half. Replacing the update system's key
/// means every existing install stops trusting new releases — rotate by
/// shipping one release signed with the old key.
pub const PUBLIC_KEY_HEX: &str = "7af72f57dae0aa4600a8abf2615c83b1e28854f56bfb35f72e809c2f9bbe3e79";

/// One downloadable build.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

/// `latest.json`: what the newest release is, and where its builds live.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub version: String,
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub published_at: String,
    #[serde(default)]
    pub notes_url: String,
    pub targets: BTreeMap<String, Target>,
}

impl Manifest {
    /// The build for the running platform, by the same key the release script
    /// writes.
    pub fn target(&self) -> Result<&Target, String> {
        self.targets
            .get(&platform_key())
            .ok_or_else(|| format!("no `{}` build in the release", platform_key()))
    }
}

/// `windows-x64`, `linux-aarch64` — the key the release script and the app
/// agree on. Kept in one place so they cannot drift.
pub fn platform_key() -> String {
    let os = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    };
    let arch = if cfg!(target_arch = "x86_64") {
        "x64"
    } else if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else {
        "other"
    };
    format!("{os}-{arch}")
}

/// `a.b.c`, tolerating a `v` prefix and any `-prerelease`/`+build` tail.
fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let text = text.strip_prefix('v').unwrap_or(text);
    let core = text
        .split(['-', '+'])
        .next()
        .unwrap_or_default();
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    Some((major, minor, patch))
}

/// Is `candidate` newer than `current`? An unparseable version is never an
/// update: refusing to move is the safe side of this comparison.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(candidate), Some(current)) => candidate > current,
        _ => false,
    }
}

fn hex_bytes(hex: &str) -> Result<Vec<u8>, String> {
    if !hex.len().is_multiple_of(2) {
        return Err("signature key: odd number of hex digits".into());
    }
    (0..hex.len())
        .step_by(2)
        .map(|i| {
            u8::from_str_radix(&hex[i..i + 2], 16)
                .map_err(|_| "signature key: not hexadecimal".to_string())
        })
        .collect()
}

/// Check the detached signature over the **exact** manifest bytes.
///
/// Verification happens before a single field is read for a decision, so a
/// forged manifest cannot influence what is downloaded.
pub fn verify(bytes: &[u8], signature_b64: &str, public_key_hex: &str) -> Result<(), String> {
    use ed25519_dalek::{Signature, VerifyingKey};

    let key_bytes: [u8; 32] = hex_bytes(public_key_hex)?
        .try_into()
        .map_err(|_| "signature key: expected 32 bytes".to_string())?;
    let key = VerifyingKey::from_bytes(&key_bytes)
        .map_err(|error| format!("signature key: {error}"))?;

    let raw = base64::engine::general_purpose::STANDARD
        .decode(signature_b64.trim())
        .map_err(|error| format!("signature: not base64: {error}"))?;
    let sig_bytes: [u8; 64] = raw
        .try_into()
        .map_err(|_| "signature: expected 64 bytes".to_string())?;
    let signature = Signature::from_bytes(&sig_bytes);

    key.verify_strict(bytes, &signature)
        .map_err(|_| "signature: the manifest does not match the release key".to_string())
}

/// Parse a manifest that has already been verified. Parsing is separate from
/// verification so the bytes signed are exactly the bytes checked.
pub fn parse(bytes: &[u8]) -> Result<Manifest, String> {
    serde_json::from_slice(bytes).map_err(|error| format!("manifest: {error}"))
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod key_tests;
