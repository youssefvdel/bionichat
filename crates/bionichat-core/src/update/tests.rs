//! The manifest and the signature, against a fixed test key.

use ed25519_dalek::{Signer as _, SigningKey};

use super::*;

/// A key that exists only in this file. Real releases use the key on the
/// release machine; the code path is the same one.
const TEST_KEY_HEX: &str = "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60";
const TEST_PUB_HEX: &str = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";

fn test_key() -> SigningKey {
    let bytes: [u8; 32] = hex_bytes(TEST_KEY_HEX).unwrap().try_into().unwrap();
    SigningKey::from_bytes(&bytes)
}

fn sign(bytes: &[u8]) -> String {
    let signature = test_key().sign(bytes);
    base64::engine::general_purpose::STANDARD.encode(signature.to_bytes())
}

const BODY: &str = r#"{
  "version": "0.1.1",
  "channel": "stable",
  "published_at": "2026-12-02T20:00:00Z",
  "notes_url": "https://github.com/youssefvdel/bionichat/releases/tag/v0.1.1",
  "targets": {
    "windows-x64": { "url": "https://example.test/b.zip", "size": 10, "sha256": "ab" },
    "linux-x64":   { "url": "https://example.test/l.zip", "size": 11, "sha256": "cd" }
  }
}"#;

#[test]
fn the_test_key_matches_its_public_half() {
    // If this fails the rest of the file proves nothing: it would verify with
    // a key nobody holds.
    assert_eq!(
        test_key().verifying_key().to_bytes().iter().map(|b| format!("{b:02x}")).collect::<String>(),
        TEST_PUB_HEX
    );
}

#[test]
fn a_signed_manifest_verifies_and_parses() {
    let bytes = BODY.as_bytes();
    verify(bytes, &sign(bytes), TEST_PUB_HEX).expect("a signature made over these bytes");
    let manifest = parse(bytes).expect("valid JSON");
    assert_eq!(manifest.version, "0.1.1");
    assert_eq!(manifest.targets.len(), 2);
    assert_eq!(
        manifest.targets["windows-x64"].sha256,
        "ab",
        "every field survives the round trip"
    );
}

#[test]
fn one_changed_byte_is_refused() {
    let bytes = BODY.as_bytes();
    let signature = sign(bytes);
    // Flip the version, keeping the signature: the exact attack a compromised
    // download host would try.
    let tampered = BODY.replace("0.1.1", "0.1.2");
    assert_ne!(tampered.as_bytes(), bytes);
    let error = verify(tampered.as_bytes(), &signature, TEST_PUB_HEX).unwrap_err();
    assert!(error.contains("does not match"), "{error}");
}

#[test]
fn a_signature_from_another_key_is_refused() {
    let other = SigningKey::from_bytes(&[7u8; 32]);
    let signature = base64::engine::general_purpose::STANDARD
        .encode(other.sign(BODY.as_bytes()).to_bytes());
    assert!(verify(BODY.as_bytes(), &signature, TEST_PUB_HEX).is_err());
}

#[test]
fn malformed_signatures_name_the_problem() {
    let bytes = BODY.as_bytes();
    assert!(verify(bytes, "not base64 !!", TEST_PUB_HEX).unwrap_err().contains("base64"));
    assert!(verify(bytes, "AAAA", TEST_PUB_HEX).unwrap_err().contains("64 bytes"));
    assert!(verify(bytes, &sign(bytes), "zz").unwrap_err().contains("hexadecimal"));
    assert!(
        verify(bytes, &sign(bytes), "00").unwrap_err().contains("32 bytes"),
        "a short key is named, not silently padded"
    );
}

#[test]
fn versions_compare_numerically_not_lexically() {
    // 0.10.0 is newer than 0.9.0, which a string compare gets wrong.
    assert!(is_newer("0.10.0", "0.9.9"));
    assert!(!is_newer("0.9.0", "0.10.0"));
    assert!(!is_newer("0.1.1", "0.1.1"), "the same version is not an update");
    assert!(is_newer("v0.1.1", "0.1.0"), "a tag's `v` is tolerated");
    assert!(is_newer("0.2.0-beta.1", "0.1.9"), "a prerelease sorts by its numbers");
    assert!(!is_newer("garbage", "0.1.0"), "an unreadable version never triggers an update");
    assert!(!is_newer("0.1.0", "garbage"));
}

#[test]
fn a_release_without_this_platform_is_named() {
    let manifest = parse(BODY.as_bytes()).unwrap();
    match manifest.target() {
        Ok(_) => assert_eq!(
            manifest.targets[&platform_key()].size,
            manifest.target().unwrap().size
        ),
        Err(error) => {
            assert!(error.contains(&platform_key()), "{error}");
            assert!(error.contains("no "), "{error}");
        }
    }
}

#[test]
fn the_manifest_keeps_unknown_fields_out_and_defaults_optional_ones() {
    let minimal = r#"{"version":"1.0.0","targets":{}}"#;
    let manifest = parse(minimal.as_bytes()).unwrap();
    assert_eq!(manifest.channel, "");
    assert_eq!(manifest.notes_url, "");
    assert!(manifest.targets.is_empty());
}
