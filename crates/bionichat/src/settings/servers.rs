//! Settings › Servers: every server in the registry, and a decision for each
//! tool it is known to have.
//!
//! The registry stays the only place a server is defined; this page reads it
//! through the hub and writes a decision back through the hub, so a change here
//! is a change to `registry.json` and nothing else. A tool is known because the
//! registry holds a decision for it, or because a client has asked the server
//! for its `tools/list` this run; a server with neither says so rather than
//! inventing names.

use rune::{El, col, row, text};
use rune_kit::{Button, ControlSize, Kit, TextInput};

use bionichat_core::Decision;

use super::tag;
use super::widgets::{self, BODY};
use crate::state::server_draft::{Mode, ServerDraft};
use crate::state::{HUB, ServerInfo, State};

/// The two decisions the window can carry out. The hub still understands Ask,
/// and an older `registry.json` may hold one, but there is no approval surface
/// in this window: an ask can only wait for a prompt that never appears.
const DECISIONS: [Decision; 2] = [Decision::Allow, Decision::Deny];
/// The same two, as the control draws them.
const LABELS: [&str; 2] = ["Allow", "Block"];

pub(crate) fn servers(s: &State, k: &Kit) -> El {
    if s.servers.is_empty() {
        return col()
            .key("servers-page")
            .w_full()
            .gap(16.0)
            .child(add_server(s, k))
            .child(widgets::section(
            k,
            "servers-section",
            "Servers",
            widgets::list(
                k,
                "servers-list",
                vec![
                    row().key("none").w_full().py(20.0).child(
                        text("No server is registered yet.")
                            .font(BODY)
                            .color(k.c.text_muted),
                    ),
                ],
            ),
        ));
    }
    let sections = s.servers.iter().fold(
        col().key("servers-sections").w_full().gap(24.0),
        |sections, info| sections.child(server(k, info)),
    );
    col()
        .key("servers-page")
        .w_full()
        .gap(16.0)
        .child(sections)
        .child(add_server(s, k))
        .child(
            text("Approval prompts are not built yet, so a call is either allowed or refused.")
                .key("servers-caption")
                .font(BODY)
                .color(k.c.text_muted)
                .wrap(),
        )
}

/// One server: its own row, then a row per tool. The server's row carries no
/// control: nothing on this page adds or removes a server.
fn server(k: &Kit, info: &ServerInfo) -> El {
    let spec = &info.spec;
    let mut rows = vec![server_row(k, info)];
    if info.tools.is_empty() {
        rows.push(
            row().key("no-tools").w_full().py(20.0).child(
                text("No tool list yet: it appears once a client has asked this server.")
                    .font(BODY)
                    .color(k.c.text_muted)
                    .wrap(),
            ),
        );
    }
    for (tool, decision) in &info.tools {
        rows.push(policy_row(k, &spec.name, tool, *decision));
    }
    widgets::section(
        k,
        &format!("servers-section-{}", spec.name),
        &spec.name,
        widgets::list(k, &format!("servers-list-{}", spec.name), rows),
    )
}

/// The server itself: its name, then its namespace, transport and whether it
/// ships with the app. Secrets are never drawn: the transport's label names a
/// command or a URL, never an environment value.
fn server_row(k: &Kit, info: &ServerInfo) -> El {
    let spec = &info.spec;
    let mut meta = row().key("meta").gap(8.0).center_y().child(
        tag(
            k,
            format!("{} · {}", spec.namespace(), spec.transport.label()),
        )
        .key("transport"),
    );
    if spec.builtin {
        meta = meta.child(tag(k, "built-in").key("builtin"));
    }
    if spec.autorestart {
        meta = meta.child(tag(k, "restarts itself").key("autorestart"));
    }
    let removable = !spec.builtin;
    let needs_rediscover = info.error.is_some() || info.tools.is_empty();
    let owner = spec.name.clone();
    col()
        .key(format!("server-{}", spec.name))
        .w_full()
        .py(20.0)
        .gap(8.0)
        .child(
            text(spec.name.clone())
                .key("title")
                .font(widgets::TITLE)
                .color(k.c.text_base),
        )
        .child(meta)
        .children(info.error.as_ref().map(|error| {
            row()
                .key("tools-error")
                .w_full()
                .py(4.0)
                .child(
                    text(format!("No tools listed: {error}"))
                        .font(BODY)
                        .color(k.c.danger.fg)
                        .wrap(),
                )
        }))
        .child(
            row()
                .key("server-actions")
                .w_full()
                .gap(8.0)
                .justify_end()
                // Only where it can change something: a server that listed its
                // tools has nothing to re-discover, and the button would read as
                // a required step.
                .children(needs_rediscover.then(|| {
                    Button::new("Re-discover")
                        .control_size(ControlSize::Regular)
                        .help("Ask this server for its tool list again")
                        .on_press(|_: &mut State| crate::state::refresh_tools())
                        .build(k)
                }))
                .children(removable.then(|| {
                    Button::new("Remove")
                        .control_size(ControlSize::Regular)
                        .on_press(move |_: &mut State| {
                            let Some(hub) = HUB.get() else {
                                return;
                            };
                            match hub.remove_server(&owner) {
                                Ok(()) => crate::state::refresh_tools(),
                                Err(error) => {
                                    eprintln!("bionichat: cannot remove a server: {error}")
                                }
                            }
                        })
                        .build(k)
                })),
        )
}

