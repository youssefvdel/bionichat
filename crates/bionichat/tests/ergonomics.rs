//! The UI's measurable promises, checked against the rendered element tree.
//!
//! Rune can dump every element with its rect, role, fill and text colour
//! (`--tree`), so these are measurements of what the window actually draws, not
//! of what the source intends. `cargo test -p bionichat` runs them.
//!
//! Thresholds and why:
//!
//! - **24 × 24 px** — WCAG 2.2 SC 2.5.8 (Target Size, AA). A pointer target
//!   below that costs accuracy for no gain: Fitts' `ID = log2(D/W + 1)` grows
//!   as `W` shrinks, so halving a target's width adds a full bit of difficulty.
//! - **4.5 : 1** — WCAG 2.2 SC 1.4.3 for body text; **3 : 1** for large text
//!   (≥ 18.66 px bold or ≥ 24 px) and for the visible edge of a control whose
//!   boundary is its only affordance (SC 1.4.11).
//! - **≤ 7 options per decision** — Hick's law, `MT = b·log2(n + 1)`: past
//!   seven, each extra choice costs more than the one before it.
//! - **1280 × 720** — the floor the layout must survive; nothing may sit
//!   outside it.
//!
//! A test that cannot fail is decoration: break one threshold in `main.rs` and
//! the test goes red.

use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;

const WINDOW: (f64, f64) = (1280.0, 720.0);
const MIN_TARGET: f64 = 24.0;
const BODY_TEXT: f64 = 4.5;
/// SC 1.4.11: a control whose boundary is the only cue to its existence.
const UI_EDGE: f64 = 3.0;
/// Hick's law `MT = b·log2(n + 1)`: past seven options one decision costs more
/// than the one before it, so it is the most any single decision may offer.
const MAX_CHOICES: usize = 7;

/// `x, y, w, h`, as the tree writes a rect.
type Rect = (f64, f64, f64, f64);

fn scene_tree(scene: &str) -> Value {
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("tree-{scene}.json"));
    let _ = std::fs::remove_file(&out);
    let status = Command::new(env!("CARGO_BIN_EXE_bionichat"))
        .args([
            "--tree",
            out.to_str().expect("utf-8 path"),
            "--scene",
            scene,
            "--size",
            "1280x720",
        ])
        .status()
        .expect("run the app headlessly");
    assert!(status.success(), "headless run failed for scene {scene}");
    let text = std::fs::read_to_string(&out).expect("tree json");
    serde_json::from_str(&text).expect("tree is json")
}

/// Every element, with the key its parent chain uses to find its ancestors.
fn elements(tree: &Value) -> Vec<&Value> {
    tree["elements"]
        .as_array()
        .or_else(|| tree.as_array())
        .expect("elements array")
        .iter()
        .collect()
}

fn rect_of(el: &Value) -> Option<Rect> {
    let r = el["rect"].as_array()?;
    if r.len() != 4 {
        return None;
    }
    Some((
        r[0].as_f64()?,
        r[1].as_f64()?,
        r[2].as_f64()?,
        r[3].as_f64()?,
    ))
}

fn is_target(el: &Value) -> bool {
    if el["focusable"].as_bool() == Some(true) {
        return true;
    }
    matches!(
        el["role"].as_str().unwrap_or_default(),
        "button" | "link" | "textbox" | "checkbox" | "switch" | "tab" | "menuitem"
    )
}

fn name_of(el: &Value) -> String {
    for key in ["label", "text", "key", "path"] {
        if let Some(s) = el[key].as_str() {
            return s.to_string();
        }
    }
    "?".into()
}

/// `#rrggbbaa` as channels in 0..=1. The tree writes every fill that way.
fn rgba(hex: &str) -> Option<[f64; 4]> {
    let h = hex.trim_start_matches('#');
    let h = if h.len() == 6 {
        format!("{h}ff")
    } else {
        h.to_string()
    };
    if h.len() != 8 {
        return None;
    }
    let c = |i: usize| {
        u8::from_str_radix(&h[i * 2..i * 2 + 2], 16)
            .ok()
            .map(|v| f64::from(v) / 255.0)
    };
    Some([c(0)?, c(1)?, c(2)?, c(3)?])
}

