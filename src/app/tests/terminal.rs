//! The bottom panel's terminals (`app::terminal`): what opens, shows and
//! closes one, and what the panel does round them. No shell is started
//! under test: a terminal's screen is a detached one.

use super::*;
use crate::TerminalMsg;
use crate::app::state::PanelKind;
use crate::backend::terminal::Told;

fn app_in_a_folder() -> App {
    let mut app = blank_app();
    app.proj.project = Some(crate::Project {
        root: PathBuf::from("/nonexistent/clew-terminal-test"),
        tree: Default::default(),
        files: Arc::new(Vec::new()),
        truncated: false,
    });
    app
}

fn tabs(app: &App) -> Vec<u64> {
    app.proj.terminals.open.iter().map(|t| t.tab).collect()
}

fn shown(app: &App) -> Option<u64> {
    app.proj.terminals.shown().map(|t| t.tab)
}

fn send(app: &mut App, message: TerminalMsg) {
    let _ = app.update(Message::Terminal(message));
}

fn show(app: &mut App, kind: PanelKind) {
    let _ = app.update(Message::Window(WindowMsg::ShowPanel(kind)));
}

/// A new terminal has a tab of its own, the panel on its terminals, and
/// the keyboard; a second stands after it, numbered.
#[test]
fn a_new_terminal_has_a_tab_the_panel_and_the_keys() {
    let mut app = app_in_a_folder();
    app.code_focused = true;
    send(&mut app, TerminalMsg::New);
    assert_eq!(tabs(&app), [1]);
    assert!(app.show_bottom);
    assert_eq!(app.panel_kind_shown(), PanelKind::Terminals);
    assert!(app.terminal_has_keys());
    assert!(!app.code_focused, "the keys are not the code's");
    send(&mut app, TerminalMsg::New);
    assert_eq!(tabs(&app), [1, 2]);
    assert_eq!(shown(&app), Some(2));
    assert_eq!(app.proj.terminals.labels(), ["Terminal", "Terminal (2)"]);
    send(&mut app, TerminalMsg::Show(1));
    assert_eq!(shown(&app), Some(1));
}

/// The terminals have no empty state: picked with none open, one is
/// opened; picked again from the runs, the one open is shown and no other
/// started. Its shell goes on while the runs are looked at.
#[test]
fn picking_the_terminals_opens_one_only_where_none_is_open() {
    let mut app = app_in_a_folder();
    show(&mut app, PanelKind::Terminals);
    assert_eq!(tabs(&app), [1]);
    assert_eq!(app.panel_kind_shown(), PanelKind::Terminals);
    show(&mut app, PanelKind::Runs);
    assert_eq!(app.panel_kind_shown(), PanelKind::Runs);
    assert!(app.show_bottom);
    assert!(!app.terminal_has_keys(), "it is not on screen");
    assert_eq!(tabs(&app), [1], "its shell goes on");
    show(&mut app, PanelKind::Terminals);
    assert_eq!(tabs(&app), [1], "no other is opened");
    assert_eq!(app.panel_kind_shown(), PanelKind::Terminals);
    assert!(app.terminal_has_keys());
}

/// With no folder open there is nowhere for a shell to start: the panel
/// shows its runs, and asking for a terminal says why there is none.
#[test]
fn with_no_folder_the_panel_shows_its_runs() {
    let mut app = blank_app();
    assert_eq!(app.terminal_why_not(), Some("Open a folder first"));
    show(&mut app, PanelKind::Terminals);
    assert!(app.show_bottom);
    assert!(tabs(&app).is_empty());
    assert_eq!(app.panel_kind_shown(), PanelKind::Runs);
    send(&mut app, TerminalMsg::New);
    assert!(tabs(&app).is_empty());
    assert_eq!(app.status, "Open a folder first");
}

/// A closed terminal's neighbour is shown in its place; the last one
/// closed takes the panel with it, and the keys go back to the code. The
/// panel shown again then opens a new one: its terminals were what it
/// showed.
#[test]
fn the_last_terminal_closed_takes_the_panel_with_it() {
    let mut app = app_in_a_folder();
    send(&mut app, TerminalMsg::New);
    send(&mut app, TerminalMsg::New);
    send(&mut app, TerminalMsg::Close(2));
    assert_eq!(tabs(&app), [1]);
    assert_eq!(shown(&app), Some(1));
    assert!(app.show_bottom);
    assert!(app.terminal_has_keys(), "the next one has the keys");
    send(&mut app, TerminalMsg::Close(1));
    assert!(tabs(&app).is_empty());
    assert!(!app.show_bottom, "nothing is left in the panel");
    assert!(!app.terminal_has_keys());
    assert!(app.code_focused, "the keys are the code's again");
    let _ = app.update(Message::Window(WindowMsg::ShowDebugPanel));
    assert!(app.show_bottom);
    assert_eq!(tabs(&app), [3]);
    assert_eq!(app.panel_kind_shown(), PanelKind::Terminals);
}

