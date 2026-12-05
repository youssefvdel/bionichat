# Four features and three follow-ups — plan

- **status**: `draft` (round 0, unreviewed). Frozen only when a review round leaves no open Blocker or Major.
- **date**: 2026-12-02
- **author**: planner (no product code written)
- **scope**: REQ-1 … REQ-7 below
- **repo**: `/home/youssefvdel/Projects/Bionichat`, branch `main`, HEAD `043bcf4`
- **appetite**: 2 working days of build. Cut before lowering the bar. First cut if it overruns:
  REQ-3's filter control (the data still lands; the button does not). Second: REQ-7's light palette.

---

## 0. Corrections to the brief (read this first)

Two premises in the task are **wrong**, and both change the work. Both were checked against the
live tree and the live tests today, not against memory.

**0.1 `crates/bionichat/src/settings/link.rs` does not exist at git HEAD.**
At `HEAD` (`043bcf4`) the tracked contents of `crates/bionichat/src/` is exactly one file —
`main.rs` (`git ls-tree HEAD crates/bionichat/src/`). The whole Rune UI (`settings/`, `state.rs`,
`sidebar.rs`, `session_view.rs`, `window.rs`, …) and most of `bionichat-core` (`hub/`, `oauth.rs`,
`app.rs`, `access.rs`) are **untracked working-tree files** (`git status --porcelain`). `link.rs`
exists only in commit `4dc21a7`, which is **not** an ancestor of `HEAD`
(`git merge-base --is-ancestor 4dc21a7 HEAD` fails). So "the old Copy" is read from `4dc21a7`, and
the pattern it used is confirmed live in today's tree: `Button::on_press_tx` + `Tx::copy`
(`crates/bionichat/src/session_view/tool.rs:370`, `session_view/error.rs:152`).
Consequence for the build: **step 0.1 commits or stashes the working tree first**, or every ACC
below is measured against an uncommitted baseline and no reviewer can see the diff.

**0.2 REQ-5's premise is false: turning OAuth off does not open the hub to the tunnel URL.**
`post_mcp_bare` (`crates/bionichat-core/src/hub/http.rs:84-107`): with enforcement off it still
answers **404** on `/mcp` whenever a secret is armed **or** a public URL exists
(`http.rs:95-98`), and the tunnel always sets a public URL. That is already proven by a green test:
`a_published_hub_with_no_secret_refuses_every_route_that_carries_one`
(`crates/bionichat-core/src/hub/tests/access.rs:84-95`) asserts `GET /mcp` → 404 on a hub with a
public URL. The only unauthenticated-bare-`/mcp` case is a hub with **no** secret **and** no public
URL, i.e. loopback-only (`access.rs:100-107`).

What turning OAuth **off** actually does:

1. wipes every grant and every in-flight code (`oauth/store.rs:198-206`) — all live clients stop;
2. `/mcp` answers 404 to everyone, bearer or not, until enforcement is turned back on;
3. the **legacy** `/s/<access.json secret>/mcp` route keeps answering — it never consulted
   enforcement (`http.rs:65-76`, no `require_auth` check) — so it becomes the only way in, with a
   256-bit credential from `access.json` the user may have forgotten exists.

So the confirm in REQ-5 is still justified (silent loss of every grant, and a forgotten path-secret
route becoming the only way in), but its copy must say **that**, not "the hub is open to anyone
with the URL".
Writing the false version would be a lie shipped in a security dialog.

---

## 1. Requirements

Numbered, each one observable from outside the process.

### REQ-1 — Copy button beside the Address

- Settings → Connection → **Address** row carries a **Copy** button, next to the Start/Stop toggle.
- It copies `<public-base>/mcp`, with no trailing slash doubling: `https://h.example/mcp`.
- It is **disabled** when no public base is up (`State.link == None`), and a disabled button draws
  dimmed (the kit sets `opacity: 0.5`, measured in the tree dump).
- Its accessible description is "Copy the MCP URL" (visible tooltip + `ElementInfo::description`).
- It never copies the loopback address and never copies the legacy path secret.
- Pressing it leaves the page unchanged (no toast, same as the deleted card).

### REQ-2 — Rename an OAuth client

- Settings → Connection → each grant row (one per live grant family) has a **Rename** control.
- Pressing it turns that row into an inline draft: a text field holding the current name, **Save**
  and **Cancel**. Escape cancels. Return saves.
- The new name is trimmed, capped at 64 characters, and refused when empty with the row showing
  "Type a name first".
- A saved name is **persisted in `oauth.json`**, survives a restart, and is what the grant list, the
  consent page, new activity rows and new sessions show.
- Renaming applies to the **client** (`client_id`), so every grant of that client shows the new
  name. Historical `activity.jsonl` lines keep the name they were written with — a log is not
  retroactively edited. The Rename button's help reads "Rename this client"; the tooltip does not
  promise a retroactive rewrite.
- Renaming never touches token hashes, families, scopes, issue times or expiry.

### REQ-3 — Per-client activity

- A session knows which OAuth client opened it: `ChatSession.grant_client` (the `client_id`), with a
  `#[serde(default)]` so old `sessions.json` files still load.
- A call record knows which client made it: `ActivityEntry.client` (the display name at call time),
  `#[serde(default)]`.
- The session header names the client ("ChatGPT work") beside the title.
- Settings → Connection → each grant row gains **Show sessions**, which sets a client filter and
  switches to the first session view; the sidebar then shows one removable chip
  ("Client: ChatGPT work ✕") and lists only that client's sessions.
- The filter matches on `client_id`, so a rename does not break it, and a revoked client's sessions
  stay filterable.
- No free-text search. Recorded as skipped in §5.

### REQ-4 — Add an MCP server from the GUI, tools always `mcpName_toolName`

- Settings → Servers gains an **Add server** card with: **Name**, a transport choice
  **stdio | http**, **Command** (stdio), **Arguments** (JSON array, optional), **URL** (http),
  **Headers** (JSON object, optional), **Add**, and an error line.
- A saved server is appended to `registry.json` with `builtin: false`, `namespace: None` (so the
  namespace equals the name) and written through `registry::save`.
- Validation refuses: an empty name, a name containing `__` or whitespace, a name over 64
  characters, a duplicate name, a namespace already claimed by another server, a stdio entry with
  an empty command, an http entry whose URL is not `http://`/`https://`, both transports filled at
  once, and unparseable args/headers.
- Every advertised tool name is `<namespace>_<tool>` **always** (not only on collision), so a
  server called `notes` advertises `notes_read`.
- Names without a prefix keep resolving for clients already connected: `bash`, `read`, `write`,
  `edit`, `skill` and any other unambiguous bare tool name keep working.
- Non-builtin servers get a **Remove** control (an add with no remove is a dead end; `registry::remove`
  already exists and is tested).

### REQ-5 — Warn before turning OAuth off

- Turning the switch **on** stays one press.
- Turning it **off** opens a confirmation surface first: it names what is lost (every grant), what
  `/mcp` will answer (404), and what still works (the older `/s/<secret>/mcp` link).
- **Cancel** holds focus; Return cancels; Escape and an outside press dismiss; the destructive
  button reads **Turn OAuth off**.
- The switch itself does not move until the confirmation is accepted — its drawn state comes from
  the poll, so it snaps back and cannot show a lie.
- The confirmation text is true for this code path (see §0.2), and a core test pins the behaviour
  the text claims.

