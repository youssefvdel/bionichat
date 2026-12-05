//! Check a release manifest the way an install would, from a terminal.
//!
//! `cargo run -p bionichat-core --example verify-manifest -- latest.json latest.json.sig 0.2.0`
//!
//! The release script runs this after signing, so a key that does not match the
//! compiled one fails there instead of on every user's machine — that failure
//! could not be repaired by the update it breaks.

use bionichat_core::update::{self, is_newer, parse, verify};

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [manifest_path, signature_path, expected] = args.as_slice() else {
        eprintln!("usage: verify-manifest <latest.json> <latest.json.sig> <version>");
        return std::process::ExitCode::FAILURE;
    };
    match check(manifest_path, signature_path, expected) {
        Ok(()) => {
            println!("manifest verifies: {manifest_path}");
            std::process::ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("manifest does not verify: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn check(manifest_path: &str, signature_path: &str, expected: &str) -> Result<(), String> {
    let bytes = std::fs::read(manifest_path).map_err(|error| error.to_string())?;
    let signature = std::fs::read_to_string(signature_path).map_err(|error| error.to_string())?;
    verify(&bytes, &signature, update::PUBLIC_KEY_HEX)?;
    let manifest = parse(&bytes)?;
    if manifest.version != expected {
        return Err(format!(
            "the manifest says {}, the release is {expected}",
            manifest.version
        ));
    }
    if !is_newer(&manifest.version, "0.0.0") {
        return Err("the version is not parseable".into());
    }
    // Every declared target must be complete. The *host's* target is not
    // required: a Windows build is signed on this machine, and refusing it for
    // having no `linux-x64` would make that release impossible.
    if manifest.targets.is_empty() {
        return Err("the manifest names no build".into());
    }
    for (name, target) in &manifest.targets {
        if target.url.is_empty() || target.sha256.len() != 64 || target.size == 0 {
            return Err(format!("target `{name}` is incomplete"));
        }
    }
    Ok(())
}
