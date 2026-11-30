//! The overview, written: its answer checked and kept, its walkthroughs
//! shelved in the walkthroughs' library in place of the last overview's,
//! one started from the page, and a walkthrough that forks walked — Back
//! retracing the way taken, not the list.

use super::*;
use crate::walkthrough;

/// A model's overview of the fixture project: what it does, why, how, and
/// a main walkthrough that forks at `origin` and joins again.
fn answer(main_title: &str, features: usize) -> String {
    let mut walks = vec![format!(
        r#"{{"kind": "main", "title": "{main_title}", "goal": "From a point to its origin.",
            "stops": [
              {{"id": "p", "symbol": "Point", "file": "src/lib.rs", "title": "A point.", "narration": "A **point**.",
                "next": [{{"to": "o"}}, {{"to": "x", "when": "if it is not at the origin"}}]}},
              {{"id": "o", "symbol": "origin", "file": "src/lib.rs", "title": "The origin.", "next": [{{"to": "end"}}]}},
              {{"id": "x", "symbol": "Point", "file": "src/lib.rs", "title": "Elsewhere.", "next": [{{"to": "end"}}]}},
              {{"id": "end", "symbol": "origin", "file": "src/lib.rs", "title": "Both ways meet."}}
            ]}}"#
    )];
    for k in 0..features {
        walks.push(format!(
            r#"{{"kind": "feature", "title": "Feature {k}", "goal": "One feature.",
                "stops": [{{"id": "a", "symbol": "Point", "file": "src/lib.rs", "title": "Starts.", "next": [{{"to": "b"}}]}},
                          {{"id": "b", "symbol": "origin", "file": "src/lib.rs", "title": "Ends."}}]}}"#
        ));
    }
    format!(
        r#"{{"what": "A geometry library.", "why": "To place points.", "why_from": [], "how": "Points are made.", "flow": ["Point", "origin"], "groups": [], "walkthroughs": [{}]}}"#,
        walks.join(",")
    )
}

/// The fixture project, scanned and its symbols indexed.
fn indexed_app(tag: &str) -> App {
    let mut app = scanned_app(tag);
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let files = app.proj.project.as_ref().unwrap().files.clone();
    let _ = app.update(Message::Watch(WatchMsg::SymbolIndexDone {
        stamp: app.stamp(),
        indexed: index::build_indexed(&root, files),
    }));
    app
}

/// The overview's answer landing for `app`'s project.
fn land(app: &mut App, answer: String) {
    let root = app.proj.project.as_ref().unwrap().root.clone();
    app.proj.overview.seq += 1;
    app.proj.overview.generating = true;
    let _ = app.update(Message::Overview(OverviewMsg::Done {
        stamp: Stamp {
            root: Some(root),
            epoch: app.project_epoch,
            conn: None,
        },
        seq: app.proj.overview.seq,
        prompt_hash: 7,
        result: Ok(answer),
    }));
}

fn overview_scopes(app: &App) -> Vec<String> {
    let mut scopes: Vec<String> = app
        .proj
        .walk
        .library
        .iter()
        .map(|w| w.scope.clone())
        .filter(|s| crate::overview::is_overview_scope(s))
        .collect();
    scopes.sort();
    scopes
}

