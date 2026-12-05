# Settings tab — build plan

Reference is on disk, cloned today from `anomalyco/opencode-rune` branch `dev`:

```
/tmp/opencode/rune-src/features/settings/src/
  shell.rs                  nav rail + page frame + nav_item
  lib.rs                    list / setting / switch / section helpers
  pages/timeline.rs         the preset scale, Advanced, the row wiring
  pages/general.rs          section + row usage
  pages/about.rs            version rows
/tmp/opencode/rune-src/crates/opencode-runtime/src/detail.rs
                            Category / Placement / Activity / Detail / PRESETS
```

Read them. Do not re-derive from this document where the file says otherwise; this
document is the mapping to Bionichat, the files are the truth about the reference.

## 1. Measured reference values (keep them; they are not preferences)

| thing | value | source |
|---|---|---|
| list card | `layer-01` fill, `px 20`, `radius 8`, 0.5 `border-muted` ring | `lib.rs:673-679` |
| row | `py 20`, `gap 16`, control justified to the end, `center_y` | `lib.rs:723-745` |
| row title | 13 px / weight 530 / lh 16 / tracking -0.04 | `lib.rs:654` |
| row description | 13 / 440 / lh 20, ink `muted`, `my -3.5` | `lib.rs:652,733` |
| separator | 0.5 px `border-base` between rows | `lib.rs:677` |
| section | label 13/530 lh 16, then 16 to its list | `lib.rs:650,662` |
| nav item | `h 28`, `px 6`, `gap 8`, `radius 6`, icon 16 | `shell.rs:195-215` |
| nav group | gap 4 inside, 16 between groups | `shell.rs:148,157` |
| rail | 256 wide, `pt 50 pb 48 pr 12`, content `max 728`, `ml 28` | `shell.rs:118-140` |
| preset count | 5, quietest last | `detail.rs:PRESETS` |

Bionichat fits the rail to its content column: **rail 220**, content `max 720`,
`gap 28`. Everything else above is unchanged.

## 2. The preset table to copy verbatim (`detail.rs:PRESETS`)

Order: `[Shell, Edit, Thinking, Subagents, Notices, Tools, Commentary]`,
`S = separate, G = grouped, H = hidden`, second value = expanded.

```
everything  S1 S1 S1 S0 S0 S0 S0   "Show all activity separately. Expand shell output, edits, and thinking."
detailed    S1 S1 G0 S0 G0 G0 S0   "Expand shell output and edits. Show subagents separately and group other activity."
compact     G0 G0 G0 S0 G0 G0 S0   "Show subagents separately. Group other activity with details collapsed."
quiet       H0 G0 H0 S0 H0 H0 S0   "Show subagents separately and group edits. Hide other activity."
text-only   H0 H0 H0 H0 H0 H0 S0   "Hide all activity."
```

`messages-only` is the reference's `text-only`; label it **Messages only**.

## 3. What Bionichat renders, and therefore what the settings can mean

| reference category | Bionichat | rendered? |
|---|---|---|
| Shell | `Body::Shell` | yes |
| Edits | `Body::File` (write/edit/delete) | yes |
| Other tools | `Body::None` (read, skill, other) | yes |
| Thinking, Subagents, Notices, Commentary | nothing equivalent | no |

Advanced therefore lists **Shell, Edits, Other tools** only, and keeps the other
four in the stored detail unchanged (so the preset table stays identical and a
future renderer inherits it). Do not draw a row for something that does not exist.

Placement, as Bionichat implements it — state the difference in a comment:

- `separate` → the call renders; the card opens per its `expanded` flag.
- `grouped` → the call renders, always folded (no turn group exists here yet).
- `hidden` → the call is not rendered at all.

**Default is `everything`**, not the reference's `compact`: this app's owner asked
for every call open by default, and ACC-10 pins it.

## 4. prefs.json (new, `bionichat-core`)

State dir (`app::state_dir`), file `prefs.json`, mode 600 not required (no secret).

