//! The floating Ask window (`ui::askfloat`, `AskView`): hidden to its pill,
//! put away, a card in the corner, or large and centred — opened, resized,
//! hidden from the keyboard (Esc one step at a time) and by what happens in
//! the window.

use super::*;

#[test]
fn ask_opens_as_a_card_grows_large_and_steps_back_with_esc() {
    let mut app = scanned_app("askfloat-steps");
    assert_eq!(app.ask_view, AskView::Hidden, "its pill, at first");
    // ⇧⌘A: a card, its input taking the keyboard.
    let _ = app.update(key_press(
        keyboard::Key::Character("a".into()),
        keyboard::Modifiers::COMMAND | keyboard::Modifiers::SHIFT,
    ));
    assert_eq!(app.ask_view, AskView::Compact);
    assert!(!app.code_focused, "the Ask input has the keyboard");
    let _ = app.update(Message::Ask(AskMsg::Expand));
    assert_eq!(app.ask_view, AskView::Expanded);
    // Esc: large to a card, a card hidden to its pill — one step a press.
    let _ = app.update(esc_press());
    assert_eq!(app.ask_view, AskView::Compact);
    let _ = app.update(esc_press());
    assert_eq!(app.ask_view, AskView::Hidden);
    assert!(app.code_focused, "the keyboard back with the code");
    // ⇧⌘A from large hides it too; Shrink only makes it a card.
    let _ = app.update(Message::Ask(AskMsg::Expand));
    let _ = app.update(Message::Ask(AskMsg::Shrink));
    assert_eq!(app.ask_view, AskView::Compact);
    let _ = app.update(Message::Ask(AskMsg::Expand));
    let _ = app.update(Message::Ask(AskMsg::Toggle));
    assert_eq!(app.ask_view, AskView::Hidden);
    let _ = app.update(Message::Ask(AskMsg::Open));
    let _ = app.update(Message::Ask(AskMsg::Hide));
    assert_eq!(app.ask_view, AskView::Hidden);
    // Open, when open, leaves it as it is.
    let _ = app.update(Message::Ask(AskMsg::Expand));
    let _ = app.update(Message::Ask(AskMsg::Open));
    assert_eq!(app.ask_view, AskView::Expanded);
    // Closed, to its pill: as hidden, and quiet.
    let _ = app.update(Message::Ask(AskMsg::Close));
    assert_eq!(app.ask_view, AskView::Hidden);
    assert!(app.code_focused);
}

/// Esc puts away the nearest thing first: the find bar, then the
/// selection, and only then the Ask card. The large window, over them all,
/// goes first of all.
#[test]
fn esc_puts_away_the_nearest_thing_first() {
    let mut app = scanned_app("askfloat-esc-order");
    open_synchronously(&mut app, "src/lib.rs", Some(3));
    // The language server's consent prompt the open brought up is an
    // overlay: Esc's first.
    if crate::ui::active_overlay(&app).is_some() {
        let _ = app.update(esc_press());
    }
    assert!(crate::ui::active_overlay(&app).is_none());
    let _ = app.update(Message::Ask(AskMsg::Open));
    app.proj.find.open = true;
    let _ = app.update(esc_press());
    assert!(!app.proj.find.open);
    assert_eq!(app.ask_view, AskView::Compact);
    assert!(app.active_viewer().unwrap().target_line.is_some());
    let _ = app.update(esc_press());
    assert!(app.active_viewer().unwrap().target_line.is_none());
    assert_eq!(app.ask_view, AskView::Compact);
    let _ = app.update(esc_press());
    assert_eq!(app.ask_view, AskView::Hidden);
    // Large: before the find bar.
    let _ = app.update(Message::Ask(AskMsg::Expand));
    app.proj.find.open = true;
    let _ = app.update(esc_press());
    assert_eq!(app.ask_view, AskView::Compact);
    assert!(app.proj.find.open);
}

/// A citation followed from the large window — any jump to code — makes it
/// a card, out of the way of the code it opened.
#[test]
fn opening_code_makes_the_large_window_a_card() {
    let mut app = scanned_app("askfloat-citation");
    let _ = app.update(Message::Ask(AskMsg::Expand));
    open_synchronously(&mut app, "src/lib.rs", Some(3));
    assert_eq!(app.ask_view, AskView::Compact);
    // A card stays a card.
    let _ = app.update(Message::Editor(EditorMsg::OpenRel {
        rel: "src/lib.rs".into(),
        line: Some(1),
    }));
    assert_eq!(app.ask_view, AskView::Compact);
}

