//! The window's own tools for clew's Ask agent (`app::windowtools`):
//! offered with every turn, run here — opening a file, going to a symbol,
//! listing and running the window's commands, the costly ones only once
//! the user says so.

use super::*;
use crate::app::integrations::ToolMap;
use crate::app::windowtools::{GO_TO_SYMBOL, LIST_COMMANDS, OPEN_FILE, RUN_COMMAND};
use serde_json::{Value, json};

/// An app with a project open, a server attached, and an agent turn
/// running: its stream, and what the app sends the server.
fn turn_app(
    tag: &str,
) -> (
    App,
    u64,
    tokio::sync::mpsc::Receiver<clew_protocol::ClientMessage>,
) {
    let mut app = scanned_app(tag);
    let mut rx = attach_server(&mut app);
    let _pump = app.start_agent_turn("show me".into(), false, Vec::new(), ToolMap::new());
    let stream = app.proj.link.agent_stream.expect("an agent turn is open");
    // What the turn was offered.
    let tools = std::iter::from_fn(|| rx.try_recv().ok())
        .find_map(|m| match m.request {
            clew_protocol::Request::AgentAsk { tools, .. } => Some(tools),
            _ => None,
        })
        .expect("the turn was asked");
    // The window's own tools first; then the tools that write plugins,
    // which run here too (`app::plugins`).
    let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(
        names[..4],
        [OPEN_FILE, GO_TO_SYMBOL, LIST_COMMANDS, RUN_COMMAND]
    );
    let plugins: Vec<String> = crate::app::plugins::plugin_tools()
        .into_iter()
        .map(|t| t.name)
        .collect();
    assert!(!plugins.is_empty());
    assert_eq!(names[4..], plugins);
    for tool in &tools {
        assert_eq!(tool.parameters["type"], "object", "{}", tool.name);
    }
    for tool in &tools[..4] {
        assert!(tool.description.starts_with("[The user's Clew window]"));
    }
    (app, stream, rx)
}

/// The turn calls `tool` with `args`, as the server relays it.
fn call(app: &mut App, stream: u64, call: u64, tool: &str, args: Value) -> Task<Message> {
    app.update(Message::Ask(AskMsg::AgentToolCalled {
        stamp: app.stamp(),
        stream,
        call,
        tool: tool.into(),
        args,
    }))
}

/// The tool results the app sent: `(call, content, is_error)`.
fn results(
    rx: &mut tokio::sync::mpsc::Receiver<clew_protocol::ClientMessage>,
) -> Vec<(u64, String, bool)> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|m| match m.request {
            clew_protocol::Request::AgentToolResult {
                call,
                content,
                is_error,
                ..
            } => Some((call, content, is_error)),
            _ => None,
        })
        .collect()
}

#[test]
fn the_agent_opens_a_file_at_a_line() {
    let (mut app, stream, mut rx) = turn_app("wt-open");
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let _ = call(
        &mut app,
        stream,
        1,
        OPEN_FILE,
        json!({"path": "./src/lib.rs", "line": 3}),
    );
    land_active_load(&mut app, root.join("src/lib.rs"), Some(3));
    let v = app.active_viewer().expect("a file is open");
    assert_eq!(v.rel, "src/lib.rs");
    assert_eq!(v.target_line, Some(3));
    let sent = results(&mut rx);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, 1);
    assert!(!sent[0].2, "{}", sent[0].1);
    assert!(sent[0].1.contains("src/lib.rs:3"), "{}", sent[0].1);
    // A step chip says so, and points there.
    let step = app.proj.ask_turns.last().unwrap().steps.last().unwrap();
    assert_eq!(step.title, "Opened `src/lib.rs:3`");
    assert_eq!(step.refs, [("src/lib.rs".to_string(), Some(3))]);
    assert_eq!(step.state, StepState::Done);
}

/// Only the project's own files: a path out of it, or one it does not
/// list, opens nothing and says why.
#[test]
fn the_agent_opens_only_the_projects_files() {
    let (mut app, stream, mut rx) = turn_app("wt-open-outside");
    for (n, path) in ["../../etc/passwd", "/etc/passwd", "src/missing.rs", ""]
        .into_iter()
        .enumerate()
    {
        let _ = call(&mut app, stream, n as u64, OPEN_FILE, json!({"path": path}));
        let sent = results(&mut rx);
        assert_eq!(sent.len(), 1, "{path}");
        assert!(sent[0].2, "{path}: {}", sent[0].1);
    }
    assert!(app.active_viewer().is_none(), "nothing was opened");
}

