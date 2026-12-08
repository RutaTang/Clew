//! What a reader has walked of a walkthrough, kept with it
//! (`Walkthrough::walked`): taken up where it was left, its walked stops
//! known, started over — and its step read in the bottom panel, under the
//! code, while a tour is open.

use super::*;
use crate::app::state::PanelKind;
use crate::walkthrough::{self, Step, Walked, Walkthrough};

fn tour(scope: &str, steps: usize) -> Walkthrough {
    Walkthrough {
        about: None,
        links: Vec::new(),
        made: None,
        title: format!("Tour of {scope}"),
        scope: scope.into(),
        steps: (0..steps)
            .map(|i| Step {
                title: format!("stop {i}"),
                file: "src/lib.rs".into(),
                symbol: None,
                line: Some(i + 1),
                narration: format!("narration {i}"),
                depth: 0,
                stop: None,
            })
            .collect(),
        walked: None,
    }
}

/// The fixture project with `tours` in its library: saved, and read by
/// the window.
fn app_with(tag: &str, tours: Vec<Walkthrough>) -> (App, PathBuf) {
    let mut app = scanned_app(tag);
    let root = app.proj.project.as_ref().unwrap().root.clone();
    std::fs::create_dir_all(root.join(".clew").join("cache")).unwrap();
    walkthrough::save_library(&root, &tours).unwrap();
    app.proj.walk.library = tours;
    (app, root)
}

fn walk(app: &mut App, message: WalkMsg) {
    let _ = app.update(Message::Walk(message));
}

fn window(app: &mut App, message: WindowMsg) {
    let _ = app.update(Message::Window(message));
}

/// What is saved as walked of the tour of `scope`.
fn stored(root: &Path, scope: &str) -> Option<Walked> {
    walkthrough::load_library(root)
        .into_iter()
        .find(|w| w.scope == scope)
        .and_then(|w| w.walked)
}

/// A tour is taken up where it was left: after another was opened, after
/// it was put away, and in another session — its record is saved with it,
/// and the tour itself left as it was made.
#[test]
fn a_tour_is_taken_up_where_it_was_left() {
    let (mut app, root) = app_with("walk-record-resume", vec![tour("a", 4), tour("b", 2)]);
    walk(&mut app, WalkMsg::Open("a".into()));
    assert_eq!(app.proj.walk.step, 0);
    walk(&mut app, WalkMsg::Step(1));
    walk(&mut app, WalkMsg::Step(1));
    assert_eq!(app.proj.walk.step, 2);
    let record = stored(&root, "a").expect("kept as it is walked");
    assert_eq!((record.at, record.stops.as_slice()), (2, &[0, 1, 2][..]));

    walk(&mut app, WalkMsg::Open("b".into()));
    assert_eq!(
        app.proj.walk.step, 0,
        "another tour starts at its own first stop"
    );
    walk(&mut app, WalkMsg::Open("a".into()));
    assert_eq!(app.proj.walk.step, 2);
    walk(&mut app, WalkMsg::Back);
    assert!(app.proj.walk.open.is_none());
    walk(&mut app, WalkMsg::Open("a".into()));
    assert_eq!(app.proj.walk.step, 2, "put away and opened again");

    // Another session reads the library from where it is saved.
    let again = walkthrough::load_library(&root);
    let a = again.iter().find(|w| w.scope == "a").unwrap();
    assert_eq!(a.left_at().0, 2);
    assert!(a.has_walked(1) && !a.has_walked(3));
    assert_eq!(a.steps, tour("a", 4).steps, "only its record was written");
    let b = again.iter().find(|w| w.scope == "b").unwrap();
    assert_eq!(b.left_at().0, 0);
    assert!(!b.walked_on(), "opened and not walked on");
}