/// Asking opens the card; the debugger opens its own panel, and Ask is
/// not in it.
#[test]
fn asking_opens_the_card_and_debug_keeps_the_bottom_panel() {
    let mut app = scanned_app("askfloat-debug");
    let mut rx = attach_server(&mut app);
    let _ = app.start_agent_turn(
        "why?".into(),
        false,
        Vec::new(),
        crate::app::integrations::ToolMap::new(),
    );
    assert!(rx.try_recv().is_ok());
    assert_eq!(app.ask_view, AskView::Compact);
    assert!(!app.show_bottom, "the bottom panel is the debugger's");
    let _ = app.update(Message::Window(WindowMsg::ShowDebugPanel));
    assert!(app.show_bottom);
    assert_eq!(app.ask_view, AskView::Compact, "both, side by side");
    let titles: Vec<String> = app
        .palette_commands()
        .into_iter()
        .map(|c| c.title)
        .collect();
    assert!(
        titles.iter().any(|t| t == "View: Hide Bottom Panel"),
        "{titles:?}"
    );
    let _ = app.update(Message::Window(WindowMsg::CollapseBottom));
    let titles: Vec<String> = app
        .palette_commands()
        .into_iter()
        .map(|c| c.title)
        .collect();
    assert!(titles.iter().any(|t| t == "View: Show Bottom Panel"));
}

/// The card stands in the window's bottom-right corner wherever the caret
/// is — left of the tool strip, over the status bar — and stays there when
/// the debugger's panel shows, over the panel's corner rather than lifted
/// above it; the large window is centred, wider than the card.
#[test]
fn the_card_stands_in_the_corner() {
    let mut app = scanned_app("askfloat-dodge");
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let body: String = (0..400).map(|i| format!("// line {i}\n")).collect();
    std::fs::write(root.join("src/long.rs"), body).unwrap();
    open_synchronously(&mut app, "src/long.rs", None);
    let _ = app.update(Message::Ask(AskMsg::Open));
    let lh = app.line_height();
    let v = app.active_viewer_mut().unwrap();
    v.viewport_h = 700.0;
    v.scroll_y = 0.0;
    let card = crate::ui::ask_place(&app).unwrap();
    // Near the top of the view, near its foot, scrolled away: the card
    // stays where it is, in the corner.
    let rows = (700.0 / lh) as usize;
    for (caret, scroll) in [(2, 0.0), (rows - 2, 0.0), (2, 300.0 * lh)] {
        let v = app.active_viewer_mut().unwrap();
        v.caret = Some((caret, 0));
        v.scroll_y = scroll;
        assert_eq!(crate::ui::ask_place(&app), Some(card), "caret {caret}");
    }
    let middle = |left: f32, width: f32| left + width / 2.0;
    let right = app.window_width - crate::ui::ASK_RIGHT;
    assert!(
        (card.left + card.width - right).abs() < 1.0,
        "{card:?} by the tool strip"
    );
    let corner = crate::ui::ask_corner_rect(&app);
    assert!(
        (corner.y + corner.height
            - (app.window_height - crate::ui::STATUSBAR_H - crate::ui::ASK_MARGIN))
            .abs()
            < 1.0,
        "{corner:?} over the status bar"
    );
    // The debugger's panel up, however tall: the card stays in the corner,
    // and Ask, on the strip, where it is.
    app.show_bottom = true;
    for height in [200.0, 500.0] {
        app.bottom_height = height;
        assert_eq!(crate::ui::ask_corner_rect(&app), corner, "{height}");
        assert_eq!(crate::ui::ask_place(&app), Some(card), "{height}");
    }
    let _ = app.update(Message::Ask(AskMsg::Hide));
    let pill = crate::ui::ask_corner_rect(&app);
    app.show_bottom = false;
    assert_eq!(crate::ui::ask_corner_rect(&app), pill);
    let _ = app.update(Message::Ask(AskMsg::Open));
    // Large: centred, wider than the card.
    let _ = app.update(Message::Ask(AskMsg::Expand));
    let place = crate::ui::ask_place(&app).unwrap();
    assert!(place.width > crate::ui::ASK_CARD_W, "{place:?}");
    assert!((middle(place.left, place.width) - app.window_width / 2.0).abs() < 1.0);
}