/// The opaque colour a point actually sees: its own fill over its parent's,
/// over its parent's, to the window. A panel tinted 10% green over `layer_02`
/// is a different surface from the root, and the contrast claim is about the
/// surface the text sits on, not the window's.
fn surface(path: &str, fills: &std::collections::HashMap<String, String>) -> [f64; 4] {
    if let Some(hex) = fills.get(path)
        && let Some(top) = rgba(hex)
    {
        if top[3] >= 1.0 {
            return top;
        }
        let below = match path.rfind('/') {
            Some(at) => surface(&path[..at], fills),
            None => [0.0, 0.0, 0.0, 1.0],
        };
        let a = top[3];
        return [
            top[0] * a + below[0] * (1.0 - a),
            top[1] * a + below[1] * (1.0 - a),
            top[2] * a + below[2] * (1.0 - a),
            1.0,
        ];
    }
    match path.rfind('/') {
        Some(at) => surface(&path[..at], fills),
        None => [0.0, 0.0, 0.0, 1.0],
    }
}

/// sRGB relative luminance, WCAG 2.x's formula.
fn luminance(hex: &str) -> Option<f64> {
    let h = hex.trim_start_matches('#');
    let h = if h.len() == 8 { &h[..6] } else { h };
    if h.len() != 6 {
        return None;
    }
    let channels: Vec<f64> = (0..3)
        .map(|i| {
            u8::from_str_radix(&h[i * 2..i * 2 + 2], 16)
                .ok()
                .map(f64::from)
        })
        .collect::<Option<Vec<f64>>>()?;
    let [r, g, b] = [
        channels[0] / 255.0,
        channels[1] / 255.0,
        channels[2] / 255.0,
    ];
    let lin = |c: f64| {
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    Some(0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b))
}

fn hex_of(c: [f64; 4]) -> String {
    format!(
        "#{:02x}{:02x}{:02x}",
        (c[0] * 255.0).round() as u8,
        (c[1] * 255.0).round() as u8,
        (c[2] * 255.0).round() as u8
    )
}

fn contrast(a: &str, b: &str) -> Option<f64> {
    let (la, lb) = (luminance(a)?, luminance(b)?);
    let (hi, lo) = (la.max(lb), la.min(lb));
    Some((hi + 0.05) / (lo + 0.05))
}

/// The scenes the app ships, so a new view cannot skip the bar. `delete` is
/// the confirmation dialog: its targets and its text sit over a scrim.
/// `history` and `legacy-partial` are visits from before the activity ring:
/// the count is real, but some or all of the call detail is gone.
const SCENES: &[&str] = &[
    "live",
    "open",
    "idle",
    "failed",
    "empty",
    "history",
    "legacy-partial",
    "nochange",
    "write",
    "deleted",
    "failed-edit",
    "empty-error",
    "projects",
    "project-add",
    "move",
    "settings",
    "settings-timeline",
    "settings-timeline-advanced",
    "settings-appearance",
    "settings-tools",
    "settings-connection",
    "settings-about",
    "settings-messages-only",
    "delete",
    "folded",
];

/// Text a scene must draw, over the same render the rest of the bar measures.
/// A visit older than the activity ring counted its calls before the hub kept
/// their detail, so the view has to name the count and the gap instead of
/// reading like an idle session. A failure whose call sent no words has nothing
/// but the hub's clock behind it, so the card has to say that itself — worded
/// for the call, since a deny never reached its tool — and never print the clock
/// as the reason. The Connection page has to show the one revoke control under
/// its own name, and say what the dead-secret count does and does not cover.
fn scene_text_failures(scene: &str, els: &[&Value]) -> Vec<String> {
    let (required, forbidden): (&[&str], &[&str]) = match scene {
        "history" => (
            &[
                "3 calls",
                "No saved call details for this session's 3 earlier calls.",
            ],
            &[],
        ),
        "legacy-partial" => (
            &[
                "3 calls",
                "Showing 1 of 3 calls. 2 earlier calls have no saved details.",
            ],
            &[],
        ),
        "empty-error" => (&["The call failed with no message."], &["server time"]),
        "settings-timeline" => (
            &["Timeline detail", "Advanced", "Timeline width", "Wrap code blocks"],
            &["Shell"],
        ),
        "settings-timeline-advanced" => (&["Shell", "Edits", "Other tools"], &[]),
        "settings-tools" => (&["Re-discover", "No tools listed", "read"], &["Remove \u{00b7}"]),
        "settings-appearance" => (&["Color scheme", "Reduce motion"], &[]),
        "settings-about" => (
            &["Version check", "Check for updates", "This build is"],
            &["Download", "Restart and update"],
        ),
        "settings-connection" => (
            &[
                "Address",
                // The paste URL and its copy control.
                "Copy",
                // The Address row's switch, labelled by what a press does.
                "Stop",
                "Require OAuth on the public link",
                "Revoke all",
            ],
            &[
                // The path-secret link card is gone: OAuth is the only way in,
                // and a leftover row would still take space from it.
                "New link (the old one dies)",
                "Dead-secret attempts",
            ],
        ),
        _ => return Vec::new(),
    };
    let texts = drawn_texts(els);
    let mut failures: Vec<String> = required
        .iter()
        .filter(|needle| !texts.iter().any(|text| text.contains(**needle)))
        .map(|needle| format!("{scene}: no text contains {needle:?}"))
        .collect();
    for needle in forbidden {
        if texts.iter().any(|text| text.contains(needle)) {
            failures.push(format!("{scene}: text draws {needle:?}"));
        }
    }
    failures
}