/// Start over clears what was walked: the open tour goes back to its
/// first stop with no other ticked, a tour that is not open is cleared
/// where it is, and there is nothing to start over from at a first stop.
#[test]
fn start_over_clears_what_was_walked() {
    let (mut app, root) = app_with("walk-record-clear", vec![tour("a", 3)]);
    let walked_on = |app: &App| {
        app.proj
            .walk
            .library
            .iter()
            .find(|w| w.scope == "a")
            .unwrap()
            .walked_on()
    };
    walk(&mut app, WalkMsg::Open("a".into()));
    assert!(!walked_on(&app), "nothing to start over from yet");
    walk(&mut app, WalkMsg::Step(1));
    walk(&mut app, WalkMsg::Step(1));
    assert!(walked_on(&app));

    walk(&mut app, WalkMsg::ClearRecord("a".into()));
    assert_eq!(app.proj.walk.step, 0, "back at its first stop");
    assert!(app.proj.walk.open.is_some(), "and still open");
    assert!(!walked_on(&app));
    let open = app.proj.walk.open_tour().unwrap();
    assert!(!open.has_walked(1) && !open.has_walked(2));
    let record = stored(&root, "a");
    assert!(
        record.as_ref().is_none_or(|w| w.at == 0 && w.stops == [0]),
        "{record:?}"
    );

    // Put away part-way, and cleared from where it is.
    walk(&mut app, WalkMsg::Step(1));
    walk(&mut app, WalkMsg::Back);
    assert!(walked_on(&app));
    walk(&mut app, WalkMsg::ClearRecord("a".into()));
    assert!(app.proj.walk.open.is_none(), "clearing opens nothing");
    assert!(!walked_on(&app));
    assert_eq!(stored(&root, "a"), None);
    walk(&mut app, WalkMsg::Open("a".into()));
    assert_eq!(app.proj.walk.step, 0);
}

/// A record of a tour made again with fewer stops does not open it past
/// its end, and one that was never saved is not written to a project that
/// has no library.
#[test]
fn a_record_is_kept_only_for_what_the_tour_has() {
    let mut short = tour("a", 2);
    short.walked = Some(Walked {
        at: 5,
        stops: vec![0, 1, 5],
        trail: vec![0, 1, 5],
    });
    assert_eq!(short.left_at(), (0, vec![0]));
    let mut kept = tour("a", 4);
    kept.walked = Some(Walked {
        at: 2,
        stops: vec![0, 2, 9],
        trail: vec![0, 9, 2],
    });
    assert_eq!(kept.left_at(), (2, vec![0, 2]));
    assert!(kept.has_walked(2) && !kept.has_walked(1));

    // A tour kept for the session only: walking it writes no library.
    let mut app = scanned_app("walk-record-unsaved");
    let root = app.proj.project.as_ref().unwrap().root.clone();
    app.proj.walk.library = vec![tour("a", 3)];
    walk(&mut app, WalkMsg::Open("a".into()));
    walk(&mut app, WalkMsg::Step(1));
    assert_eq!(app.proj.walk.step, 1);
    assert!(app.proj.walk.open_tour().unwrap().has_walked(1));
    assert!(
        !root.join(".clew").join(walkthrough::LIBRARY_REL).exists(),
        "no library made of a record alone"
    );
}

/// What a remote project is sent for a record: that one field of the tour
/// as it is stored, the tour another client made left as it is; nothing
/// for a tour no longer there; and cleared, a tour with no record.
#[test]
fn a_remote_record_changes_only_the_tours_own_field() {
    let stored = serde_json::to_string(&vec![tour("a", 3), tour("b", 2)]).unwrap();
    let record = Some(Walked {
        at: 1,
        stops: vec![0, 1],
        trail: vec![0, 1],
    });
    let merged = clew_core::statefile::merge_entries_checked(
        Some(&stored),
        &walkthrough::merge_walked("a", &record),
    )
    .unwrap()
    .expect("a library");
    let tours: Vec<Walkthrough> = serde_json::from_str(&merged).unwrap();
    assert_eq!(tours[0].walked, record);
    assert_eq!(tours[0].steps, tour("a", 3).steps);
    assert_eq!(tours[1], tour("b", 2));

    let cleared = clew_core::statefile::merge_entries_checked(
        Some(&merged),
        &walkthrough::merge_walked("a", &None),
    )
    .unwrap()
    .expect("a library");
    let tours: Vec<Walkthrough> = serde_json::from_str(&cleared).unwrap();
    assert_eq!(tours[0].walked, None);

    let gone = clew_core::statefile::merge_entries_checked(
        Some(&stored),
        &walkthrough::merge_walked("deleted", &record),
    )
    .unwrap()
    .expect("a library");
    let tours: Vec<Walkthrough> = serde_json::from_str(&gone).unwrap();
    assert_eq!(
        tours,
        vec![tour("a", 3), tour("b", 2)],
        "no tour made of it"
    );
}