/// A terminal closed while the panel is on its runs leaves the panel as it
/// is.
#[test]
fn a_terminal_closed_from_the_runs_leaves_the_panel() {
    let mut app = app_in_a_folder();
    send(&mut app, TerminalMsg::New);
    show(&mut app, PanelKind::Runs);
    send(&mut app, TerminalMsg::Close(1));
    assert!(tabs(&app).is_empty());
    assert!(app.show_bottom);
    assert_eq!(app.panel_kind_shown(), PanelKind::Runs);
}

/// A shell that ends — `exit`, ^D — closes its tab.
#[test]
fn a_shell_that_ends_closes_its_tab() {
    let mut app = app_in_a_folder();
    send(&mut app, TerminalMsg::New);
    let stamp = app.stamp();
    send(
        &mut app,
        TerminalMsg::Told {
            stamp,
            tab: 1,
            told: Told::Ended(Some(0)),
        },
    );
    assert!(tabs(&app).is_empty());
    assert!(!app.show_bottom);
}

/// What a session of a project left behind says is not this project's.
#[test]
fn what_a_left_projects_terminal_says_is_dropped() {
    let mut app = app_in_a_folder();
    send(&mut app, TerminalMsg::New);
    let mut stale = app.stamp();
    stale.epoch += 1;
    send(
        &mut app,
        TerminalMsg::Told {
            stamp: stale,
            tab: 1,
            told: Told::Ended(Some(0)),
        },
    );
    assert_eq!(tabs(&app), [1], "not this project's to close");
}

/// What is typed reaches the shell, at the prompt: the screen scrolled
/// back comes down to its last line, and what was selected is let go.
#[test]
fn what_is_typed_reaches_the_shell_at_the_prompt() {
    use alacritty_terminal::grid::Scroll;
    let mut app = app_in_a_folder();
    send(&mut app, TerminalMsg::New);
    let offset = |app: &App| {
        let terminal = app.proj.terminals.shown().unwrap();
        terminal.session.screen.lock().grid().display_offset()
    };
    {
        let session = &app.proj.terminals.shown().unwrap().session;
        let lines: String = (0..100).map(|n| format!("line {n}\r\n")).collect();
        session.feed(lines.as_bytes());
        session.screen.lock().scroll_display(Scroll::Delta(5));
    }
    assert_eq!(offset(&app), 5);
    send(
        &mut app,
        TerminalMsg::Typed {
            tab: 1,
            bytes: b"ls\r".to_vec(),
        },
    );
    assert_eq!(offset(&app), 0);
    let session = &app.proj.terminals.shown().unwrap().session;
    assert_eq!(session.written(), b"ls\r");
}

/// The size its view says reaches the screen; a title its shell gives is
/// kept, and an empty one is none.
#[test]
fn a_size_and_a_title_reach_the_terminal() {
    let mut app = app_in_a_folder();
    send(&mut app, TerminalMsg::New);
    let size = crate::backend::terminal::Size {
        cols: 132,
        rows: 43,
        cell_w: 8,
        cell_h: 17,
    };
    send(&mut app, TerminalMsg::Sized { tab: 1, size });
    assert_eq!(app.proj.terminals.shown().unwrap().session.size(), size);
    let stamp = app.stamp();
    let title = |title: Option<&str>| TerminalMsg::Told {
        stamp: stamp.clone(),
        tab: 1,
        told: Told::Title(title.map(str::to_string)),
    };
    send(&mut app, title(Some("vim src/lib.rs")));
    let said = |app: &App| app.proj.terminals.shown().unwrap().title.clone();
    assert_eq!(said(&app).as_deref(), Some("vim src/lib.rs"));
    send(&mut app, title(Some("  ")));
    assert_eq!(said(&app), None);
}

