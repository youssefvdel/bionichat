//! Projects: the folders the user added, and only those.
//!
//! `~/Projects` is a folder, not a project list. A folder becomes a project
//! when someone picks it here, and nothing is scanned to fill the list. The
//! picker is drawn by this app — no external dialog, so a desktop whose GTK
//! windows never map cannot leave Add folder doing nothing.

use std::path::Path;

use rune::{El, TextStyle, col, el, icon, row, text};
use rune_kit::{Button, ControlSize, Kit, TextInput, scrim};
use rune_theme_opencode as theme;

use crate::project_picker::{CAP, ProjectDraft};
use crate::state::{HUB, State};

fn count_label(count: usize) -> String {
    match count {
        0 => "none yet".to_string(),
        1 => "1 project".to_string(),
        other => format!("{other} projects"),
    }
}

/// Title, count, and the one control that opens the picker.
fn header(s: &State, k: &Kit) -> El {
    row()
        .key("projects-header")
        .w_full()
        .min_h(32.0)
        .gap(8.0)
        .center_y()
        .child(
            text("Projects")
                .font(TextStyle {
                    size: 15.0,
                    tracking: -0.13,
                    ..k.ty.ui_medium
                })
                .color(k.c.text_base),
        )
        .child(
            text(count_label(s.projects.len()))
                .font(k.ty.caption())
                .color(k.c.text_muted),
        )
        .child(el().grow(1.0))
        .child(
            Button::new("Add folder")
                .icon(&theme::icons::PLUS)
                .control_size(ControlSize::Regular)
                .help("Choose a folder to add as a project")
                .on_press(|s: &mut State| s.project_add = Some(ProjectDraft::open()))
                .build(k),
        )
}

/// The last add or migration failure the hub reported, on the surface rather
/// than in a log the user never opens.
fn error_card(message: &str, k: &Kit) -> El {
    row()
        .key("projects-error")
        .w_full()
        .gap(8.0)
        .padding(12.0)
        .radius(k.radius.md)
        .fill(k.c.layer_01)
        .items_start()
        .child(
            icon(&theme::icons::CIRCLE_BAN_SIGN, 16.0)
                .color(k.c.danger.icon)
                .mt(1.0),
        )
        .child(
            text(message.to_string())
                .font(k.ty.ui)
                .color(k.c.text_base)
                .wrap()
                .min_w(0.0)
                .grow(1.0),
        )
}

fn empty_card(k: &Kit) -> El {
    col()
        .key("projects-empty")
        .w_full()
        .gap(4.0)
        .padding(16.0)
        .radius(k.radius.lg)
        .fill(k.c.layer_01)
        .child(
            text("No projects yet. Add the folder you want the agent to work in.")
                .font(k.ty.ui)
                .color(k.c.text_base),
        )
        .child(
            text("Add folder opens the folder picker.")
                .font(k.ty.caption())
                .color(k.c.text_muted),
        )
}

/// One added project: what it is called, where it is, and the way back out.
/// Remove also moves its sessions to `No project`, so no session is left
/// pointing at a folder that stopped being a project.
fn project_row(index: usize, path: &str, k: &Kit) -> El {
    let target = path.to_string();
    let name = bionichat_core::Hub::project_label(path);
    row()
        .key(format!("project-{index}"))
        .w_full()
        .min_h(40.0)
        .gap(10.0)
        .center_y()
        .child(icon(&theme::icons::FOLDER, 16.0).color(k.c.text_muted))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(
                    text(name.clone())
                        .font(k.ty.ui)
                        .color(k.c.text_base)
                        .truncate(),
                )
                .child(
                    text(path.to_string())
                        .font(TextStyle::new(11.5, 400.0).mono().lh(16.0))
                        .color(k.c.text_muted)
                        .truncate()
                        .min_w(0.0),
                ),
        )
        .child(
            Button::new("Remove")
                .control_size(ControlSize::Regular)
                .help(format!("Remove {name} from the project list"))
                .on_press(move |_: &mut State| {
                    if let Some(hub) = HUB.get() {
                        hub.remove_project(&target);
                    }
                })
                .build(k),
        )
}

