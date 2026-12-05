//! The left column: the app's own header, the two views, one row per session.
//!
//! The header carries the app's mark and name, nothing else: the fold control
//! lives in the pane's band, so it never moves when the column folds.
//! A row is OpenCode's: the client's logo, the session's name, then the live
//! action. Right-click opens the session menu, which can hide; the trash that
//! appears on hover asks for confirmation before it deletes the visit.

use rune::{El, Icon, Tx, col, icon, row, text};
use rune_kit::shell::{RowStatus, Sidebar, SidebarRow, SidebarSection};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit};
use rune_theme_opencode as theme;

use crate::state::{
    State, TITLEBAR, View, open_session, session_busy, session_title, session_unread,
};

static CLAUDE: Icon = Icon {
    name: "claude",
    view: 24.0,
    body: r#"<path d="m4.7144 15.9555 4.7174-2.6471.079-.2307-.079-.1275h-.2307l-.7893-.0486-2.6956-.0729-2.3375-.0971-2.2646-.1214-.5707-.1215-.5343-.7042.0546-.3522.4797-.3218.686.0608 1.5179.1032 2.2767.1578 1.6514.0972 2.4468.255h.3886l.0546-.1579-.1336-.0971-.1032-.0972L6.973 9.8356l-2.55-1.6879-1.3356-.9714-.7225-.4918-.3643-.4614-.1578-1.0078.6557-.7225.8803.0607.2246.0607.8925.686 1.9064 1.4754 2.4893 1.8336.3643.3035.1457-.1032.0182-.0728-.164-.2733-1.3539-2.4467-1.445-2.4893-.6435-1.032-.17-.6194c-.0607-.255-.1032-.4674-.1032-.7285L6.287.1335 6.6997 0l.9957.1336.419.3642.6192 1.4147 1.0018 2.2282 1.5543 3.0296.4553.8985.2429.8318.091.255h.1579v-.1457l.1275-1.706.2368-2.0947.2307-2.6957.0789-.7589.3764-.9107.7468-.4918.5828.2793.4797.686-.0668.4433-.2853 1.8517-.5586 2.9021-.3643 1.9429h.2125l.2429-.2429.9835-1.3053 1.6514-2.0643.7286-.8196.85-.9046.5464-.4311h1.0321l.759 1.1293-.34 1.1657-1.0625 1.3478-.8804 1.1414-1.2628 1.7-.7893 1.36.0729.1093.1882-.0183 2.8535-.607 1.5421-.2794 1.8396-.3157.8318.3886.091.3946-.3278.8075-1.967.4857-2.3072.4614-3.4364.8136-.0425.0304.0486.0607 1.5482.1457.6618.0364h1.621l3.0175.2247.7892.522.4736.6376-.079.4857-1.2142.6193-1.6393-.3886-3.825-.9107-1.3113-.3279h-.1822v.1093l1.0929 1.0686 2.0035 1.8092 2.5075 2.3314.1275.5768-.3218.4554-.34-.0486-2.2039-1.6575-.85-.7468-1.9246-1.621h-.1275v.17l.4432.6496 2.3436 3.5214.1214 1.0807-.17.3521-.6071.2125-.6679-.1214-1.3721-1.9246L14.38 17.959l-1.1414-1.9428-.1397.079-.674 7.2552-.3156.3703-.7286.2793-.6071-.4614-.3218-.7468.3218-1.4753.3886-1.9246.3157-1.53.2853-1.9004.17-.6314-.0121-.0425-.1397.0182-1.4328 1.9672-2.1796 2.9446-1.7243 1.8456-.4128.164-.7164-.3704.0667-.6618.4008-.5889 2.386-3.0357 1.4389-1.882.929-1.0868-.0062-.1579h-.0546l-6.3385 4.1164-1.1293.1457-.4857-.4554.0608-.7467.2307-.2429 1.9064-1.3114Z"/>"#,
};