#[test]
fn the_agent_goes_to_a_symbol_by_name() {
    let (mut app, stream, mut rx) = turn_app("wt-symbol");
    let root = app.proj.project.as_ref().unwrap().root.clone();
    if app.fresh_symbol_index().is_empty() {
        let abs = root.join("src/lib.rs");
        app.proj.symbol_index_by_file.insert(
            abs.clone(),
            Arc::new(vec![crate::index::SymbolEntry {
                owner: None,
                name: "origin".into(),
                kind: "function".into(),
                rel: "src/lib.rs".into(),
                abs,
                line: 3,
                end_line: 0,
                is_test: false,
                entry: None,
            }]),
        );
        app.proj.symbol_index_stale = true;
    }
    let _ = call(&mut app, stream, 1, GO_TO_SYMBOL, json!({"name": "origin"}));
    land_active_load(&mut app, root.join("src/lib.rs"), Some(3));
    let sent = results(&mut rx);
    assert!(!sent[0].2, "{}", sent[0].1);
    assert!(sent[0].1.contains("src/lib.rs:3"), "{}", sent[0].1);
    assert_eq!(
        app.active_viewer().map(|v| v.rel.as_str()),
        Some("src/lib.rs")
    );
    // Regardless of case, when no name matches exactly.
    let _ = call(&mut app, stream, 2, GO_TO_SYMBOL, json!({"name": "ORIGIN"}));
    assert!(!results(&mut rx)[0].2);
    // None by that name: said, with what to do instead.
    let _ = call(
        &mut app,
        stream,
        3,
        GO_TO_SYMBOL,
        json!({"name": "nowhere"}),
    );
    let sent = results(&mut rx);
    assert!(sent[0].2);
    assert!(sent[0].1.contains("search"), "{}", sent[0].1);
}

#[test]
fn the_agent_lists_and_runs_the_windows_commands() {
    let (mut app, stream, mut rx) = turn_app("wt-commands");
    let _ = call(&mut app, stream, 1, LIST_COMMANDS, json!({}));
    let listed = results(&mut rx).remove(0).1;
    let keys = crate::keymap::local_keys;
    assert!(
        listed.contains(&format!("- Call Graph ({})", keys("⇧⌘C"))),
        "{listed}"
    );
    assert!(listed.contains(&format!(
        "- Explain All ({}) — asks the user first",
        keys("⇧⌘E")
    )));
    assert!(
        listed.contains(&format!("- Overview ({})\n", keys("⇧⌘O"))),
        "{listed}"
    );
    // One with no key: its title alone.
    assert!(listed.contains("- Window: Minimize\n"), "{listed}");
    // Something that only shows: run at once.
    let _ = call(
        &mut app,
        stream,
        2,
        RUN_COMMAND,
        json!({"title": "Call Graph"}),
    );
    assert_eq!(app.proj.overlay, Some(Overlay::ProjectCalls));
    let sent = results(&mut rx);
    assert_eq!(sent, [(2, "Ran “Call Graph”.".to_string(), false)]);
    let _ = app.update(Message::Graph(GraphMsg::CloseOverlay));
    // Its words rather than its title still find it.
    let _ = call(
        &mut app,
        stream,
        3,
        RUN_COMMAND,
        json!({"title": "show the stats"}),
    );
    assert!(app.proj.stats.showing);
    assert!(!results(&mut rx)[0].2);
    // And the name a command had before it was renamed: Architecture
    // Overview is now Overview.
    let _ = call(
        &mut app,
        stream,
        5,
        RUN_COMMAND,
        json!({"title": "show the architecture overview"}),
    );
    assert!(app.proj.overview.showing);
    assert!(!results(&mut rx)[0].2);
    // Two plugins' commands named alike, named without the id: neither run
    // on a guess, and the titles to call it by said.
    let (mut acme, mut beta) = (
        crate::app::tests::installed_plugin(true),
        crate::app::tests::installed_plugin(true),
    );
    acme.id = "acme-wc".into();
    beta.id = "beta-wc".into();
    app.plugins.installed = vec![acme, beta];
    let _ = call(
        &mut app,
        stream,
        6,
        RUN_COMMAND,
        json!({"title": "Word count: Count words"}),
    );
    let sent = results(&mut rx);
    assert!(sent[0].2, "{sent:?}");
    assert!(
        sent[0].1.contains("“Word count: Count words (acme-wc)”")
            && sent[0].1.contains("“Word count: Count words (beta-wc)”"),
        "{}",
        sent[0].1
    );
    app.plugins.installed.clear();
    // No such command: said, and how to find one.
    let _ = call(
        &mut app,
        stream,
        4,
        RUN_COMMAND,
        json!({"title": "Make Coffee"}),
    );
    let sent = results(&mut rx);
    assert!(sent[0].2);
    assert!(sent[0].1.contains(LIST_COMMANDS), "{}", sent[0].1);
}