/// The tour's Ask step shows the card; the steps after it put it away.
/// Every place the tour puts the caret is in Tea Shop, on the name it
/// says: a line the sample no longer has, or a name not on it, would land
/// the step's caret on nothing.
#[test]
fn the_tour_lands_on_the_names_it_names() {
    let app = scanned_app("askfloat-tour-places");
    let steps = crate::app::tutorial::steps(&app);
    let places: Vec<_> = steps.iter().filter_map(|s| s.place).collect();
    assert!(places.len() >= 5, "{}", places.len());
    for place in places {
        let line = crate::app::tour_sample::line_of(place.rel, place.line_has)
            .unwrap_or_else(|| panic!("{place:?}: no such line"));
        let text = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("assets/tour/teashop")
                .join(place.rel),
        )
        .unwrap();
        let held = text.lines().nth(line - 1).unwrap();
        assert!(held.contains(place.name), "{place:?}: {held}");
    }
}

#[test]
fn the_tour_shows_the_ask_card() {
    let mut app = scanned_app("askfloat-tour");
    let _ = app.update(Message::Tutorial(TutorialMsg::Begin));
    let ask_step = crate::app::tutorial::steps(&app)
        .iter()
        .position(|s| s.title == "Ask Clew")
        .expect("an Ask step");
    while app.tutorial.is_some_and(|s| s < ask_step) {
        let _ = app.update(Message::Tutorial(TutorialMsg::Step(1)));
    }
    assert_eq!(app.ask_view, AskView::Compact);
    // Speak Mode, said to the same card; then away.
    let _ = app.update(Message::Tutorial(TutorialMsg::Step(1)));
    assert_eq!(app.ask_view, AskView::Compact);
    let _ = app.update(Message::Tutorial(TutorialMsg::Step(1)));
    assert_eq!(app.ask_view, AskView::Hidden);
    let debug_step = crate::app::tutorial::steps(&app)
        .iter()
        .position(|s| s.title == "Run and Debug")
        .expect("a Run and debug step");
    // Before Ask on the strip: stepped back to, the card goes again.
    assert!(debug_step < ask_step, "the strip from its top down");
    while app.tutorial.is_some_and(|s| s > debug_step) {
        let _ = app.update(Message::Tutorial(TutorialMsg::Step(-1)));
    }
    assert_eq!(app.ask_view, AskView::Hidden);
    assert!(app.show_bottom, "the Debug step shows the debugger's panel");
}

/// An answered question as the stream that carried it ends: the turn on
/// the card, finished.
fn answered(app: &mut App, question: &str, answer: &str) {
    let stream = app
        .next_req_id
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    app.proj.ask_turns.push(crate::app::model::AskTurn {
        stream,
        question: question.into(),
        answer_md: answer.into(),
        streaming: true,
        ..Default::default()
    });
    app.proj.asking = true;
    let _ = app.on_ask_stream_ended(stream, clew_protocol::StreamOutcome::Done);
}