/// A program that asks what colour the ground is — to tell a dark terminal
/// from a light one — is told the window's.
#[test]
fn a_program_asking_a_colour_is_told_the_windows() {
    let mut app = app_in_a_folder();
    send(&mut app, TerminalMsg::New);
    let stamp = app.stamp();
    let ground = alacritty_terminal::vte::ansi::NamedColor::Background as usize;
    send(
        &mut app,
        TerminalMsg::Told {
            stamp,
            tab: 1,
            told: Told::ColourAsked {
                index: ground,
                answer: Arc::new(|c| format!("{},{},{}", c.r, c.g, c.b)),
            },
        },
    );
    let is = crate::ui::terminal::indexed_rgb(ground);
    let session = &app.proj.terminals.shown().unwrap().session;
    assert_eq!(
        String::from_utf8(session.written()).unwrap(),
        format!("{},{},{}", is.r, is.g, is.b)
    );
}

/// While a terminal has the keyboard its Escape is its shell's: the window
/// does nothing with it, though it is told of it too. Once the terminal is
/// off the screen, Escape is the window's again.
#[test]
fn escape_in_a_terminal_is_not_the_windows() {
    use keyboard::key::Named;
    let mut app = app_in_a_folder();
    send(&mut app, TerminalMsg::New);
    app.proj.find.open = true;
    let escape = || keyboard::Key::Named(Named::Escape);
    let _ = app.handle_key(escape(), keyboard::Modifiers::empty());
    assert!(app.proj.find.open, "the find bar is not closed by it");
    show(&mut app, PanelKind::Runs);
    let _ = app.handle_key(escape(), keyboard::Modifiers::empty());
    assert!(!app.proj.find.open);
}

/// The keys a terminal held are no one's once its panel is put away: the
/// view went without a word, and the next key is the window's.
#[test]
fn the_keys_are_let_go_with_the_panel() {
    let mut app = app_in_a_folder();
    send(&mut app, TerminalMsg::New);
    assert!(app.proj.terminals.has_keys);
    let _ = app.update(Message::Window(WindowMsg::CollapseBottom));
    assert!(!app.terminal_has_keys());
    let _ = app.update(Message::Noop);
    assert!(!app.proj.terminals.has_keys, "settled by the next message");
    // Shown again, the terminal has them again.
    let _ = app.update(Message::Window(WindowMsg::ShowDebugPanel));
    assert_eq!(tabs(&app), [1]);
    assert!(app.terminal_has_keys());
}

/// The Terminal key shows the terminal from anywhere, and from inside it
/// puts the panel away.
#[test]
fn the_terminal_key_shows_it_and_puts_it_away() {
    let mut app = app_in_a_folder();
    let _ = app.run_command_action(crate::keymap::Action::Terminal);
    assert_eq!(tabs(&app), [1]);
    assert!(app.terminal_has_keys());
    let _ = app.run_command_action(crate::keymap::Action::Terminal);
    assert!(!app.show_bottom);
    assert_eq!(tabs(&app), [1], "put away, not closed");
    let _ = app.run_command_action(crate::keymap::Action::Terminal);
    assert!(app.show_bottom);
    assert_eq!(tabs(&app), [1]);
    assert_eq!(app.panel_kind_shown(), PanelKind::Terminals);
}

/// A run that starts shows the panel's runs, over a terminal; the terminal
/// stays open behind them.
#[test]
fn a_run_shows_the_runs_over_a_terminal() {
    let mut app = app_in_a_folder();
    send(&mut app, TerminalMsg::New);
    app.show_runs_panel();
    assert_eq!(app.panel_kind_shown(), PanelKind::Runs);
    assert!(!app.runs_hidden());
    assert_eq!(tabs(&app), [1]);
    show(&mut app, PanelKind::Terminals);
    assert!(app.runs_hidden(), "the terminals are over the runs");
}

/// The folder closed, its terminals go with it, and the panel is back on
/// its runs.
#[test]
fn a_closed_folder_takes_its_terminals() {
    let mut app = app_in_a_folder();
    send(&mut app, TerminalMsg::New);
    let _ = app.update(Message::Project(ProjectMsg::CloseFolder));
    assert!(tabs(&app).is_empty());
    assert_eq!(app.panel_kind, PanelKind::Runs);
    assert!(!app.terminal_has_keys());
}

/// The command bar has a command for another terminal where one can open.
#[test]
fn the_command_bar_opens_a_terminal() {
    let mut app = app_in_a_folder();
    let titles = |app: &App| -> Vec<String> {
        app.palette_commands()
            .into_iter()
            .map(|c| c.title)
            .collect()
    };
    assert!(titles(&app).iter().any(|t| t == "Terminal: New Terminal"));
    let _ = app.run_palette("Terminal: New Terminal");
    assert_eq!(tabs(&app), [1]);
    let bare = blank_app();
    assert!(!titles(&bare).iter().any(|t| t == "Terminal: New Terminal"));
}