### REQ-6 — Remove filler copy on Connection

Exact final strings, in §6.

### REQ-7 — Consent page matches the app

- `GET /authorize` serves a page that uses the window's palette, type scale, radii and button
  hierarchy, in both schemes via `prefers-color-scheme`.
- Body text ≥ 4.5:1 on the surface it sits on; control edges ≥ 3:1; every target ≥ 24 × 24.
- Approve is the primary (filled) button; Deny is neutral; the scope checkboxes are the app's
  three scopes with their existing labels.
- The palette lives in **one** place: `crates/bionichat-core/src/oauth/consent.rs`, with a parity
  test in `crates/bionichat` (the only crate that already depends on `rune-theme-opencode`) that
  fails when the duplicated hexes drift from `theme.json`.

---

## 2. What was checked today

Every fact below was read or run on this box on 2026-12-02. `curl`/`cargo` outputs are quoted in
§9. Nothing here is from memory.

| # | Fact | Value | Source |
|---|---|---|---|
| F1 | Working tree is uncommitted | `crates/bionichat/src/` at HEAD = `main.rs` only | `git ls-tree HEAD crates/bionichat/src/` |
| F2 | File-size gate is **already red** | `crates/bionichat/src/state.rs: 602 lines, limit 600` | `bash scripts/check-file-size.sh` → exit 1 |
| F3 | Clippy gate is green | core + app, `-D warnings` | `cargo clippy -p bionichat-core --all-targets` / `-p bionichat`, both `Finished` |
| F4 | Tests are green | 140 passed (core), 1 passed (ergonomics) | `cargo test -p bionichat-core`, `cargo test -p bionichat` |
| F5 | Tree render works standalone | `--tree <path> --scene <name> --size 1280x720` | ran it; 127 elements for `settings-connection` |
| F6 | Tree dump has **no `disabled` key** | keys: `blur,borderColor,color,fill,focusVisible,focusable,focused,inert,itemSelected,key,label,loopPhase,opacity,path,radius,rect,role,scale,text,textStyle` | dumped `settings-connection` |
| F7 | A disabled control draws at `opacity: 0.5` | `k.disabled_dim_alpha(e, …, 0.5)` | `rune-kit/src/controls/actions.rs:376`, `skin().disabled_opacity` at `:63` |
| F8 | `Tx::copy` exists | `pub fn copy(&mut self, text: impl Into<String>)` | `rune/src/clipboard/tx.rs:38` |
| F9 | `Button::disabled` / `on_press_tx` exist | `:273` / `:320` | `rune-kit/src/controls/actions.rs` |
| F10 | `TextInput` field API | `new(&TextEdit)`, `width`, `label`, `placeholder`, `on_edit`, `on_submit`, `text_style` | `rune-kit/src/controls/text_input/mod.rs:319,423,430,461,557,561` |
| F11 | `SidebarRow::subtitle` defaults to `text_faint` | documented at `sidebar.rs:387`; `text_faint` = 3.93:1 on `layer_01`, under the 4.5 gate | `rune-kit/src/shell/sidebar.rs`, `docs/tasks/tool-preview/build-spec.md` |
| F12 | No `oauth.json` on this box | OAuth is off here; the 3 live grants live on the Windows box | `ls ~/.local/share/bionichat/` |
| F13 | Real `sessions.json` schema | `calls, client, hidden, opened, project, sid, title` (4 rows) | `~/.local/share/bionichat/sessions.json` |
| F14 | Real `activity.jsonl` schema | `arguments, chat, duration_ms, result, seq, server, status, time, tool` | first line |
| F15 | Real `registry.json` | 1 server (`core`), policies keyed `core__bash` etc. | `~/.local/share/bionichat/registry.json` |
| F16 | `parse_anthropic` is dead in production | only called from its own tests | `rg parse_anthropic crates/` |
| F17 | Theme hexes | see §7 table | `themes/opencode/assets/theme.json` (rune rev `4918969`) |
| F18 | `Theme::color` / `authored` | `authored()` skips blend re-solving | `rune-core/src/theme.rs:158-171` |
| F19 | `srgb_encode` reachable from the app | `rune::color::srgb_encode` | `rune/src/lib.rs:331` → `rune-core/src/color.rs:7` |
| F20 | Tool-name rule today | prefix only on collision, single underscore, `server__tool` for policies | `hub/tools.rs:235-255`, `registry.rs:78-80,110` |
| F21 | Bare `/mcp` is closed when public | 404 | `hub/tests/access.rs:84-95` |

---

## 3. Design record — one ADR per real decision

### ADR-1 — Copy is a button in the Address row
**Chosen:** `Button::new("Copy").disabled(url.is_none()).help("Copy the MCP URL").on_press_tx(…tx.copy(url))`.
**Beat:** making the address value itself click-to-copy. Undiscoverable, has no disabled state, and
the tree dump has no "this text is a control" marker — the ergonomics gate could not measure it.
**Cost:** one more target in a row that already has two (dot + value + Stop). Fine at 1280.

### ADR-2 — A rename rewrites `Client.name` **and** every `Token.client_name` of that client
**Chosen:** `Vault::rename_client(client_id, name) -> Result<(), String>`; it edits `clients[i].name`
and every token whose `client_id` matches, then `save()`.
**Beat:** a separate `labels: BTreeMap<client_id, String>` beside the store. A second source of
truth for the same string, and the consent page reads `Client.name`
(`oauth/http.rs:120-147`) — the page would show the old name while the list showed the new one.
**Beat:** keying the rename on the grant family. `Token.client_name` is copied at issue
(`store.rs:347,358`) and re-copied on refresh (`store.rs:403-408`), so a family-keyed label would
be lost on every re-authorization while the user's intent ("this connector is my work ChatGPT")
outlives it.
**Cost:** a rename writes `oauth.json`. Token hashes, families, scopes and expiries are untouched,
so no live grant breaks; a test pins that.

### ADR-3 — Client identity at `initialize` = grant display + `client_id`, chat key untouched
**Chosen:** `resolve_session` takes `grant: Option<&Grant>`, uses `grant.client` as the session's
display name and stamps `grant.client_id` on the row. The chat key logic
(`x-openai-session`, `Mcp-Session-Id`, `client/<key>`) is unchanged.
**Beat:** re-keying stateless clients by `client_id`. It would give each grant its own session (nice)
but it forks the sessions of the live Gemini/ChatGPT installs on the next restart, and it is not
needed to answer "which client made this call".
**Proof it is available at that point:** `post_mcp_with` has the `Grant` at `http.rs:170` and
`resolve_session` is called at `:230` — one extra parameter, no new lookup.

### ADR-4 — Add-server form: four fields + a transport choice; args/headers as JSON
**Chosen:** Name, transport segmented, Command **or** URL, Arguments (JSON array), Headers (JSON
object). Saved via `registry::add` → `registry::save`.
**Beat:** one paste-a-config JSON box reusing `parse_anthropic`. Cheapest by ~120 lines, but it
asks the user to author JSON to add a server, and quoting is this repo's proven failure mode
(`hub/tools.rs:46-53`: one escaped control byte costs six). `parse_anthropic` stays as the tested
importer for a future "paste a config" affordance.
**Beat:** space-splitting an "arguments" line. `C:\Program Files\node\npx.cmd` splits wrong on the
first target platform that matters (§8 R3).
**Cost:** ~150 lines in `state/servers.rs` (draft + validation) and `settings/servers.rs` (form).
Both stay far under the 600-line file cap.