/// Ask's sessions: an answer keeps the conversation as a session, named
/// for its first question; a new session is an empty card, the last one in
/// the menu; going back to one puts its questions and answers on the card;
/// one forgotten, or cleared, goes from the menu; and they are kept in the
/// project's own data, there when the project is opened again.
#[test]
fn ask_keeps_its_sessions() {
    let mut app = scanned_app("ask-sessions");
    let derived = app.proj.derived_dir.clone().expect("a derived dir");
    let _ = std::fs::remove_file(derived.join("ask-sessions.json"));
    app.proj.ask_sessions.clear();
    assert_eq!(app.ask_session_title(), "New Session");
    answered(&mut app, "Where is the origin?", "In `origin.rs`.");
    assert_eq!(app.proj.ask_sessions.len(), 1);
    let first = app.proj.ask_session.expect("a session once answered");
    assert_eq!(app.ask_session_title(), "Where is the origin?");
    answered(&mut app, "And its tests?", "In `tests/`.");
    assert_eq!(
        app.proj.ask_sessions[0].turns.len(),
        2,
        "one session, two turns"
    );

    // A new session: an empty card, the last one in the menu.
    let _ = app.update(Message::Ask(AskMsg::NewSession));
    assert!(app.proj.ask_turns.is_empty());
    assert_eq!(app.proj.ask_session, None);
    assert_eq!(app.ask_view, AskView::Compact, "the card, open on it");
    assert_eq!(app.ask_session_title(), "New Session");
    answered(&mut app, "How is a host connected?", "Over SSH.");
    assert_eq!(app.proj.ask_sessions.len(), 2);
    assert_eq!(
        app.proj.ask_sessions[0].title, "How is a host connected?",
        "newest first"
    );

    // The menu, drawn over everything, goes as the command palette comes
    // over it: it stayed on top, and took the palette's clicks.
    let _ = app.update(Message::Ask(AskMsg::SessionsMenu(true)));
    assert!(app.ask_sessions_menu);
    app.ask_sessions_query = "host".into();
    let _ = app.update(Message::Nav(crate::NavMsg::PaletteOpened));
    assert!(!app.ask_sessions_menu, "closed under the palette");
    assert!(app.ask_sessions_query.is_empty(), "and its search with it");
    dismiss_overlays(&mut app);

    // Back to the first: its questions and answers on the card.
    let _ = app.update(Message::Ask(AskMsg::SessionsMenu(true)));
    assert!(app.ask_sessions_menu);
    let _ = app.update(Message::Ask(AskMsg::SwitchSession(first)));
    assert!(!app.ask_sessions_menu, "the menu closes on a pick");
    assert_eq!(app.proj.ask_session, Some(first));
    let questions: Vec<&str> = app
        .proj
        .ask_turns
        .iter()
        .map(|t| t.question.as_str())
        .collect();
    assert_eq!(questions, ["Where is the origin?", "And its tests?"]);
    assert_eq!(app.proj.ask_turns[0].answer_md, "In `origin.rs`.");
    assert!(app.proj.ask_turns.iter().all(|t| !t.streaming));

    // The menu's search: what is found, and Enter goes back to the first.
    let _ = app.update(Message::Ask(AskMsg::SessionsMenu(true)));
    let _ = app.update(Message::Ask(AskMsg::SessionsQuery("ssh".into())));
    let found: Vec<String> = app
        .found_ask_sessions()
        .iter()
        .map(|(s, _)| s.title.clone())
        .collect();
    assert_eq!(found, ["How is a host connected?"], "by its answer");
    let host = app
        .proj
        .ask_sessions
        .iter()
        .find(|s| s.title == "How is a host connected?")
        .map(|s| s.id);
    let before: Vec<u64> = app.proj.ask_sessions.iter().map(|s| s.id).collect();
    let _ = app.update(Message::Ask(AskMsg::OpenFirstFound));
    assert_eq!(app.proj.ask_session, host);
    assert_eq!(app.proj.ask_turns[0].question, "How is a host connected?");
    assert_eq!(
        app.proj
            .ask_sessions
            .iter()
            .map(|s| s.id)
            .collect::<Vec<_>>(),
        before,
        "only looked at, the one left keeps its place"
    );
    assert!(!app.ask_sessions_menu && app.ask_sessions_query.is_empty());
    let _ = app.update(Message::Ask(AskMsg::SessionsMenu(true)));
    let _ = app.update(Message::Ask(AskMsg::SessionsQuery(
        "nothing like it".into(),
    )));
    assert!(app.found_ask_sessions().is_empty());
    let _ = app.update(Message::Ask(AskMsg::OpenFirstFound));
    assert!(app.ask_sessions_menu, "nothing found: nothing to go to");
    assert!(app.step_ask_down());
    assert!(
        app.ask_sessions_query.is_empty(),
        "closed, the search is cleared"
    );
    let _ = app.update(Message::Ask(AskMsg::SwitchSession(first)));

    // Kept in the project's own data: opened again, they are there.
    let mut again = scanned_app("ask-sessions");
    assert_eq!(again.proj.derived_dir, Some(derived.clone()));
    assert_eq!(again.proj.ask_sessions.len(), 2);
    assert_eq!(again.proj.ask_session, None, "the card starts on a new one");

    // Forgotten from the menu; the one on screen cleared goes too.
    let other = again.proj.ask_sessions[0].id;
    let _ = again.update(Message::Ask(AskMsg::DeleteSession(other)));
    assert_eq!(again.proj.ask_sessions.len(), 1);
    let _ = again.update(Message::Ask(AskMsg::SwitchSession(first)));
    let _ = again.update(Message::Ask(AskMsg::Clear));
    assert!(again.proj.ask_sessions.is_empty());
    assert!(again.proj.ask_turns.is_empty());
    assert!(
        crate::app::ask_sessions::load(&derived).unwrap().is_empty(),
        "forgotten on disk too"
    );

    // Esc closes the menu before it hides the card.
    again.ask_view = AskView::Compact;
    again.ask_sessions_menu = true;
    assert!(again.step_ask_down());
    assert!(!again.ask_sessions_menu);
    assert_eq!(again.ask_view, AskView::Compact);
}