fn project_list(s: &State, k: &Kit) -> El {
    let mut card = col()
        .key("projects-list")
        .w_full()
        .gap(2.0)
        .padding(12.0)
        .radius(k.radius.lg)
        .fill(k.c.layer_01);
    for (index, path) in s.projects.iter().enumerate() {
        card = card.child(project_row(index, path, k));
    }
    card
}

/// The Projects view: the explicit list, its add control, and the last error.
pub(crate) fn projects(s: &State, k: &Kit) -> El {
    let mut body = col()
        .w(s.prefs.column())
        .grow(1.0)
        .min_h(0.0)
        .gap(12.0)
        .padding(24.0)
        .scroll(rune::ScrollSpec::default())
        .child(header(s, k));
    if let Some(error) = &s.project_error {
        body = body.child(error_card(error, k));
    }
    body.child(if s.projects.is_empty() {
        empty_card(k)
    } else {
        project_list(s, k)
    })
}

/// Commit the folder the field names. A rejected add keeps the dialog open
/// with the reason, so a failure can never look like a closed dialog.
fn commit(s: &mut State) {
    let Some(draft) = &mut s.project_add else {
        return;
    };
    if !draft.navigate() {
        return;
    }
    let path = draft.path.clone();
    let problem = match HUB.get() {
        Some(hub) => hub.add_project(path).err(),
        None => Some("the hub is not running, so nothing was added".to_string()),
    };
    match problem {
        Some(problem) => {
            if let Some(draft) = &mut s.project_add {
                draft.error = Some(problem);
            }
        }
        None => s.project_add = None,
    }
}

fn heading(k: &Kit) -> El {
    col()
        .key("header")
        .w_full()
        .gap(4.0)
        .padding(16.0)
        .child(
            text("Add a project folder")
                .font(
                    TextStyle {
                        size: 15.0,
                        tracking: -0.13,
                        ..k.ty.ui_medium
                    }
                    .lh(20.0),
                )
                .color(k.c.text_base),
        )
        .child(
            text("Only the folder you add becomes a project.")
                .font(k.ty.ui.lh(20.0))
                .color(k.c.text_muted),
        )
}

/// The path field and the two ways out of the current folder. The field is
/// the keyboard route: Enter navigates, Backspace edits, Escape closes.
fn path_row(draft: &ProjectDraft, k: &Kit) -> El {
    row()
        .key("path")
        .w_full()
        .gap(8.0)
        .px(16.0)
        .center_y()
        .child(
            TextInput::new(&draft.edit)
                .width(None)
                .label("Folder path")
                .placeholder("/home/…")
                // A 24 pt line makes the editor itself a 24 pt target: the
                // ergonomics bar measures the node the field exposes, not the
                // box around it.
                .text_style(k.ty.ui.lh(24.0))
                .on_edit(|s: &mut State| {
                    // A stray edit event after dismissal opens a fresh draft
                    // instead of panicking: the handler must never be fatal.
                    &mut s.project_add.get_or_insert_with(ProjectDraft::open).edit
                })
                .on_submit(|s: &mut State, _| {
                    if let Some(draft) = &mut s.project_add {
                        draft.navigate();
                    }
                })
                .build(k)
                .autofocus(),
        )
        .child(
            Button::new("Up")
                .control_size(ControlSize::Regular)
                .help("Go to the parent folder")
                .on_press(|s: &mut State| {
                    if let Some(draft) = &mut s.project_add {
                        draft.up();
                    }
                })
                .build(k),
        )
        .child(
            Button::new("Home")
                .control_size(ControlSize::Regular)
                .help("Go to your home folder")
                .on_press(|s: &mut State| {
                    if let Some(draft) = &mut s.project_add {
                        draft.home();
                    }
                })
                .build(k),
        )
}