### ADR-5 — Always prefix advertised names, and keep bare names as legacy aliases
**Chosen:** `tools_union` always calls `spec.advertised(&tool.name)`; the route map also accepts
`tool.name` when exactly one server provides it. `tool_is_read_only` learns to strip a namespace.
**Beat:** keeping the conditional prefix. The owner asked for `mcpName_toolName` on every tool, and
conditional naming means a tool silently changes its name the day a second server arrives — a
contract that moves under a connected client.
**Beat:** always-prefix with no aliases. Every already-connected client would get `-32602 unknown
tool` on its very first call.
**Consequence that must ship with it:** the briefing (`hub/mod.rs:316-336`) currently teaches the
model bare names, and the unknown-tool message (`tools.rs:381-387`) advertises `bash` first. Both
must say the prefixed name, with the bare one as the fallback.

### ADR-6 — The OFF transition is a modal, reusing the delete composition
**Chosen:** `State.oauth_off_confirm: bool`; a `settings::connection` panel drawn in `window::view`'s
layer, composed like `delete_panel` (`session_view.rs:220-332`): scrim, `k.elevate`, `El::modal`,
Cancel autofocused, destructive button last.
**Beat:** a two-step press (first press arms, label becomes "Turn off?"). It needs a timer or a
hidden armed state; while armed the switch either lies about its state or the user cannot tell
whether the second press is required.
**Beat:** an inline confirm row under the switch. The consequence text is two lines and the row's
control column is 200 pt wide; the row would wrap into the description and read as more copy.
**Cost:** ~50 lines and one branch in `window::view`, both already patterned.

### ADR-7 — REQ-7's palette is duplicated in core, with a parity test
**Chosen:** `crates/bionichat-core/src/oauth/consent.rs` holds `PALETTE_DARK` / `PALETTE_LIGHT` as
`&str` hex constants; `crates/bionichat`'s tests compare them to `theme::theme(dark).authored("v2-…")`.
**Beat:** depending on `rune-theme-opencode` from `bionichat-core`. That drags Rune (winit, wgpu)
into the crate CI builds on a bare runner — the exact contract `.github/workflows/check.yml` says
must not break.
**Beat:** hand-picked colours with no test. Same drift, no alarm; the theme is a pinned git rev that
will be bumped.
**Cost:** the numbers live twice, and a Rune bump turns the parity test red — which is the point.

### ADR-8 — The consent page follows `prefers-color-scheme`
**Chosen:** both palettes as CSS custom properties under `@media (prefers-color-scheme: …)`.
**Beat:** hardcoded dark. Defensible for a local tool and half the CSS, but the app itself is
theme-adaptive (`window.rs:280` `theme::kit(cx.system_dark())`), so dark-only reproduces today's
defect in the opposite direction: a light-desktop user gets a page that is not their app.
**Cost:** ~20 extra custom properties and a light palette that must be kept honest by the same
parity test.

---

## 4. Decision table

| # | Question | Option A | Option B | Chosen | Why the loser lost | Settled at |
|---|---|---|---|---|---|---|
| D1 | Where the clipboard action lives | Button in the Address row | Click-to-copy on the value | A | no disabled state, not measurable, undiscoverable | `connection.rs:29-84`, `rune/clipboard/tx.rs:38` |
| D2 | Rename storage | `Client.name` + token rewrite | `labels: client_id→name` map | A | two sources for one string; the consent page reads `Client.name` | `oauth/store.rs:52-58,302-311`; `oauth/http.rs:120-147` |
| D3 | Rename key | `client_id` | grant `family` | `client_id` | a family dies on re-authorization; the user's name should not | `oauth/store.rs:39-40,330-372` |
| D4 | Client at initialize | grant display + `client_id` stamped | re-key sessions by `client_id` | A | forks live sessions; not needed for the question | `hub/http.rs:166-171,331-404` |
| D5 | Activity client field | display name (snapshot) | `client_id` (+ resolve in UI) | name | a log line should read on its own; the filter uses `client_id` on sessions | `hub/activity.rs:117-137` |
| D6 | Filter surface | per-grant "Show sessions" + one chip | chip per client in the sidebar | A | Hick's 7 (gate counts `role=radio` per group); churns the sidebar's 28 pt rhythm | `ergonomics.rs:436-478` |
| D7 | Add-server input | 4 fields + transport | paste-a-config JSON | A | owner asked for fields; JSON quoting is the repo's proven trap | `registry.rs:200-283`, `hub/tools.rs:46-53` |
| D8 | Add-server validation | `Transport::validate()` + `Registry::add()` | duplicate the rules in the form | A | one rule, one place; `parse_anthropic` reuses it with its JSON path as prefix | `registry.rs:231-265` |
| D9 | Tool naming | always prefix + bare aliases | prefix only on collision | always | a name that changes under a connected client is a moving contract | `hub/tools.rs:235-262` |
| D10 | Read-only lookup for prefixed names | strip namespace via the registry | keep the `__`/any-server fallback | A | a read-scope token can no longer call `core_read` (fail-closed but broken) | `hub/tools.rs:188-203` |
| D11 | OFF confirmation | modal | two-step press | modal | hidden armed state; the switch cannot show it truthfully | `session_view.rs:220-332`, `window.rs:319-324` |
| D12 | Consent scheme | `prefers-color-scheme` | dark-only | A | the app follows the system; dark-only repeats today's mismatch | `window.rs:280` |
| D13 | Consent palette source | duplicate + parity test | `rune-theme-opencode` in core | duplicate | Rune in core breaks the bare-runner CI contract | `check.yml:30-45` |

---

## 5. Per-REQ file map, smallest change, deliberately skipped

### REQ-1 — Copy
| File | Change |
|---|---|
| `crates/bionichat/src/settings/connection.rs` | build the URL from `s.link`, add the Copy `Button` (disabled + help) to the Address control row |
| `crates/bionichat/src/state/scenes.rs` | `seed_connection` keeps the link; new `seed_connection_off` with `link = None` for the disabled case |
| `crates/bionichat/tests/ergonomics.rs` | add `settings-connection-off` to `SCENES`; require the text "Copy" in `settings-connection` |

**Smallest correct change:** ~18 lines in one function, one new scene.
**Skipped:** a "Copied" toast or checkmark (the old card had none; a transient state needs a timer);
copying the loopback URL; a keyboard shortcut.

### REQ-2 — Rename
| File | Change |
|---|---|
| `crates/bionichat-core/src/oauth/store.rs` | `rename_client(client_id, name) -> Result<(), String>`; reuse `clean_name`; refuse empty |
| `crates/bionichat-core/src/oauth.rs` | `Hub::rename_client` (public), `Grant.client_id` + `GrantView.client_id` |
| `crates/bionichat/src/state.rs` | `RenameDraft { client_id, edit: TextEdit, error }` on `State` |
| `crates/bionichat/src/settings/connection.rs` | `grant_row` draws either the name + Rename/Save/Cancel or the draft |
| `crates/bionichat/src/state/scenes.rs` | `seed_connection` seeds two grants with different, long names |
| `crates/bionichat-core/src/hub/tests/oauth.rs` | 2 `Grant {}` literals gain `client_id` |