/// A project's sessions, read afresh from its data, their names sorted.
fn kept_titles(derived: &std::path::Path) -> Vec<String> {
    let mut titles: Vec<String> = crate::app::ask_sessions::load(derived)
        .unwrap()
        .into_iter()
        .map(|s| s.title)
        .collect();
    titles.sort();
    titles
}

/// Two windows on one project: each keeps its session in the file as it
/// stands, so neither writes over what the other kept since it opened the
/// project, nor names its session with the other's id; one forgotten in
/// one window leaves the other's.
#[test]
fn two_windows_keep_each_others_sessions() {
    let mut one = scanned_app("ask-sessions-two-windows");
    let derived = one.proj.derived_dir.clone().expect("a derived dir");
    let _ = std::fs::remove_file(derived.join("ask-sessions.json"));
    one.proj.ask_sessions.clear();
    let mut two = scanned_app("ask-sessions-two-windows");
    assert_eq!(two.proj.derived_dir, Some(derived.clone()));
    assert!(two.proj.ask_sessions.is_empty());

    answered(&mut one, "Where is the origin?", "In `origin.rs`.");
    answered(&mut two, "How is a host connected?", "Over SSH.");
    assert_eq!(
        kept_titles(&derived),
        ["How is a host connected?", "Where is the origin?"],
        "the second window's session did not write over the first's"
    );
    assert_ne!(one.proj.ask_session, two.proj.ask_session, "two ids");
    assert_eq!(
        two.proj.ask_sessions,
        crate::app::ask_sessions::load(&derived).unwrap(),
        "the window's menu is what is kept"
    );

    // The first window forgets its session: the second's stays.
    let first = one.proj.ask_session.expect("kept");
    let _ = one.update(Message::Ask(AskMsg::DeleteSession(first)));
    assert_eq!(kept_titles(&derived), ["How is a host connected?"]);
    // And the second, asked in again, keeps the first's forgotten.
    answered(&mut two, "And its keys?", "The user's own.");
    assert_eq!(kept_titles(&derived), ["How is a host connected?"]);
    assert_eq!(
        crate::app::ask_sessions::load(&derived).unwrap()[0]
            .turns
            .len(),
        2,
        "one session, two turns"
    );
}

/// Leaving a session while clew's agent answers on the server keeps the
/// question and what was written of its answer — for a session's first
/// question, the session itself. The server's end of the stopped turn,
/// coming later, changes nothing.
#[test]
fn leaving_a_session_keeps_the_question_the_server_is_answering() {
    let mut app = scanned_app("ask-sessions-leave-agent");
    let derived = app.proj.derived_dir.clone().expect("a derived dir");
    let _ = std::fs::remove_file(derived.join("ask-sessions.json"));
    app.proj.ask_sessions.clear();
    // A turn of clew's agent, answering on the server.
    let stream = app.mint_request_id();
    app.proj.ask_turns.push(crate::app::model::AskTurn {
        stream,
        question: "Where is the origin?".into(),
        answer_md: "It is set in".into(),
        streaming: true,
        ..Default::default()
    });
    app.proj.link.agent_stream = Some(stream);

    let _ = app.update(Message::Ask(AskMsg::NewSession));
    assert!(app.proj.ask_turns.is_empty(), "a new session's empty card");
    assert!(app.proj.link.agent_stream.is_none(), "the turn stopped");
    let kept = crate::app::ask_sessions::load(&derived).unwrap();
    assert_eq!(kept.len(), 1, "the session of its first question: {kept:?}");
    assert_eq!(kept[0].turns[0].question, "Where is the origin?");
    assert!(
        kept[0].turns[0].answer.starts_with("It is set in"),
        "{:?}",
        kept[0].turns[0].answer
    );
    assert_eq!(app.proj.ask_sessions, kept, "in the menu");

    let stamp = app.stamp();
    let _ = app.update(Message::Ask(AskMsg::AgentTurnEnded {
        stamp,
        stream,
        outcome: clew_protocol::StreamOutcome::Stopped,
    }));
    assert_eq!(crate::app::ask_sessions::load(&derived).unwrap(), kept);
    assert!(app.proj.ask_turns.is_empty());
}

