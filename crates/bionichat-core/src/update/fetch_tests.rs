//! The fetch path against a local server: signature, size, hash, archive.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::PathBuf;

use ed25519_dalek::{Signer as _, SigningKey};

use super::*;
use crate::update::{Manifest, Target};

const TEST_KEY_HEX: &str = "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60";
const TEST_PUB_HEX: &str = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";

fn test_key() -> SigningKey {
    let bytes: [u8; 32] = (0..64)
        .step_by(2)
        .map(|i| u8::from_str_radix(&TEST_KEY_HEX[i..i + 2], 16).unwrap())
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    SigningKey::from_bytes(&bytes)
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join("bionichat-tests")
        .join(format!("update-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch");
    dir
}

fn sha256(bytes: &[u8]) -> String {
    use sha2::Digest as _;
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Build an archive carrying `entries` as `(name, bytes)`.
fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options = zip::write::SimpleFileOptions::default();
        for (name, bytes) in entries {
            writer.start_file(*name, options).expect("start entry");
            writer.write_all(bytes).expect("write entry");
        }
        writer.finish().expect("finish archive");
    }
    buffer.into_inner()
}

/// A one-request-per-connection server that answers from a fixed map.
async fn serve(files: Vec<(String, Vec<u8>)>) -> (String, tokio::task::JoinHandle<()>) {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    let handle = tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let mut buf = vec![0u8; 8192];
            let read = socket.read(&mut buf).await.unwrap_or(0);
            let request = String::from_utf8_lossy(&buf[..read]).to_string();
            let path = request
                .split_whitespace()
                .nth(1)
                .unwrap_or("/")
                .to_string();
            let body = files
                .iter()
                .find(|(name, _)| path.ends_with(name.as_str()))
                .map(|(_, bytes)| bytes.clone());
            let response = match body {
                Some(body) => {
                    let mut out = format!(
                        "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                        body.len()
                    )
                    .into_bytes();
                    out.extend_from_slice(&body);
                    out
                }
                None => b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
                    .to_vec(),
            };
            let _ = socket.write_all(&response).await;
        }
    });
    (base, handle)
}

const TEST_MANIFEST: &str = r#"{"version":"9.9.9","channel":"stable","targets":{}}"#;

fn sign(body: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(test_key().sign(body).to_bytes())
}

/// A manifest naming one archive, signed with the test key.
fn release_files(version: &str, digest: &str, size: u64) -> (Vec<u8>, String) {
    let mut targets = BTreeMap::new();
    targets.insert(
        platform_key(),
        Target {
            url: "http://placeholder/bionichat.zip".into(),
            size,
            sha256: digest.into(),
        },
    );
    let manifest = Manifest {
        version: version.into(),
        channel: "stable".into(),
        published_at: "2026-12-02T20:00:00Z".into(),
        notes_url: "https://example.test/notes".into(),
        targets,
    };
    let bytes = serde_json::to_vec_pretty(&manifest).expect("manifest");
    let signature = sign(&bytes);
    (bytes, signature)
}

async fn publish(
    version: &str,
    archive: &[u8],
    digest: &str,
    size: u64,
) -> (String, tokio::task::JoinHandle<()>) {
    let (manifest, signature) = release_files(version, digest, size);
    serve(vec![
        ("/latest.json".into(), manifest),
        ("/latest.json.sig".into(), signature.into_bytes()),
        ("/bionichat.zip".into(), archive.to_vec()),
    ])
    .await
}

#[tokio::test]
async fn a_signed_release_is_an_update_and_survives_the_whole_fetch() {
    let dir = scratch("whole");
    let exe_bytes = if cfg!(windows) {
        b"MZ fake build".to_vec()
    } else {
        b"#!/bin/sh\necho 'bionichat 9.9.9'\n".to_vec()
    };
    let archive = zip_of(&[(
        if cfg!(windows) {
            "bionichat.exe"
        } else {
            "bionichat"
        },
        exe_bytes.as_slice(),
    )]);
    let digest = sha256(&archive);
    let (base, server) = publish("9.9.9", &archive, &digest, archive.len() as u64).await;

    let release = check_with(&base, "0.1.0", TEST_PUB_HEX)
        .await
        .expect("a reachable, signed feed")
        .expect("a newer version is an update");
    assert_eq!(release.manifest.version, "9.9.9");

    // The manifest's URL points at the fixture server by construction below.
    let mut release = release;
    release.target.url = format!("{base}/bionichat.zip");

    let archive_path = download(&release, &dir).await.expect("a matching download");
    let exe = extract(&archive_path, &dir, 1 << 20).expect("the one executable");
    assert_eq!(std::fs::read(&exe).unwrap(), exe_bytes, "the bytes extracted intact");
    if cfg!(unix) {
        assert_eq!(
            version_of(&exe).expect("the staged build answers"),
            "9.9.9",
            "the staged build names the version the manifest claims"
        );
    }
    server.abort();
}

