# UI maths — the numbers behind the window

Every number here was measured on this box on **2026-11-27**, not chosen by
feel. Each section names the command that reproduces it.

Two rules for this file: a threshold that cannot fail is decoration, and a law
quoted without its formula is a slogan.

## Where the numbers come from

```sh
cargo build -p bionichat
./target/debug/bionichat --tree target/tmp/tree-idle.json --scene idle --size 1280x720
cargo test -p bionichat --test ergonomics
```

`--tree` dumps every drawn element with its rect, role, focusability, fill,
text colour and text style. `tests/ergonomics.rs` asserts the promises below
against that dump for five scenes. Break a threshold and the test fails with the
element's name, its value and the floor.

## Contrast — WCAG 2.2 SC 1.4.3 and 1.4.11

Computed from `@opencode/ui`'s tokens (the values `rune-theme-opencode` reads out
of `theme.json`), sRGB relative luminance, against the ground `#161616`:

| token | hex | contrast | verdict |
|---|---|---|---|
| `text-base` | `#fafafa` | **17.34 : 1** | AAA |
| `text-muted` | `#aeaeae` | **8.16 : 1** | AAA |
| `text-faint` | `#808080` | **4.58 : 1** | AA, with 0.08 to spare |
| `text-accent` | `#a2bcff` | **9.63 : 1** | AAA |
| `border-base` | `#ffffff1a` | **1.33 : 1** | decorative only |
| `border-strong` | `#ffffff33` | **1.89 : 1** | decorative only |
| `layer-01` fill | `#242424` | **1.17 : 1** | a surface, not a boundary |
| `text-muted` on `layer-01` | `#aeaeae` on `#242424` | **7.00 : 1** | AAA — panel text |
| `text-faint` on `layer-01` | `#808080` on `#242424` | **3.93 : 1** | fails AA — never panel text |

Three consequences, and they are the reason the layout looks the way it does:

1. **`text-faint` is the floor, and only on the ground.** 4.58 : 1 passes by
   0.08. On a raised panel the same ink is 3.93 : 1, below AA, so panel text is
   `text-muted` (7.00 : 1 there). The test resolves each element's real
   surface — compositing the 10 % diff tint over the code block over the
   panel — so a faint token on a panel fails the build.
2. **Panels are not separated by contrast** — 1.17 : 1 is invisible as an edge.
   They are separated by position, spacing and the 2 pt accent rule. Do not put
   a decision on the user's ability to see a panel edge.
3. **No theme border reaches 3 : 1.** A control whose boundary is its only cue
   (a text field, a checkbox, a switch track) therefore needs either 3 : 1 from
   something else — a label inside it, a focus ring — or a stronger colour.
   For 3 : 1 against `#161616` the border has to be **`#616161`** (L = 0.120).
   That is the exact hex to use for a field edge; `border-strong` at 1.89 : 1 is
   for dividers, never for the only edge of an input.

## Target size — WCAG 2.2 SC 2.5.8 (AA), and Fitts

Measured in the rendered tree, scene `idle`:

| target | size (pt) | note |
|---|---|---|
| tool panel header | 992 × 36 | the whole header expands the call |
| sidebar row | 208 × 36 | navigation is the most repeated action |
| caption button | 32 × 32 | minimize / maximize / close |
| `Revoke` (destructive) | 73 × **28** | deliberately larger than the floor |
| `Add server` | **24 × 24** | the floor, admitted: rare, non-destructive |
| floor | 24 × 24 | anything under fails the test |

Fitts' index of difficulty, `ID = log2(D/W + 1)` — a pure number of bits, no
calibration needed. `D` is cursor travel in points:

| target | W | ID at D=320 | ID at D=700 | ID at D=1100 |
|---|---|---|---|---|
| tool panel header | 36 | 3.31 | 4.35 | 4.98 |
| sidebar row | 36 | 3.31 | 4.35 | 4.98 |
| caption button | 32 | 3.46 | 4.52 | 5.14 |
| `Revoke` | 28 | 3.64 | 4.70 | 5.33 |
| `Add server` | 24 | 3.84 | 4.91 | 5.55 |

What this decides:

- **The destructive control is larger than the neutral ones.** `Revoke` sat at
  24 pt — the exact floor — which put the costliest mis-click at the highest
  difficulty. It is 28 pt (`Large`): 3.64 bits at D=320 instead of 3.84.
- **Rows beat small buttons** at the same distance (3.31 vs 3.84 bits at
  D=320): navigation and expanding a call are the repeated actions, so they
  get the taller targets.
- Fitts gives *relative* difficulty. Converting it to milliseconds needs
  `MT = a + b·ID` fitted to this one user on this one pointing device; that is
  not measured, so no millisecond claim is made here. **Judgement**, not
  measurement.

## Choices — Hick's law

`MT = b·log2(n + 1)`. The sidebar carries 3 views and 3 servers: 2.0 bits for
the view decision. The test fails above 7 selectable rows in any one list,
because 8 options cost 3.17 bits — half a bit more than 7 for one extra choice.
Server rows are `select_only` rows in their own section, not a second decision
the user must weigh while navigating.

## Memory — Cowan, 4 ± 1 chunks

A live call shows: tool icon, subject, diff stat, elapsed — four facts, inside
the limit. The board carries no finished calls, so there is no second shape to
learn and the result never competes for attention.

## Response time — Doherty and Nielsen

| event | budget | now |
|---|---|---|
| first frame after a click | < 100 ms to *some* feedback | kit `press` overlay: instant |
| keep flow | < 400 ms | view switch is a rebuild of 128 elements, no network |
| frame | ≤ 16.67 ms at 60 fps | **8.32 ms** p99, 222 nodes (`--trace`) |

Measured by Rune's own headless timer (`--snap` prints `first frame … ms`).
7.78 ms is 47 % of a 60 fps frame, leaving 8.9 ms for text shaping as the board
grows. The 50-entry log needs `virtual_rows` before that headroom is gone.

## Typography

Drawn text sizes in `live`, from the tree: 11, 12, 12.5 and 13 px.
Weight 400–500.

- 11 px is OpenCode's caption size and the smallest in the app: elapsed times,
  line numbers, a server's tool count. Never a sentence.
- 12 px mono is code and the diff stat; 12.5 px mono is a panel's subject.
- Body is 13 px / 16 (`ui_compact`) and 13 / 20 (`ui`).
- Bringhurst's 45–75 characters applies to prose. The widest prose in this
  window is the empty state's one sentence (~48 characters at 13 px), inside
  the range. Command lines are mono and exempt: they are data, not prose, and
  wrap or truncate instead.

## Deliberately not proven yet

- Live-window frame time and input latency (only headless frames measured).
- Launch-to-first-frame on `:0` (GPU init measured at 180–198 ms headless; a
  real window waits for the display).
- Reduced-motion behaviour — nothing animates yet, so there is nothing to check.
- Mouse-travel paths: Fitts gives per-target difficulty, not the sum along a
  task. That needs a task list and a fitted `b`, and is the next measurement if
  the ergonomics ever feel wrong.