/// Written, the overview shows and its walkthroughs are in the library —
/// and written again, the last overview's give way to the new ones, a
/// tour of the reader's own kept.
#[test]
fn an_overviews_walkthroughs_take_the_last_ones_place_in_the_library() {
    let mut app = indexed_app("overview-walks-shelved");
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let mine = walkthrough::Walkthrough {
        title: "Mine".into(),
        scope: "my scope".into(),
        steps: Vec::new(),
        made: None,
        about: None,
        links: Vec::new(),
    };
    walkthrough::save_library(&root, std::slice::from_ref(&mine)).unwrap();
    app.proj.walk.library.push(mine);
    land(&mut app, answer("First", 2));
    let overview = app
        .proj
        .overview
        .content
        .clone()
        .expect("the overview shows");
    assert_eq!(overview.what, "A geometry library.");
    assert_eq!(overview.walkthroughs.len(), 3);
    let main = &overview.walkthroughs[0];
    assert_eq!(main.title, "First");
    assert!(walkthrough::is_graph(main), "it forks and joins");
    assert_eq!(main.steps[1].line, Some(3), "found where the index has it");
    assert_eq!(
        overview_scopes(&app),
        [
            "@overview/feature-1",
            "@overview/feature-2",
            crate::overview::MAIN_SCOPE
        ]
    );
    land(&mut app, answer("Second", 1));
    assert_eq!(
        overview_scopes(&app),
        ["@overview/feature-1", crate::overview::MAIN_SCOPE],
        "the last overview's second feature is gone"
    );
    let main = app
        .proj
        .walk
        .library
        .iter()
        .find(|w| w.scope == crate::overview::MAIN_SCOPE)
        .unwrap();
    assert_eq!(main.title, "Second");
    assert!(
        app.proj.walk.library.iter().any(|w| w.scope == "my scope"),
        "the reader's own tour is kept"
    );
}

/// Walk through, on the page: the walkthrough opens in the Walkthroughs
/// tab at its first stop — kept in the library first, where it was not.
#[test]
fn a_walkthrough_is_started_from_the_overview() {
    let mut app = indexed_app("overview-walks-start");
    land(&mut app, answer("Main", 0));
    app.proj.walk.library.clear();
    app.sidebar = crate::SidebarTab::Files;
    let _ = app.update(Message::Overview(OverviewMsg::StartWalk(
        crate::overview::MAIN_SCOPE.into(),
    )));
    assert_eq!(app.sidebar, crate::SidebarTab::Walk);
    assert_eq!(
        app.proj.walk.open.as_deref(),
        Some(crate::overview::MAIN_SCOPE)
    );
    assert_eq!(app.proj.walk.step, 0);
    assert_eq!(overview_scopes(&app), [crate::overview::MAIN_SCOPE]);
}

/// A walkthrough that forks, walked: Next goes on in reading order, a way
/// on is taken by its stop, and Back goes back along the stops walked —
/// from the other way's stop to the fork, not to the stop before it in
/// the list.
#[test]
fn back_retraces_the_way_walked() {
    let mut app = indexed_app("overview-walks-back");
    land(&mut app, answer("Main", 0));
    let scope = crate::overview::MAIN_SCOPE.to_string();
    let _ = app.update(Message::Overview(OverviewMsg::StartWalk(scope.clone())));
    // The fork's other way: from stop 0 straight to stop 2.
    let _ = app.update(Message::Walk(WalkMsg::Goto {
        scope: scope.clone(),
        step: 2,
    }));
    assert_eq!(app.proj.walk.step, 2);
    let _ = app.update(Message::Walk(WalkMsg::Step(-1)));
    assert_eq!(app.proj.walk.step, 0, "back to the fork, not to stop 1");
    // Next: on in reading order.
    let _ = app.update(Message::Walk(WalkMsg::Step(1)));
    assert_eq!(app.proj.walk.step, 1);
    let _ = app.update(Message::Walk(WalkMsg::Step(1)));
    let _ = app.update(Message::Walk(WalkMsg::Step(1)));
    assert_eq!(app.proj.walk.step, 3);
    let _ = app.update(Message::Walk(WalkMsg::Step(-1)));
    assert_eq!(app.proj.walk.step, 2);
}

/// Asked for while the call graph is read, the overview waits for it —
/// busy, nothing asked of the model yet — and is asked for once it lands.
#[test]
fn an_overview_waits_for_the_call_graph() {
    let mut app = scanned_app("overview-walks-wait");
    app.proj.project_calls.building = true;
    app.proj.overview.awaiting_calls = true;
    app.proj.overview.generating = true;
    let seq = app.proj.overview.seq;
    // No model to ask: the wait ends, not busy any more.
    app.llm_available = false;
    let _ = app.overview_after_calls();
    assert!(!app.proj.overview.awaiting_calls);
    assert_eq!(app.proj.overview.seq, seq, "nothing asked of a model");
}