/// A setting that turns the microphone on and keeps it on, sends what it
/// hears, or sends the project's code somewhere else is the reader's to
/// change: the agent asking for it waits for their yes, on a card that
/// says why. One that only changes how the window looks runs.
#[test]
fn the_agent_asks_before_a_setting_that_listens_or_sends() {
    let (mut app, stream, mut rx) = turn_app("wt-private");
    app.asking.delay = std::time::Duration::ZERO;
    app.voice.prefs.wake = false;
    let listening = app.voice.mic_on;
    for (call_id, title) in [
        (1, "Talk"),
        (2, "Embeddings: A Service"),
        (3, "Start Listening When You Say “Hey, Clew”: On"),
    ] {
        let _ = call(
            &mut app,
            stream,
            call_id,
            RUN_COMMAND,
            json!({ "title": title }),
        );
        assert!(results(&mut rx).is_empty(), "{title} ran without asking");
        let turn = app.proj.ask_turns.last().unwrap();
        let card = turn
            .extras
            .approvals
            .iter()
            .find(|a| a.key == ApprovalKey::Window { call: call_id })
            .unwrap_or_else(|| panic!("no card for {title}"));
        assert!(card.title.contains(title), "{}", card.title);
    }
    assert_eq!(app.voice.mic_on, listening, "it changed unasked");
    assert!(!app.voice.prefs.wake, "it changed unasked");
    // How the window looks is the agent's to change.
    let _ = call(
        &mut app,
        stream,
        5,
        RUN_COMMAND,
        json!({"title": "Theme: Dark"}),
    );
    assert_eq!(
        results(&mut rx),
        [(5, "Ran “Theme: Dark”.".to_string(), false)]
    );
}

/// A command that costs something waits for the user's answer on a card;
/// a no is told to the turn; a turn that ended is answered nothing more.
#[test]
fn a_costly_command_waits_for_the_users_yes() {
    let (mut app, stream, mut rx) = turn_app("wt-costly");
    app.asking.delay = std::time::Duration::ZERO;
    app.ask_view = AskView::Hidden;
    let _ = call(
        &mut app,
        stream,
        1,
        RUN_COMMAND,
        json!({"title": "Explain All"}),
    );
    assert!(results(&mut rx).is_empty(), "nothing yet");
    assert!(!app.settings.open, "nothing ran");
    assert_eq!(app.ask_view, AskView::Compact, "the card is shown");
    let turn = app.proj.ask_turns.last().unwrap();
    assert_eq!(turn.extras.approvals.len(), 1);
    assert_eq!(
        turn.extras.approvals[0].key,
        ApprovalKey::Window { call: 1 }
    );
    assert!(turn.extras.approvals[0].title.contains("Explain All"));
    assert_eq!(turn.steps.last().unwrap().state, StepState::Waiting);
    let _ = app.update(Message::Ask(AskMsg::Approve {
        stream,
        key: ApprovalKey::Window { call: 1 },
        option: "once".into(),
    }));
    assert!(
        app.settings.open,
        "it ran: with no key, Settings asks for one"
    );
    assert_eq!(
        results(&mut rx),
        [(1, "Ran “Explain All”.".to_string(), false)]
    );
    assert_eq!(
        app.proj
            .ask_turns
            .last()
            .unwrap()
            .steps
            .last()
            .unwrap()
            .state,
        StepState::Done
    );
    let _ = app.update(Message::Settings(SettingsMsg::Close));
    // No.
    let _ = call(
        &mut app,
        stream,
        2,
        RUN_COMMAND,
        json!({"title": "Explain All"}),
    );
    let _ = app.update(Message::Ask(AskMsg::Approve {
        stream,
        key: ApprovalKey::Window { call: 2 },
        option: "deny".into(),
    }));
    assert!(!app.settings.open);
    let sent = results(&mut rx);
    assert!(sent[0].2 && sent[0].1.contains("declined"), "{sent:?}");
    // Asked, then the turn ended: its card goes, and nothing is run.
    let _ = call(
        &mut app,
        stream,
        3,
        RUN_COMMAND,
        json!({"title": "Explain All"}),
    );
    app.drop_turn_tools(stream);
    assert!(app.proj.link.window_pending.is_empty());
    let _ = app.update(Message::Ask(AskMsg::Approve {
        stream,
        key: ApprovalKey::Window { call: 3 },
        option: "once".into(),
    }));
    assert!(!app.settings.open);
}