static OPENAI: Icon = Icon {
    name: "openai",
    view: 24.0,
    body: r#"<path d="M22.2819 9.8211a5.9847 5.9847 0 0 0-.5157-4.9108 6.0462 6.0462 0 0 0-6.5098-2.9A6.0651 6.0651 0 0 0 4.9807 4.1818a5.9847 5.9847 0 0 0-3.9977 2.9 6.0462 6.0462 0 0 0 .7427 7.0966 5.98 5.98 0 0 0 .511 4.9107 6.051 6.051 0 0 0 6.5146 2.9001A5.9847 5.9847 0 0 0 13.2599 24a6.0557 6.0557 0 0 0 5.7718-4.2058 5.9894 5.9894 0 0 0 3.9977-2.9001 6.0557 6.0557 0 0 0-.7475-7.0729zm-9.022 12.6081a4.4755 4.4755 0 0 1-2.8764-1.0408l.1419-.0804 4.7783-2.7582a.7948.7948 0 0 0 .3927-.6813v-6.7369l2.02 1.1686a.071.071 0 0 1 .038.052v5.5826a4.504 4.504 0 0 1-4.4945 4.4944zm-9.6607-4.1254a4.4708 4.4708 0 0 1-.5346-3.0137l.142.0852 4.783 2.7582a.7712.7712 0 0 0 .7806 0l5.8428-3.3685v2.3324a.0804.0804 0 0 1-.0332.0615L9.74 19.9502a4.4992 4.4992 0 0 1-6.1408-1.6464zM2.3408 7.8956a4.485 4.485 0 0 1 2.3655-1.9728V11.6a.7664.7664 0 0 0 .3879.6765l5.8144 3.3543-2.0201 1.1685a.0757.0757 0 0 1-.071 0l-4.8303-2.7865A4.504 4.504 0 0 1 2.3408 7.872zm16.5963 3.8558L13.1038 8.364 15.1192 7.2a.0757.0757 0 0 1 .071 0l4.8303 2.7913a4.4944 4.4944 0 0 1-.6765 8.1042v-5.6772a.79.79 0 0 0-.407-.667zm2.0107-3.0231l-.142-.0852-4.7735-2.7818a.7759.7759 0 0 0-.7854 0L9.409 9.2297V6.8974a.0662.0662 0 0 1 .0284-.0615l4.8303-2.7866a4.4992 4.4992 0 0 1 6.6802 4.66zM8.3065 12.863l-2.02-1.1638a.0804.0804 0 0 1-.038-.0567V6.0742a4.4992 4.4992 0 0 1 7.3757-3.4537l-.142.0805L8.704 5.459a.7948.7948 0 0 0-.3927.6813zm1.0976-2.3654l2.602-1.4998 2.6069 1.4998v2.9994l-2.5974 1.4997-2.6067-1.4997Z"/>"#,
};

static GEMINI: Icon = Icon {
    name: "googlegemini",
    view: 24.0,
    body: r#"<path d="M11.04 19.32Q12 21.51 12 24q0-2.49.93-4.68.96-2.19 2.58-3.81t3.81-2.55Q21.51 12 24 12q-2.49 0-4.68-.93a12.3 12.3 0 0 1-3.81-2.58 12.3 12.3 0 0 1-2.58-3.81Q12 2.49 12 0q0 2.49-.96 4.68-.93 2.19-2.55 3.81a12.3 12.3 0 0 1-3.81 2.58Q2.49 12 0 12q2.49 0 4.68.96 2.19.93 3.81 2.55t2.55 3.81"/>"#,
};

static OPENCODE: Icon = Icon {
    name: "opencode",
    view: 24.0,
    body: r#"<path d="M22 24H2V0h20zM17 4.8H7v14.4h10z"/>"#,
};

/// The app's own mark, the bars from `assets/logo/bionichat-master.svg` with
/// its plate dropped: the header says whose window this is, not which client.
static LOGO: Icon = Icon {
    name: "bionichat",
    view: 256.0,
    body: r#"<g fill="currentColor"><path d="M 133 45 L 65 45 L 45 65 L 45 133 L 51.5 139.5 L 72 119 L 72 75 L 75 72 L 119 72 L 139.5 51.5 Z"/><path d="M 197.5 45 L 160 45 L 45 160 L 45 197.5 Z"/><path d="M 58.5 211 L 96 211 L 211 96 L 211 58.5 Z"/><path d="M 123 211 L 191 211 L 211 191 L 211 123 L 204.5 116.5 L 184 137 L 184 181 L 181 184 L 137 184 L 116.5 204.5 Z"/></g>"#,
};

/// The client sends its own name in `initialize.clientInfo`; the logo is the
/// only session identity shown in the row. Unknown clients get no fake icon.
fn client_icon(client: &str) -> Option<&'static Icon> {
    let name = client.to_ascii_lowercase();
    if name.contains("claude") || name.contains("anthropic") {
        Some(&CLAUDE)
    } else if name.contains("gemini") {
        Some(&GEMINI)
    } else if name.contains("chatgpt") || name.contains("openai") || name.contains("gpt") {
        Some(&OPENAI)
    } else if name.contains("opencode") {
        Some(&OPENCODE)
    } else {
        None
    }
}