fn error_line(message: &str, k: &Kit) -> El {
    row()
        .key("project-add-error")
        .w_full()
        .gap(8.0)
        .px(16.0)
        .pt(12.0)
        .items_start()
        .child(
            icon(&theme::icons::CIRCLE_BAN_SIGN, 16.0)
                .color(k.c.danger.icon)
                .mt(1.0),
        )
        .child(
            text(message.to_string())
                .font(k.ty.ui)
                .color(k.c.text_base)
                .wrap()
                .min_w(0.0)
                .grow(1.0),
        )
}

fn folder_row(index: usize, entry: &Path, k: &Kit) -> El {
    let target = entry.to_path_buf();
    let name = entry
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| entry.display().to_string());
    row()
        .key(format!("folder-{index}"))
        .w_full()
        .h(28.0)
        .px(8.0)
        .gap(8.0)
        .center_y()
        .radius(k.radius.sm)
        .role("button")
        .label(name.clone())
        .focusable(true)
        .hover(k.c.hover)
        .on_press(move |s: &mut State| {
            if let Some(draft) = &mut s.project_add {
                draft.enter(target.clone());
            }
        })
        .child(icon(&theme::icons::FOLDER, 14.0).color(k.c.text_muted))
        .child(
            text(name)
                .font(k.ty.ui)
                .color(k.c.text_base)
                .truncate()
                .min_w(0.0),
        )
}

/// The folder's immediate children, scrollable, capped by the draft's scan.
fn listing(draft: &ProjectDraft, k: &Kit) -> El {
    let mut list = col()
        .key("folders")
        .w_full()
        .gap(1.0)
        .pt(12.0)
        .px(16.0)
        .max_h(300.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default());
    if draft.entries.is_empty() {
        list = list.child(
            row().h(36.0).px(8.0).center_y().child(
                text("No folders here. Add this folder or go up.")
                    .font(k.ty.ui)
                    .color(k.c.text_muted),
            ),
        );
    } else {
        for (index, entry) in draft.entries.iter().enumerate() {
            list = list.child(folder_row(index, entry, k));
        }
    }
    if draft.truncated {
        list = list.child(
            row().h(28.0).px(8.0).center_y().child(
                text(format!(
                    "Showing the first {CAP} folders; the rest are hidden."
                ))
                .font(k.ty.caption())
                .color(k.c.text_muted),
            ),
        );
    }
    list
}

fn footer(k: &Kit) -> El {
    row()
        .key("body")
        .w_full()
        .gap(8.0)
        .px(16.0)
        .pt(12.0)
        .pb(16.0)
        .child(el().grow(1.0))
        .child(
            Button::new("Cancel")
                .control_size(ControlSize::Regular)
                .on_press(|s: &mut State| s.project_add = None)
                .build(k),
        )
        .child(
            Button::new("Add this folder")
                .control_size(ControlSize::Regular)
                .on_press(commit)
                .build(k),
        )
}

fn panel(draft: &ProjectDraft, k: &Kit) -> El {
    col()
        .key("project-add-dialog")
        .role("dialog")
        .label("Add a project folder")
        .description("Only the folder you add becomes a project.")
        .w_full()
        .max_w(560.0)
        .shrink()
        .min_h(0.0)
        .radius(k.radius.md)
        .fill(k.c.layer_01)
        .token_motion(k.motion.overlay)
        .child(heading(k))
        .child(path_row(draft, k))
        .children(draft.error.as_ref().map(|error| error_line(error, k)))
        .child(listing(draft, k))
        .child(footer(k))
}

/// The add dialog and its scrim, built like the delete confirmation: the kit's
/// own surface, Escape and an outside press for dismissal, focus back to the
/// Add folder trigger as the modal closes.
pub(crate) fn project_add_dialog(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let Some(draft) = &s.project_add else {
        return;
    };
    let dismiss = |s: &mut State| s.project_add = None;
    layer.push(
        scrim("project-add-scrim", dismiss)
            .fill(k.c.scrim)
            .token_motion(k.motion.overlay)
            .a11y_hidden(),
    );
    layer.push(
        col()
            .key("project-add-layer")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .padding(16.0)
            .center()
            .child(
                k.elevate(panel(draft, k), &k.elevation.overlay)
                    .modal(true, dismiss)
                    .modal_click_outside(true),
            ),
    );
}