**Smallest correct change:** one store method, one hub method, one draft struct, one row branch.
**Skipped:** rename history, uniqueness across clients, a rename for the built-in "Anonymous" label;
renaming from the consent page.

### REQ-3 — Per-client activity
| File | Change |
|---|---|
| `crates/bionichat-core/src/oauth.rs` | `Grant.client_id` (shared with REQ-2) |
| `crates/bionichat-core/src/hub/sessions.rs` | `ChatSession.grant_client: Option<String>` (`serde(default)`), `Hub::tag_session_grant` |
| `crates/bionichat-core/src/hub/http.rs` | pass `grant.as_ref()` into `resolve_session`; tag the row after it exists; add `client=` to the minted log line |
| `crates/bionichat-core/src/hub/activity.rs` | `ActivityEntry.client: Option<String>` (`serde(default)`); `note()` reads it off the session |
| `crates/bionichat/src/state.rs` | `client_filter: Option<String>`; resolution helper `client_name(state, visit) -> Option<String>` |
| `crates/bionichat/src/sidebar.rs` | the filter chip above `SidebarSection::new("Sessions")` |
| `crates/bionichat/src/session_view.rs` | client name as a muted tag in the header |
| `crates/bionichat/src/settings/connection.rs` | "Show sessions" on the grant row |
| `crates/bionichat/src/main.rs` | `stamp()` already covers `grants`; add `v.client`/client_id to the visits part if the filter must repaint on rename |

**Smallest correct change:** two optional fields, one tag call, one filter.
**Skipped:** free-text search; per-row client subtitles in the sidebar (they need the 44 pt two-line
row and a `text_muted` override, or the ergonomics contrast gate goes red — F11); an activity view
grouped by client.

### REQ-4 — Add server
| File | Change |
|---|---|
| `crates/bionichat-core/src/registry.rs` | `Transport::validate()`; `add(registry, spec)`; `parse_anthropic` calls `validate()` with its JSON path as the message prefix |
| `crates/bionichat-core/src/hub/mod.rs` | `Hub::add_server`, `Hub::remove_server` (both go through `registry::save`) |
| `crates/bionichat-core/src/hub/tools.rs` | always `spec.advertised`; legacy bare aliases; `tool_is_read_only` strips a namespace |
| `crates/bionichat-core/src/hub/mod.rs` | briefing and unknown-tool message name the prefixed tool |
| `crates/bionichat/src/state/servers.rs` | `ServerDraft` (5 fields + transport + error) + `parse_args`/`parse_headers` |
| `crates/bionichat/src/settings/servers.rs` | the Add card and Remove button |
| `crates/bionichat-core/src/hub/tests/tools_list.rs` | names become `core_read`, … ; a new test asserts `bash` still routes |
| `crates/bionichat-core/src/hub/tests/oauth.rs` | new: a `mcp:call:read` token calls `core_read` (200), and a write tool still 403s |

**Smallest correct change:** one validator, two hub methods, three lines in `tools_union`, one
draft, one card.
**Skipped:** editing an existing server (remove + add covers it), autorestart toggle, env/header
secret entry beyond the JSON object, OAuth-protected remote servers, import from a URL.

### REQ-5 — OFF confirmation
| File | Change |
|---|---|
| `crates/bionichat/src/state.rs` | `oauth_off_confirm: bool` |
| `crates/bionichat/src/settings/connection.rs` | the switch's press sets the flag when turning off; `off_confirm(s, k, layer)` panel |
| `crates/bionichat/src/window.rs` | draw the panel when the flag is set |
| `crates/bionichat/tests/ergonomics.rs` | a scene `settings-oauth-off` + a text assertion |

**Smallest correct change:** one bool, one panel, one branch.
**Skipped:** a confirm for ON (owner said one press is fine), a "type OFF to confirm" input.

### REQ-6 — Copy audit
| File | Change |
|---|---|
| `crates/bionichat/src/settings/connection.rs` | six description strings, one `help`, one empty-state string |
| `crates/bionichat-core/src/oauth.rs` | `local_stamp` → date-only for the two grant labels (see §6) |

No structural change. §6 has the exact words.

### REQ-7 — Consent page
| File | Change |
|---|---|
| `crates/bionichat-core/src/oauth/consent.rs` (new) | `PALETTE_DARK`/`PALETTE_LIGHT`, `page(&Requested, requested_scope) -> String`, `escape` |
| `crates/bionichat-core/src/oauth/http.rs` | `mod consent;` and `consent_page` delegates (file is 554 lines; +120 would breach 600) |
| `crates/bionichat-core/src/oauth.rs` | `mod consent;` |
| `crates/bionichat/tests/consent.rs` (new) | palette parity against `rune-theme-opencode`, contrast floors, no raw palette hex outside `consent.rs` |

**Smallest correct change:** move the function, restyle, add the parity test.
**Skipped:** a logo image (the page has no asset route that is safe to inline beyond `logo.svg`,
which is a public asset — could be added later), custom fonts (Inter would need a served font route
and ~300 KB), client-side JS, a CSP header.

---

## 6. REQ-6 — exact final wording

Audited from the rendered tree of `settings-connection` (the baseline render at the end of §9 Phase 0), not from the source comments.

| Row | Now | After |
|---|---|---|
| Address | "The public endpoint this machine answers on. Start and stop it here; the link below changes when it comes up." | **"" (no description)**. The value shows the host, the dot shows up/off, the toggle says Start/Stop. The Copy button carries `.help("Copy the MCP URL")`, which is a control's description, not page copy. |
| Port | "" | **""** (unchanged) |
| Sessions | "" | **"Clients that have connected."** — the number alone cannot say whether it counts live chats or every visit |
| Require OAuth | "Every /mcp call must present a token issued here. Turning this on revokes every existing grant: each client authorizes again through the approve page." | **"Turning this on revokes every grant, so each client approves again. Turning it off revokes them too, and the address answers 404 until it is back on."** |
| Revoke all grants | "Every client must authorize again. The tunnel address stays the same." | **"Every client must approve again. The address stays."** |
| Grant row (new subtitle line rule) | "`mcp:list mcp:call:read mcp:call:write` · issued 2026-12-01 14:02 · last used 2026-12-02 09:11" | **"Full access · since 2026-12-01 · last used 2026-12-02"**, with `Full access` when all three scopes are held, `Read + list` for the read pair, `List only` otherwise, and `never` for a grant with no use. Scope jargon is not information a user can act on; the three words are. This drops the time of day from both labels: `GrantView::issued_label`/`last_used_label` switch `local_stamp` (`oauth.rs:165-183`) to a date-only format — one helper change, in `oauth.rs`, not in the page. |
| Empty grant list | "No client is authorized yet." | **"No client has approved yet."** ("authorized" is the RFC's word, "approved" is the button's) |
| Hidden sessions | "" | **""** (unchanged) |

Rules applied: a sentence stays only if it says something the control cannot — a consequence
(grant loss, 404, re-approval) or a definition the label cannot give. Cut: what the row already
shows, any reference to the deleted link card, and the RFC vocabulary.

### 6.1 REQ-5 confirmation copy (exact)

- title: **"Turn OAuth off?"**
- body: **"Every grant is revoked, so each client must approve again. The address stops answering
  until you turn this back on; the older /s/<secret>/mcp link keeps working."**
- buttons: **Cancel** (focused) and **Turn OAuth off** (danger).