/// The add form: a name, a transport, and the field that transport needs.
fn add_server(s: &State, k: &Kit) -> El {
    let Some(draft) = &s.server_draft else {
        return add_closed(k);
    };
    let rows = add_rows(draft, k);
    widgets::section(
        k,
        "servers-add",
        "Add a server",
        widgets::list(k, "servers-add-list", rows),
    )
}

fn add_closed(k: &Kit) -> El {
    widgets::section(
        k,
        "servers-add",
        "Add a server",
        widgets::list(
            k,
            "servers-add-closed",
            vec![
                row()
                    .key("add-row")
                    .w_full()
                    .py(20.0)
                    .center_y()
                    .child(
                        text("A second MCP server shows its tools as `<name>_<tool>`.")
                            .font(BODY)
                            .color(k.c.text_muted)
                            .wrap(),
                    )
                    .child(rune::el().grow(1.0))
                    .child(
                        Button::new("Add server")
                            .control_size(ControlSize::Regular)
                            .on_press(|s: &mut State| {
                                s.server_draft = Some(ServerDraft::default());
                            })
                            .build(k),
                    ),
            ],
        ),
    )
}

fn add_rows(draft: &ServerDraft, k: &Kit) -> Vec<El> {
    let mut rows = vec![field(
        k,
        "add-name",
        "Name",
        TextInput::new(&draft.name)
            .width(None)
            .label("Server name")
            .placeholder("notes")
            .text_style(k.ty.ui.lh(24.0))
            .on_edit(|s: &mut State| {
                &mut s
                    .server_draft
                    .get_or_insert_with(ServerDraft::default)
                    .name
            })
            .build(k),
    )];
    rows.push(add_mode_row(k));
    rows.extend(add_transport_rows(draft, k));
    // The syntax answer while typing: this is what a missing comma looks like
    // before Add is pressed. A failed add keeps its own message until the text
    // changes, so a server-side refusal is not overwritten by "no problem".
    if let Some(error) = draft.live_error().or_else(|| draft.error.clone()) {
        rows.push(
            row().key("add-error").w_full().py(12.0).px(16.0).child(
                text(error)
                    .font(BODY)
                    .color(k.c.danger.fg)
                    .wrap(),
            ),
        );
    }
    rows.push(add_actions(k));
    rows
}

fn add_mode_row(k: &Kit) -> El {
    row()
        .key("add-mode")
        .w_full()
        .py(12.0)
        .gap(8.0)
        .center_y()
        .child(
            Button::new("Command")
                .control_size(ControlSize::Regular)
                .on_press(|s: &mut State| {
                    if let Some(draft) = &mut s.server_draft {
                        draft.mode = Mode::Stdio;
                    }
                })
                .build(k),
        )
        .child(
            Button::new("URL")
                .control_size(ControlSize::Regular)
                .on_press(|s: &mut State| {
                    if let Some(draft) = &mut s.server_draft {
                        draft.mode = Mode::Http;
                    }
                })
                .build(k),
        )
        .child(
            Button::new("Paste JSON")
                .control_size(ControlSize::Regular)
                .help("A map of servers, with or without the `mcpServers` wrapper")
                .on_press(|s: &mut State| {
                    if let Some(draft) = &mut s.server_draft {
                        draft.mode = Mode::Paste;
                    }
                })
                .build(k),
        )
}

fn add_transport_rows(draft: &ServerDraft, k: &Kit) -> Vec<El> {
    match draft.mode {
        Mode::Paste => paste_rows(draft, k),
        Mode::Stdio => stdio_rows(draft, k),
        Mode::Http => http_rows(draft, k),
    }
}

