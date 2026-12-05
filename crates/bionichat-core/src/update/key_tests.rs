//! The release key, proven against a signature made by the release tool.
//!
//! Two mechanisms meet here: `openssl` signs with the private key on the release
//! machine, `ed25519-dalek` verifies in the app. Nothing else proves they agree,
//! and a mismatch would only surface on a user's machine after a release —
//! where it is unfixable by update. So the fixture is a real openssl signature
//! over a real manifest, checked in, verified against the compiled constant.

use super::*;

const MANIFEST: &[u8] = include_bytes!("../../tests/fixtures/latest.json");
const SIGNATURE: &str = include_str!("../../tests/fixtures/latest.json.sig");

#[test]
fn the_compiled_key_is_a_real_key_not_a_placeholder() {
    // A zero key verifies nothing, ships silently, and cannot be repaired by
    // the very mechanism it breaks.
    assert_ne!(PUBLIC_KEY_HEX, "0".repeat(64));
    assert_eq!(PUBLIC_KEY_HEX.len(), 64);
    let bytes: [u8; 32] = hex_bytes(PUBLIC_KEY_HEX).expect("hex").try_into().expect("32 bytes");
    assert!(ed25519_dalek::VerifyingKey::from_bytes(&bytes).is_ok());
}

#[test]
fn an_openssl_signature_verifies_here() {
    // OPEN-1 from the design review: dalek must accept the bytes openssl
    // produced. If this fails, the release step and the app disagree.
    verify(MANIFEST, SIGNATURE, PUBLIC_KEY_HEX).expect("the release tool's signature");
    let manifest = parse(MANIFEST).expect("the fixture is a manifest");
    assert_eq!(manifest.version, "9.9.9");
}

#[test]
fn the_fixture_is_not_self_signed_by_the_app() {
    // Guards the test above from passing on a signature made with the *public*
    // key bytes as the secret: a different key must fail.
    let other = ed25519_dalek::SigningKey::from_bytes(&[9u8; 32]);
    let made_here = {
        use base64::Engine as _;
        use ed25519_dalek::Signer as _;
        base64::engine::general_purpose::STANDARD.encode(other.sign(MANIFEST).to_bytes())
    };
    assert!(verify(MANIFEST, &made_here, PUBLIC_KEY_HEX).is_err());
}