/// The step being walked is read in the bottom panel once asked for —
/// under the code, which a dialog over the window hid — and only while a
/// tour is open: the panel's × and its other kinds send it back to the
/// sidebar, and the panel goes with the tour where nothing runs in it.
#[test]
fn a_step_is_read_in_the_bottom_panel_while_a_tour_is_open() {
    let (mut app, _root) = app_with("walk-panel", vec![tour("a", 3)]);
    // With no tour open there is no step to show: the runs.
    assert!(!app.walk_panel_able());
    window(&mut app, WindowMsg::ShowPanel(PanelKind::Walk));
    assert!(app.show_bottom);
    assert_eq!(app.panel_kind_shown(), PanelKind::Runs);
    assert!(!app.walk_in_panel());
    window(&mut app, WindowMsg::CollapseBottom);

    walk(&mut app, WalkMsg::Open("a".into()));
    assert!(app.walk_panel_able());
    assert!(!app.walk_in_panel(), "in the sidebar until asked for");
    assert!(!app.show_bottom, "opening a tour shows no panel");
    window(&mut app, WindowMsg::ShowPanel(PanelKind::Walk));
    assert!(app.walk_in_panel());
    assert!(
        crate::ui::active_overlay(&app).is_none(),
        "nothing over the code"
    );
    walk(&mut app, WalkMsg::Step(1));
    assert!(app.walk_in_panel(), "stepping reads on in it");
    assert_eq!(app.proj.walk.step, 1);

    // The panel's ×: the step is the sidebar's again, the tour still open.
    window(&mut app, WindowMsg::CollapseBottom);
    assert!(!app.walk_in_panel());
    assert_eq!(app.proj.walk.open.as_deref(), Some("a"));
    assert_eq!(app.proj.walk.step, 1);
    // The panel shown again is on what it showed.
    window(&mut app, WindowMsg::ShowDebugPanel);
    assert!(app.walk_in_panel());
    // Its runs picked: the step goes back to the sidebar, the panel stays.
    window(&mut app, WindowMsg::ShowPanel(PanelKind::Runs));
    assert!(app.show_bottom && !app.walk_in_panel());
    window(&mut app, WindowMsg::ShowPanel(PanelKind::Walk));
    assert!(app.walk_in_panel());

    // The tour put away: the panel with it, not left on "Nothing Is Running".
    walk(&mut app, WalkMsg::Back);
    assert!(!app.show_bottom);
    assert_eq!(app.panel_kind, PanelKind::Runs);

    // Clew's own tour shows the runs there: no step under it.
    walk(&mut app, WalkMsg::Open("a".into()));
    app.tutorial = Some(0);
    assert!(!app.walk_panel_able());
    window(&mut app, WindowMsg::ShowPanel(PanelKind::Walk));
    assert_eq!(app.panel_kind_shown(), PanelKind::Runs);
}

/// A tour deleted while its step is read in the bottom panel takes the
/// panel with it, as one put away does.
#[test]
fn a_deleted_tour_takes_its_panel_with_it() {
    let (mut app, _root) = app_with("walk-panel-deleted", vec![tour("a", 3)]);
    walk(&mut app, WalkMsg::Open("a".into()));
    window(&mut app, WindowMsg::ShowPanel(PanelKind::Walk));
    assert!(app.walk_in_panel());
    walk(&mut app, WalkMsg::Delete("a".into()));
    assert!(app.proj.walk.open_tour().is_none());
    assert!(!app.show_bottom);
    assert_eq!(app.panel_kind, PanelKind::Runs);
}
