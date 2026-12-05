//! The Settings page's own pieces: the list card, a row, a section, a switch,
//! a three-way choice and the preset stops.
//!
//! Every measurement is the reference's (`features/settings/src/lib.rs`,
//! `settings.css`), listed in `docs/tasks/settings-tab/plan.md` §1: the card is
//! `layer-01` 20 pt in from each side with 8 pt corners and a half-pixel
//! `border-muted` ring; a row is 20 pt above and below with a 16 pt gap and its
//! control at the end; a title is 13 pt at 530 on a 16 pt line, its description
//! 13 pt at 440 on a 20 pt line in the muted ink.

use rune::{El, TextStyle, Tx, col, row, text};
use rune_kit::{Kit, SegmentedControl, Switch};

/// `settings-row-title`: 13 / 530 on a 16 pt line, -0.04 tracking.
pub(crate) const TITLE: TextStyle = TextStyle::new(13.0, 530.0).lh(16.0).tracking(-0.04);
/// `settings-row-description`: 13 / 440 on a 20 pt line.
pub(crate) const BODY: TextStyle = TextStyle::new(13.0, 440.0).lh(20.0).tracking(-0.04);
/// `.settings-section-title`: 13 / 530 on a 16 pt line.
pub(crate) const SECTION: TextStyle = TextStyle::new(13.0, 530.0).lh(16.0);

/// `[data-component="settings-list"]`: one card holding its rows, split by a
/// half-pixel rule between them.
pub(crate) fn list(k: &Kit, key: &str, rows: Vec<El>) -> El {
    let n = rows.len();
    rows.into_iter().enumerate().fold(
        col()
            .key(key)
            .w_full()
            .px(20.0)
            .radius(8.0)
            .fill(k.c.layer_01)
            .border(0.5, k.c.border_muted)
            .border_layout(),
        |card, (i, r)| {
            card.child(r)
                .children((i + 1 < n).then(|| rune::rule(0.5, k.c.border_base)))
        },
    )
}

/// `.settings-section`: its label, 16 pt above its list.
pub(crate) fn section(k: &Kit, key: &str, label: &str, list: El) -> El {
    col()
        .key(key)
        .w_full()
        .gap(16.0)
        .child(text(label.to_string()).font(SECTION).color(k.c.text_base))
        .child(list)
}

/// `SettingsRow`: its title and description, the control centred on them at the
/// row's end. A row Settings search could name carries `setting-<key>`, which is
/// also what the measurement run reads.
pub(crate) fn setting(k: &Kit, key: &str, title: &str, description: &str, control: El) -> El {
    let mut copy = col().grow(1.0).shrink().min_w(0.0).gap(8.0).child(
        text(title.to_string())
            .key("title")
            .font(TITLE)
            .color(k.c.text_base)
            .wrap(),
    );
    if !description.is_empty() {
        // `margin-block: -3.5` keeps a 20 pt description on the title's 16 pt rhythm.
        copy = copy.child(
            text(description.to_string())
                .key("about")
                .font(BODY)
                .color(k.c.text_muted)
                .wrap()
                .my(-3.5),
        );
    }
    row()
        .key(format!("setting-{key}"))
        .w_full()
        .gap(16.0)
        .py(20.0)
        .center_y()
        .child(copy)
        .child(row().key("control").shrink().child(control))
}

/// A settings switch, named by its row's title: the web look the reference uses
/// (24 × 16 track), with the 4 pt padding a row gives it so the target is 24 pt
/// tall, this app's floor (WCAG 2.5.8).
pub(crate) fn switch(k: &Kit, key: &str, title: &str, on: bool) -> El {
    Switch::new(on)
        .label(title)
        .hide_label()
        .web()
        .build(k)
        .key(key)
        .padding(4.0)
}

/// A row's three-way choice: a category's placement, or a tool's decision. One
/// segment per option, the current one raised, a press reporting its index.
pub(crate) fn segmented<S: 'static>(
    k: &Kit,
    label: &str,
    options: &[&str],
    selected: usize,
    pick: impl Fn(&mut S, usize) + Clone + 'static,
) -> El {
    SegmentedControl::new(options, Some(selected))
        .label(label.to_string())
        .fit()
        .on_pick(move |s: &mut S, i: usize, _tx: &mut Tx| pick(s, i))
        .build(k)
}