#[tokio::test]
async fn the_same_or_an_older_version_is_not_an_update() {
    let archive = zip_of(&[("bionichat.exe", b"x".as_slice())]);
    let digest = sha256(&archive);
    let (base, server) = publish("0.1.0", &archive, &digest, archive.len() as u64).await;
    assert!(
        check_with(&base, "0.1.0", TEST_PUB_HEX).await.unwrap().is_none(),
        "the same version installs nothing"
    );
    assert!(
        check_with(&base, "0.1.1", TEST_PUB_HEX).await.unwrap().is_none(),
        "an older feed never downgrades"
    );
    server.abort();
}

#[tokio::test]
async fn a_tampered_manifest_is_refused_before_it_is_read() {
    let archive = zip_of(&[("bionichat.exe", b"x".as_slice())]);
    let (manifest, signature) = release_files("9.9.9", &sha256(&archive), 1);
    let text = String::from_utf8(manifest).unwrap();
    let tampered = text.replace("9.9.9", "6.6.6").into_bytes();
    let (base, server) = serve(vec![
        ("/latest.json".into(), tampered),
        ("/latest.json.sig".into(), signature.into_bytes()),
    ])
    .await;
    let error = check_with(&base, "0.1.0", TEST_PUB_HEX).await.unwrap_err();
    assert!(error.contains("signature"), "{error}");
    server.abort();
}

#[tokio::test]
async fn an_unreachable_feed_is_one_named_error() {
    let dir = scratch("missing");
    let (base, server) = serve(vec![]).await;
    let error = check_with(&base, "0.1.0", TEST_PUB_HEX).await.unwrap_err();
    assert!(error.starts_with("feed:"), "{error}");
    assert!(error.contains("404"), "{error}");
    assert!(dir.exists());
    server.abort();
}

#[tokio::test]
async fn a_size_or_hash_mismatch_deletes_the_download() {
    let dir = scratch("mismatch");
    let archive = zip_of(&[("bionichat.exe", b"x".as_slice())]);
    let (base, server) = publish("9.9.9", &archive, &sha256(&archive), archive.len() as u64).await;
    let release = check_with(&base, "0.1.0", TEST_PUB_HEX)
        .await
        .unwrap()
        .unwrap();
    let url = format!("{base}/bionichat.zip");

    let mut wrong_size = release.clone();
    wrong_size.target.url = url.clone();
    wrong_size.target.size += 1;
    let error = download(&wrong_size, &dir).await.unwrap_err();
    assert!(error.contains("does not match") || error.contains("bytes"), "{error}");
    assert!(!dir.join("bionichat.zip").exists(), "a bad download is not kept");

    let mut wrong_hash = release;
    wrong_hash.target.url = url;
    wrong_hash.target.sha256 = "00".repeat(32);
    let error = download(&wrong_hash, &dir).await.unwrap_err();
    assert!(error.contains("sha256"), "{error}");
    assert!(!dir.join("bionichat.zip").exists(), "a bad download is not kept");
    server.abort();
}

#[test]
fn an_archive_that_escapes_the_directory_is_refused() {
    let dir = scratch("slip");
    let archive = dir.join("evil.zip");
    std::fs::write(&archive, zip_of(&[("../evil.exe", b"evil".as_slice())])).unwrap();
    let error = extract(&archive, &dir, 1 << 20).unwrap_err();
    assert!(error.contains("refusing"), "{error}");
    assert!(!dir.join("../evil.exe").exists());
}

#[test]
fn an_archive_carrying_a_huge_executable_is_refused() {
    let dir = scratch("huge");
    let archive = dir.join("huge.zip");
    std::fs::write(&archive, zip_of(&[(super::fetch::exe_name(), &vec![0u8; 4096])])).unwrap();
    let error = extract(&archive, &dir, 1024).unwrap_err();
    assert!(error.contains("more than"), "{error}");
}

#[test]
fn an_archive_without_the_executable_is_named() {
    let dir = scratch("no-exe");
    let archive = dir.join("other.zip");
    std::fs::write(&archive, zip_of(&[("README.txt", b"hello".as_slice())])).unwrap();
    let error = extract(&archive, &dir, 1 << 20).unwrap_err();
    assert!(error.contains("no `bionichat"), "{error}");
}

#[tokio::test]
async fn a_body_that_is_not_json_is_a_feed_error_not_a_forgery() {
    // A proxy or a captive portal answers 200 with HTML: the user must read
    // "not JSON", not "the manifest does not match the release key".
    let archive = zip_of(&[("bionichat.exe", b"x".as_slice())]);
    let (_, signature) = release_files("9.9.9", &sha256(&archive), 1);
    let html = b"<html><body>Sign in to continue</body></html>".to_vec();
    let (base, server) = serve(vec![
        ("/latest.json".into(), html),
        ("/latest.json.sig".into(), signature.into_bytes()),
    ])
    .await;
    let error = check_with(&base, "0.1.0", TEST_PUB_HEX).await.unwrap_err();
    assert!(error.contains("not JSON"), "{error}");
    assert!(error.starts_with("feed:"), "{error}");
    server.abort();
}

