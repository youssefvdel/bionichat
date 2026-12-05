//! The credential behind the public link: one 256-bit secret in `access.json`.
//!
//! Minted on the first run, read on every later one, replaced on demand. A
//! missing file is minted and saved; a file that will not parse is reported in
//! one line and replaced, so a damaged credential store costs the old link and
//! never the window.

use std::path::Path;

use serde::{Deserialize, Serialize};

/// The file this module owns, under the state dir.
const FILE: &str = "access.json";
/// Bytes of entropy behind the path secret. 32 bytes is 256 bits, and 64 hex
/// characters is a path segment every connector can carry.
const SECRET_BYTES: usize = 32;

/// The path secret, and when it was minted.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Access {
    /// Format version, so a later shape can be told apart from this one.
    #[serde(default = "version_one")]
    pub version: u32,
    /// 64 lowercase hex characters.
    pub secret: String,
    /// RFC 3339, local time: for a person reading the file, never a decision.
    pub created: String,
}

fn version_one() -> u32 {
    1
}

impl Access {
    /// A fresh credential: 32 random bytes as 64 lowercase hex, stamped now.
    pub fn mint() -> Access {
        Access {
            version: 1,
            secret: mint_secret(),
            created: chrono::Local::now().to_rfc3339(),
        }
    }

    /// The credential in `dir`, minting and saving one when the file is missing
    /// or does not hold a secret we minted. Never an error: the link is worth a
    /// log line, not a refusal to start.
    pub fn load(dir: &Path) -> Access {
        let path = dir.join(FILE);
        match std::fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<Access>(&text) {
                Ok(access) if access.is_well_formed() => access,
                Ok(_) => {
                    eprintln!(
                        "bionichat: {} holds no 256-bit secret; minting a new link",
                        path.display()
                    );
                    mint_and_save(dir)
                }
                Err(error) => {
                    eprintln!(
                        "bionichat: cannot read {} ({error}); minting a new link",
                        path.display()
                    );
                    mint_and_save(dir)
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => mint_and_save(dir),
            Err(error) => {
                eprintln!(
                    "bionichat: cannot read {} ({error}); minting a new link",
                    path.display()
                );
                mint_and_save(dir)
            }
        }
    }

    /// Write this credential into `dir`. The only writer: nothing else in the
    /// crate writes `access.json`.
    pub fn save(&self, dir: &Path) -> Result<(), String> {
        self.write(&dir.join(FILE))
    }

    /// Write this credential to one exact file. `save` and a rotation both land
    /// here, so the mode and the rename are the same on both paths.
    pub(crate) fn write(&self, path: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self)
            .map_err(|error| format!("cannot encode the credential: {error}"))?;
        crate::write_atomic_private(path, &text)
            .map_err(|error| format!("cannot write {}: {error}", path.display()))
    }

    /// Whether this file is one we minted: 64 lowercase hex characters.
    fn is_well_formed(&self) -> bool {
        is_secret(&self.secret)
    }
}

fn mint_and_save(dir: &Path) -> Access {
    let access = Access::mint();
    if let Err(error) = access.save(dir) {
        eprintln!("bionichat: {error}; this link lasts until the app quits");
    }
    access
}

/// 32 bytes from the OS generator, as 64 lowercase hex.
pub fn mint_secret() -> String {
    let mut bytes = [0u8; SECRET_BYTES];
    getrandom::getrandom(&mut bytes).expect("cannot mint the link secret");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The shape a minted secret has. A file holding anything else was not written
/// by this code, so it is treated as damaged rather than trusted.
fn is_secret(secret: &str) -> bool {
    secret.len() == SECRET_BYTES * 2
        && secret
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests;
