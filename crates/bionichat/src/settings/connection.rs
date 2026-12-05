//! Settings › Connection: the public link, the OAuth grants behind it, and the
//! sessions the user hid.
//!
//! The link is a credential for this machine, so it lives here rather than on
//! the main pane, which is a place other people see over a shoulder. The OAuth
//! card is the kill switch and the per-grant list: one row per client, each
//! with the scope it holds and when it was last used.

use rune::{El, TextStyle, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, TextInput, scrim};

use super::widgets::{self, BODY};
use super::{tag, value};
use crate::state::{HUB, RenameDraft, State, copy_url, session_title};

pub(crate) fn connection(s: &State, k: &Kit) -> El {
    col()
        .key("connection-sections")
        .w_full()
        .gap(24.0)
        .child(public_link(s, k))
        .child(oauth(s, k))
        .children(hidden_sessions(s, k))
}

/// Where this machine answers, and how many sessions are live. The credential
/// itself is the next card's business: `link.rs` owns the secret, the Reveal and
/// the one control that replaces it.
fn public_link(s: &State, k: &Kit) -> El {
    let address = match &s.link {
        Some(host) => row()
            .gap(8.0)
            .center_y()
            .child(el().size(8.0, 8.0).radius(4.0).fill(k.c.success.icon))
            .child(value(k, host.clone())),
        None => row()
            .gap(8.0)
            .center_y()
            .child(el().size(8.0, 8.0).radius(4.0).fill(k.c.text_faint))
            .child(tag(k, "off")),
    };
    // The URL a client pastes: the bare `/mcp` endpoint, not the old
    // path-secret route. Copy is dead while no public base is up.
    let url = copy_url(s.link.as_deref());
    let copy = url.clone();
    let copy_button = Button::new("Copy")
        .control_size(ControlSize::Regular)
        .disabled(url.is_none())
        .help("Copy the MCP URL")
        .on_press_tx(move |_: &mut State, tx: &mut rune::Tx| {
            if let Some(url) = &copy {
                tx.copy(url.clone());
            }
        })
        .build(k);
    // Start and stop, in place. The label says what the press will do, so the
    // row reads as a switch rather than a status: a link that is down is one
    // press from up, and one that is up is one press from gone.
    let toggle = Button::new(if s.link.is_some() { "Stop" } else { "Start" })
        .control_size(ControlSize::Regular)
        .on_press(|s: &mut State| {
            let on = s.link.is_none();
            s.tunnel_error = crate::state::set_tunnel(on).err();
        })
        .build(k);
    let address = row()
        .gap(8.0)
        .center_y()
        .child(address)
        .child(copy_button)
        .child(toggle);
    let mut rows = vec![widgets::setting(
        k,
        "address",
        "Address",
        "The public endpoint this machine answers on. Start and stop it here; the link below changes when it comes up.",
        address,
    )];
    if let Some(error) = &s.tunnel_error {
        rows.push(
            row().key("tunnel-error").w_full().py(20.0).child(
                text(format!("Link failed: {error}"))
                    .font(BODY)
                    .color(k.c.danger.fg)
                    .wrap(),
            ),
        );
    }
    rows.push(widgets::setting(k, "port", "Port", "", value(k, s.port.to_string())));
    rows.push(widgets::setting(
        k,
        "sessions",
        "Sessions",
        "",
        value(k, s.visits.len().to_string()),
    ));
    widgets::section(
        k,
        "connection-section",
        "Connection",
        widgets::list(k, "connection-list", rows),
    )
}

/// OAuth behind the public link: the enforcement switch, one kill-all, and one
/// row per live grant. Revoking here and revoking over RFC 7009 reach the same
/// store, so a click and a client call cannot disagree.
fn oauth(s: &State, k: &Kit) -> El {
    let mut rows = vec![
        widgets::setting(
            k,
            "require-auth",
            "Require OAuth on the public link",
            "Turning this on revokes every grant, so each client approves again. Turning it off revokes them too, and the address answers 404 until it is back on.",
            widgets::switch(
                k,
                "require-auth-switch",
                "Require OAuth on the public link",
                s.require_auth,
            )
            .on_press(|s: &mut State| {
                // Off is the destructive direction: it revokes every grant and
                // closes the address. Ask first; on is one press, because
                // re-approving is the whole recovery path.
                if s.require_auth {
                    s.oauth_off_confirm = true;
                    return;
                }
                let Some(hub) = HUB.get() else {
                    return;
                };
                if let Err(error) = hub.set_require_auth(true) {
                    eprintln!("bionichat: cannot change OAuth enforcement: {error}");
                }
            }),
        ),
        widgets::setting(
            k,
            "revoke-all",
            "Revoke all grants",
            "Every client must approve again. The address stays.",
            Button::new("Revoke all")
                .control_size(ControlSize::Regular)
                .on_press(|_: &mut State| {
                    let Some(hub) = HUB.get() else {
                        return;
                    };
                    if let Err(error) = hub.revoke_all_grants() {
                        eprintln!("bionichat: cannot revoke grants: {error}");
                    }
                })
                .build(k),
        ),
    ];
    if s.grants.is_empty() {
        rows.push(
            row().key("no-grants").w_full().py(20.0).child(
                text("No client has approved yet.")
                    .font(BODY)
                    .color(k.c.text_muted),
            ),
        );
    }
    for grant in &s.grants {
        rows.push(grant_row(k, grant));
    }
    widgets::section(
        k,
        "oauth-section",
        "OAuth",
        widgets::list(k, "oauth-list", rows),
    )
}

