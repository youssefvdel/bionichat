//! What the window remembers about how it looks: the timeline's detail, whether
//! motion is reduced, and whether the sidebar starts folded.
//!
//! The detail is the reference's (`timeline/detail.ts`): for each kind of
//! activity whether it stands on its own, folds into the turn, or does not show,
//! and for the kinds that have a body whether that body shows open. Five presets
//! name the common mixes; anything else is `custom`.
//!
//! Bionichat renders three of the seven categories — shell output, file edits,
//! and every other tool call. The other four are stored unchanged, so the preset
//! table stays the reference's own and a future renderer inherits it. A page
//! never draws a row for something this app cannot show.

use std::path::Path;

use serde::{Deserialize, Serialize};

/// The file's shape version. A build that reads a newer file still loads it: an
/// unknown key is ignored rather than turning the whole file into defaults.
const VERSION: u32 = 1;

/// The preset a fresh install runs. The reference defaults to Compact, and the
/// owner asked for the same: a first session shows the shape of the work, and a
/// console opens when it is asked for.
pub const DEFAULT_DETAIL: &str = "compact";

/// The kinds of activity, in the order Settings lists them (`Category::ALL`,
/// the reference's `timelineCategories`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    Shell,
    Edit,
    Thinking,
    Subagents,
    Notices,
    Tools,
    Commentary,
}

impl Category {
    pub const ALL: [Category; 7] = [
        Category::Shell,
        Category::Edit,
        Category::Thinking,
        Category::Subagents,
        Category::Notices,
        Category::Tools,
        Category::Commentary,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Category::Shell => "shell",
            Category::Edit => "edit",
            Category::Thinking => "thinking",
            Category::Subagents => "subagents",
            Category::Notices => "notices",
            Category::Tools => "tools",
            Category::Commentary => "commentary",
        }
    }

    pub fn parse(id: &str) -> Option<Category> {
        Category::ALL.into_iter().find(|c| c.id() == id)
    }

    /// Its name in Settings. The three this app renders are named after what it
    /// draws: a shell's console, a file's change, and every other call.
    pub fn label(self) -> &'static str {
        match self {
            Category::Shell => "Shell",
            Category::Edit => "Edits",
            Category::Thinking => "Thinking",
            Category::Subagents => "Subagents",
            Category::Notices => "Notices",
            Category::Tools => "Other tools",
            Category::Commentary => "Commentary",
        }
    }

    /// Whether the category has a body to show open: a console or a change.
    /// The rest only place: their `expanded` is never consulted.
    pub fn has_details(self) -> bool {
        matches!(self, Category::Shell | Category::Edit)
    }
}

/// Where a category shows.
///
/// The reference folds a grouped row into the turn's own group. Bionichat has no
/// turn group on the timeline yet, so `grouped` here means drawn folded: the
/// call is in the list and its body stays shut.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Placement {
    Separate,
    Grouped,
    Hidden,
}

impl Placement {
    pub fn name(self) -> &'static str {
        match self {
            Placement::Separate => "separate",
            Placement::Grouped => "grouped",
            Placement::Hidden => "hidden",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Placement::Separate => "Separate",
            Placement::Grouped => "Grouped",
            Placement::Hidden => "Hidden",
        }
    }

    pub fn parse(name: &str) -> Option<Placement> {
        [Placement::Separate, Placement::Grouped, Placement::Hidden]
            .into_iter()
            .find(|p| p.name() == name)
    }
}

/// One category's setting: where it shows, and whether its body shows open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Activity {
    pub placement: Placement,
    pub expanded: bool,
}

const fn a(placement: Placement, expanded: bool) -> Activity {
    Activity {
        placement,
        expanded,
    }
}

use Placement::{Grouped as G, Hidden as H, Separate as S};

/// A named mix of placements, quietest last (`timelinePresets`).
#[derive(Clone, Copy, Debug)]
pub struct Preset {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    /// One activity per [`Category::ALL`], in that order.
    pub detail: [Activity; 7],
}

/// The reference's table, verbatim but for the label of the quietest stop: the
/// id stays `text-only` so the file this build writes is the reference's too.
pub const PRESETS: [Preset; 5] = [
    Preset {
        id: "everything",
        label: "Everything",
        description: "Show all activity separately. Expand shell output, edits, and thinking.",
        detail: [
            a(S, true),
            a(S, true),
            a(S, true),
            a(S, false),
            a(S, false),
            a(S, false),
            a(S, false),
        ],
    },
    Preset {
        id: "detailed",
        label: "Detailed",
        description: "Expand shell output and edits. Show subagents separately and group other activity.",
        detail: [
            a(S, true),
            a(S, true),
            a(G, false),
            a(S, false),
            a(G, false),
            a(G, false),
            a(S, false),
        ],
    },
    Preset {
        id: "compact",
        label: "Compact",
        description: "Show subagents separately. Group other activity with details collapsed.",
        detail: [
            a(G, false),
            a(G, false),
            a(G, false),
            a(S, false),
            a(G, false),
            a(G, false),
            a(S, false),
        ],
    },
    Preset {
        id: "quiet",
        label: "Quiet",
        description: "Show subagents separately and group edits. Hide other activity.",
        detail: [
            a(H, false),
            a(G, false),
            a(H, false),
            a(S, false),
            a(H, false),
            a(H, false),
            a(S, false),
        ],
    },
    Preset {
        id: "text-only",
        label: "Messages only",
        description: "Hide all activity.",
        detail: [
            a(H, false),
            a(H, false),
            a(H, false),
            a(H, false),
            a(H, false),
            a(H, false),
            a(S, false),
        ],
    },
];

