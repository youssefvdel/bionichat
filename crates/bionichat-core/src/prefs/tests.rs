use super::*;

/// A path no other test uses, so the suite stays parallel-safe.
fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir()
        .join("bionichat-tests")
        .join(format!("prefs-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir.join("prefs.json")
}

/// The file the plan documents, as a person would write it.
fn plan_example() -> String {
    serde_json::json!({
        "version": 1,
        "detail": "everything",
        "activities": [
            {"category": "shell", "placement": "separate", "expanded": true},
            {"category": "edit", "placement": "separate", "expanded": true},
            {"category": "thinking", "placement": "separate", "expanded": true},
            {"category": "subagents", "placement": "separate", "expanded": false},
            {"category": "notices", "placement": "separate", "expanded": false},
            {"category": "tools", "placement": "separate", "expanded": false},
            {"category": "commentary", "placement": "separate", "expanded": false}
        ],
        "wrap_code_blocks": false,
        "reduce_motion": false,
        "sidebar_folded": false
    })
    .to_string()
}

#[test]
fn the_default_is_compact() {
    let prefs = Prefs::default();
    // The reference's default, and the owner's: a first session shows the shape
    // of the work, and a console opens when it is asked for.
    assert_eq!(prefs.detail, "compact");
    assert_eq!(prefs.activity(Category::Shell).placement, Placement::Grouped);
    assert!(!prefs.shows_open(Category::Shell), "a console starts folded");
    assert!(
        !prefs.shows_open(Category::Tools),
        "a read has nothing to open"
    );
    assert_eq!(
        prefs.activities.len(),
        Category::ALL.len(),
        "all seven are stored, in the table's order"
    );
    assert_eq!(prefs.current().map(|p| p.id), Some("compact"));
}

#[test]
fn missing_file_reads_as_default() {
    let path = scratch("missing");
    assert_eq!(load(&path), Prefs::default());
    assert!(!path.exists(), "load must not create the file");
}

#[test]
fn corrupt_file_reads_as_default() {
    let path = scratch("corrupt");
    std::fs::write(&path, "{ this is not json").expect("write");
    assert_eq!(
        load(&path),
        Prefs::default(),
        "a bad file must not empty the window, and must not panic"
    );
}

#[test]
fn a_file_of_the_wrong_shape_reads_as_default() {
    // Valid JSON, wrong types: `activities` is a number and `detail` a bool.
    let path = scratch("wrong-shape");
    std::fs::write(&path, r#"{"detail": true, "activities": 7}"#).expect("write");
    assert_eq!(load(&path), Prefs::default());
}

#[test]
fn the_scheme_and_width_survive_a_restart() {
    let path = scratch("scheme-width");
    let mut prefs = Prefs::default();
    // A fresh install follows the system and draws the wide column.
    assert_eq!(prefs.color_scheme, "system");
    assert_eq!(prefs.column(), 744.0);
    assert!(prefs.dark(true));
    assert!(!prefs.dark(false));

    prefs.color_scheme = "light".into();
    prefs.timeline_width = "narrow".into();
    save(&path, &prefs).expect("save");
    let loaded = load(&path);
    assert_eq!(loaded.color_scheme, "light");
    assert_eq!(loaded.timeline_width, "narrow");
    assert_eq!(loaded.column(), 560.0);
    // A pinned scheme wins over the system, in both directions.
    assert!(!loaded.dark(true));
    let mut pinned_dark = loaded;
    pinned_dark.color_scheme = "dark".into();
    assert!(pinned_dark.dark(false));
}

#[test]
fn an_unknown_scheme_falls_back_to_the_system() {
    let path = scratch("scheme-unknown");
    std::fs::write(&path, r#"{"version":1,"color_scheme":"sepia"}"#).expect("write");
    assert_eq!(load(&path).color_scheme, "system");
}

#[test]
fn roundtrip_keeps_every_setting() {
    let path = scratch("roundtrip");
    let mut wanted = Prefs::default();
    assert!(wanted.pick("quiet"));
    wanted.wrap_code_blocks = true;
    wanted.reduce_motion = true;
    wanted.sidebar_folded = true;
    save(&path, &wanted).expect("save");
    assert_eq!(load(&path), wanted);
    assert!(
        !path.with_extension("tmp").exists(),
        "the temp file is renamed away"
    );
}

#[test]
fn a_session_web_url_survives_a_restart() {
    let path = scratch("web");
    let mut prefs = Prefs::default();
    assert!(prefs.web.is_empty(), "no session has a web pane by default");
    prefs.web.insert(
        "sid-web".into(),
        WebPane {
            open: true,
            url: "https://chatgpt.com/".into(),
        },
    );
    save(&path, &prefs).expect("save");
    let loaded = load(&path);
    assert_eq!(
        loaded.web.get("sid-web").map(|pane| pane.url.as_str()),
        Some("https://chatgpt.com/"),
        "the page a session last showed is remembered"
    );
    assert_eq!(loaded.web.len(), 1);
    // A file written before the field existed carries no panes and still loads.
    std::fs::write(&path, r#"{"reduce_motion":true}"#).expect("write");
    assert!(load(&path).web.is_empty());
}

#[test]
fn the_saved_file_is_the_shape_the_plan_documents() {
    let path = scratch("shape");
    save(&path, &Prefs::default()).expect("save");
    let written: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("read")).expect("json");
    assert_eq!(written["version"], 1);
    assert_eq!(written["detail"], "compact");
    assert_eq!(written["activities"].as_array().map(Vec::len), Some(7));
    assert_eq!(written["activities"][0]["category"], "shell");
    // Compact groups shell output and keeps it folded.
    assert_eq!(written["activities"][0]["placement"], "grouped");
    assert_eq!(written["activities"][0]["expanded"], false);
    assert_eq!(written["wrap_code_blocks"], false);
    assert_eq!(written["reduce_motion"], false);
    assert_eq!(written["sidebar_folded"], false);
}

#[test]
fn a_preset_rewrites_every_activity() {
    let mut prefs = Prefs::default();
    assert!(prefs.pick("text-only"));
    assert_eq!(prefs.detail, "text-only");
    for category in Category::ALL {
        let placement = prefs.placement(category);
        let want = if category == Category::Commentary {
            Placement::Separate
        } else {
            Placement::Hidden
        };
        assert_eq!(placement, want, "{}", category.id());
        assert!(!prefs.shows_open(category), "nothing shows open");
    }
    // And back: the table is not one-way.
    assert!(prefs.pick("everything"));
    assert!(prefs.shows_open(Category::Shell));
    assert_eq!(prefs.detail, "everything");
}

#[test]
fn an_unknown_preset_is_refused_rather_than_applied() {
    let mut prefs = Prefs::default();
    assert!(!prefs.pick("loud"));
    assert_eq!(prefs, Prefs::default(), "a typo changes nothing");
}

#[test]
fn changing_one_category_makes_the_mix_custom() {
    let mut prefs = Prefs::default();
    // Start from a known preset, so this test does not move when the default
    // does.
    prefs.pick("everything");
    prefs.set_activity(
        Category::Shell,
        Activity {
            placement: Placement::Grouped,
            expanded: false,
        },
    );
    assert_eq!(prefs.detail, "custom");
    assert_eq!(prefs.name(), "Custom");
    assert_eq!(prefs.placement(Category::Shell), Placement::Grouped);
    // Back to the preset's own value and it is that preset again.
    prefs.set_activity(
        Category::Shell,
        Activity {
            placement: Placement::Separate,
            expanded: true,
        },
    );
    assert_eq!(prefs.detail, "everything");
}

#[test]
fn a_hidden_category_does_not_count_its_detail_against_a_preset() {
    // Quiet hides shells; whether a hidden shell would show open is moot, so
    // it must not stop the file reading as Quiet.
    let mut prefs = Prefs::default();
    assert!(prefs.pick("quiet"));
    prefs.activities[Category::Shell as usize].expanded = true;
    assert_eq!(prefs.current().map(|p| p.id), Some("quiet"));
}

#[test]
fn the_plan_example_loads_as_written() {
    let path = scratch("plan-example");
    std::fs::write(&path, plan_example()).expect("write");
    // The example spells out every field, so it is the "everything" preset —
    // not the default it used to coincide with.
    let loaded = load(&path);
    assert_eq!(loaded.detail, "everything");
    assert!(loaded.shows_open(Category::Shell));
}

#[test]
fn a_partial_file_keeps_defaults_for_what_it_leaves_out() {
    let path = scratch("partial");
    // Only the flag: every activity and the detail keep their defaults.
    std::fs::write(&path, r#"{"reduce_motion": true}"#).expect("write");
    let prefs = load(&path);
    assert!(prefs.reduce_motion);
    assert_eq!(prefs.detail, "compact");
    assert!(!prefs.shows_open(Category::Shell));
}

#[test]
fn a_file_that_names_a_preset_takes_its_table() {
    let path = scratch("detail-only");
    std::fs::write(&path, r#"{"detail": "quiet"}"#).expect("write");
    let prefs = load(&path);
    assert_eq!(prefs.detail, "quiet");
    assert_eq!(prefs.placement(Category::Shell), Placement::Hidden);
    assert_eq!(prefs.placement(Category::Edit), Placement::Grouped);
}

#[test]
fn an_unknown_category_and_an_unknown_placement_are_ignored() {
    let path = scratch("unknown-id");
    let text = serde_json::json!({
        "detail": "everything",
        "activities": [
            {"category": "telepathy", "placement": "hidden", "expanded": false},
            {"category": "shell", "placement": "sideways", "expanded": true},
        ],
        "from_the_future": {"nested": true}
    })
    .to_string();
    std::fs::write(&path, text).expect("write");
    let prefs = load(&path);
    assert_eq!(
        prefs.placement(Category::Shell),
        Placement::Separate,
        "an unknown placement keeps the default's"
    );
    assert!(prefs.shows_open(Category::Shell));
    assert_eq!(prefs.activities.len(), Category::ALL.len());
}

#[test]
fn a_newer_files_own_detail_label_cannot_lie_about_the_activities() {
    // The file says Quiet but holds Everything's table: what the session view
    // draws is the table, so that is what the label must name.
    let path = scratch("lying-label");
    let text = serde_json::json!({
        "detail": "quiet",
        "activities": [
            {"category": "shell", "placement": "separate", "expanded": true},
            {"category": "edit", "placement": "separate", "expanded": true},
            {"category": "thinking", "placement": "separate", "expanded": true},
            {"category": "subagents", "placement": "separate", "expanded": false},
            {"category": "notices", "placement": "separate", "expanded": false},
            {"category": "tools", "placement": "separate", "expanded": false},
            {"category": "commentary", "placement": "separate", "expanded": false}
        ]
    })
    .to_string();
    std::fs::write(&path, text).expect("write");
    assert_eq!(load(&path).detail, "everything");
}

#[test]
fn a_grouped_category_is_folded_even_with_its_flag_on() {
    // The Advanced rows let a grouped category keep its expand flag on; grouped
    // means folded here, so the session view must not open it anyway.
    let mut prefs = Prefs::default();
    prefs.set_activity(
        Category::Edit,
        Activity {
            placement: Placement::Grouped,
            expanded: true,
        },
    );
    assert_eq!(prefs.detail, "custom");
    assert!(
        !prefs.shows_open(Category::Edit),
        "grouped renders folded whatever the flag says"
    );
    prefs.set_activity(
        Category::Edit,
        Activity {
            placement: Placement::Separate,
            expanded: true,
        },
    );
    assert!(prefs.shows_open(Category::Edit));
}