/// A call of a turn that is no longer running is not run.
#[test]
fn a_stopped_turns_calls_are_not_run() {
    let (mut app, stream, mut rx) = turn_app("wt-stopped");
    let _ = app.update(Message::Ask(AskMsg::Stop));
    let _ = call(
        &mut app,
        stream,
        1,
        RUN_COMMAND,
        json!({"title": "Call Graph"}),
    );
    assert_eq!(app.proj.overlay, None);
    let sent = results(&mut rx);
    assert!(sent.iter().any(|(c, _, err)| *c == 1 && *err), "{sent:?}");
}

/// The agent runs what the user would say with a value in it — a line, a
/// place to scroll to — by the same tool as a command's title: there was
/// no way for it to go to a line, or to the end of what is read.
#[test]
fn the_agent_runs_a_phrase_with_a_value() {
    let (mut app, stream, mut rx) = turn_app("wt-phrase");
    open_synchronously(&mut app, "src/lib.rs", None);
    let _ = results(&mut rx);
    let _ = call(
        &mut app,
        stream,
        1,
        RUN_COMMAND,
        json!({"title": "go to line 4"}),
    );
    assert_eq!(
        app.active_viewer().and_then(|v| v.caret).map(|c| c.0 + 1),
        Some(4)
    );
    let sent = results(&mut rx);
    assert!(!sent[0].2, "{sent:?}");
    assert!(sent[0].1.contains("Line 4"), "{}", sent[0].1);
    let _ = call(
        &mut app,
        stream,
        2,
        RUN_COMMAND,
        json!({"title": "scroll to the bottom"}),
    );
    assert_eq!(
        app.active_viewer().and_then(|v| v.caret).map(|c| c.0 + 1),
        Some(app.active_viewer().unwrap().lines.len())
    );
    assert!(!results(&mut rx)[0].2);
    // What spends on a model is not run by a phrase: the turn's own to do.
    let _ = call(
        &mut app,
        stream,
        3,
        RUN_COMMAND,
        json!({"title": "walk me through the origin"}),
    );
    let sent = results(&mut rx);
    assert!(sent[0].2, "{sent:?}");
    assert!(app.proj.walk.generating.is_none());
}

/// Commands in one call are each run as the window stands once the one
/// before is done: one after a command that opens a file waits for the
/// file. Run at once, "go to line 4" went to line 4 of the file open
/// before — or, that one too short, ended the call saying it has no such
/// line. A turn stopped while they wait runs none of them.
#[test]
fn a_command_waits_for_the_file_the_one_before_it_opens() {
    let land = |app: &mut App| {
        let pane = app.proj.active;
        let req = app.proj.link.pane_pending[pane].expect("a file is on its way");
        let open = app.proj.link.pane_opening[pane]
            .clone()
            .filter(|o| o.req == req)
            .expect("the pane's open is kept");
        land_active_load(app, open.abs, open.target);
        // The server's answer is applied here outside an update: the next
        // one, whatever it is of, is where the rest is run.
        let _ = app.update(Message::Noop);
    };
    let (mut app, stream, mut rx) = turn_app("wt-waits");
    open_synchronously(&mut app, "notes.txt", None);
    let _ = results(&mut rx);
    let _ = call(
        &mut app,
        stream,
        1,
        RUN_COMMAND,
        json!({"titles": ["open lib.rs", "go to line 4"]}),
    );
    assert_eq!(
        results(&mut rx),
        [],
        "told of the line before the file was there"
    );
    assert!(app.proj.link.window_waiting.is_some());
    land(&mut app);
    assert_eq!(
        app.active_viewer().map(|v| v.rel.as_str()),
        Some("src/lib.rs")
    );
    assert_eq!(
        app.active_viewer().and_then(|v| v.caret).map(|c| c.0 + 1),
        Some(4),
        "{}",
        app.status
    );
    let sent = results(&mut rx);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(!sent[0].2 && sent[0].1.contains("Line 4"), "{sent:?}");
    assert!(app.proj.link.window_waiting.is_none());

    // The turn stopped as the rest waits: not run when the file lands.
    let (mut app, stream, mut rx) = turn_app("wt-waits-stopped");
    open_synchronously(&mut app, "notes.txt", None);
    let _ = call(
        &mut app,
        stream,
        1,
        RUN_COMMAND,
        json!({"titles": ["open lib.rs", "Call Graph"]}),
    );
    assert!(app.proj.link.window_waiting.is_some());
    let _ = app.update(Message::Ask(AskMsg::Stop));
    assert!(app.proj.link.window_waiting.is_none(), "kept past its turn");
    let _ = results(&mut rx);
    if app.proj.link.pane_pending[app.proj.active].is_some() {
        land(&mut app);
    }
    assert_eq!(app.proj.overlay, None, "run for a turn that was stopped");
    assert_eq!(results(&mut rx), []);
}