/// The preset `id` names, if any.
pub fn preset(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

/// Everything the window remembers. One small file, no secrets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prefs {
    /// A preset's id, or `custom`. Kept equal to [`Prefs::activities`] by
    /// [`Prefs::set_activity`] and [`Prefs::pick`], so the file cannot claim a
    /// preset the timeline is not drawing.
    pub detail: String,
    /// All seven, in [`Category::ALL`]'s order.
    pub activities: [Activity; 7],
    pub wrap_code_blocks: bool,
    pub reduce_motion: bool,
    pub sidebar_folded: bool,
    /// `system`, `light` or `dark`. The window follows this instead of the OS
    /// when it is not `system`, which is the whole point of the row.
    pub color_scheme: String,
    /// `wide` or `narrow`: how wide the session column is drawn.
    pub timeline_width: String,
    /// The colour theme's id. `opencode` is the app's own token set.
    pub theme: String,
    /// Per-session web panes, by session id: whether the pane was open, and the
    /// page it remembers. Absent in an older file, which reads as no panes.
    pub web: std::collections::BTreeMap<String, WebPane>,
}

/// One session's web pane, as the window remembers it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebPane {
    /// Whether the pane was open when the window last saved. A launch still
    /// starts with it closed: no browser host exists before the user opens one.
    #[serde(default)]
    pub open: bool,
    /// The page the pane shows when it is opened again.
    #[serde(default)]
    pub url: String,
}

impl Default for Prefs {
    fn default() -> Self {
        let detail = preset(DEFAULT_DETAIL).expect("the default preset exists");
        Prefs {
            detail: detail.id.to_string(),
            activities: detail.detail,
            wrap_code_blocks: false,
            reduce_motion: false,
            sidebar_folded: false,
            color_scheme: "system".to_string(),
            timeline_width: "wide".to_string(),
            theme: "opencode".to_string(),
            web: std::collections::BTreeMap::new(),
        }
    }
}

/// The schemes the Appearance page offers, in the order it shows them.
pub const SCHEMES: [&str; 3] = ["system", "light", "dark"];
/// The two widths the Timeline page offers.
pub const WIDTHS: [&str; 2] = ["wide", "narrow"];

impl Prefs {
    /// Whether the window draws dark, given what the OS says.
    pub fn dark(&self, system_dark: bool) -> bool {
        match self.color_scheme.as_str() {
            "dark" => true,
            "light" => false,
            _ => system_dark,
        }
    }

    /// The session column's width: the reference's 744, or the narrower read.
    pub fn column(&self) -> f32 {
        if self.timeline_width == "narrow" {
            560.0
        } else {
            744.0
        }
    }

    pub fn activity(&self, category: Category) -> Activity {
        self.activities[category as usize]
    }

    pub fn placement(&self, category: Category) -> Placement {
        self.activity(category).placement
    }

    /// Whether a call of this category is drawn with its body open: placed
    /// separately, and its own flag on. Grouped means folded whatever the flag
    /// says — Bionichat has no turn group to fold into yet — and a category with
    /// no body is never open.
    pub fn shows_open(&self, category: Category) -> bool {
        category.has_details()
            && self.placement(category) == Placement::Separate
            && self.activity(category).expanded
    }

    /// Change one category. The detail becomes `custom` unless the result is a
    /// preset again, so the file never names a mix it does not hold.
    pub fn set_activity(&mut self, category: Category, activity: Activity) {
        self.activities[category as usize] = activity;
        self.relabel();
    }

    /// Take a preset, rewriting every activity with it. `false` for an id no
    /// preset has: a typo must not silently blank the timeline.
    pub fn pick(&mut self, id: &str) -> bool {
        let Some(preset) = preset(id) else {
            return false;
        };
        self.activities = preset.detail;
        self.detail = preset.id.to_string();
        true
    }

    /// The preset these activities are, if they are one (`timelinePreset`).
    /// A hidden category's body state does not count: it is never drawn.
    pub fn current(&self) -> Option<&'static Preset> {
        PRESETS.iter().find(|preset| {
            Category::ALL.into_iter().all(|category| {
                let (now, want) = (self.activity(category), preset.detail[category as usize]);
                now.placement == want.placement
                    && (now.placement == Placement::Hidden
                        || !category.has_details()
                        || now.expanded == want.expanded)
            })
        })
    }

    /// The name of the mix, for the row above the scale.
    pub fn name(&self) -> &'static str {
        self.current().map_or("Custom", |preset| preset.label)
    }

    /// What the chosen mix does, in one line.
    pub fn description(&self) -> &'static str {
        self.current()
            .map_or("A custom mix of placements and details.", |preset| {
                preset.description
            })
    }

    fn relabel(&mut self) {
        self.detail = self
            .current()
            .map_or_else(|| "custom".to_string(), |preset| preset.id.to_string());
    }
}

