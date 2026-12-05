//! Keeping `oauth.json` small.
//!
//! Every refresh appends an access/refresh pair, and the first version never
//! removed one: a connector open for a day left dozens of dead rows behind, and
//! the file grew with every reconnect. This module owns the rule that bounds
//! it, and the tests that keep it from eating the reuse detection.

use std::collections::HashMap;

use super::super::now;
use super::{Store, TokenKind};

/// How many of each kind a family keeps: the current token and the one it
/// rotated out. The predecessor has to survive one rotation, because presenting
/// it again is what proves a token was stolen.
const KEPT_PER_KIND: usize = 2;

/// Keep the file small. Every refresh used to append an access/refresh pair and
/// nothing ever removed one, so a connector open for a day left dozens of dead
/// rows behind and the file grew with every reconnect.
///
/// Expired material can never authenticate again, so it goes. Of what is left,
/// a family keeps its newest two of each kind.
pub(super) fn prune(store: &mut Store) {
    let now = now();
    store.tokens.retain(|token| token.expires > now);
    // Newest first by issue time, then by position: two rotations can share a
    // second, and the one appended later is the live one. Sorting on the
    // timestamp alone would keep an arbitrary pair and could drop the token the
    // client is holding.
    let mut order: Vec<usize> = (0..store.tokens.len()).collect();
    order.sort_by_key(|&index| {
        (
            std::cmp::Reverse(store.tokens[index].issued),
            std::cmp::Reverse(index),
        )
    });
    let mut kept: HashMap<(String, TokenKind), usize> = HashMap::new();
    let mut drop = vec![false; store.tokens.len()];
    for index in order {
        let key = (store.tokens[index].family.clone(), store.tokens[index].kind);
        let seen = kept.entry(key).or_default();
        if *seen >= KEPT_PER_KIND {
            drop[index] = true;
        } else {
            *seen += 1;
        }
    }
    let mut index = 0;
    store.tokens.retain(|_| {
        let keep = !drop[index];
        index += 1;
        keep
    });
}

impl Default for Store {
    fn default() -> Self {
        Self {
            version: 1,
            require_auth: false,
            clients: Vec::new(),
            tokens: Vec::new(),
            codes: HashMap::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Vault;

    #[test]
    fn rotation_keeps_the_file_small_and_the_newest_refresh_rotates() {
        let vault = Vault::default();
        let mut issued = vault.issue("c1", "client", &crate::oauth::ALL_SCOPES, "f1".into());
        for round in 0..10 {
            issued = vault
                .refresh(&issued.refresh, "c1")
                .unwrap_or_else(|| panic!("rotation {round} was refused"));
        }
        let stored = vault.lock().tokens.len();
        assert!(
            stored <= 4,
            "a family keeps its newest pair and one predecessor, found {stored} tokens"
        );
        assert!(
            vault.refresh(&issued.refresh, "c1").is_some(),
            "the newest refresh token still works after ten rotations"
        );
    }

    #[test]
    fn replaying_the_previous_refresh_still_ends_the_family() {
        // Pruning must not cost the reuse detection it protects: the token one
        // rotation back is kept for exactly this.
        let vault = Vault::default();
        let first = vault.issue("c1", "client", &crate::oauth::ALL_SCOPES, "f1".into());
        let second = vault.refresh(&first.refresh, "c1").expect("first rotation");
        assert!(
            vault.refresh(&first.refresh, "c1").is_none(),
            "a replayed refresh token is refused"
        );
        assert!(
            vault.lock().tokens.iter().all(|token| token.family != "f1"),
            "and the whole family dies with it"
        );
        assert!(
            vault.refresh(&second.refresh, "c1").is_none(),
            "including the replacement the thief never saw"
        );
    }
}