/// Everything the app sent the server since it was last read.
fn requests(
    rx: &mut tokio::sync::mpsc::Receiver<clew_protocol::ClientMessage>,
) -> Vec<clew_protocol::Request> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .map(|m| m.request)
        .collect()
}

/// A turn for what was said aloud (`spoken`) or typed: the app, its
/// stream, what it sends the server, and what the turn was told beside
/// the question.
fn asked_app(
    tag: &str,
    question: &str,
    spoken: bool,
) -> (
    App,
    u64,
    tokio::sync::mpsc::Receiver<clew_protocol::ClientMessage>,
    String,
) {
    let mut app = scanned_app(tag);
    let mut rx = attach_server(&mut app);
    let _pump = app.start_agent_turn(question.into(), spoken, Vec::new(), ToolMap::new());
    let stream = app.proj.link.agent_stream.expect("an agent turn is open");
    let context = requests(&mut rx)
        .into_iter()
        .find_map(|r| match r {
            clew_protocol::Request::AgentAsk { context, .. } => Some(context),
            _ => None,
        })
        .expect("the turn was asked");
    (app, stream, rx, context)
}

/// What is said aloud and names no command is Clew's AI's to work out: the
/// turn is told so, with the window's commands as they stand — doing what
/// was meant is one step, not a listing first. A typed question is told
/// none of it.
#[test]
fn a_turn_for_what_was_said_is_told_the_windows_commands() {
    let (app, _, _, context) = asked_app("wt-said", "I want to know the architecture", true);
    assert!(context.contains("### Said aloud"), "{context}");
    assert!(context.contains(RUN_COMMAND), "{context}");
    // Sent with every question said: it stays about a thousand tokens.
    assert!(context.len() < 6_000, "{} bytes", context.len());
    for title in ["Call Graph", "Architecture", "Code Statistics", "Settings"] {
        assert!(
            context.contains(&format!("{title}; ")) || context.contains(&format!("; {title}")),
            "{title}: {context}"
        );
    }
    // Not the microphone's own key: listening is the reader's to end.
    let voice_key = app
        .palette_commands()
        .into_iter()
        .find(|c| c.is_the_voice_key())
        .expect("a voice key");
    assert!(
        !context.contains(&format!("; {};", voice_key.title)),
        "{}",
        voice_key.title
    );
    // Read aloud, the answer is asked to be brief; not read, it is not.
    assert!(app.voice.prefs.read_aloud.reads(true));
    assert!(context.contains("read aloud"), "{context}");
    let (_, _, _, typed) = asked_app("wt-typed", "I want to know the architecture", false);
    assert!(!typed.contains("Said aloud"), "{typed}");
    assert!(!typed.contains("Call Graph;"), "{typed}");
}

