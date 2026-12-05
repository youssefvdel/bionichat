# Tool preview — 1:1 with opencode-rune

Reference source (downloaded, read-only):
`/tmp/opencode/ref/tools/*.rs`, `/tmp/opencode/ref/style.rs`
From `github.com/anomalyco/opencode-rune`, `crates/session-view/src/` at HEAD.
Their rune pin (`17d203e4…`) is **not fetchable** from `anomalyco/rune`, so the crate
cannot be depended on. This is a port, measured against their source.

## Trigger row (every tool)

| Property | Value | Source |
|---|---|---|
| Row height | **28 pt** | `tools/mod.rs:454` |
| Row gap (compact tools: shell/execute) | **6 pt** | `mod.rs:417,454` |
| Row gap (others) | **0**, words gap **8 pt** | `mod.rs:417` |
| Title | the tool name, **muted** ink, UI font. **Not ported:** the shimmer while running — the hub never records a running call, so every row arrives finished | `mod.rs:482-487` |
| Subtitle | shell: the command in **mono, lh 16**; others: path/name in UI with `tnum`; truncate-fade | `mod.rs:424-431` |
| Args | `key=value` words after the subtitle, UI + `tnum`, truncate-fade | `mod.rs:433-440` |
| Arrow | **16 × 24** compact, **24 × 24** otherwise; only when open or hovered (fades in) | `mod.rs:456-458` |
| Button | role `button`, label = title, `expanded` state, radius 4 | `mod.rs:459-467` |
| Body gap | `pt(gap)`; `pl(12)` only when railed (a file card is flush, a console is full width) | `mod.rs:496-499` |

Titles by tool: `Shell`, `Read`, `Edit`, `Write`, `Skill` (their `ui.tool.*` keys).

## Bash body — console card (`tools/console.rs`)

| Property | Value |
|---|---|
| Card | radius **6**, border **0.5**, fill `bg_base`, max height **240** |
| Scroll | one region, **no scrollbar**, command and output scroll together |
| Command section | fill `bg_base`, padding **12**, mono, text ink |
| Output section | fill `layer_1`, **0.5 hairline above**, padding **12**, mono, muted ink, lh **20** |
| Copy button | **24 × 24**, radius 6, 4 pt in from the section's top-right, fades in on hover |
| Trigger while open | drops the command subtitle (it is inside the console) |
| Failure tag | `exit N` in danger, on the trigger, for a command that exited non-zero; every other failure is the error card, whose tag is `Failed` |

## Edit / Write body — file card (`tools/files.rs`, `tools/diff.rs`)

| Property | Value |
|---|---|
| Card | radius **8**, row height **32**, px **12**, gap **20**, border **1**, fill `bg_base` |
| Row | file icon 16, then dir (muted, truncate-head) + name (text, truncate-fade) at **13 px / lh 19.5** |
| Counts | `+N -M` at **14 px mono / lh 21** (`#6bd586` / `#f17471`); `Created` / `Deleted` in **UI medium 13 / lh 19.5** instead, `#c4ffc0` / `#f17471` (the reference's `#ec2f14` is an icon token: 3.68:1 on our row, under the 4.5 gate) |
| Grabber | `CHEVRON_GRABBER_VERTICAL` 16, `mr(-4)` |
| Open content | fill `layer_1`, 1 pt left/right/bottom border, 0.5 hairline on top, no enter animation |
| Diff rows | **24 pt**, mono **13 px**, numbers right-aligned, **2 pt** coloured bar at the left edge, no `+`/`-` column |
| Diff colours | added: fill `alpha(green-800, 0.10)`, bar `v2-green-400` #96e3a6, ink `text-diff-add-base` #6bd586; removed: fill `alpha(red-600, 0.10)`, bar/ink `v2-red-500` #f17471; **unchanged `text_muted` #aeaeae** — `text_faint` measures 3.93:1 on `layer_01` and the repo gate wants 4.5:1, so the reference's faint ink is a recorded deviation; hunk gap row 24 pt `surface-raised-base-hover` |
| Context | 4 unchanged lines around a change (`TEXT_CONTEXT`) |

## Read (`tools/lists.rs:24`)

Trigger only, no body: `Read` + file **name** + `offset=`/`limit=` args when present.

## Skill

Trigger row reading `Loaded <name> skill` (`Loaded <n> skills` for several), bare `Skill`
when the call carries no name; no body.

## Mapping to bionichat tokens

`k.c.bg_base`, `k.c.layer_01`, `k.c.text_base`, `k.c.text_muted`, `k.c.text_faint`,
`k.c.border_weak`, `k.c.danger` (the error card's ink and tag).

Surfaces as shipped: a file card's row is `layer_01` #242424 and its open content wrapper
`layer_02` #2e2e2e — the diff block inside stays `layer_01`, because the reference's #f17471
ink over its 10 % tint measures 4.36:1 on a #2e2e2e body, under the 4.5 gate; a console card
is `layer_01`, its command section `layer_01` and its output section `layer_02`. The
reference's `bg_base` card read as a black band on the pane.

The diff draws from the theme's own diff family, read by name from
`rune_theme_opencode::theme(dark)` (`palette.rs:551-586`):

| What | Token (dark) |
|---|---|
| `Created` / `Deleted` | `icon-diff-add-base` #c4ffc0 / `v2-state-fg-danger` #f17471 (icon token #ec2f14 fails contrast on our row) |
| `+N` / `-M` | `text-diff-add-base` #6bd586 / `v2-red-500` #f17471 |
| 2 pt bar, and a changed line's number and ink | `v2-green-400` #96e3a6 / `v2-red-500` #f17471 |
| A changed line's fill | `v2-green-800` / `v2-red-600` at 10 % |
| The quiet row between hunks | `surface-raised-base-hover` — `mix_lab` of the diff's own background 5 % toward white |

## Removed bionichat extras (not in the reference)

- The chat-id label and the elapsed time inside the row.
- The 36 pt header and the leading status glyph.
- `No tool calls yet` stays (empty state, not a tool row).

## Deviations (product decisions)

- **Calls open by default.** The reference's `default_open` keeps a shell closed unless it is
  running (`tools/mod.rs:120,136-143`), and judge finding F-01 asked for exactly that; the user
  overrode it — every call whose body has content opens on arrival, and a call the reader
  closes stays closed.

## Acceptance

1. `--tree` scene `open`, jq: every tool row is **28 pt** tall; a `Shell` trigger shows
   `Shell` muted + the command in mono; the arrow is 16×24 and appears only when open.
2. Bash open: a `console` card exists, `max_h <= 242`, two sections, one `0.5` rule.
3. Edit open: a `files` card exists, row height 32, radius 8, diff rows 24, a 2 pt bar on a
   changed line.
4. `Read` row has no body element.
5. `cargo test -p bionichat`, `clippy -D warnings`, `rustfmt --check` all exit 0.
6. Screenshot of the real window with one bash and one edit call. **Accepted gap:** a
   side-by-side against `apps/desktop/src/stories/timeline/tool_open.rs` is not possible
   here — that story needs the opencode-rune workspace, which pins
   `anomalyco/rune` rev `17d203e4…`, and that commit is not fetchable from the public
   repo (`git fetch` answers `not our ref`). The comparison is against the source and
   its measured geometry instead. Evidence: `/tmp/opencode/r4-real.png`,
   `/tmp/opencode/f2-expanded.png`.
