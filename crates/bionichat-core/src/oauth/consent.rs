//! The consent page a client opens to approve a grant.
//!
//! Served to a browser, so nothing here comes from Rune: the palette is copied
//! from the app's theme (`themes/opencode/assets/theme.json`, the `v2-*`
//! tokens) and pinned by a parity test in the app crate. The page follows
//! `prefers-color-scheme`: the owner may be on a light desktop, and a white
//! flash between the app and this page reads as a different program.

use super::http::Requested;
use crate::oauth::{ALL_SCOPES, Scope};

// One source of truth for the two palettes. Every hex below appears in the
// stylesheet exactly once, through these constants; the test below refuses a
// stray literal.
const DARK_PAGE: &str = "#161616";
const DARK_CARD: &str = "#242424";
const DARK_INK: &str = "#fafafa";
const DARK_MUTED: &str = "#aeaeae";
const DARK_FAINT: &str = "#808080";
const DARK_PRIMARY: &str = "#dbdbdb";
const DARK_PRIMARY_INK: &str = "#161616";
const LIGHT_PAGE: &str = "#ffffff";
const LIGHT_CARD: &str = "#fafafa";
const LIGHT_INK: &str = "#161616";
const LIGHT_MUTED: &str = "#5c5c5c";
const LIGHT_FAINT: &str = "#808080";
const LIGHT_PRIMARY: &str = "#242424";
const LIGHT_PRIMARY_INK: &str = "#ffffff";
const DARK_ACCENT: &str = "#a2bcff";
const LIGHT_ACCENT: &str = "#3b5cf6";

/// Every hex the page may contain. A parity test in `crates/bionichat`
/// compares these to the app theme, so a theme bump that skips this file fails
/// the gate instead of shipping two different darks.
pub(crate) const PALETTE: [&str; 16] = [
    DARK_PAGE,
    DARK_CARD,
    DARK_INK,
    DARK_MUTED,
    DARK_FAINT,
    DARK_PRIMARY,
    DARK_PRIMARY_INK,
    LIGHT_PAGE,
    LIGHT_CARD,
    LIGHT_INK,
    LIGHT_MUTED,
    LIGHT_FAINT,
    LIGHT_PRIMARY,
    LIGHT_PRIMARY_INK,
    DARK_ACCENT,
    LIGHT_ACCENT,
];

/// The stylesheet, with both palettes as custom properties.
fn stylesheet() -> String {
    format!(
        r#":root {{
  --page: {light_page}; --card: {light_card}; --ink: {light_ink};
  --muted: {light_muted}; --faint: {light_faint};
  --primary: {light_primary}; --primary-ink: {light_primary_ink};
  --accent: {light_accent};
}}
@media (prefers-color-scheme: dark) {{
  :root {{
    --page: {dark_page}; --card: {dark_card}; --ink: {dark_ink};
    --muted: {dark_muted}; --faint: {dark_faint};
    --primary: {dark_primary}; --primary-ink: {dark_primary_ink};
    --accent: {dark_accent};
  }}
}}
* {{ box-sizing: border-box; }}
body {{
  margin: 0; min-height: 100vh; display: grid; place-items: center;
  background: var(--page); color: var(--ink); padding: 24px;
  font: 15px/1.5 -apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, sans-serif;
  -webkit-font-smoothing: antialiased;
}}
main {{
  width: 100%; max-width: 30rem; background: var(--card);
  border: 1px solid color-mix(in srgb, var(--ink) 10%, transparent);
  border-radius: 12px; padding: 28px;
}}
.brand {{ display: flex; align-items: center; gap: 8px; margin-bottom: 20px; }}
.dot {{ width: 8px; height: 8px; border-radius: 4px; background: var(--accent); }}
.brand span {{ font-size: 12px; letter-spacing: .08em; text-transform: uppercase; color: var(--muted); }}
h1 {{ font-size: 20px; line-height: 1.3; margin: 0 0 8px; font-weight: 600; letter-spacing: -0.01em; }}
h1 b {{ color: var(--ink); }}
p.lead {{ margin: 0 0 20px; color: var(--muted); }}
.scope {{
  display: flex; gap: 12px; align-items: flex-start; padding: 12px;
  border: 1px solid color-mix(in srgb, var(--ink) 8%, transparent);
  border-radius: 8px; margin-bottom: 8px; cursor: pointer; min-height: 44px;
}}
.scope:hover {{ border-color: color-mix(in srgb, var(--ink) 20%, transparent); }}
.scope input {{ width: 16px; height: 16px; margin: 3px 0 0; accent-color: var(--accent); flex: none; }}
.scope b {{ display: block; font-weight: 500; }}
.scope small {{ display: block; color: var(--muted); font-size: 13px; }}
.actions {{ display: flex; gap: 8px; justify-content: flex-end; margin-top: 24px; }}
button {{
  font: inherit; font-weight: 500; padding: 9px 16px; min-height: 40px;
  border-radius: 8px; cursor: pointer;
}}
button.allow {{
  background: var(--primary); color: var(--primary-ink); border: 1px solid var(--primary);
}}
button.deny {{
  background: transparent; color: var(--ink);
  border: 1px solid color-mix(in srgb, var(--ink) 20%, transparent);
}}
button:focus-visible {{ outline: 2px solid var(--accent); outline-offset: 2px; }}
footer {{ margin-top: 20px; color: var(--faint); font-size: 12px; }}
"#,
        light_page = LIGHT_PAGE,
        light_card = LIGHT_CARD,
        light_ink = LIGHT_INK,
        light_muted = LIGHT_MUTED,
        light_faint = LIGHT_FAINT,
        light_primary = LIGHT_PRIMARY,
        light_primary_ink = LIGHT_PRIMARY_INK,
        light_accent = LIGHT_ACCENT,
        dark_page = DARK_PAGE,
        dark_card = DARK_CARD,
        dark_ink = DARK_INK,
        dark_muted = DARK_MUTED,
        dark_faint = DARK_FAINT,
        dark_primary = DARK_PRIMARY,
        dark_primary_ink = DARK_PRIMARY_INK,
        dark_accent = DARK_ACCENT,
    )
}

