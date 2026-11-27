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

fn rect_of(el: &Value) -> Option<(f64, f64, f64, f64)> {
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
    let h = if h.len() == 6 { format!("{h}ff") } else { h.to_string() };
    if h.len() != 8 {
        return None;
    }
    let c = |i: usize| u8::from_str_radix(&h[i * 2..i * 2 + 2], 16).ok().map(|v| f64::from(v) / 255.0);
    Some([c(0)?, c(1)?, c(2)?, c(3)?])
}

/// The opaque colour a point actually sees: its own fill over its parent's,
/// over its parent's, to the window. A panel tinted 10% green over `layer_02`
/// is a different surface from the root, and the contrast claim is about the
/// surface the text sits on, not the window's.
fn surface(path: &str, fills: &std::collections::HashMap<String, String>) -> [f64; 4] {
    if let Some(hex) = fills.get(path) {
        if let Some(top) = rgba(hex) {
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
        .map(|i| u8::from_str_radix(&h[i * 2..i * 2 + 2], 16).ok().map(f64::from))
        .collect::<Option<Vec<f64>>>()?;
    let [r, g, b] = [channels[0] / 255.0, channels[1] / 255.0, channels[2] / 255.0];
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

/// The scenes the app ships, so a new view cannot skip the bar.
const SCENES: &[&str] = &["live", "open", "idle", "failed", "empty", "projects", "settings"];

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
            let Some((_, _, w, h)) = rect_of(el) else { continue };
            if w > 0.0 && h > 0.0 && (w < MIN_TARGET || h < MIN_TARGET) {
                failures.push(format!(
                    "{scene}: target {} is {w:.0}×{h:.0}, below {MIN_TARGET:.0}",
                    name_of(el)
                ));
            }
        }

        // 2. Nothing is drawn outside the window it was measured in.
        for el in &els {
            let Some((x, y, w, h)) = rect_of(el) else { continue };
            if w <= 0.0 || h <= 0.0 {
                continue;
            }
            if x < -0.5 || y < -0.5 || x + w > WINDOW.0 + 0.5 || y + h > WINDOW.1 + 0.5 {
                failures.push(format!(
                    "{scene}: {} at {x:.0},{y:.0} {w:.0}×{h:.0} is outside the window",
                    name_of(el)
                ));
            }
        }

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
            let Some(path) = el["path"].as_str() else { continue };
            let bg = surface(path, &fills);
            let Some(ratio) = contrast(&hex_of(ink), &hex_of(bg)) else { continue };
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

        // 4. Nav is a decision: keep it under Hick's seven.
        let nav = els
            .iter()
            .filter(|e| e["selected"].as_bool().is_some())
            .count();
        if nav > 7 {
            failures.push(format!("{scene}: {nav} selectable nav rows, above Hick's 7"));
        }
    }

    assert!(
        failures.is_empty(),
        "{} problem(s):\n  {}",
        failures.len(),
        failures.join("\n  ")
    );
}