/// The open folder on another machine, reached over `ssh`.
fn app_in_a_remote_folder() -> App {
    let mut app = app_in_a_folder();
    app.connection = crate::connect::ConnTarget::Ssh {
        label: "me@host".into(),
        args: vec!["me@host".into()],
    };
    app
}

/// How the host is reached, come back: what starts a remote terminal.
fn reached(app: &App) -> TerminalMsg {
    TerminalMsg::Remote {
        stamp: app.stamp(),
        program: "/usr/bin/ssh".into(),
        args: vec!["-t".into(), "me@host".into()],
    }
}

fn ended(app: &App, tab: u64, code: i32) -> TerminalMsg {
    TerminalMsg::Told {
        stamp: app.stamp(),
        tab,
        told: Told::Ended(Some(code)),
    }
}

/// In a folder on another machine a terminal is a shell on that machine:
/// asked for, how its host is reached is asked first, once; that known, it
/// has its tab, the panel and the keys as one on this machine has.
#[test]
fn a_terminal_in_a_remote_folder_is_a_shell_on_its_host() {
    let mut app = app_in_a_remote_folder();
    assert_eq!(app.terminal_why_not(), None);
    show(&mut app, PanelKind::Terminals);
    assert!(tabs(&app).is_empty(), "not before its host is reached");
    assert!(app.proj.terminals.reaching);
    // Asked for again before the answer: no second one.
    send(&mut app, TerminalMsg::New);
    let answer = reached(&app);
    send(&mut app, answer);
    assert_eq!(tabs(&app), [1]);
    assert!(!app.proj.terminals.reaching);
    let terminal = app.proj.terminals.shown().unwrap();
    assert!(terminal.remote && !terminal.lost);
    assert!(app.show_bottom);
    assert_eq!(app.panel_kind_shown(), PanelKind::Terminals);
    assert!(app.terminal_has_keys());
    // Another, asked for once the first is up.
    send(&mut app, TerminalMsg::New);
    assert!(app.proj.terminals.reaching);
    let answer = reached(&app);
    send(&mut app, answer);
    assert_eq!(tabs(&app), [1, 2]);
    // One on this machine is no remote one.
    let mut local = app_in_a_folder();
    send(&mut local, TerminalMsg::New);
    assert!(!local.proj.terminals.shown().unwrap().remote);
}

/// A remote terminal whose `ssh` failed — the host not reached, the
/// connection dropped — keeps its tab and its screen, where `ssh` said
/// why, and reads nothing typed; it is closed as any tab is. One whose
/// shell ended, on whatever status, closes; so does one on this machine
/// that ended on `ssh`'s own status.
#[test]
fn a_remote_terminal_whose_connection_failed_keeps_its_tab() {
    let mut app = app_in_a_remote_folder();
    send(&mut app, TerminalMsg::New);
    let answer = reached(&app);
    send(&mut app, answer);
    let said = "ssh: connect to host host port 22: Connection refused";
    app.proj
        .terminals
        .get(1)
        .unwrap()
        .session
        .feed(said.as_bytes());
    let lost = ended(&app, 1, 255);
    send(&mut app, lost);
    assert_eq!(tabs(&app), [1], "its tab stays");
    assert!(app.show_bottom);
    let terminal = app.proj.terminals.get(1).unwrap();
    assert!(terminal.lost);
    assert!(terminal.session.text().contains(said));
    let _ = terminal.session.written();
    send(
        &mut app,
        TerminalMsg::Typed {
            tab: 1,
            bytes: b"ls\r".to_vec(),
        },
    );
    let terminal = app.proj.terminals.get(1).unwrap();
    assert!(terminal.session.written().is_empty(), "no shell to read it");
    send(&mut app, TerminalMsg::Close(1));
    assert!(tabs(&app).is_empty());

    // The remote shell's own end: `exit`, or its last command's status.
    for code in [0, 1, 130] {
        send(&mut app, TerminalMsg::New);
        let answer = reached(&app);
        send(&mut app, answer);
        let tab = shown(&app).unwrap();
        let over = ended(&app, tab, code);
        send(&mut app, over);
        assert!(tabs(&app).is_empty(), "{code}");
    }

    let mut local = app_in_a_folder();
    send(&mut local, TerminalMsg::New);
    let over = ended(&local, 1, 255);
    send(&mut local, over);
    assert!(tabs(&local).is_empty());
}
