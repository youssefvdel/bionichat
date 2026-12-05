//! The public surface: the path secret behind the tunnel's URL, the logo the
//! client fetches, and the image links a tool result can carry.
//!
//! Pictures are kept a few calls back, by token, decoded only when someone
//! fetches one. The secret compares byte by byte without early exit, so a URL
//! cannot be guessed by timing.

use std::path::PathBuf;
use std::sync::{Arc, atomic::Ordering};

use serde_json::{Value, json};

use super::Hub;

pub(super) struct PublishedImage {
    token: String,
    /// The file name the URL ends with, for humans reading the link.
    #[allow(dead_code)]
    name: String,
    mime: String,
    /// Base64 as the tool produced it; decoded only when someone fetches it.
    data: String,
}

/// Pictures kept for the image URLs. A screenshot is a few MB, and only the
/// last few calls matter to whoever is reading the chat.
const MAX_PUBLISHED_IMAGES: usize = 6;

fn extension_for(mime: &str) -> &'static str {
    match mime {
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/bmp" => "bmp",
        _ => "png",
    }
}

impl Hub {
    /// Arm the path secret. Every `/s/<token>/mcp` request must then carry it, and
    /// the un-prefixed `/mcp` route stops answering.
    pub fn with_token(self: Arc<Self>, token: String) -> Arc<Self> {
        *self
            .token
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(token);
        self
    }

    /// The live secret, cloned out. The window draws it masked; the headless
    /// binary prints it only when asked.
    pub fn token(&self) -> Option<String> {
        self.token
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Point the credential at the file a rotation rewrites.
    pub fn attach_access_store(self: &Arc<Self>, path: PathBuf) {
        *self
            .access_store
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(path);
    }

    /// Drop every image link handed out so far. A token minted before a
    /// rotation must not outlive it.
    pub fn clear_images(&self) {
        self.images
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
    }

    /// Replace the path secret. Saved first, so a store that refuses the write
    /// leaves the old secret live and the caller can say so; only after the
    /// file holds the new value does the live one change.
    ///
    /// Irreversible: the old value is never written again.
    pub fn rotate_secret(self: &Arc<Self>) -> Result<String, String> {
        let Some(path) = self
            .access_store
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
        else {
            return Err("no credential store is attached".to_string());
        };
        let access = crate::access::Access::mint();
        access.write(&path)?;
        let secret = access.secret;
        *self
            .token
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(secret.clone());
        self.clear_images();
        Ok(secret)
    }

    /// Compare without leaking where the first difference is: a timing oracle
    /// on a URL secret is a secret that can be guessed a byte at a time.
    ///
    /// A hub with no secret refuses everything except the one case it is meant
    /// for: local-only, unpublished. A public URL with no secret behind it would
    /// publish the bare route, which is the hole this whole path closes.
    pub(super) fn token_matches(&self, candidate: &str) -> bool {
        let public = self.public_url();
        let guard = self
            .token
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(expected) = guard.as_deref() else {
            return public.is_none();
        };
        let (expected, candidate) = (expected.as_bytes(), candidate.as_bytes());
        if expected.len() != candidate.len() {
            return false;
        }
        let mut diff = 0u8;
        for (a, b) in expected.iter().zip(candidate) {
            diff |= a ^ b;
        }
        diff == 0
    }

    /// A logo the client can fetch, or nothing. Google rejects a `data:` icon
    /// outright, so the only shape that survives a real connector is an https
    /// URL we serve; with no public URL there is nothing to point at.
    pub(super) fn attach_icon(&self, result: &mut Value) {
        let base = self
            .public_url
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let Some(base) = base else { return };
        if let Some(info) = result.get_mut("serverInfo").and_then(Value::as_object_mut) {
            info.insert(
                "icons".into(),
                json!([
                    {
                        "src": format!("{}/logo.png", base.trim_end_matches('/')),
                        "mimeType": "image/png",
                        "sizes": ["256x256"]
                    },
                    {
                        "src": format!("{}/logo-512.png", base.trim_end_matches('/')),
                        "mimeType": "image/png",
                        "sizes": ["512x512"]
                    },
                    {
                        "src": format!("{}/logo.svg", base.trim_end_matches('/')),
                        "mimeType": "image/svg+xml",
                        "sizes": ["any"]
                    }
                ]),
            );
        }
    }

    pub fn set_public_url(&self, url: Option<String>) {
        *self
            .public_url
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = url;
    }

    /// The tunnel's base URL, once it is up; the window shows it.
    pub fn public_url(&self) -> Option<String> {
        self.public_url
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Publish every image in a finished tool result as a link, and say so in
    /// the text block. Clients that render only text still get a way to the
    /// picture; clients that take image blocks already have the bytes.
    pub(super) fn publish_images(&self, value: &mut Value, tool: &str) {
        let Some(content) = value.pointer_mut("/content").and_then(Value::as_array_mut) else {
            return;
        };
        let mut published: Vec<(String, String)> = Vec::new();
        for block in content.iter() {
            let Some(kind) = block.get("type").and_then(Value::as_str) else {
                continue;
            };
            if kind != "image" {
                continue;
            }
            let Some(data) = block.get("data").and_then(Value::as_str) else {
                continue;
            };
            let mime = block
                .get("mimeType")
                .and_then(Value::as_str)
                .unwrap_or("image/png")
                .to_string();
            let token = format!(
                "{:016x}{:016x}",
                self.next_id.fetch_add(1, Ordering::SeqCst),
                {
                    use std::hash::{Hash, Hasher};
                    let mut hasher = std::collections::hash_map::DefaultHasher::new();
                    data.hash(&mut hasher);
                    hasher.finish()
                }
            );
            let name = format!("{tool}.{}", extension_for(&mime));
            let mut images = self
                .images
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            images.push_back(PublishedImage {
                token: token.clone(),
                name: name.clone(),
                mime,
                data: data.to_string(),
            });
            while images.len() > MAX_PUBLISHED_IMAGES {
                images.pop_front();
            }
            published.push((token, name));
        }
        if published.is_empty() {
            return;
        }
        let base = self
            .public_url
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
            .unwrap_or_else(|| format!("http://127.0.0.1:{}", self.port));
        let links: Vec<String> = published
            .iter()
            .map(|(token, name)| format!("{base}/files/{token}/{name}"))
            .collect();
        let note = format!("Image URL: {}", links.join(" "));
        match content
            .iter_mut()
            .rev()
            .find_map(|block| block.get_mut("text"))
        {
            Some(text) => {
                if let Some(existing) = text.as_str() {
                    *text = Value::String(format!("{existing}\n\n{note}"));
                }
            }
            None => content.push(json!({ "type": "text", "text": note })),
        }
    }

    /// Bytes and type for a published image, by token.
    pub fn published_image(&self, token: &str) -> Option<(String, String)> {
        let images = self
            .images
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        images
            .iter()
            .find(|image| image.token == token)
            .map(|image| (image.mime.clone(), image.data.clone()))
    }
}