/// One session row. Its name is the first command/path; the subtitle is the
/// live action. Click opens its calls; right-click opens the session menu; the
/// trash that appears on hover asks for confirmation, then deletes. Hiding now
/// lives in the right-click menu, so no stray click can make a row vanish.
///
/// The trash is a 24 pt `IconButton` in the row's trailing slot rather than
/// `SidebarRow::on_close`, whose slot is 20 pt: this app's target floor is
/// 24 pt (WCAG 2.5.8), and a control that misses it fails `ergonomics`.
fn session_row(s: &State, visit: &bionichat_core::ChatSession, k: &Kit) -> El {
    let title = session_title(visit);
    let sid = visit.sid.clone();
    let close_sid = visit.sid.clone();
    let focused = s.focused.as_deref() == Some(visit.sid.as_str());
    let menu_sid = visit.sid.clone();
    let mut row = SidebarRow::new(title)
        .height(28.0)
        .depth(1)
        .selected(focused)
        .on_select(move |s: &mut State, _: &mut Tx| open_session(s, sid.clone()))
        .trailing(
            IconButton::new(&theme::icons::TRASH)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Regular)
                .label("Delete session")
                .on_press(move |s: &mut State| {
                    s.delete_confirm = Some(close_sid.clone());
                })
                .build(k)
                // Revealed by the row's hover, like the kit's own trailing slot.
                .group_opacity(0.0, 1.0)
                .focusable(false),
        );
    if session_busy(s, &visit.sid) {
        row = row.status(RowStatus::Busy);
    } else if session_unread(s, &visit.sid) {
        row = row.status(RowStatus::Unread);
    }
    if let Some(logo) = client_icon(&visit.client) {
        row = row.icon(logo);
    }
    row.build(k).on_secondary_press(move |s: &mut State, p, _| {
        s.menu = Some((menu_sid.clone(), p));
    })
}

/// Sessions are nested under their project, like OpenCode's source list. The
/// group wears the project folder's name, not the whole absolute path. Empty
/// projects stay out of the sidebar; the Projects view lists them all.
/// Hidden visits stay out of the list until Settings restores them.
fn session_rows(s: &State, k: &Kit) -> Vec<El> {
    let mut rows = Vec::new();
    // One client at a time, when the user asked for it from a grant row: the
    // question "what did this client do" is a list, not a filter box.
    let only = s.client_filter.as_ref().map(|(client_id, _)| client_id.as_str());
    if let Some((_, name)) = &s.client_filter {
        rows.push(
            SidebarRow::new(format!("Only: {name}"))
                .height(28.0)
                .on_select(|s: &mut State, _: &mut Tx| s.client_filter = None)
                .trailing(
                    IconButton::new(&theme::icons::CLOSE)
                        .variant(IconButtonVariant::GhostMuted)
                        .control_size(ControlSize::Regular)
                        .label("Show every session")
                        .on_press(|s: &mut State| s.client_filter = None)
                        .build(k)
                        .focusable(false),
                )
                .build(k),
        );
    }
    let mut groups: Vec<(Option<&str>, Vec<&bionichat_core::ChatSession>)> = Vec::new();
    for visit in s.visits.iter().filter(|visit| !visit.hidden).filter(|visit| {
        only.is_none_or(|client_id| visit.grant_client.as_deref() == Some(client_id))
    }) {
        let project = visit.project.as_deref();
        if let Some((_, visits)) = groups.iter_mut().find(|(name, _)| *name == project) {
            visits.push(visit);
        } else {
            groups.push((project, vec![visit]));
        }
    }
    groups.sort_by_key(|(project, _)| project.is_some());
    for (project, visits) in groups {
        let label = project
            .map(bionichat_core::Hub::project_label)
            .unwrap_or_else(|| "No project".to_string());
        rows.push(
            SidebarRow::new(label)
                .icon(&theme::icons::FOLDER)
                .height(28.0)
                .select_only()
                .build(k),
        );
        for visit in visits {
            rows.push(session_row(s, visit, k));
        }
    }
    rows
}

pub(crate) fn nav(s: &State, k: &Kit) -> El {
    let item = |view: View, name: &'static str, glyph: &'static Icon| {
        SidebarRow::new(name)
            .icon(glyph)
            .height(32.0)
            .selected(s.view == view)
            .on_select(move |s: &mut State, _: &mut Tx| s.view = view)
            .build(k)
    };

    Sidebar::new()
        .child(
            row()
                .w_full()
                .h(TITLEBAR)
                .px(10.0)
                .gap(8.0)
                .center_y()
                .window_drag()
                .child(
                    icon(&LOGO, 18.0)
                        .color(k.c.text_base)
                        .role("img")
                        .label("bionichat logo"),
                )
                .child(text("bionichat").font(k.ty.ui_medium).color(k.c.text_base)),
        )
        .child(
            col()
                .w_full()
                .px(8.0)
                .pt(2.0)
                .gap(1.0)
                .child(item(View::Projects, "Projects", &theme::icons::FOLDER))
                .child(item(
                    View::Settings,
                    "Settings",
                    &theme::icons::SETTINGS_GEAR,
                )),
        )
        .section(SidebarSection::new("Sessions").rows(session_rows(s, k)))
        .footer(
            row().w_full().px(8.0).py(6.0).child(
                text(env!("CARGO_PKG_VERSION"))
                    .font(k.ty.caption())
                    .color(k.c.text_faint),
            ),
        )
        .build(k)
}

#[cfg(test)]
mod tests {
    use super::client_icon;

    #[test]
    fn client_icon_logos_known_clients_and_leaves_anonymous_bare() {
        for client in ["Anthropic/Toolbox", "Gemini", "ChatGPT", "OpenCode"] {
            assert!(client_icon(client).is_some(), "{client} gets a logo");
        }
        assert!(client_icon("Anonymous").is_none(), "Anonymous has no logo");
    }
}