/// Every string a scene puts on screen: a text node's words, and a button's
/// accessible label, which is what a control is called when it carries no text
/// node of its own.
fn drawn_texts<'a>(els: &[&'a Value]) -> Vec<&'a str> {
    els.iter()
        .flat_map(|el| [el["text"].as_str(), el["label"].as_str()])
        .flatten()
        .collect()
}

/// Whether a drawn string carries a run of 64 lowercase hex characters: the
/// shape of the link's secret. The window draws that value masked, and no scene
/// may put the whole thing on screen — a tree dump is a file like any other.
fn carries_a_secret(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.windows(64).any(|window| {
        window
            .iter()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
    })
}

/// No scene draws anything shaped like the link's secret.
fn secret_failures(scene: &str, els: &[&Value]) -> Vec<String> {
    drawn_texts(els)
        .into_iter()
        .find(|text| carries_a_secret(text))
        .map(|text| format!("{scene}: text {text:?} carries a 64-hex secret"))
        .into_iter()
        .collect()
}

/// Where an element may be: horizontally inside the frame it belongs to, and
/// vertically inside the window unless it scrolls.
///
/// Content under a scroll viewport is *taller* than the viewport by design: it
/// scrolls, and the viewport that clips it is the element that has to fit, so a
/// scene that opens every call or lists every server has more content than one
/// 720 pt screen and that is not a defect. Vertical overflow inside a viewport
/// is therefore exempt. The app has two: the session's call list and the
/// Settings screen, which scrolls its rail and page as one.
///
/// Horizontal is not. Both viewports scroll down, so content past a right edge
/// is clipped with nowhere to scroll to: the reader cannot reach it, and it
/// either hides words or pushes the layout. It is measured against the viewport
/// rather than the window, so content too wide for the column still fails on a
/// window wide enough to hide the mistake.
const VIEWPORTS: &[&str] = &["session-scroll", "settings-page"];

fn bounds_failures(scene: &str, els: &[&Value]) -> Vec<String> {
    let viewports: Vec<(&str, Rect)> = els
        .iter()
        .filter(|e| VIEWPORTS.contains(&e["key"].as_str().unwrap_or_default()))
        .filter_map(|e| Some((e["path"].as_str()?, rect_of(e)?)))
        .collect();
    // The (left, right) an element must fit: its innermost viewport's, or the
    // window's when it is inside no viewport at all.
    let span = |path: &str| {
        viewports.iter().find_map(|(viewport, (x, _, w, _))| {
            path.strip_prefix(*viewport)
                .is_some_and(|rest| rest.starts_with('/'))
                .then_some((*x, *x + *w))
        })
    };
    let mut failures = Vec::new();
    for el in els {
        let Some((x, y, w, h)) = rect_of(el) else {
            continue;
        };
        if w <= 0.0 || h <= 0.0 {
            continue;
        }
        let scrolled = el["path"].as_str().and_then(span);
        let (left, right) = scrolled.unwrap_or((0.0, WINDOW.0));
        if x < left - 0.5 || x + w > right + 0.5 {
            failures.push(format!(
                "{scene}: {} at {x:.0},{y:.0} {w:.0}×{h:.0} overflows {left:.0}..{right:.0} horizontally",
                name_of(el)
            ));
        }
        if scrolled.is_none() && (y < -0.5 || y + h > WINDOW.1 + 0.5) {
            failures.push(format!(
                "{scene}: {} at {x:.0},{y:.0} {w:.0}×{h:.0} is outside the window",
                name_of(el)
            ));
        }
    }
    failures
}