/// Conversations a later clew kept are not this one's to write over: said
/// as the project opens, and asked in all the same, for the run. What it
/// asks in those it can read keeps what a later clew wrote of them.
#[test]
fn a_later_clews_sessions_are_kept() {
    let mut app = scanned_app("ask-sessions-later");
    let derived = app.proj.derived_dir.clone().expect("a derived dir");
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let file = derived.join("ask-sessions.json");
    let theirs = r#"{"version":2,"threads":[{"id":1,"title":"Where?"}]}"#;
    std::fs::write(&file, theirs).unwrap();
    scan_synchronously(&mut app, root.clone());
    assert_eq!(
        app.status,
        "Some saved state is from a newer Clew and was left as is (ask-sessions.json). \
         Update Clew to use it."
    );
    answered(&mut app, "Where is the origin?", "In `origin.rs`.");
    assert_eq!(app.proj.ask_sessions.len(), 1, "in the menu, for the run");
    assert_eq!(
        app.status,
        "Could not save Ask sessions: the file was written by a newer Clew. \
         It was left untouched, not overwritten"
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs);

    // Of the format this clew writes, with more in it than it knows of.
    let more = r#"{"version":1,"pinned":[7],"sessions":[{"id":7,"title":"Where?","updated":5,
        "colour":"red","turns":[{"question":"Where?","answer":"Here.","model":"m"}]}]}"#;
    std::fs::write(&file, more).unwrap();
    scan_synchronously(&mut app, root);
    let _ = app.update(Message::Ask(AskMsg::SwitchSession(7)));
    answered(&mut app, "And why?", "Because.");
    let now: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let session = &now["sessions"][0];
    assert_eq!(now["pinned"], serde_json::json!([7]));
    assert_eq!(session["colour"], "red");
    assert_eq!(session["turns"][0]["model"], "m");
    assert_eq!(session["turns"][1]["question"], "And why?");
    assert_eq!(session["turns"][1].get("model"), None);
}

/// Going back to the oldest session of a full menu while an answer streams
/// on this machine: the conversation left is kept, and the oldest of the
/// others makes room for it — not the one gone back to, which is on screen.
#[test]
fn going_back_to_the_oldest_session_keeps_it() {
    use crate::app::ask_sessions::{AskSession, MAX_SESSIONS, SavedTurn, load, save};
    let mut app = scanned_app("ask-sessions-oldest");
    let derived = app.proj.derived_dir.clone().expect("a derived dir");
    let full: Vec<AskSession> = (1..=MAX_SESSIONS as u64)
        .map(|id| AskSession {
            id,
            title: format!("s{id}"),
            updated: 1_000 + id as i64,
            turns: vec![SavedTurn {
                question: format!("q{id}"),
                spoken: false,
                answer: "a".into(),
            }],
        })
        .collect();
    save(&derived, &full).unwrap();
    app.proj.ask_sessions = load(&derived).unwrap();
    app.proj.ask_session = None;
    // A new session's first answer, streaming from the provider here.
    let stream = app.mint_request_id();
    let _ = app.start_ask_stream(
        crate::app::state::PendingAsk {
            stream,
            question: "why?".into(),
            sources: Vec::new(),
            spoken: false,
        },
        unreachable_llm(),
        "system".into(),
        vec![llm::ChatMsg::user("why?")],
    );
    assert!(app.proj.inflight.ask_local.is_some());

    let _ = app.update(Message::Ask(AskMsg::SwitchSession(1)));
    assert_eq!(app.proj.ask_session, Some(1));
    assert_eq!(app.proj.ask_turns[0].question, "q1");
    let kept = load(&derived).unwrap();
    assert_eq!(kept.len(), MAX_SESSIONS);
    assert!(kept.iter().any(|s| s.id == 1), "the one on screen is kept");
    assert!(
        kept.iter().any(|s| s.turns[0].question == "why?"),
        "and the one left"
    );
    assert!(
        !kept.iter().any(|s| s.id == 2),
        "the oldest of the others made room"
    );
    assert_eq!(app.proj.ask_sessions, kept, "in the menu");
}