The `/s/<secret>/mcp` string is literal — it is the route name (`hub/mod.rs:414`), not a value, so
it carries no credential and may be drawn. The scene check forbids a 64-hex run anywhere
(`ergonomics.rs:293-310`), which this text cannot trip.

---

## 7. REQ-7 — palette, layout, states

### 7.1 Palette (measured from the pinned theme, `themes/opencode/assets/theme.json`, rune rev `4918969`)

Contrast figures computed with the WCAG 2.x formula (`srgb → linear → relative luminance`) on the
surface named in the last column — the same formula `ergonomics.rs:150-191` uses.

| Role | Dark | Light | Token (theme.json key, under `v2-`) | Contrast on its surface |
|---|---|---|---|---|
| page | `#161616` | `#ffffff` | `background-bg-base` | — |
| card | `#242424` | `#fafafa` | `background-bg-layer-01` | 1.27:1 vs page (decorative, as in the app) |
| card edge | `#363636` | `#e6e6e6` | `border-border-muted` `#ffffff14` / `#00000014` composited over the card | decorative only — 1.27:1, never a control edge |
| body ink | `#fafafa` | `#161616` | `text-text-base` | 14.87:1 / 17.34:1 on card |
| secondary ink | `#aeaeae` | `#5c5c5c` | `text-text-muted` | 7.00:1 / 6.41:1 on card |
| faint ink | `#808080` | `#808080` | `text-text-faint` | 3.93:1 / 3.78:1 — **checkbox/radio edges only, never body text** |
| approve fill | `#dbdbdb` | `#242424` | `background-bg-icon-button-contrast` | ink `#161616` / `#ffffff`: 13.07:1 / 15.52:1 |
| deny / neutral fill | `#242424` (6% white over page) | `#ffffff` | `background-bg-button-neutral` `#ffffff0f` / `#ffffffff` | ink body: 14.87:1 / 18.10:1 |
| focus ring | `#a2bcff` | `#3b5cf6` | `icon-icon-accent` / `background-bg-accent` | 8.26:1 / 4.97:1 on card |
| danger (deny hover/ink if needed) | `#f17471` | `#b82d35` | `state-fg-danger` | 6.44:1 / 5.81:1 |