pub fn page(requested: &Requested, requested_scope: &str) -> String {
    // The parity test in the app crate reads this; the assertion keeps it from
    // being dead code in a build that only serves the page.
    debug_assert_eq!(PALETTE.len(), 16, "the palettes are pinned by count");
    let name = escape(&requested.client_name);
    let scopes = ALL_SCOPES
        .iter()
        .map(|scope| {
            let (field, label, blurb) = match scope {
                Scope::List => ("scope_list", "List tools", "See which tools exist and ping the hub."),
                Scope::Read => (
                    "scope_read",
                    "Read files and run read-only tools",
                    "Look at this machine. Cannot change anything.",
                ),
                Scope::Write => (
                    "scope_write",
                    "Change this machine",
                    "Write files and run commands. This is full control.",
                ),
            };
            let checked = if requested.scopes.contains(scope) {
                " checked"
            } else {
                ""
            };
            format!(
                r#"<label class="scope"><input type="checkbox" name="{field}" value="on"{checked}><span><b>{label}</b><small>{blurb}</small></span></label>"#
            )
        })
        .collect::<Vec<_>>()
        .join("\n      ");
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex">
<title>Approve {name} — Bionichat</title>
{style}
</style>
</head>
<body>
<main>
  <div class="brand"><span class="dot"></span><span>Bionichat</span></div>
  <h1><b>{name}</b> is asking to use tools on this computer.</h1>
  <p class="lead">Approving issues a token that lasts until you revoke it in Settings → Connection.</p>
  <form method="post" action="/authorize">
      <input type="hidden" name="response_type" value="code">
      <input type="hidden" name="client_id" value="{client_id}">
      <input type="hidden" name="redirect_uri" value="{redirect_uri}">
      <input type="hidden" name="code_challenge" value="{challenge}">
      <input type="hidden" name="code_challenge_method" value="S256">
      <input type="hidden" name="state" value="{state}">
      <input type="hidden" name="scope" value="{scope}">
      {scopes}
      <div class="actions">
        <button type="submit" class="deny" name="decision" value="deny">Deny</button>
        <button type="submit" class="allow" name="decision" value="allow">Approve</button>
      </div>
  </form>
  <footer>Only approve a client you started. The page stays on this machine; nothing is sent anywhere else.</footer>
</main>
</body>
</html>
"#,
        name = name,
        client_id = escape(&requested.client_id),
        redirect_uri = escape(&requested.redirect_uri),
        challenge = escape(&requested.challenge),
        state = escape(&requested.state),
        scope = escape(requested_scope),
        scopes = scopes,
        style = stylesheet(),
    )
}

pub(crate) fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_covers_markup() {
        assert_eq!(
            escape("<script>\"x\"&</script>"),
            "&lt;script&gt;&quot;x&quot;&amp;&lt;/script&gt;"
        );
    }

    #[test]
    fn every_hex_in_the_page_is_a_palette_constant() {
        let html = page(
            &Requested {
                client_name: "ChatGPT".into(),
                client_id: "c1".into(),
                redirect_uri: "https://example.com/cb".into(),
                challenge: "challenge".into(),
                state: "s".into(),
                scopes: vec![Scope::List, Scope::Read, Scope::Write],
            },
            "mcp:list mcp:call:read mcp:call:write",
        );
        let mut seen = 0;
        for token in html.split(['"', ';', ':', ' ']).filter(|t| t.starts_with('#')) {
            assert!(
                PALETTE.contains(&token.trim()),
                "`{token}` is not a palette constant"
            );
            seen += 1;
        }
        assert!(seen >= 10, "the palettes must actually be in the page: {seen}");
    }

    #[test]
    fn the_dark_scheme_is_offered() {
        let html = page(
            &Requested {
                client_name: "x".into(),
                client_id: "c".into(),
                redirect_uri: "https://e.com/cb".into(),
                challenge: "ch".into(),
                state: "s".into(),
                scopes: vec![Scope::List],
            },
            "mcp:list",
        );
        assert!(html.contains("prefers-color-scheme: dark"));
        assert!(html.contains("Approve") && html.contains("Deny"));
    }
}
