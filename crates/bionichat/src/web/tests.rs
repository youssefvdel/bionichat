//! The web pane's model, without an engine: the status branches, the remembered
//! page, the profile path, and the fact that a closed pane holds no host.

use super::*;
use browser_pane::{EngineStatus, Failure, Fault, PauseReason};

use crate::state::State;

fn kit() -> &'static Kit {
    crate::settings::themes::kit("opencode", false)
}

/// Every status that cannot show a page draws a card; only `Ready` names the
/// surface. Mapping `NotInstalled` or `Downloading` to `Surface` fails here, and
/// so does dropping the status branch that draws their card.
#[test]
fn web_pane_status_branches_draw_cards_not_the_surface() {
    let not_installed = EngineStatus::NotInstalled;
    assert_eq!(surface_key(&not_installed), None);
    assert_eq!(pane_for(&not_installed, false), Pane::NotInstalled);
    assert!(
        card_el(&pane_for(&not_installed, false), kit()).is_some(),
        "the download prompt is a card, not an empty surface"
    );

    let downloading = EngineStatus::Downloading {
        downloaded_bytes: 64_000_000,
        total_bytes: Some(128_000_000),
    };
    assert_eq!(surface_key(&downloading), None);
    let view = pane_for(&downloading, false);
    assert_eq!(
        view,
        Pane::Downloading {
            downloaded: 64_000_000,
            total: Some(128_000_000),
            dismissed: false,
        }
    );
    assert!(card_el(&view, kit()).is_some());
    let label = download_label(64_000_000, Some(128_000_000));
    assert!(label.contains("64 of 128 MB"), "the card names the size: {label}");
    assert!(label.contains("50%"), "the card names the percent: {label}");
    // Dismiss only stops the progress card; it is still a card, never a page.
    let dismissed = pane_for(&downloading, true);
    assert!(card_el(&dismissed, kit()).is_some());
    assert_eq!(surface_key(&downloading), None);

    let ready = EngineStatus::Ready;
    assert_eq!(pane_for(&ready, false), Pane::Surface);
    assert_eq!(surface_key(&ready), Some(SURFACE_KEY));
    assert_eq!(SURFACE_KEY, "web-surface");
    assert!(
        card_el(&Pane::Surface, kit()).is_none(),
        "the page is not a card"
    );

    let failed = EngineStatus::Failed(Failure {
        fault: Fault::Corrupt,
        retry_at: None,
    });
    let Pane::Failed { text, retryable } = pane_for(&failed, false) else {
        panic!("a failure draws its own card");
    };
    assert!(retryable, "Retry is offered for a fault that can be retried");
    assert!(!text.is_empty(), "the card carries the engine's reason");
}

/// A launch has no browser host: the engine is not looked for, started or
/// downloaded until the user opens the pane.
#[test]
fn web_pane_off_by_default_holds_no_host() {
    let state = State::default();
    assert!(!state.web.is_open("sid-never-opened"));
    assert!(
        state.web.host.is_none(),
        "no host exists before Web is opened"
    );
    assert_eq!(state.web.url("sid-never-opened"), DEFAULT_URL);
    assert_eq!(DEFAULT_URL, "https://chatgpt.com/");
}

/// The page a session remembers outlives a toggle and a move to another
/// session, and is what the next launch reopens.
#[test]
fn web_pane_remembers_its_url_across_toggles_and_sessions() {
    let mut stored = BTreeMap::new();
    stored.insert(
        "a".to_string(),
        bionichat_core::prefs::WebPane {
            open: true,
            url: "https://example.com/chat".to_string(),
        },
    );
    stored.insert(
        "b".to_string(),
        bionichat_core::prefs::WebPane {
            open: false,
            url: "https://example.org/".to_string(),
        },
    );
    let mut web = Web::default();
    web.adopt(&stored);
    assert!(
        !web.is_open("a"),
        "a file that said open still starts closed: a launch makes no host"
    );
    assert_eq!(web.url("a"), "https://example.com/chat");
    // Close a, open b: a's page is still there when it is opened again.
    web.set_open("a", true);
    web.set_open("a", false);
    web.set_open("b", true);
    assert_eq!(
        web.url("a"),
        "https://example.com/chat",
        "a toggle does not lose another session's page"
    );
    assert_eq!(web.url("b"), "https://example.org/");

    let mut prefs = bionichat_core::Prefs::default();
    web.store(&mut prefs);
    assert_eq!(prefs.web["a"].url, "https://example.com/chat");
    assert!(!prefs.web["a"].open);
    assert!(prefs.web["b"].open);
}

/// Every remaining status has its own card, and none of them draws the page.
#[test]
fn web_pane_each_other_status_has_a_card() {
    for status in [
        EngineStatus::Unchecked,
        EngineStatus::Installed,
        EngineStatus::Connecting,
    ] {
        assert_eq!(pane_for(&status, false), Pane::Starting);
        assert!(card_el(&Pane::Starting, kit()).is_some());
        assert_eq!(surface_key(&status), None);
    }
    assert_eq!(pane_for(&EngineStatus::Verifying, false), Pane::Verifying);
    assert!(card_el(&Pane::Verifying, kit()).is_some());
    assert_eq!(surface_key(&EngineStatus::Verifying), None);
    assert_eq!(pane_for(&EngineStatus::Unsupported, false), Pane::Unsupported);
    assert!(card_el(&Pane::Unsupported, kit()).is_some());
    assert_eq!(surface_key(&EngineStatus::Unsupported), None);
}

/// A paused download says why it stopped, so it cannot read as a stall.
#[test]
fn web_pane_paused_card_names_the_reason() {
    let Pane::Paused(reason) = pane_for(&EngineStatus::Paused(PauseReason::Metered), false) else {
        panic!("a pause draws its own card, not the page");
    };
    assert!(!reason.is_empty(), "the card says why it paused");
    assert!(card_el(&Pane::Paused(reason), kit()).is_some());
    assert_eq!(surface_key(&EngineStatus::Paused(PauseReason::OnBattery)), None);
}

/// A deleted session takes its pane with it: the map is rebuilt, not merged,
/// so no entry for it can survive in the file.
#[test]
fn web_pane_forgets_a_deleted_session() {
    let mut web = Web::default();
    web.set_open("gone", true);
    web.set_open("kept", true);
    let mut prefs = bionichat_core::Prefs::default();
    web.store(&mut prefs);
    assert!(prefs.web.contains_key("gone"));

    web.forget("gone");
    web.store(&mut prefs);
    assert!(!prefs.web.contains_key("gone"), "a dead session leaves no pane");
    assert!(prefs.web.contains_key("kept"), "the other session keeps its pane");
    assert!(!web.is_open("gone"));
}

/// The engine profile lives inside the app's own state directory, never at a
/// fixed path and never through the debug socket override.
#[test]
fn web_pane_profile_is_under_the_state_dir() {
    let state = std::path::Path::new("/state/bionichat");
    assert_eq!(
        profile_dir_in(state),
        std::path::Path::new("/state/bionichat/browser/profile")
    );
    if let (Some(dir), Ok(state)) = (profile_dir(), bionichat_core::app::state_dir()) {
        assert!(
            dir.starts_with(&state),
            "{} is under {}",
            dir.display(),
            state.display()
        );
    }
}