/// One live grant: who holds it, what it can do, when it last did it, and the
/// one control that ends it.
fn grant_row(k: &Kit, grant: &bionichat_core::oauth::GrantView) -> El {
    let family = grant.family.clone();
    let client_id = grant.client_id.clone();
    let name = grant.client.clone();
    let shown = grant.family.clone();
    let key: String = grant.family.chars().take(8).collect();
    let description = format!(
        "{} · since {} · last used {}",
        grant.scope_label(),
        grant.issued_label(),
        grant.last_used_label()
    );
    widgets::setting(
        k,
        &format!("grant-{key}"),
        &grant.client,
        &description,
        row()
            .gap(8.0)
            .center_y()
            .child(
                // Two connectors both call themselves "ChatGPT"; this is where
                // the user gives each one a name they can tell apart.
                Button::new("Rename")
                    .control_size(ControlSize::Regular)
                    .on_press({
                        let client_id = client_id.clone();
                        let name = name.clone();
                        move |s: &mut State| {
                            s.rename = Some(RenameDraft::new(client_id.clone(), &name));
                        }
                    })
                    .build(k),
            )
            .child(
                Button::new("Log")
                    .control_size(ControlSize::Regular)
                    .help("Show only this client's sessions")
                    .on_press({
                        let client_id = client_id.clone();
                        let name = name.clone();
                        move |s: &mut State| {
                            s.client_filter = Some((client_id.clone(), name.clone()));
                            s.focused = None;
                        }
                    })
                    .build(k),
            )
            .child(
                Button::new("Revoke")
                    .control_size(ControlSize::Regular)
                    .on_press(move |_: &mut State| {
                        let _ = &shown;
                        let Some(hub) = HUB.get() else {
                            return;
                        };
                        if let Err(error) = hub.revoke_grant(&family) {
                            eprintln!("bionichat: cannot revoke a grant: {error}");
                        }
                    })
                    .build(k),
            ),
    )
}

/// The rename dialog: one field, focused, Enter saves, Escape closes.
pub fn rename_dialog(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let Some(draft) = &s.rename else {
        return;
    };
    let dismiss = |s: &mut State| s.rename = None;
    layer.push(
        scrim("rename-scrim", dismiss)
            .fill(k.c.scrim)
            .token_motion(k.motion.overlay)
            .a11y_hidden(),
    );
    let title_font = TextStyle {
        size: 15.0,
        tracking: -0.13,
        ..k.ty.ui_medium
    }
    .lh(20.0);
    let panel = col()
        .key("rename-dialog")
        .role("dialog")
        .label("Rename client")
        .description("The name this client shows in Settings, the session list and the log.")
        .w_full()
        .max_w(480.0)
        .shrink()
        .min_h(0.0)
        .radius(k.radius.md)
        .fill(k.c.layer_01)
        .token_motion(k.motion.overlay)
        .child(
            col()
                .key("header")
                .w_full()
                .padding(16.0)
                .gap(10.0)
                .child(text("Rename client").font(title_font).color(k.c.text_base))
                .child(
                    TextInput::new(&draft.edit)
                        .width(None)
                        .label("Client name")
                        .placeholder("Work ChatGPT")
                        .text_style(k.ty.ui.lh(24.0))
                        .on_edit(|s: &mut State| {
                            &mut s
                                .rename
                                .get_or_insert_with(|| RenameDraft::new(String::new(), ""))
                                .edit
                        })
                        .on_submit(|s: &mut State, _| save_rename(s))
                        .build(k)
                        .autofocus(),
                )
                .child(
                    text("A rename keeps the client's tokens: nobody re-approves for a new label.")
                        .font(BODY)
                        .color(k.c.text_muted)
                        .wrap(),
                ),
        )
        .child(
            row()
                .key("actions")
                .w_full()
                .padding(16.0)
                .gap(8.0)
                .justify_end()
                .child(
                    Button::new("Cancel")
                        .control_size(ControlSize::Regular)
                        .on_press(|s: &mut State| s.rename = None)
                        .build(k),
                )
                .child(
                    Button::new("Save")
                        .control_size(ControlSize::Regular)
                        .on_press(|s: &mut State| save_rename(s))
                        .build(k),
                ),
        );
    layer.push(
        col()
            .key("rename-layer")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .padding(16.0)
            .center()
            .child(
                k.elevate(panel, &k.elevation.overlay)
                    .modal(true, dismiss)
                    .modal_click_outside(true),
            ),
    );
}