#[tokio::test]
async fn a_manifest_pointing_at_the_previous_build_is_refused() {
    // The one failure every other check passes: the bytes, the size, the hash
    // and the signature all agree, and the archive holds the old version.
    let old = zip_of(&[(super::fetch::exe_name(), b"old".as_slice())]);
    let (base, server) = publish("9.9.9", &old, &sha256(&old), old.len() as u64).await;
    let mut release = check_with(&base, "0.1.0", TEST_PUB_HEX)
        .await
        .unwrap()
        .unwrap();
    release.target.url = format!("{base}/bionichat.zip");
    let dir = scratch("wrong-version");
    let archive = download(&release, &dir).await.expect("bytes match the manifest");
    extract(&archive, &dir, 1 << 20).expect("the executable is there");

    let error = accept_version("9.9.9", "8.8.8").unwrap_err();
    assert!(error.contains("reports 8.8.8"), "{error}");
    assert!(error.contains("Nothing was installed"), "{error}");
    assert!(accept_version("9.9.9", "9.9.9").is_ok());
    server.abort();
}

#[test]
fn a_single_byte_of_tampering_is_refused() {
    // Flipping one byte anywhere in the signed body must fail, not just a
    // changed version string.
    let signature = sign(TEST_MANIFEST.as_bytes());
    let mut bytes = TEST_MANIFEST.as_bytes().to_vec();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0x01;
    verify(&bytes, &signature, TEST_PUB_HEX).expect_err("one flipped byte");
}

#[cfg(unix)]
#[tokio::test]
async fn staging_refuses_a_build_that_reports_the_wrong_version() {
    // The whole chain through `stage`, the only function the About button and
    // `--update` both call: a dropped version check here would leave every
    // other assertion in this file green.
    let dir = scratch("stage");
    let script = b"#!/bin/sh\necho 'bionichat 8.8.8'\n".to_vec();
    let archive = zip_of(&[("bionichat", script.as_slice())]);
    let (base, server) = publish("9.9.9", &archive, &sha256(&archive), archive.len() as u64).await;
    let mut release = check_with(&base, "0.1.0", TEST_PUB_HEX)
        .await
        .unwrap()
        .unwrap();
    release.target.url = format!("{base}/bionichat.zip");
    let error = stage(&release, &dir).await.unwrap_err();
    assert!(error.contains("reports 8.8.8"), "{error}");
    assert!(error.contains("Nothing was installed"), "{error}");
    server.abort();
}

#[cfg(unix)]
#[tokio::test]
async fn staging_accepts_a_build_that_matches_the_manifest() {
    let dir = scratch("stage-ok");
    let script = b"#!/bin/sh\necho 'bionichat 9.9.9'\n".to_vec();
    let archive = zip_of(&[("bionichat", script.as_slice())]);
    let (base, server) = publish("9.9.9", &archive, &sha256(&archive), archive.len() as u64).await;
    let mut release = check_with(&base, "0.1.0", TEST_PUB_HEX)
        .await
        .unwrap()
        .unwrap();
    release.target.url = format!("{base}/bionichat.zip");
    let exe = stage(&release, &dir).await.expect("every check passes");
    assert!(exe.exists());
    assert!(exe.to_string_lossy().contains("9.9.9"), "staged under its version");
    server.abort();
}

#[test]
fn a_version_that_is_a_path_is_refused() {
    assert!(staging_version("9.9.9-../../x").is_err());
    assert!(staging_version("a/b").is_err());
    assert!(staging_version("0.2.0").is_ok());
}

#[test]
fn version_output_is_read_not_guessed() {
    assert_eq!(parse_version_output("bionichat 0.2.0\n").unwrap(), "0.2.0");
    assert_eq!(parse_version_output("0.2.0").unwrap(), "0.2.0");
    assert!(parse_version_output("  \n").unwrap_err().contains("no version"));
}

#[test]
fn the_install_directory_is_preflighted() {
    let dir = scratch("writable");
    assert!(writable(&dir.join("bionichat")).is_ok());
    // A directory that cannot be created inside is the read-only case.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let locked = dir.join("locked");
        std::fs::create_dir(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
        let error = writable(&locked.join("bionichat")).unwrap_err();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(error.contains("cannot be replaced"), "{error}");
    }
}

#[test]
fn the_sweep_keeps_the_previous_build() {
    let dir = scratch("sweep-previous");
    let previous = dir.join("updates").join("previous");
    std::fs::create_dir_all(&previous).unwrap();
    std::fs::write(previous.join("bionichat"), b"old build").unwrap();
    super::apply::sweep(&dir);
    assert!(
        previous.join("bionichat").exists(),
        "the way back is not swept away"
    );
}

#[test]
fn the_sweep_removes_staged_builds_and_leaves_the_rest() {
    let dir = scratch("sweep");
    let staged = dir.join("updates").join("0.1.1");
    std::fs::create_dir_all(&staged).unwrap();
    std::fs::write(staged.join("bionichat.zip"), b"zip").unwrap();
    std::fs::write(dir.join("prefs.json"), b"{}").unwrap();
    super::apply::sweep(&dir);
    assert!(!staged.exists(), "the staged build is gone");
    assert!(dir.join("prefs.json").exists(), "state is untouched");
}