```json
{
  "version": 1,
  "detail": "everything",
  "activities": [
    {"category": "shell",   "placement": "separate", "expanded": true},
    {"category": "edit",    "placement": "separate", "expanded": true},
    {"category": "thinking","placement": "separate", "expanded": true},
    {"category": "subagents","placement": "separate","expanded": false},
    {"category": "notices", "placement": "separate", "expanded": false},
    {"category": "tools",   "placement": "separate", "expanded": false},
    {"category": "commentary","placement": "separate","expanded": false}
  ],
  "wrap_code_blocks": false,
  "reduce_motion": false,
  "sidebar_folded": false
}
```

Rules:

- `detail` is a preset id or `"custom"`; picking a preset rewrites `activities`.
- `activities` always holds all seven, in the table's order.
- Unknown ids ignored, missing fields defaulted, a corrupt file logs one line and
  returns `Prefs::default()` — never a panic, never an empty window.
- Save is atomic (write `prefs.json.tmp`, rename) like the other stores.

## 5. Wiring

- `State` gains `prefs: Prefs` (loaded once at start) and a `settings_page` field.
- `state.rs` stops pushing every readable call into `expanded` (`state.rs:329`);
  the open state comes from `prefs.activities` for the call's category, and a
  category changed to `hidden` removes the call from the tree.
- `reduce_motion` replaces the hard-coded `Tx::motion_curve`/fade durations in
  `sidebar.rs` and `window.rs` with an instant path (`tx.instant()`).
- `sidebar_folded` sets the initial `folded` value in `State::default`/load.
- Wrap code blocks: with the setting on, diff/log bodies wrap instead of clipping
  to the 240 pt console cap. If a body cannot wrap in the current widget, leave
  the switch inert and say so in the report instead of faking it.

## 6. Files

New:

```
crates/bionichat-core/src/prefs.rs        Prefs, Category, Placement, presets, load/save + tests
crates/bionichat/src/settings/mod.rs      shell: rail, nav items, page dispatch, title
crates/bionichat/src/settings/widgets.rs  list(), setting(), section(), switch(), segmented(), scale()
crates/bionichat/src/settings/timeline.rs
crates/bionichat/src/settings/appearance.rs
crates/bionichat/src/settings/servers.rs
crates/bionichat/src/settings/connection.rs
crates/bionichat/src/settings/about.rs
```

Changed: `crates/bionichat/src/settings.rs` (deleted, replaced by the module),
`state.rs`, `sidebar.rs`, `window.rs`, `session_view.rs`, `state/scenes.rs`,
`crates/bionichat-core/src/lib.rs`.

Keep every new file under the 400-line gate; split rather than pad.

## 7. Scenes (ergonomics gate sees them)

`settings-timeline`, `settings-appearance`, `settings-servers`,
`settings-connection`, `settings-about`, and `settings-messages-only` (the
session scene under the quietest preset). Register in `SCENES`; the count in
`scenes()` and the gate's list must match.

## 8. Acceptance commands

```sh
cargo test -p bionichat-core
cargo test -p bionichat
cargo clippy --workspace --all-targets -- -D warnings
cargo build -p bionichat
./target/debug/bionichat --tree /tmp/timeline.json --scene settings-timeline --size 1280x720
./target/debug/bionichat --tree /tmp/session.json  --scene settings-messages-only --size 1280x720
rustfmt --edition 2024 --check <touched files>
./scripts/check-file-size.sh
```

`jq` assertions:

- `settings-timeline`: 5 stop elements, `settings-nav` with 5 children, one row
  keyed `setting-` for shell/edit/tools.
- `settings-messages-only`: zero `console` keys and zero `file-` keys.
- `settings-about`: the version text equals `cargo pkgid -p bionichat`'s version.
- every page: no element outside `0..1280 x 0..720` horizontally.

## 9. Deliberately skipped (report, do not build)

- Adding/removing servers, provider accounts, worktrees, notifications, i18n,
  themes, fonts, zoom, tab strip, settings search, keybind editor.
- `changed files`, `timeline width`, `background activity` rows: no turn groups
  or subagents to place.

## 10. Stop rules

- If the two-pane layout cannot fit 1280x720 without horizontal overflow, stop
  and report instead of shrinking type below 13 px.
- If `wrap_code_blocks` cannot genuinely wrap in the existing widgets, leave it
  inert and say so; do not ship a switch that changes nothing.