fn save_rename(s: &mut State) {
    let Some(draft) = s.rename.take() else {
        return;
    };
    let Some(hub) = HUB.get() else {
        return;
    };
    let name = draft.edit.text.clone();
    if let Err(error) = hub.rename_oauth_client(&draft.client_id, &name) {
        eprintln!("bionichat: cannot rename the client: {error}");
    }
}

/// The sessions the user hid, with a way back. Hiding never touched the visit
/// or its calls: the row is only out of the sidebar's list.
fn hidden_sessions(s: &State, k: &Kit) -> Option<El> {
    let hidden: Vec<&bionichat_core::ChatSession> =
        s.visits.iter().filter(|visit| visit.hidden).collect();
    if hidden.is_empty() {
        return None;
    }
    let mut rows = Vec::new();
    for visit in hidden {
        let sid = visit.sid.clone();
        let skip = visit.sid.chars().count().saturating_sub(6);
        let suffix: String = visit.sid.chars().skip(skip).collect();
        rows.push(
            row()
                .key(format!("hidden-{suffix}"))
                .w_full()
                .gap(8.0)
                .py(12.0)
                .center_y()
                .child(text(session_title(visit)).font(BODY).color(k.c.text_base))
                .child(
                    text(suffix)
                        .font(TextStyle::new(11.0, 400.0).mono().lh(16.0))
                        .color(k.c.text_muted),
                )
                .child(el().grow(1.0))
                .child(
                    Button::new("Restore")
                        .control_size(ControlSize::Regular)
                        .on_press(move |_: &mut State| {
                            if let Some(hub) = HUB.get() {
                                hub.set_session_hidden(&sid, false);
                            }
                        })
                        .build(k),
                ),
        );
    }
    Some(widgets::section(
        k,
        "hidden-section",
        "Hidden sessions",
        widgets::list(k, "hidden-list", rows),
    ))
}

/// The OFF transition, with what it costs spelled out.
///
/// On is a single press: re-approving every client is the recovery, and the
/// switch already says so. Off revokes every grant *and* closes the address
/// (`/mcp` answers 404 until it is back on), so it asks first — the same
/// composition as the delete confirmation, Cancel focused, destructive last.
pub fn oauth_off_confirm(k: &Kit, layer: &mut Vec<El>) {
    let dismiss = |s: &mut State| s.oauth_off_confirm = false;
    let title_font = TextStyle {
        size: 15.0,
        tracking: -0.13,
        ..k.ty.ui_medium
    }
    .lh(20.0);
    layer.push(
        scrim("oauth-off-scrim", dismiss)
            .fill(k.c.scrim)
            .token_motion(k.motion.overlay)
            .a11y_hidden(),
    );
    let panel = col()
        .key("oauth-off-dialog")
        .role("dialog")
        .label("Turn OAuth off?")
        .description(
            "Every grant is revoked, so each client must approve again. The address stops answering until you turn this back on; the older /s/<secret>/mcp link keeps working.",
        )
        .w_full()
        .max_w(480.0)
        .shrink()
        .min_h(0.0)
        .radius(k.radius.md)
        .fill(k.c.layer_01)
        .token_motion(k.motion.overlay)
        .child(
            col()
                .key("header")
                .w_full()
                .padding(16.0)
                .gap(6.0)
                .child(
                    text("Turn OAuth off?")
                        .font(title_font)
                        .color(k.c.text_base),
                )
                .child(
                    text("Every grant is revoked, so each client must approve again. The address stops answering until you turn this back on; the older /s/<secret>/mcp link keeps working.")
                        .font(BODY)
                        .color(k.c.text_muted)
                        .wrap(),
                ),
        )
        .child(
            row()
                .key("actions")
                .w_full()
                .padding(16.0)
                .gap(8.0)
                .justify_end()
                .child(
                    Button::new("Cancel")
                        .control_size(ControlSize::Regular)
                        .on_press(|s: &mut State| s.oauth_off_confirm = false)
                        .build(k)
                        .autofocus(),
                )
                .child(
                    Button::new("Turn OAuth off")
                        .variant(ButtonVariant::Danger)
                        .control_size(ControlSize::Regular)
                        .on_press(|s: &mut State| {
                            s.oauth_off_confirm = false;
                            let Some(hub) = HUB.get() else {
                                return;
                            };
                            if let Err(error) = hub.set_require_auth(false) {
                                eprintln!("bionichat: cannot change OAuth enforcement: {error}");
                            }
                        })
                        .build(k),
                ),
        );
    layer.push(
        col()
            .key("oauth-off-layer")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .padding(16.0)
            .center()
            .child(
                k.elevate(panel, &k.elevation.overlay)
                    .modal(true, dismiss)
                    .modal_click_outside(true),
            ),
    );
}