fn paste_rows(draft: &ServerDraft, k: &Kit) -> Vec<El> {
    vec![
        field(
            k,
            "add-paste",
            "Servers (paste the map, no wrapper needed)",
            TextInput::new(&draft.paste)
                .width(None)
                .label("mcpServers JSON")
                .placeholder(r#"{"notes":{"command":"npx","args":["-y","notes-mcp"]}}"#)
                .text_style(k.ty.ui.lh(24.0))
                .on_edit(|s: &mut State| {
                    &mut s
                        .server_draft
                        .get_or_insert_with(ServerDraft::default)
                        .paste
                })
                .build(k),
        ),
        row()
            .key("add-example")
            .w_full()
            .px(16.0)
            .pb(8.0)
            .child(
                Button::new("Use example")
                    .control_size(ControlSize::Regular)
                    .help("Fill the box with a config to edit")
                    .on_press(|s: &mut State| {
                        if let Some(draft) = &mut s.server_draft {
                            draft.paste = rune::TextEdit::new(
                                r#"{"notes":{"command":"npx","args":["-y","notes-mcp"]}}"#,
                            );
                        }
                    })
                    .build(k),
            ),
    ]
}

fn stdio_rows(draft: &ServerDraft, k: &Kit) -> Vec<El> {
    vec![
        field(
            k,
            "add-command",
            "Command",
            TextInput::new(&draft.command)
                .width(None)
                .label("Command")
                .placeholder("npx")
                .text_style(k.ty.ui.lh(24.0))
                .on_edit(|s: &mut State| {
                    &mut s
                        .server_draft
                        .get_or_insert_with(ServerDraft::default)
                        .command
                })
                .build(k),
        ),
        field(
            k,
            "add-args",
            "Arguments (JSON array)",
            TextInput::new(&draft.args)
                .width(None)
                .label("Arguments")
                .placeholder(r#"["-y","pkg"]"#)
                .text_style(k.ty.ui.lh(24.0))
                .on_edit(|s: &mut State| {
                    &mut s
                        .server_draft
                        .get_or_insert_with(ServerDraft::default)
                        .args
                })
                .build(k),
        ),
    ]
}

fn http_rows(draft: &ServerDraft, k: &Kit) -> Vec<El> {
    vec![
        field(
            k,
            "add-url",
            "URL",
            TextInput::new(&draft.url)
                .width(None)
                .label("Server URL")
                .placeholder("https://example.com/mcp")
                .text_style(k.ty.ui.lh(24.0))
                .on_edit(|s: &mut State| {
                    &mut s
                        .server_draft
                        .get_or_insert_with(ServerDraft::default)
                        .url
                })
                .build(k),
        ),
        field(
            k,
            "add-headers",
            "Headers (JSON object)",
            TextInput::new(&draft.headers)
                .width(None)
                .label("Headers")
                .placeholder(r#"{"Authorization":"Bearer ..."}"#)
                .text_style(k.ty.ui.lh(24.0))
                .on_edit(|s: &mut State| {
                    &mut s
                        .server_draft
                        .get_or_insert_with(ServerDraft::default)
                        .headers
                })
                .build(k),
        ),
    ]
}

fn add_actions(k: &Kit) -> El {
    row()
        .key("add-actions")
        .w_full()
        .py(12.0)
        .px(16.0)
        .gap(8.0)
        .justify_end()
        .child(
            Button::new("Cancel")
                .control_size(ControlSize::Regular)
                .on_press(|s: &mut State| s.server_draft = None)
                .build(k),
        )
        .child(
            Button::new("Add")
                .control_size(ControlSize::Regular)
                .on_press(|s: &mut State| {
                    let Some(hub) = HUB.get() else {
                        return;
                    };
                    let Some(draft) = &s.server_draft else {
                        return;
                    };
                    let outcome = if draft.mode == Mode::Paste {
                        draft.paste_specs().and_then(|specs| {
                            for spec in specs {
                                hub.add_server(spec)?;
                            }
                            Ok(())
                        })
                    } else {
                        draft.build().and_then(|spec| hub.add_server(spec))
                    };
                    match outcome {
                        Ok(()) => {
                            s.server_draft = None;
                            crate::state::refresh_tools();
                        }
                        Err(error) => {
                            if let Some(draft) = &mut s.server_draft {
                                draft.error = Some(error);
                            }
                        }
                    }
                })
                .build(k),
        )
}

/// One labelled field, in the page's own row rhythm.
fn field(k: &Kit, key: &str, title: &str, control: El) -> El {
    col()
        .key(key)
        .w_full()
        .py(12.0)
        .px(16.0)
        .gap(6.0)
        .child(text(title.to_string()).font(BODY).color(k.c.text_muted))
        .child(control)
}

/// One tool's row: the name a client calls it, and the decision in force. A
/// press writes the decision into `registry.json`; the next poll redraws from
/// the file, so the control never drifts from the stored policy — except that
/// an Ask, which this window cannot carry out, can only read as Block.
fn policy_row(k: &Kit, server: &str, tool: &str, decision: Decision) -> El {
    // Only Allow has a stop of its own. An Ask left by an older build keeps
    // its stored value (`prepare` never overwrites it), but this page cannot
    // carry one out, and a call it judges is refused — so it reads Block.
    let at = usize::from(decision != Decision::Allow);
    let owner = server.to_string();
    let named = tool.to_string();
    widgets::setting(
        k,
        &format!("policy-{server}-{tool}"),
        tool,
        "",
        widgets::segmented(
            k,
            &format!("{tool} decision"),
            &LABELS,
            at,
            move |_s: &mut State, i: usize| {
                let Some(hub) = HUB.get() else {
                    return;
                };
                let decision = DECISIONS[i.min(DECISIONS.len() - 1)];
                if let Err(error) = hub.set_policy(&owner, &named, decision) {
                    eprintln!("bionichat: cannot set {owner}__{named}: {error}");
                }
            },
        ),
    )
}