/// Several things asked for in one breath are one call: run in the order
/// given, and told of together.
#[test]
fn several_commands_run_in_one_call_in_the_order_given() {
    let (mut app, stream, mut rx) = turn_app("wt-several");
    let _ = call(
        &mut app,
        stream,
        1,
        RUN_COMMAND,
        json!({"titles": ["Theme: Dark", "Call Graph"]}),
    );
    assert_eq!(app.proj.overlay, Some(Overlay::ProjectCalls));
    assert_eq!(
        results(&mut rx),
        [(1, "Ran “Theme: Dark”. Ran “Call Graph”.".to_string(), false)]
    );
    let steps: Vec<&str> = app
        .proj
        .ask_turns
        .last()
        .unwrap()
        .steps
        .iter()
        .map(|s| s.title.as_str())
        .collect();
    assert_eq!(steps, ["Ran Theme: Dark", "Ran Call Graph"]);
    let _ = app.update(Message::Graph(GraphMsg::CloseOverlay));
    // One that cannot be run ends them: what ran, why, and what was left.
    let _ = call(
        &mut app,
        stream,
        2,
        RUN_COMMAND,
        json!({"titles": ["Code Statistics", "Make Coffee", "Call Graph"]}),
    );
    assert!(app.proj.stats.showing);
    assert_eq!(app.proj.overlay, None, "nothing after the one that failed");
    let sent = results(&mut rx);
    assert!(sent[0].2, "{sent:?}");
    assert!(
        sent[0]
            .1
            .starts_with("Ran “Code Statistics”. The window has no command “Make Coffee” now."),
        "{}",
        sent[0].1
    );
    assert!(
        sent[0].1.ends_with("Not run after it: “Call Graph”."),
        "{}",
        sent[0].1
    );
    // No title at all: said.
    let _ = call(&mut app, stream, 3, RUN_COMMAND, json!({"titles": []}));
    assert!(results(&mut rx)[0].2);
}

/// The window having done all that was asked, the turn ends there: the
/// model is asked nothing more, nothing is written or read aloud, and no
/// answer waits to be read — the status line and, for what was said, the
/// pill say what was done. It is not kept as a conversation either.
#[test]
fn a_call_that_does_all_that_was_asked_ends_the_turn() {
    let (mut app, stream, mut rx, _) =
        asked_app("wt-done", "show me the call graph, in the dark theme", true);
    app.ask_view = AskView::Hidden;
    app.proj.ask_sessions.clear();
    let task = call(
        &mut app,
        stream,
        1,
        RUN_COMMAND,
        json!({"titles": ["Theme: Dark", "Call Graph"], "done": true}),
    );
    settle(&mut app, task);
    assert_eq!(app.proj.overlay, Some(Overlay::ProjectCalls));
    let sent = requests(&mut rx);
    assert!(
        sent.iter()
            .any(|r| matches!(r, clew_protocol::Request::Cancel { id } if *id == stream)),
        "the server's turn is stopped: {sent:?}"
    );
    assert!(
        !sent
            .iter()
            .any(|r| matches!(r, clew_protocol::Request::AgentToolResult { .. })),
        "and not answered: {sent:?}"
    );
    let turn = app.proj.ask_turns.last().unwrap();
    assert!(turn.extras.window_did && !turn.streaming);
    assert!(turn.answer_md.is_empty());
    assert_eq!(app.proj.link.agent_stream, None, "another may be asked");
    assert!(!app.proj.ask_unread, "nothing to read");
    assert_eq!(app.ask_view, AskView::Hidden, "the card is not opened");
    assert!(!app.voice.speech.is_speaking());
    assert_eq!(
        app.status,
        "“show me the call graph, in the dark theme” → Theme: Dark, Call Graph"
    );
    assert_eq!(
        app.voice.heard.as_ref().map(|h| &h.outcome),
        Some(&crate::app::voice::HeardOutcome::Ran(
            "Theme: Dark, Call Graph".into()
        ))
    );
    assert!(app.proj.ask_sessions.is_empty(), "no conversation to keep");
    // The server's own word that the turn stopped changes nothing.
    let status = app.status.clone();
    let task = app.update(Message::Ask(AskMsg::AgentTurnEnded {
        stamp: app.stamp(),
        stream,
        outcome: clew_protocol::StreamOutcome::Stopped,
    }));
    settle(&mut app, task);
    assert_eq!(app.status, status);
    assert!(!app.proj.ask_unread);
    // A file opened, or a symbol gone to, ends it the same way.
    let (mut app, stream, mut rx, _) = asked_app("wt-done-open", "open the library", false);
    let _ = call(
        &mut app,
        stream,
        1,
        OPEN_FILE,
        json!({"path": "src/lib.rs", "done": true}),
    );
    let sent = requests(&mut rx);
    assert!(
        sent.iter()
            .any(|r| matches!(r, clew_protocol::Request::Cancel { id } if *id == stream)),
        "{sent:?}"
    );
    assert_eq!(app.status, "“open the library” → src/lib.rs");
    assert!(app.voice.heard.is_none(), "typed: the pill says nothing");
    // What could not be done is the model's to say: the turn goes on.
    let (mut app, stream, mut rx, _) = asked_app("wt-done-fails", "make coffee", true);
    let _ = call(
        &mut app,
        stream,
        1,
        RUN_COMMAND,
        json!({"titles": ["Make Coffee"], "done": true}),
    );
    let sent = requests(&mut rx);
    assert!(
        sent.iter().any(|r| matches!(
            r,
            clew_protocol::Request::AgentToolResult { is_error: true, .. }
        )),
        "{sent:?}"
    );
    assert_eq!(app.proj.link.agent_stream, Some(stream));
    assert!(app.proj.ask_turns.last().unwrap().streaming);
}