/// The file as it is written: the plan's shape, one key per fact.
#[derive(Serialize, Deserialize)]
struct Stored {
    #[serde(default = "stored_version")]
    version: u32,
    #[serde(default)]
    detail: Option<String>,
    #[serde(default)]
    activities: Option<Vec<StoredActivity>>,
    #[serde(default)]
    wrap_code_blocks: bool,
    #[serde(default)]
    reduce_motion: bool,
    #[serde(default)]
    sidebar_folded: bool,
    #[serde(default)]
    color_scheme: Option<String>,
    #[serde(default)]
    timeline_width: Option<String>,
    #[serde(default)]
    theme: Option<String>,
    /// Session id to its pane. `serde` skips unknown keys inside an entry, so a
    /// newer build's file still loads here.
    #[serde(default)]
    web: std::collections::BTreeMap<String, WebPane>,
}

fn stored_version() -> u32 {
    VERSION
}

#[derive(Serialize, Deserialize)]
struct StoredActivity {
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    placement: Option<String>,
    #[serde(default)]
    expanded: Option<bool>,
}

/// Read the file. A missing file, an unreadable one and a corrupt one all mean
/// "defaults": a bad `prefs.json` must never stop the window from opening, and
/// it must never be overwritten until the user saves again.
///
/// Every field and every activity is optional, so a file written by an older
/// build, or edited by hand, keeps defaults for what it leaves out. Unknown
/// category ids are ignored and unknown keys are skipped (`serde`'s default),
/// so a newer build's file still loads here.
pub fn load(path: &Path) -> Prefs {
    let Some(text) = std::fs::read_to_string(path).ok() else {
        return Prefs::default();
    };
    let stored: Stored = match serde_json::from_str(&text) {
        Ok(stored) => stored,
        Err(error) => {
            eprintln!(
                "prefs: {} is not valid JSON ({error}); using defaults",
                path.display()
            );
            return Prefs::default();
        }
    };
    let mut prefs = Prefs::default();
    // A file that names a preset but carries no activities (an older build, or
    // one hand-edited to a single key) takes that preset's table.
    if let Some(id) = stored.detail.as_deref() {
        prefs.pick(id);
    }
    for stored in stored.activities.unwrap_or_default() {
        let Some(category) = stored.category.as_deref().and_then(Category::parse) else {
            continue;
        };
        let base = prefs.activity(category);
        prefs.activities[category as usize] = Activity {
            placement: stored
                .placement
                .as_deref()
                .and_then(Placement::parse)
                .unwrap_or(base.placement),
            expanded: stored.expanded.unwrap_or(base.expanded),
        };
    }
    prefs.wrap_code_blocks = stored.wrap_code_blocks;
    prefs.reduce_motion = stored.reduce_motion;
    prefs.sidebar_folded = stored.sidebar_folded;
    if let Some(scheme) = stored.color_scheme.as_deref()
        && SCHEMES.contains(&scheme)
    {
        prefs.color_scheme = scheme.to_string();
    }
    if let Some(theme) = stored.theme.as_deref()
        && !theme.is_empty()
        && theme.len() <= 32
    {
        prefs.theme = theme.to_string();
    }
    if let Some(width) = stored.timeline_width.as_deref()
        && WIDTHS.contains(&width)
    {
        prefs.timeline_width = width.to_string();
    }
    // The activities are what the session view draws, so they decide the label.
    prefs.web = stored.web;
    prefs.relabel();
    prefs
}

/// Write the file: pretty, so it stays hand-editable, and atomically, so a
/// crash mid-write cannot leave half a file behind.
pub fn save(path: &Path, prefs: &Prefs) -> Result<(), String> {
    let stored = Stored {
        version: VERSION,
        detail: Some(prefs.detail.clone()),
        activities: Some(
            Category::ALL
                .into_iter()
                .map(|category| {
                    let activity = prefs.activity(category);
                    StoredActivity {
                        category: Some(category.id().to_string()),
                        placement: Some(activity.placement.name().to_string()),
                        expanded: Some(activity.expanded),
                    }
                })
                .collect(),
        ),
        wrap_code_blocks: prefs.wrap_code_blocks,
        reduce_motion: prefs.reduce_motion,
        sidebar_folded: prefs.sidebar_folded,
        color_scheme: Some(prefs.color_scheme.clone()),
        timeline_width: Some(prefs.timeline_width.clone()),
        theme: Some(prefs.theme.clone()),
        web: prefs.web.clone(),
    };
    let text = serde_json::to_string_pretty(&stored)
        .map_err(|error| format!("cannot write prefs: {error}"))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    crate::write_atomic_private(path, &text)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))
}

#[cfg(test)]
mod tests;