#[test]
fn every_scene_meets_the_bar() {
    // One app instance at a time: the headless run takes the app's single-instance slot.
    let mut failures: Vec<String> = Vec::new();

    for scene in SCENES {
        let tree = scene_tree(scene);
        let els = elements(&tree);

        // 1. Targets are reachable: 24 × 24 minimum, in the tree the user gets.
        for el in &els {
            if !is_target(el) {
                continue;
            }
            let Some((_, _, w, h)) = rect_of(el) else {
                continue;
            };
            if w > 0.0 && h > 0.0 && (w < MIN_TARGET || h < MIN_TARGET) {
                failures.push(format!(
                    "{scene}: target {} is {w:.0}×{h:.0}, below {MIN_TARGET:.0}",
                    name_of(el)
                ));
            }
        }

        // 2. Nothing is drawn outside the frame it belongs to: horizontally
        // inside its scroll viewport (or the window), vertically inside the
        // window unless it scrolls. `bounds_failures` says why the two differ.
        failures.extend(bounds_failures(scene, &els));

        // 3. Body text stays readable against the surface it is drawn on.
        let fills: std::collections::HashMap<String, String> = els
            .iter()
            .filter_map(|e| {
                let path = e["path"].as_str()?;
                let fill = e["fill"].as_str()?;
                Some((path.to_string(), fill.to_string()))
            })
            .collect();
        for el in &els {
            let (Some(color), Some(text)) = (el["color"].as_str(), el["text"].as_str()) else {
                continue;
            };
            if text.trim().is_empty() {
                continue;
            }
            let Some(ink) = rgba(color) else { continue };
            let Some(path) = el["path"].as_str() else {
                continue;
            };
            let bg = surface(path, &fills);
            let Some(ratio) = contrast(&hex_of(ink), &hex_of(bg)) else {
                continue;
            };
            let size = el["textStyle"]["size"].as_f64().unwrap_or(13.0);
            let weight = el["textStyle"]["weight"].as_f64().unwrap_or(400.0);
            let large = size >= 24.0 || (size >= 18.66 && weight >= 700.0);
            let floor = if large { UI_EDGE } else { BODY_TEXT };
            if ratio < floor {
                failures.push(format!(
                    "{scene}: text {text:?} at {ratio:.2}:1 on {}, needs {floor:.1}:1 ({size:.0}px/{weight:.0})",
                    hex_of(bg)
                ));
            }
        }

        // 4. Nav is a decision: keep it under Hick's seven. Hick's law bounds
        //    one choice at a time, not every control on a page, so each real
        //    decision is counted on its own: the nav is one (`role = "tab"`),
        //    and each segmented control is another — its visible `role =
        //    "radio"` stops, grouped by the control that holds them. Three
        //    3-stop rows are three easy choices, never one nine-way decision.
        let labels: std::collections::HashMap<&str, &str> = els
            .iter()
            .filter_map(|e| Some((e["path"].as_str()?, e["label"].as_str()?)))
            .collect();
        let mut decisions: std::collections::HashMap<&str, usize> =
            std::collections::HashMap::new();
        let nav = els
            .iter()
            .filter(|e| e["role"].as_str() == Some("tab"))
            .count();
        if nav > 0 {
            decisions.insert("nav", nav);
        }
        for el in &els {
            if el["role"].as_str() != Some("radio") {
                continue;
            }
            let Some((_, _, w, h)) = rect_of(el) else {
                continue;
            };
            if w <= 0.0 || h <= 0.0 {
                continue;
            }
            let Some(path) = el["path"].as_str() else {
                continue;
            };
            let group = path.rsplit_once('/').map_or(path, |(parent, _)| parent);
            *decisions.entry(group).or_default() += 1;
        }
        for (group, count) in decisions {
            if count > MAX_CHOICES {
                let name = labels.get(group).copied().unwrap_or(group);
                failures.push(format!(
                    "{scene}: {name} offers {count} choices, above Hick's {MAX_CHOICES}"
                ));
            }
        }

        // 5. A legacy visit says what it cannot show, rather than reading idle.
        failures.extend(scene_text_failures(scene, &els));

        // 6. The credential never reaches a scene, or the tree it is written to.
        failures.extend(secret_failures(scene, &els));
    }

    assert!(
        failures.is_empty(),
        "{} problem(s):\n  {}",
        failures.len(),
        failures.join("\n  ")
    );
}