/// A command that costs something, asked for among others, waits for the
/// user's yes with the rest behind it: allowed, it runs and they follow;
/// declined, they are not run — and where the call was all that was asked,
/// the turn ends at the no, with nothing more asked of the model.
#[test]
fn a_costly_command_among_others_holds_the_rest_for_the_users_answer() {
    let (mut app, stream, mut rx) = turn_app("wt-costly-among");
    app.asking.delay = std::time::Duration::ZERO;
    let _ = call(
        &mut app,
        stream,
        1,
        RUN_COMMAND,
        json!({"titles": ["Theme: Dark", "Explain All", "Call Graph"]}),
    );
    assert!(results(&mut rx).is_empty(), "nothing told yet");
    assert_eq!(app.proj.overlay, None, "what follows waits");
    let turn = app.proj.ask_turns.last().unwrap();
    assert_eq!(turn.extras.approvals.len(), 1);
    assert!(turn.extras.approvals[0].title.contains("Explain All"));
    let _ = app.update(Message::Ask(AskMsg::Approve {
        stream,
        key: ApprovalKey::Window { call: 1 },
        option: "once".into(),
    }));
    assert_eq!(
        results(&mut rx),
        [(
            1,
            "Ran “Theme: Dark”. Ran “Explain All”. Ran “Call Graph”.".to_string(),
            false
        )]
    );
    assert_eq!(app.proj.overlay, Some(Overlay::ProjectCalls));
    let _ = app.update(Message::Settings(SettingsMsg::Close));
    let _ = app.update(Message::Graph(GraphMsg::CloseOverlay));
    // Declined: the model is told what ran, that this was refused, and
    // what was left.
    let _ = call(
        &mut app,
        stream,
        2,
        RUN_COMMAND,
        json!({"titles": ["Theme: Light", "Explain All", "Call Graph"]}),
    );
    let _ = app.update(Message::Ask(AskMsg::Approve {
        stream,
        key: ApprovalKey::Window { call: 2 },
        option: "deny".into(),
    }));
    let sent = results(&mut rx);
    assert!(sent[0].2, "{sent:?}");
    assert!(
        sent[0]
            .1
            .starts_with("Ran “Theme: Light”. The user declined")
    );
    assert!(
        sent[0].1.ends_with("Not run after it: “Call Graph”."),
        "{}",
        sent[0].1
    );
    assert_eq!(app.proj.overlay, None);
    // Declined, the call being all that was asked: the turn ends there.
    let _ = call(
        &mut app,
        stream,
        3,
        RUN_COMMAND,
        json!({"titles": ["Explain All"], "done": true}),
    );
    let _ = app.update(Message::Ask(AskMsg::Approve {
        stream,
        key: ApprovalKey::Window { call: 3 },
        option: "deny".into(),
    }));
    let sent = requests(&mut rx);
    assert!(
        sent.iter()
            .any(|r| matches!(r, clew_protocol::Request::Cancel { id } if *id == stream)),
        "{sent:?}"
    );
    assert!(
        !sent
            .iter()
            .any(|r| matches!(r, clew_protocol::Request::AgentToolResult { .. })),
        "{sent:?}"
    );
    assert_eq!(app.status, "Didn't run Explain All");
    assert!(!app.settings.open, "nothing ran");
    assert_eq!(app.proj.link.agent_stream, None);
    let turn = app.proj.ask_turns.last().unwrap();
    assert!(turn.extras.window_did && !turn.streaming);
}