Radius: `8` for the card (`k.radius.lg`), `6` for buttons and checkboxes (`k.radius.md`,
`widgets.rs` card = 8). Type: title **15/20** (the app's dialog title, `session_view.rs:231-236`),
body **13/20** (`widgets::BODY`), caption **11/16** (`k.ty.caption`). Widths: card `max-width: 26rem`
(416 px), padding `24`, gap `16` between sections, `8` between a checkbox and its label.

### 7.2 Layout

```
┌ card 416 × auto, radius 8, fill layer-01, 1px border-muted ──────┐
│  Bionichat  (caption 11/16, muted)                              │
│  <Client name> wants to use tools on this computer  (15/20)     │
│  Approving gives it a token until you revoke it in Settings.    │
│                                                    (13/20 muted)│
│  ── 1px border-muted ────────────────────────────────────────── │
│  ☑ List tools and ping                        (24pt rows, 13/20)│
│  ☑ Call read-only tools                                         │
│  ☑ Call tools that change this machine                          │
│  ── 1px border-muted ────────────────────────────────────────── │
│                                    [ Deny ]  [ Approve ]        │
└─────────────────────────────────────────────────────────────────┘
```

- Approve = filled (`#dbdbdb`/`#242424`), Deny = neutral. Deny comes first in DOM order so it is the
  left button and Approve is the primary at the right, which is the platform order on both Linux and
  Windows.
- Buttons are `h 32`, `padding-inline 12`, `radius 6` — the app's 24 pt control scaled to a web
  page, and 8 pt above WCAG's 24 px floor.
- Every checkbox row is a `<label>` with `min-height: 24px`, `display: flex`, `gap: 8px`, so the
  whole row is the target.
- `:focus-visible` draws `outline: 2px solid var(--focus); outline-offset: 2px` on buttons and
  checkbox rows, with `:focus:not(:focus-visible)` cleared.
- `prefers-reduced-motion` disables the 120 ms hover/active transition.
- `prefers-color-scheme: light` swaps the custom properties; the markup is identical.

### 7.3 Single source of truth

`consent.rs` holds the hexes. `crates/bionichat/tests/consent.rs` asserts each one equals
`rune_theme_opencode::theme(dark).authored("v2-…")`, converted with `rune::color::srgb_encode`
(F18/F19). A Rune bump that changes a token turns that test red — which is the desired alarm, not a
nuisance.

---

## 8. Risks

Severity: **B**locker (no build), **M**ajor (must be mitigated before merge), **m**inor.
Likelihood: H/M/L. Every row names the check that catches it.

| id | Risk | Sev | Lik | Owner | Check |
|---|---|---|---|---|---|
| R1 | The rename rewrites `oauth.json` and corrupts the 3 live ChatGPT grants (3 families on the Windows install) | **B** | L | builder | core test: two clients, one with a name containing `"` `\` `é` and 64 chars; rename; drop and re-attach the vault; `verify_bearer` still returns the grant and `serde_json::from_str::<Store>` succeeds. Plus: hash count and family ids in `oauth.json` unchanged across a rename (owner reads the Windows file before/after; the plan does not touch that box) |
| R2 | `sessions.json` / `activity.jsonl` schema change breaks a running install | **M** | M | builder | new fields are `#[serde(default)] Option<String>`; test loads a **copy** of this box's real `sessions.json` and `activity.jsonl` (F13/F14) and asserts 4 rows / no error |
| R3 | JSON escaping on Windows: a rename with a quote or a backslash, or a command like `C:\Program Files\node\npx.cmd` | **M** | H | builder | round-trip tests through `registry::save`/`load` and `Vault::save`/`attach`, then `python3 -c 'json.load(...)'` on the written file; assert `\\` and `\"` survive and the args array is not split |
| R4 | Clippy `-D warnings` with `too_many_lines = 100` (workspace lint) on the new form and the consent page | **M** | M | builder | `cargo clippy --workspace --all-targets -- -D warnings`; the add form is split into `add_card` + `draft_row`; the consent page moves to its own file |
| R5 | `tools_union` always-prefix breaks a live model's tool names | **M** | M | builder | rewritten `tools_list` test; a new test calls `bash` (bare) and `core_bash` (prefixed) in one hub and both reach the tool; the briefing names `core_bash` |
| R6 | Read-scope token can no longer call `core_read` (the scope gate fails closed → 403) | **M** | H | builder | new oauth test: `mcp:call:read` token → `tools/call core_read` = 200; `mcp:call:read` token → `core_bash` = 403 with `mcp:call:write` |
| R7 | **The file-size gate is already red** (`state.rs` 602 lines) — every ACC below runs on a tree that fails its own constraint | **B** | certainty | planner→builder | `bash scripts/check-file-size.sh` must exit 0 at step 0.1, before any feature work |
| R8 | The ergonomics gate cannot see the new controls because no scene seeds grants or a link | m | M | builder | `settings-connection` seeds 2 grants (one 40-char name); `settings-connection-off` sets no link; `scene_text_failures` requires "Copy" and "Rename" |
| R9 | A disabled Copy is only visible as `opacity: 0.5`; the tree has no `disabled` key (F6) | m | M | builder | ACC-1.3 asserts `opacity < 1.0` on the Copy node in `settings-connection-off` and `== 1.0` in `settings-connection` |
| R10 | Palette drift on a Rune bump silently restyles the page | m | M | builder | the parity test in §7.3 |
| R11 | The owner's REQ-5 belief (the hub opens) gets shipped in the dialog copy | **M** | M | reviewer | the dialog text is quoted in ACC-5.2 and must contain "404", not "anyone with the link" |
| R12 | Windows build tree at `C:\Users\youssefvdel\Projects\bionichat-oauth-test` goes stale against the new schema | m | L | owner | not run by this plan; the schema is additive, so an old build reading the new file still loads |

Unmitigated Blockers: **R7** (must be cleared before step 1) and **R1** (must have its test before
REQ-2 lands). No build starts with either open.

---

## 9. Ordered steps

Each step names its file and the command that proves it. `ACC-n.m` ids are referenced by the
reviewer. Run from the repo root. Sequencing inside a phase is the build order.

### Phase 0 — baseline

**Step 0.1 — Commit the working tree so the plan has a baseline.**
`git add -A && git commit -m "wip: checkpoint before four-features"` (owner approves; this is the
only irreversible-ish step and it is reversible).
**ACC-0.1** `git status --porcelain` prints nothing.

**Step 0.2 — Clear the file-size gate (R7).**
Split `crates/bionichat/src/state.rs` (602 → ≤600): move `Call`, `Body`, `Status`, `FileKind` and
their `impl`s into `crates/bionichat/src/state/call.rs`, re-exported from `state.rs` (`pub(crate)
use call::{Body, Call, FileKind, Status};`). No behaviour change.
**ACC-0.2** `bash scripts/check-file-size.sh; echo $?` prints `0`.
**ACC-0.3** `cargo test -p bionichat` still passes and
`cargo clippy --workspace --all-targets -- -D warnings` is clean.
**Baseline render, for later comparison:**
`./target/debug/bionichat --tree /tmp/opencode/base.json --scene settings-connection --size 1280x720`
then `python3 -c "import json;d=json.load(open('/tmp/opencode/base.json'));print(len(d['elements']))"`
→ 127 elements today.

### Phase 1 — Connection page UI (REQ-1, REQ-6, REQ-5 in one pass over one file)

**Step 1.1 — REQ-6 wording.** Replace the six strings listed in §6 in
`crates/bionichat/src/settings/connection.rs`.
**ACC-1.1** `rg -n "the link below changes" crates/bionichat/src/settings/` prints nothing (exit 1).
**ACC-1.2** `rg -n "Turning this on revokes every grant, so each client approves again" crates/bionichat/src/settings/connection.rs` finds it.

**Step 1.2 — REQ-1 Copy.** In `public_link`, build
`let url = s.link.as_ref().map(|base| format!("{}/mcp", base.trim_end_matches('/')));` and add the
button to the control row before the toggle.
**ACC-1.3** Render and read the tree:
```sh
./target/debug/bionichat --tree /tmp/opencode/conn.json --scene settings-connection --size 1280x720
python3 -c "
import json
els=json.load(open('/tmp/opencode/conn.json'))['elements']
c=[e for e in els if e.get('label')=='Copy']
assert len(c)==1, f'expected one Copy, got {len(c)}'
c=c[0]
assert c['role']=='button' and c['opacity']==1.0, c
w,h=c['rect'][2],c['rect'][3]
assert w>=24 and h>=24, (w,h)
print('copy ok', w, h)
"
```
Exits non-zero with the node printed when the button is missing, dimmed, or under 24 pt.
**ACC-1.4** The disabled case, once the `settings-connection-off` scene exists (step 1.4):
```sh
./target/debug/bionichat --tree /tmp/opencode/off.json --scene settings-connection-off --size 1280x720
python3 -c "
import json
els=json.load(open('/tmp/opencode/off.json'))['elements']
c=[e for e in els if e.get('label')=='Copy']
assert len(c)==1, len(c)
assert 0.0 < c[0]['opacity'] < 1.0, c[0]['opacity']
print('copy dimmed', c[0]['opacity'])
"
```
Fails when the button is missing or still full-strength with no link.
**ACC-1.5** The URL built is `<base>/mcp` with no `//`: a `#[test]` in `state/tests.rs` over a
small `copy_url(link: Option<&str>) -> Option<String>` helper (extract it so it is testable without
a window): `None → None`, `"https://h/" → Some("https://h/mcp")`.

**Step 1.3 — REQ-5 OFF confirmation.** `State.oauth_off_confirm: bool`; the switch press sets it when
`s.require_auth` is true; a `off_confirm` panel in `connection.rs` drawn from `window::view`; the
confirm calls `hub.set_require_auth(false)`.
**ACC-1.6** A scene `settings-oauth-off` (flag set) renders `role: "dialog"` with the label
"Turn OAuth off?" and the text "answers 404".
**ACC-1.7** `rg -c "anyone with the" crates/bionichat/src/` → no match: the false claim never lands.

**Step 1.4 — Scene fixtures (R8).** `seed_connection` gains two `GrantView`s with `client_id`s and
distinct names (one 40 characters); new `seed_connection_off` (no link, no grants); new
`seed_oauth_off`; add all three to `scenes()` **and** to `SCENES` in `tests/ergonomics.rs`.
**ACC-1.8** `cargo test -p bionichat` passes and the failure message for a deliberately broken
threshold names one of the new scenes (break `MIN_TARGET` to 30 and watch it fail, then revert).

**Step 1.5 — Text assertions.** Extend `scene_text_failures` for `settings-connection`: require
"Copy" and "Rename"; forbid "issued" (the jargon word the new grant line drops).
**ACC-1.9** `cargo test -p bionichat --test ergonomics` passes; delete the Copy button and it fails.

### Phase 2 — identity and rename (REQ-3 core, then REQ-2)

**Step 2.1 — `Grant.client_id`.** Add the field to `Grant` and `GrantView`
(`crates/bionichat-core/src/oauth.rs:133,148`), fill it in `store.rs:261,277`, fix the two `Grant {}`
literals in `oauth.rs` tests.
**ACC-2.1** `cargo test -p bionichat-core oauth` passes.

**Step 2.2 — Session identity.** `ChatSession.grant_client: Option<String>` with `#[serde(default)]`;
`Hub::tag_session_grant(&self, sid, grant: Option<&Grant>)`; `resolve_session` takes
`grant: Option<&Grant>` and calls it after the row exists; the minted log line gains `client=`.
**ACC-2.2** New test `a_session_records_the_grant_that_opened_it`: register + authorize + call
`initialize` with a bearer, then `hub.visits()[0].grant_client == Some(client_id)`.
**ACC-2.3** Old file still loads: point a hub at a copy of this box's `sessions.json`, assert 4
visits and `grant_client == None` on each.

**Step 2.3 — Activity client.** `ActivityEntry.client: Option<String>`, filled in `note()` from the
session behind `entry.chat`.
**ACC-2.4** New test in `hub/tests/redaction.rs` style: open a session, tag it with a grant, run one
`note`, then `rg '"client":"<name>"' activity.jsonl` on the temp file — or assert
`hub.activity()[0].client == Some(name.into())` in the test.

**Step 2.4 — `Vault::rename_client`.** As ADR-2.
**ACC-2.5** Test `a_rename_survives_a_restart_and_keeps_every_token`: two clients (`ChatGPT`,
`ChatGPT work`), issue 2 token pairs each, rename client 2 to `Work — "main" \\ é` (64-char cap
applied), drop the vault, re-attach, then: `grants()` shows the new name twice, `verify_bearer` on
each of the 4 access tokens still succeeds, and the file parses with `serde_json`.
**ACC-2.6** `rg -c '"hash"' oauth.json` before == after the rename (hash count unchanged).

**Step 2.5 — Rename UI.** `RenameDraft` on `State`, the row branch, Save/Cancel, Escape.
**ACC-2.7** Render `settings-connection`: two grant rows, each with a "Rename" label; the tree's
text includes the seeded long name truncated, not overflowing (the ergonomics bounds check covers
this).

**Step 2.6 — Display the client on a session.** `session_view` header tag; `client_name(state,
visit)` resolves `grant_client → grants[].client`, falling back to `visit.client`.
**ACC-2.8** A `state/tests.rs` unit test over `client_name`: grant present → new name; grant
revoked (absent) → the stored snapshot; neither → `None`.

### Phase 3 — filter (REQ-3 UI)

**Step 3.1 — "Show sessions" + chip.** `State.client_filter`; the grant row's button; the chip in
`sidebar.rs` above the Sessions section; `session_rows` filters on `client_id`.
**ACC-3.1** `state/tests.rs`: 3 visits across 2 clients, filter set → `filtered_visits` returns 2,
chip text is the client's name, clearing returns 3.
**ACC-3.2** Render a scene with the filter set and assert the chip's label is drawn and that the
other client's session title is **not** in the tree.

### Phase 4 — add server and always-prefixed names (REQ-4, riskiest, shipped alone)

**Step 4.1 — `Transport::validate()` + `Registry::add`.** One rule set; `parse_anthropic` prefixes
its JSON path onto the same messages.
**ACC-4.1** `cargo test -p bionichat-core registry` passes, including the four existing
`parse_anthropic` tests unchanged in what they assert (`both`, `mcpServers`, `invalid JSON at line 1`).
**ACC-4.2** New: `add(&mut r, spec)` with (a) empty name, (b) `a__b`, (c) duplicate name, (d)
namespace collision with `core`, (e) stdio with empty command, (f) `ftp://x` → six distinct errors.

**Step 4.2 — always prefix + legacy aliases + read-only fix.** `tools_union` always advertises
`spec.advertised`; insert the bare name into `routes` when its raw count is 1; `tool_is_read_only`
resolves `<namespace>_<tool>` through `self.registry()`.
**ACC-4.3** Rewritten `tools_list_is_the_union_of_both_servers` expects
`["core_read","core_write","core_edit","core_bash","core_skill"]`.
**ACC-4.4** New test: a hub where one server provides `read`; `tools/call` with `name: "read"`
succeeds, and with `name: "core_read"` succeeds. Both return the same text.
**ACC-4.5** New oauth test: `mcp:call:read` token → `core_read` = 200; → `core_bash` = 403 with
`mcp:call:write`.

**Step 4.3 — Briefing and error text.** `hub/mod.rs` briefing names `core_bash` etc.; the
unknown-tool message leads with the prefixed name.
**ACC-4.6** `rg -n '"`bash` runs any shell' crates/bionichat-core/src/hub/mod.rs` → no match;
`rg -n 'core_bash' crates/bionichat-core/src/hub/mod.rs` → a match.

**Step 4.4 — `Hub::add_server` / `remove_server`.** Both read → mutate → `registry::save`;
`add` calls `forget(&name)` first so a re-add cannot reuse a dead session.
**ACC-4.7** Test: add a second stdio server pointing at the same `core` binary under a new name →
`tools/list` shows `notes_read` **and** `core_read`; remove it → `notes_read` gone from the list and
no `notes__` key remains in `policies`.

**Step 4.5 — The form.** `ServerDraft` in `state/servers.rs` (`parse_args`, `parse_headers`,
`build() -> Result<ServerSpec, String>`), the Add card and Remove button in `settings/servers.rs`.
**ACC-4.8** `state/servers.rs` unit tests: args `["-y","@scope/pkg","C:\\\\Program Files\\\\x"]`
round-trips to 3 items with the backslashes intact; headers `{"Authorization":"Bearer x"}` → 1 pair;
`["a"` → an error naming args.
**ACC-4.9** Render `settings-servers`: the tree contains the field labels "Name", "Command",
"Arguments", "Add"; every target ≥ 24 × 24 (the gate checks it).

### Phase 5 — consent page (REQ-7)

**Step 5.1 — Move the page.** New `oauth/consent.rs` with `page()` and `escape()`; `http.rs` keeps a
thin `consent_page` delegating to it.
**ACC-5.1** `bash scripts/check-file-size.sh` exits 0 and `wc -l crates/bionichat-core/src/oauth/http.rs`
drops by ~70.

**Step 5.2 — Restyle.** The two palettes as custom properties, the layout of §7.2.
**ACC-5.2** `cargo test -p bionichat-core consent` — new unit tests:
`page_uses_only_the_palette_constants` (every `#rrggbb` in the output is a constant from the module),
`escape_covers_markup` (existing, moved), and a body-text floor test that parses the constants and
asserts ≥ 4.5:1 for body ink on the card and ≥ 3:1 for the checkbox edge.
**ACC-5.3** Live fetch, no browser. The headless binary takes `--port`, `--root`, `--skills`,
`--public-url` and nothing else (`crates/bionichat-core/src/main.rs:8-28`), so the state dir is
isolated through `HOME`:
```sh
HOME=/tmp/opencode/hubstate ./target/debug/bionichat-core --port 8799 --root /tmp/opencode &
curl -s -X POST http://127.0.0.1:8799/register -H 'content-type: application/json' \
  -d '{"client_name":"Probe","redirect_uris":["https://x.test/cb"],"token_endpoint_auth_method":"none"}'
curl -s "http://127.0.0.1:8799/authorize?response_type=code&client_id=<id>&redirect_uri=https%3A%2F%2Fx.test%2Fcb&code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM&code_challenge_method=S256" \
  | tee /tmp/opencode/consent.html | rg -c 'prefers-color-scheme'   # 1
rg -c '#dbdbdb' /tmp/opencode/consent.html                          # 1
rg -c 'f6f6f4' /tmp/opencode/consent.html                           # 0 (the old light page is gone)
```

**Step 5.3 — Palette parity.** `crates/bionichat/tests/consent.rs`.
**ACC-5.4** `cargo test -p bionichat --test consent` passes; change one hex in `consent.rs` and it
fails naming the token.

### Phase 6 — close

**Step 6.1** Update `docs/tasks/four-features/plan.md` status, and `CONSTRAINTS.md` only if a new
rule was added (it was not).
**ACC-6.1** `git diff --stat` matches the file map in §5.

---

## 10. Test plan — the four cases per REQ

| REQ | Hardest case | Failure path | Empty set | Large case |
|---|---|---|---|---|
| 1 | base URL with a trailing slash → no `//mcp` | no link → button disabled (`opacity 0.5`) | no grant, no link scene | a 200-char tunnel host still fits the row (bounds check) |
| 2 | name `Work — "main" \\ é` + 64 chars, two clients, 4 tokens | empty name refused with a message; `oauth.json` unreadable → store starts empty, page still opens | zero grants → "No client has approved yet." | 12 grants → the card scrolls, Hick's limit untouched |
| 3 | 3 clients × 2 sessions, one revoked | a session whose grant was revoked still shows the snapshot name | a call with no chat → `client: None`, no crash | 500 activity rows → one lock read per note, measure the write rate |
| 4 | `C:\Program Files\node\npx.cmd` + backslash args | url `ftp://`, both transports, dup namespace | registry with only `core` → adding a server works | 20 servers × 30 tools → the alias map rebuilds in one pass |
| 5 | OFF with 3 live grants | press Cancel → nothing written to `oauth.json` | enforcement already off → the switch does nothing | — |
| 6 | n/a (copy) | the forbidden-string check for the deleted card's text | empty grant list string | description wraps at 720 pt without overflow |
| 7 | 64-char client name with `<`, `"`, `&` in it | a client name of only markup → escaped, no injection | no scopes ticked → the form still posts, `access_denied` | all three scopes + a 64-char name → the card does not overflow 416 px |

Generation: property-style for the rename (random 1..=64-char names from a charset including `"`,
`\`, `&`, `<`, emoji) — `proptest` is **not** installed and this plan does not add a dependency; a
fixed table of 20 adversarial names is enough and is what the step specifies.

---

## 11. Rollout, rollback, stop metric

There is no fleet: one desktop app per machine, launched by the owner. A canary is therefore a
*sequencing* decision, not a deployment one.

- **Ship 1:** Phase 1 (REQ-1, REQ-5, REQ-6) — UI only, no store or routing change. Revert = one
  commit; nothing on disk changes shape.
- **Ship 2:** Phase 2 + 3 (REQ-3 core + REQ-2 + filter) — two additive `serde(default)` fields and
  one write path on `oauth.json`. Revert leaves the new fields in the files, which the old build
  ignores; the rename already written to `oauth.json` stays (a name, not a credential).
- **Ship 3:** Phase 4 (REQ-4) alone, because it changes the advertised tool contract for live
  clients. Revert = one commit; `registry.json` may already hold a user-added server, which the old
  build reads fine (`namespace: None` and `builtin: false` are already in the schema).
- **Ship 4:** Phase 5 (REQ-7) — cosmetic, no state.

**Verification on the live install after each ship:** the owner connects ChatGPT once and runs one
tool. That is the only end-to-end check that the grants and the tool names still work, and it
happens on the Windows box, which this plan does not touch.

**Stop metric:** `rg -c "unknown tool" activity.jsonl` (or the same string in `tunnel.log` /
`requests.jsonl`) must be **0** after ship 3. Any increase means the legacy alias path failed →
revert ship 3 before touching anything else. Secondary: the tool count in a client's `tools/list`
must not drop (it grows from 5 to 5 prefixed + 5 aliases are *not* advertised, so the list shows 5).

**Rollback:** `git revert <commit>` per ship. No migration runs forward-only; `oauth.json` and
`sessions.json` stay readable by the previous build because every new field is optional.

---

## 12. Definition of done — commands, not adjectives

Run in this order; each must exit 0.

```sh
bash scripts/check-file-size.sh
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p bionichat-core
cargo test -p bionichat
./target/debug/bionichat --tree /tmp/opencode/done.json --scene settings-connection --size 1280x720
rg -c '"label":"Copy"' /tmp/opencode/done.json      # 1
rg -c 'Rename' /tmp/opencode/done.json             # >= 1
rg -c 'Show sessions' /tmp/opencode/done.json      # >= 1
./target/debug/bionichat --tree /tmp/opencode/off.json --scene settings-connection-off --size 1280x720
rg -n 'the link below changes' crates/bionichat/src | wc -l   # 0
cargo test -p bionichat --test consent
```

Manual, one look each (a screenshot, not a claim):

1. The consent page in a dark browser and a light browser.
2. The rename draft open, typed into, saved, and still there after restarting the app.
3. The OFF dialog: Cancel leaves enforcement on.

Not in scope of "done": the Windows box. The owner runs `cargo test -p bionichat-core` there; this
plan only guarantees the code compiles for Windows by using `std` only and no `cfg(unix)` paths.

---

## 13. Build order and what ships together

| Ship | REQs | Why together | Revert risk |
|---|---|---|---|
| 1 | REQ-1, REQ-5, REQ-6 | one file (`settings/connection.rs`), one scene pass; copy and the confirm share the Address/OAuth rows | none (UI only) |
| 2 | REQ-3 + REQ-2 | REQ-2 needs `Grant.client_id`, which REQ-3 introduces; the rename is only visible on sessions once the session carries the client | low (additive fields) |
| 3 | REQ-3 filter | the filter needs ship 2's identity | none (UI only) |
| 4 | REQ-4 | changes the advertised tool contract; must be isolated so a bad deploy is one revert | medium (live clients) |
| 5 | REQ-7 | cosmetic; first thing cut if the appetite runs out | none |

Total: **7 REQs, 7 phases, 23 steps** (0.1–0.2, 1.1–1.5, 2.1–2.6, 3.1, 4.1–4.5, 5.1–5.3, 6.1).

---

## 14. Open items — what I could not verify, and one that closed while writing

- **OPEN-1 — the 3 live ChatGPT grants.** There is no `oauth.json` on this box (F12); the grants are
  on `C:\Users\youssefvdel\...\bionichat\oauth.json`, which the task forbids touching. R1's
  before/after hash check is therefore specified but not run. Everything about the rename is
  designed against the **code**, not against that file.
- **OPEN-2 — `link.rs` at HEAD.** It is not there (§0.1). The copy pattern was read from `4dc21a7`
  and from live usages in the working tree.
- **OPEN-3 — resolved.** The headless binary accepts `--port`, `--root`, `--skills`,
  `--public-url` only (`crates/bionichat-core/src/main.rs:8-28`); there is no `--state-dir`. ACC-5.3
  isolates the store with `HOME=/tmp/opencode/hubstate` instead, which is what `app::state_dir()`
  reads on Unix (`app.rs:72-74`). On Windows the same isolation needs `LOCALAPPDATA`
  (`app.rs:56-58`) — not needed here, since the Windows box is not touched.
- **OPEN-4 — `Rune`'s `disabled` rendering in the tree.** There is no `disabled` key (F6); the
  proof uses `opacity`, which is an implementation detail of `k.disabled_dim_alpha`. If a Rune bump
  changes it, ACC-1.4 breaks loudly rather than silently — acceptable, but it is a coupling worth
  naming.
- **OPEN-5 — Windows `%LOCALAPPDATA%`** is `...\AppData\Local\bionichat` (the memory note saying
  `%APPDATA%\com.bionichat.app\...` is the Tauri era and is stale; `app.rs:56-58` is the source).
  Not exercised here because the box is not touched.
- **OPEN-6 — whether ChatGPT asks for all three scopes.** REQ-6's "Full access" wording assumes it
  does. If a live grant holds only `mcp:list`, the row would read "List only" — correct, but worth
  one look on the Windows install when the owner next connects.

---

## 15. Review hooks

- Blocker/Major findings go in `docs/tasks/four-features/review/`, one id per problem, answered by
  editing this file.
- Machine-readable risks: `docs/tasks/four-features/risks.yaml`.
- Round count and status live in the header of this file.
