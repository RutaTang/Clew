//! Run and Debug for real: a file of a project run or debugged as the app
//! does it, with the tools this machine has — every task's messages handed
//! back to the window as the runtime hands them, the debugger stopped at a
//! breakpoint, stepped and let go — each state printed, and drawn to a PNG.
//! Not a test of anything: a way to see what a real run does, in a language
//! whose tools are here and in one whose tools are not. Ignored, and passing
//! with nothing set.

use super::*;
use iced::futures::stream::SelectAll;
use std::time::{Duration, Instant};

/// The window's tasks, run as the runtime runs them: all at once, on one
/// runtime that lives as long as the run does (a debug adapter's reader is
/// a task of it, gone with the runtime [`run_task`] makes for each task),
/// each message handed to the window in turn.
struct Running {
    runtime: tokio::runtime::Runtime,
    streams: SelectAll<std::pin::Pin<Box<dyn iced::futures::Stream<Item = Message> + Send>>>,
}

/// What [`Running::next`] came to.
enum Next {
    Said(Box<Message>),
    /// Nothing within the wait.
    Quiet,
    /// No task is left to say anything.
    Over,
}

impl Running {
    fn new() -> Self {
        Running {
            runtime: tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap(),
            streams: SelectAll::new(),
        }
    }

    /// Hand `message` to the window, and run what it starts.
    fn send(&mut self, app: &mut App, message: Message) {
        let task = {
            let _runtime = self.runtime.enter();
            app.update(message)
        };
        if let Some(stream) = iced_test::runtime::task::into_stream(task) {
            use iced::futures::StreamExt;
            let said = stream.filter_map(|action| async move {
                match action {
                    iced_test::runtime::Action::Output(message) => Some(message),
                    _ => None,
                }
            });
            self.streams.push(Box::pin(said));
        }
    }

    /// The next message any task gives, within `wait`.
    fn next(&mut self, wait: Duration) -> Next {
        use iced::futures::StreamExt;
        if self.streams.is_empty() {
            return Next::Over;
        }
        let Running { runtime, streams } = self;
        match runtime.block_on(async { tokio::time::timeout(wait, streams.next()).await }) {
            Ok(Some(message)) => Next::Said(Box::new(message)),
            Ok(None) => Next::Over,
            Err(_) => Next::Quiet,
        }
    }
}

/// The window as the app draws it, to `name` in `shots`.
fn shoot(app: &App, shots: &Path, name: &str) {
    crate::ui::tests::frame_at_2x(app, shots, name, super::archpage::probe_size());
}

/// [`shoot`], after a press at `at`: what the press gives the keyboard to
/// is drawn with it.
fn shoot_pressed(app: &App, shots: &Path, name: &str, at: iced::Point) {
    crate::fonts::load();
    let theme = app.theme();
    let settings = iced::Settings {
        default_font: crate::fonts::UI,
        ..Default::default()
    };
    for old in std::fs::read_dir(shots).unwrap().flatten() {
        if old.file_name().to_string_lossy().starts_with(name) {
            let _ = std::fs::remove_file(old.path());
        }
    }
    let size = super::archpage::probe_size();
    let mut sim = iced_test::Simulator::with_size(settings, size, crate::ui::view(app));
    sim.point_at(at);
    let _ = sim.simulate(iced_test::simulator::click());
    let shot = sim.snapshot(&theme).expect("a snapshot");
    assert!(shot.matches_image(shots.join(name)).expect("saved"));
}

/// [`shoot`], with the pointer resting at `at`: what shows only under
/// it — a scrollbar, a row's band — is drawn.
fn shoot_pointed(app: &App, shots: &Path, name: &str, at: iced::Point) {
    crate::fonts::load();
    let theme = app.theme();
    let settings = iced::Settings {
        default_font: crate::fonts::UI,
        ..Default::default()
    };
    for old in std::fs::read_dir(shots).unwrap().flatten() {
        if old.file_name().to_string_lossy().starts_with(name) {
            let _ = std::fs::remove_file(old.path());
        }
    }
    let size = super::archpage::probe_size();
    let mut sim = iced_test::Simulator::with_size(settings, size, crate::ui::view(app));
    sim.point_at(at);
    let _ = sim.simulate([iced::Event::Mouse(iced::mouse::Event::CursorMoved {
        position: at,
    })]);
    let shot = sim.snapshot(&theme).expect("a snapshot");
    assert!(shot.matches_image(shots.join(name)).expect("saved"));
}

/// A debug message by its name alone: what happened, in the order it did.
fn named(message: &Message) -> Option<String> {
    let Message::Debug(debug) = message else {
        return None;
    };
    let said = format!("{debug:?}");
    let name: String = said
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    Some(match debug {
        DebugMsg::DapEvent { event, .. } => {
            let event = format!("{event:?}");
            let kind: String = event
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            format!("{name}:{kind}")
        }
        _ => name,
    })
}

/// `RD_FILE` of the project `RD_ROOT`, run as `RD_MODE` says — `run`,
/// `debug` (the default), `test` and `debugtest` (the test at `RD_LINE`,
/// or the file's), `main` and `debugmain` (the margin's ▶ at `RD_LINE`) —
/// with breakpoints on the lines of `RD_BREAK` (`7,12`), the watches of
/// `RD_WATCH` (`total; len(lines)`), and at each stop the next of
/// `RD_STEPS` (`over,in,out,continue`; `continue` once they are used up).
/// What the status line said, each stop with its stack and variables, how
/// the run ended and the end of what it printed go to stderr; the window
/// at each stop and at the end to PNGs in `RD_SHOT`. With `RD_INDEX` set
/// the project is read first: what a chapter is a part of is known by it.
#[test]
#[ignore = "needs RD_ROOT and RD_FILE"]
fn probe_a_real_run_or_debug() {
    let (Some(root), Ok(file)) = (
        std::env::var_os("RD_ROOT").map(PathBuf::from),
        std::env::var("RD_FILE"),
    ) else {
        eprintln!("skipped: RD_ROOT or RD_FILE is not set");
        return;
    };
    let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let mode = var("RD_MODE").unwrap_or_else(|| "debug".into());
    let line: Option<usize> = var("RD_LINE").and_then(|l| l.parse().ok());
    let breaks: Vec<usize> = var("RD_BREAK")
        .map(|b| b.split(',').filter_map(|l| l.trim().parse().ok()).collect())
        .unwrap_or_default();
    let mut steps: std::collections::VecDeque<String> = var("RD_STEPS")
        .map(|s| s.split(',').map(|s| s.trim().to_string()).collect())
        .unwrap_or_default();
    let secs: u64 = var("RD_SECS").and_then(|s| s.parse().ok()).unwrap_or(120);
    let shots = std::env::var_os("RD_SHOT").map(PathBuf::from);
    if let Some(shots) = &shots {
        std::fs::create_dir_all(shots).unwrap();
    }
    super::archpage::probe_light();
    let size = super::archpage::probe_size();

    let root = root.canonicalize().unwrap();
    let mut app = blank_app();
    app.window_width = size.width;
    app.window_height = size.height;
    scan_synchronously(&mut app, root.clone());
    if var("RD_INDEX").is_some() {
        let files = app.proj.project.as_ref().unwrap().files.clone();
        let indexed = app.update(Message::Watch(WatchMsg::SymbolIndexDone {
            stamp: app.stamp(),
            indexed: index::build_indexed(&root, files),
        }));
        settle_imports(&mut app, indexed);
    }
    open_synchronously(&mut app, &file, None);
    super::archpage::probe_light();
    let abs = root.join(&file);
    for &line in &breaks {
        let _ = app.update(Message::Debug(DebugMsg::BreakpointToggle {
            path: abs.clone(),
            line,
        }));
    }
    if let Some(watches) = var("RD_WATCH") {
        app.debug.watches = watches.split(';').map(|w| w.trim().to_string()).collect();
    }
    let start = match mode.as_str() {
        "run" => DebugMsg::Run,
        "debug" => DebugMsg::Start,
        "test" => DebugMsg::RunTest {
            line,
            no_debug: true,
        },
        "debugtest" => DebugMsg::RunTest {
            line,
            no_debug: false,
        },
        "main" => DebugMsg::RunMain {
            line: line.expect("RD_LINE"),
            no_debug: true,
        },
        "debugmain" => DebugMsg::RunMain {
            line: line.expect("RD_LINE"),
            no_debug: false,
        },
        other => panic!("RD_MODE={other}"),
    };
    let shot = |app: &App, name: &str| {
        if let Some(shots) = &shots {
            shoot(app, shots, name);
        }
    };

    let mut running = Running::new();
    let began = Instant::now();
    running.send(&mut app, Message::Debug(start));
    eprintln!("status: {}", app.status);
    eprintln!(
        "plan: {:?}",
        app.debug.plan.as_ref().map(|plan| plan.label())
    );
    let mut status = app.status.clone();
    let mut state = app.debug.session.as_ref().map(|s| s.status);
    let mut stops = 0;
    let mut ended: Option<Instant> = None;
    let mut at_stop = false;
    let mut seen: Vec<String> = Vec::new();
    loop {
        if began.elapsed() > Duration::from_secs(secs) {
            eprintln!("gave up after {secs} s");
            break;
        }
        // A run that ended is given a moment for what it still has to say.
        if ended.is_some_and(|at| at.elapsed() > Duration::from_secs(2)) {
            break;
        }
        let message = match running.next(Duration::from_millis(500)) {
            Next::Said(message) => *message,
            // A stop is looked at once it has gone quiet: its watches
            // are worked out after its stack and variables.
            Next::Quiet if at_stop => {
                at_stop = false;
                stops += 1;
                let session = app.debug.session.as_ref().unwrap();
                eprintln!(
                    "stop {stops}: {} at {:?}",
                    app.status,
                    session
                        .current
                        .as_ref()
                        .map(|(path, line)| (path.strip_prefix(&root).unwrap_or(path), line))
                );
                for frame in session.frames.iter().take(8) {
                    eprintln!(
                        "  frame {} {}:{}",
                        frame.name,
                        frame.path.as_ref().map_or("—".into(), |p| p
                            .strip_prefix(&root)
                            .unwrap_or(p)
                            .display()
                            .to_string()),
                        frame.line
                    );
                }
                for scope in &session.scopes {
                    eprintln!("  scope {} ({} variables)", scope.name, scope.vars.len());
                    for v in scope.vars.iter().take(14) {
                        let value: String = v.value.chars().take(90).collect();
                        eprintln!(
                            "    {}: {} = {}{}",
                            v.name,
                            v.type_name.as_deref().unwrap_or("?"),
                            value,
                            if v.variables_reference > 0 {
                                " ▸"
                            } else {
                                ""
                            }
                        );
                    }
                }
                for (expr, value) in &session.watches {
                    eprintln!("  watch {expr} = {value}");
                }
                shot(&app, &format!("stop-{stops}"));
                let step = steps.pop_front().unwrap_or_else(|| "continue".into());
                eprintln!("  then: {step}");
                let cmd = match step.as_str() {
                    "over" => DebugCmd::StepOver,
                    "in" => DebugCmd::StepIn,
                    "out" => DebugCmd::StepOut,
                    "stop" => {
                        running.send(&mut app, Message::Debug(DebugMsg::Stop));
                        continue;
                    }
                    _ => DebugCmd::Continue,
                };
                running.send(&mut app, Message::Debug(DebugMsg::Control(cmd)));
                continue;
            }
            Next::Quiet => continue,
            Next::Over => break,
        };
        let inspected = matches!(&message, Message::Debug(DebugMsg::DapStopInspected { .. }));
        if let Some(name) = named(&message)
            && seen.last() != Some(&name)
        {
            seen.push(name);
        }
        running.send(&mut app, message);
        if app.status != status {
            status = app.status.clone();
            eprintln!("status: {status}");
        }
        let now = app.debug.session.as_ref().map(|s| s.status);
        if now != state {
            state = now;
            eprintln!("session: {state:?}");
        }
        // A question of the run's in the way (a debugger to install, the
        // project's dependencies): said, drawn, and left unanswered. A
        // language server's, asked as the file opened, is not the run's.
        while let Some((number, consent)) = app.proj.pending_lsp_consent.on_screen()
            && !matches!(consent.provision, LspProvision::DebugAdapter { .. })
        {
            let _ = app.proj.pending_lsp_consent.answer(number);
        }
        let question = app
            .proj
            .pending_lsp_consent
            .iter()
            .find(|consent| matches!(consent.provision, LspProvision::DebugAdapter { .. }));
        if let Some(consent) = question {
            eprintln!(
                "asks: {} {} — {}",
                consent.server_name,
                consent.version,
                consent.describe()
            );
            shot(&app, "asked");
            break;
        }
        if inspected && state == Some(DebugStatus::Stopped) {
            at_stop = true;
        }
        if state == Some(DebugStatus::Terminated) && ended.is_none() {
            ended = Some(Instant::now());
        }
    }
    eprintln!("messages: {}", seen.join(" "));
    eprintln!("status at the end: {}", app.status);
    eprintln!("said: {:?}", app.debug.said);
    let tab = app.debug.tab;
    match app.debug.session.as_ref() {
        None => eprintln!("no session"),
        Some(session) => {
            eprintln!(
                "ended: {:?}, exit code {:?}, did not start: {}, build failed: {}, stops: {stops}",
                session.status,
                session.exit_code,
                app.debug.not_run.contains(&tab),
                app.debug.build_failed.contains(&tab),
            );
            eprintln!("program: {} {:?}", session.program.display(), session.args);
            let lines: Vec<String> = session
                .output
                .iter()
                .flat_map(|(category, text)| {
                    text.lines()
                        .map(move |line| format!("{category:>8} | {line}"))
                        .collect::<Vec<_>>()
                })
                .collect();
            for line in &lines[lines.len().saturating_sub(30)..] {
                eprintln!("{line}");
            }
        }
    }
    // What the run made, drawn for the pane it is in.
    crate::ui::tests::settle_media(&mut app, size);
    shot(&app, "end");
    // Whatever still runs goes with the window.
    running.send(&mut app, Message::Debug(DebugMsg::Stop));
    let _ = running.next(Duration::from_millis(500));
}

/// Hand the window what its tasks say until the run on screen has ended
/// and gone quiet, or `secs` have passed.
fn follow(running: &mut Running, app: &mut App, secs: u64) {
    let began = Instant::now();
    let mut ended: Option<Instant> = None;
    while began.elapsed() < Duration::from_secs(secs) {
        if ended.is_some_and(|at| at.elapsed() > Duration::from_secs(2)) {
            break;
        }
        match running.next(Duration::from_millis(300)) {
            Next::Said(message) => running.send(app, *message),
            Next::Quiet => {}
            Next::Over => break,
        }
        let over = app
            .debug
            .session
            .as_ref()
            .is_some_and(|s| s.status == DebugStatus::Terminated);
        if over && ended.is_none() {
            ended = Some(Instant::now());
        }
    }
}

/// What the run on screen came to, and the end of what it printed.
fn said_of_the_run(app: &App) {
    eprintln!("status: {}", app.status);
    eprintln!("plan: {:?}", app.debug.plan.as_ref().map(|p| p.label()));
    eprintln!(
        "ran: {:?}",
        app.debug
            .ran
            .as_ref()
            .map(|a| (&a.target, a.config, &a.given))
    );
    match app.debug.session.as_ref() {
        None => eprintln!("no session"),
        Some(session) => {
            eprintln!(
                "ended: {:?}, exit code {:?}; program: {} {:?} in {}",
                session.status,
                session.exit_code,
                session.program.display(),
                session.args,
                session.cwd.display()
            );
            let lines: Vec<String> = session
                .output
                .iter()
                .flat_map(|(category, text)| {
                    text.lines()
                        .map(move |line| format!("{category:>8} | {line}"))
                        .collect::<Vec<_>>()
                })
                .collect();
            for line in &lines[lines.len().saturating_sub(12)..] {
                eprintln!("{line}");
            }
        }
    }
}

/// Run's menu of what there is to run in the project `RD_ROOT` with
/// `RD_FILE` being read, as the strip's Run opens it: its rows printed,
/// and drawn — Run's and Debug's — then the sheet of the first row that
/// takes settings, given `RD_ARGS`, `RD_CWD` and `RD_ENV` and saved; a
/// configuration added beside it; and, with `RD_PICK`, that row of the
/// menu run (`RD_DEBUG` set: debugged) to its end, run again, and its
/// header's settings opened. Each state to a PNG in `RD_SHOT`.
#[test]
#[ignore = "needs RD_ROOT and RD_FILE"]
fn probe_the_run_menu() {
    use crate::app::runchoice::RunField;
    let (Some(root), Ok(file)) = (
        std::env::var_os("RD_ROOT").map(PathBuf::from),
        std::env::var("RD_FILE"),
    ) else {
        eprintln!("skipped: RD_ROOT or RD_FILE is not set");
        return;
    };
    let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let secs: u64 = var("RD_SECS").and_then(|s| s.parse().ok()).unwrap_or(120);
    let shots = std::env::var_os("RD_SHOT").map(PathBuf::from);
    if let Some(shots) = &shots {
        std::fs::create_dir_all(shots).unwrap();
    }
    super::archpage::probe_light();
    let size = super::archpage::probe_size();
    let root = root.canonicalize().unwrap();
    let mut app = blank_app();
    app.window_width = size.width;
    app.window_height = var("RD_HEIGHT")
        .and_then(|h| h.parse().ok())
        .unwrap_or(size.height);
    scan_synchronously(&mut app, root.clone());
    open_synchronously(&mut app, &file, None);
    super::archpage::probe_light();
    // A language server's question, asked as the file opened, is not the
    // menu's: answered no.
    while let Some((number, _)) = app.proj.pending_lsp_consent.on_screen() {
        let _ = app.proj.pending_lsp_consent.answer(number);
    }
    let shot = |app: &App, name: &str| {
        if let Some(shots) = &shots {
            shoot(app, shots, name);
        }
    };
    let rows = |app: &App, of: &str| match app.proj.run_chooser.as_ref() {
        None => eprintln!("{of}: no menu; status: {}", app.status),
        Some(chooser) => {
            eprintln!("{of}: {} rows", chooser.rows.len());
            for r in &chooser.rows {
                eprintln!(
                    "  [{}] {} | {} | debugs: {} | {:?} {:?}",
                    r.group, r.label, r.detail, r.debugs, r.target, r.config
                );
            }
        }
    };
    let mut running = Running::new();
    let choose = |debug: bool| Message::Debug(DebugMsg::Choose { debug });
    running.send(&mut app, choose(false));
    rows(&app, "Run");
    if app.proj.run_chooser.is_none() {
        // One thing to run: it ran. Its settings are its header's: set
        // there, and the run started again.
        follow(&mut running, &mut app, secs);
        said_of_the_run(&app);
        shot(&app, "ran");
        running.send(&mut app, Message::Debug(DebugMsg::ConfigureRan));
        if app.proj.run_edit.is_some() {
            let typed = [
                (RunField::Args, var("RD_ARGS")),
                (RunField::Cwd, var("RD_CWD")),
                (RunField::Env, var("RD_ENV")),
            ];
            for (field, value) in typed {
                if let Some(value) = value {
                    running.send(
                        &mut app,
                        Message::Debug(DebugMsg::ConfigField(field, value)),
                    );
                }
            }
            shot(&app, "ran-settings");
            running.send(&mut app, Message::Debug(DebugMsg::ConfigSave));
            running.send(&mut app, Message::Debug(DebugMsg::Again));
            follow(&mut running, &mut app, secs);
            eprintln!("— run again, given —");
            said_of_the_run(&app);
            shot(&app, "ran-given");
            if var("RD_DEBUG").is_some() {
                running.send(&mut app, choose(true));
                follow(&mut running, &mut app, secs);
                eprintln!("— debugged, given —");
                said_of_the_run(&app);
            }
        } else {
            eprintln!("no settings sheet: {}", app.status);
        }
        running.send(&mut app, Message::Debug(DebugMsg::Stop));
        return;
    }
    shot(&app, "menu-run");
    running.send(&mut app, Message::Debug(DebugMsg::ChooserClose));
    running.send(&mut app, choose(true));
    shot(&app, "menu-debug");
    running.send(&mut app, Message::Debug(DebugMsg::ChooserClose));

    // The first row that takes settings: given some, and saved.
    running.send(&mut app, choose(false));
    let own = app
        .proj
        .run_chooser
        .as_ref()
        .and_then(|c| app.new_config_row(&c.rows).cloned());
    if let Some(own) = own {
        running.send(
            &mut app,
            Message::Debug(DebugMsg::Configure {
                target: own.target.clone(),
                config: None,
            }),
        );
        shot(&app, "blank-sheet");
        let field =
            |f: RunField, v: Option<String>| v.map(|v| Message::Debug(DebugMsg::ConfigField(f, v)));
        for typed in [
            field(RunField::Args, var("RD_ARGS")),
            field(RunField::Cwd, var("RD_CWD")),
            field(RunField::Env, var("RD_ENV")),
        ]
        .into_iter()
        .flatten()
        {
            running.send(&mut app, typed);
        }
        shot(&app, "sheet-own");
        running.send(&mut app, Message::Debug(DebugMsg::ConfigSave));
        shot(&app, "after-save");
        running.send(&mut app, choose(false));
        rows(&app, "Run, its first row given");
        shot(&app, "menu-run-given");
        // A configuration added beside it.
        running.send(&mut app, Message::Debug(DebugMsg::ConfigNew));
        shot(&app, "sheet-new");
        running.send(
            &mut app,
            Message::Debug(DebugMsg::ConfigField(RunField::Name, "fast".into())),
        );
        running.send(
            &mut app,
            Message::Debug(DebugMsg::ConfigField(
                RunField::Args,
                "--fast --workers 8".into(),
            )),
        );
        running.send(&mut app, Message::Debug(DebugMsg::ConfigSave));
        running.send(&mut app, choose(false));
        rows(&app, "Run, a configuration added");
        shot(&app, "menu-run-added");
        let kept = app
            .proj
            .run_chooser
            .as_ref()
            .and_then(|c| c.rows.iter().find(|r| r.config.is_some()).cloned());
        if let Some(kept) = kept {
            running.send(
                &mut app,
                Message::Debug(DebugMsg::Configure {
                    target: kept.target,
                    config: kept.config,
                }),
            );
            shot(&app, "sheet-kept");
            running.send(&mut app, Message::Debug(DebugMsg::ConfigCancel));
        }
    }
    running.send(&mut app, Message::Debug(DebugMsg::ChooserClose));
    running.send(&mut app, choose(true));
    shot(&app, "menu-debug-added");
    eprintln!("kept: {:?}", app.proj.run_kept);
    // A breakpoint's condition, its Remove at the foot's left as a
    // configuration's is.
    if var("RD_BP").is_some() {
        running.send(&mut app, Message::Debug(DebugMsg::ChooserClose));
        let menu = |app: &mut App| {
            app.proj.context_menu = Some(crate::ContextMenu {
                pane: 0,
                line: 2,
                col: 0,
                x: 40.0,
                y: 40.0,
                insight: None,
                served: true,
                document: None,
                by_pointer: true,
                line_top: None,
                test: None,
                gutter: None,
            });
        };
        menu(&mut app);
        running.send(
            &mut app,
            Message::Debug(DebugMsg::ConditionalBreakpointFromMenu),
        );
        shot(&app, "bp-new");
        running.send(
            &mut app,
            Message::Debug(DebugMsg::BpConditionInput("i == 3".into())),
        );
        running.send(&mut app, Message::Debug(DebugMsg::BpConditionSet));
        menu(&mut app);
        running.send(
            &mut app,
            Message::Debug(DebugMsg::ConditionalBreakpointFromMenu),
        );
        shot(&app, "bp-kept");
        running.send(&mut app, Message::Debug(DebugMsg::BpConditionCancel));
    }

    // A row of it run to its end, and run again.
    let Some(pick) = var("RD_PICK").and_then(|p| p.parse::<usize>().ok()) else {
        return;
    };
    let debug = var("RD_DEBUG").is_some();
    running.send(&mut app, Message::Debug(DebugMsg::ChooserClose));
    running.send(&mut app, choose(debug));
    let Some(row) = app
        .proj
        .run_chooser
        .as_ref()
        .and_then(|c| c.rows.get(pick).cloned())
    else {
        eprintln!("no row {pick}");
        return;
    };
    eprintln!("picked: {} | {}", row.label, row.detail);
    running.send(
        &mut app,
        Message::Debug(DebugMsg::RunChoice {
            target: row.target,
            config: row.config,
            no_debug: !debug,
        }),
    );
    eprintln!("status as it starts: {}", app.status);
    follow(&mut running, &mut app, secs);
    said_of_the_run(&app);
    shot(&app, "ran");
    running.send(&mut app, Message::Debug(DebugMsg::Again));
    follow(&mut running, &mut app, secs);
    eprintln!("— run again —");
    said_of_the_run(&app);
    running.send(&mut app, Message::Debug(DebugMsg::ConfigureRan));
    eprintln!(
        "its settings: {:?}",
        app.proj
            .run_edit
            .as_ref()
            .map(|e| (&e.label, &e.of, &e.given))
    );
    shot(&app, "ran-settings");
    running.send(&mut app, Message::Debug(DebugMsg::ConfigCancel));
    running.send(&mut app, Message::Debug(DebugMsg::Stop));
    let _ = running.next(Duration::from_millis(500));
}

/// The Fake Run sheet over the file `RD_FILE` of the project `RD_ROOT`, in
/// each of its states: nothing to give, parameters empty and filled, a
/// type, a suggestion being asked for and one that failed, Fake Debug's,
/// and a name longer than the sheet. Each to a PNG in `RD_SHOT`.
#[test]
#[ignore = "needs RD_ROOT, RD_FILE and RD_SHOT"]
fn probe_the_fake_sheet() {
    use crate::app::fakerun::Sheet;
    use crate::fakerun::{Field, Target};
    let (Some(root), Ok(file), Some(shots)) = (
        std::env::var_os("RD_ROOT").map(PathBuf::from),
        std::env::var("RD_FILE"),
        std::env::var_os("RD_SHOT").map(PathBuf::from),
    ) else {
        eprintln!("skipped: RD_ROOT, RD_FILE or RD_SHOT is not set");
        return;
    };
    std::fs::create_dir_all(&shots).unwrap();
    super::archpage::probe_light();
    let size = super::archpage::probe_size();
    let mut app = blank_app();
    app.window_width = size.width;
    app.window_height = size.height;
    scan_synchronously(&mut app, root.canonicalize().unwrap());
    open_synchronously(&mut app, &file, None);
    super::archpage::probe_light();
    while let Some((number, _)) = app.proj.pending_lsp_consent.on_screen() {
        let _ = app.proj.pending_lsp_consent.answer(number);
    }
    let target = |name: &str, kind: &str| Target {
        name: name.into(),
        kind: kind.into(),
        rel: file.clone(),
        line: 1,
        end_line: 9,
        lang: "Rust".into(),
        source: String::new(),
    };
    let param = |name: &str, hint: &str, default: &str| Field::Param {
        name: name.into(),
        hint: hint.into(),
        default: default.into(),
    };
    let sheet = |target: Target, fields: Vec<Field>, values: &[&str]| Sheet {
        target,
        values: (0..fields.len())
            .map(|i| values.get(i).copied().unwrap_or("").to_string())
            .collect(),
        fields,
        suggesting: None,
        suggest_failed: None,
        debug: false,
    };
    let params = || {
        vec![
            param("order", "Order", ""),
            param("rate", "f64", "0.2"),
            param("note", "", ""),
            Field::Context,
        ]
    };
    let function = || target("total_with_tax", "function");
    let states: Vec<(&str, Sheet)> = vec![
        (
            "fake-none",
            sheet(
                target("test_large_dataset", "function"),
                vec![Field::Context],
                &[],
            ),
        ),
        ("fake-params", sheet(function(), params(), &[])),
        (
            "fake-filled",
            sheet(
                function(),
                params(),
                &["Order { items: 3, total: 40.0 }", "0.25", "a gift", ""],
            ),
        ),
        (
            "fake-inputs",
            sheet(function(), vec![Field::Inputs, Field::Context], &[]),
        ),
        (
            "fake-type",
            sheet(
                target("NanoVectorDB", "struct"),
                vec![Field::Construct, Field::Calls, Field::Context],
                &[],
            ),
        ),
        (
            "fake-suggesting",
            Sheet {
                suggesting: Some(1),
                ..sheet(function(), params(), &[])
            },
        ),
        (
            "fake-failed",
            Sheet {
                suggest_failed: Some("HTTP 401: invalid api key".into()),
                ..sheet(function(), params(), &[])
            },
        ),
        (
            "fake-debug",
            Sheet {
                debug: true,
                ..sheet(function(), params(), &[])
            },
        ),
        (
            "fake-long",
            sheet(
                target(
                    "a_function_whose_name_goes_on_well_past_the_width_of_the_sheet_it_is_named_in",
                    "function",
                ),
                vec![Field::Context],
                &[],
            ),
        ),
    ];
    for (name, state) in states {
        app.proj.fake.sheet = Some(state);
        shoot(&app, &shots, name);
    }
}

/// The setup sheet over the project `RD_ROOT` (its file `RD_FILE` open),
/// as "Set Up Project" and as Explain All asking first, in each of their
/// states — and the strip's tips of the two, the pointer resting on each.
/// Each to a PNG in `RD_SHOT`.
#[test]
#[ignore = "needs RD_ROOT, RD_FILE and RD_SHOT"]
fn probe_the_setup_sheet() {
    use crate::app::setup::{Census, Fetch, ProjectSetup, SetupMode, SetupServer};
    let (Some(root), Ok(file), Some(shots)) = (
        std::env::var_os("RD_ROOT").map(PathBuf::from),
        std::env::var("RD_FILE"),
        std::env::var_os("RD_SHOT").map(PathBuf::from),
    ) else {
        eprintln!("skipped: RD_ROOT, RD_FILE or RD_SHOT is not set");
        return;
    };
    std::fs::create_dir_all(&shots).unwrap();
    super::archpage::probe_light();
    let size = super::archpage::probe_size();
    let mut app = blank_app();
    app.window_width = size.width;
    app.window_height = size.height;
    let root = root.canonicalize().unwrap();
    scan_synchronously(&mut app, root.clone());
    open_synchronously(&mut app, &file, None);
    super::archpage::probe_light();
    while let Some((number, _)) = app.proj.pending_lsp_consent.on_screen() {
        let _ = app.proj.pending_lsp_consent.answer(number);
    }
    app.llm_available = true;
    app.embed_available = true;
    app.usage.model = "claude-sonnet-5".into();

    // The strip's tips of the ⋯ menu's two rows.
    for (row, name) in [
        (crate::ui::ToolsRow::ExplainAll, "tip-explain"),
        (crate::ui::ToolsRow::SetUp, "tip-setup"),
    ] {
        // In a window too short for them, they are in the ⋯ menu.
        let Some(at) = crate::ui::strip_slot_center(&app, crate::ui::StripSlot::Row(row)) else {
            continue;
        };
        crate::ui::tip::warm_now();
        shoot_pointed(&app, &shots, name, at);
    }

    let server = |name: &str, fetch: Fetch, builds: bool| SetupServer {
        language: "rust".into(),
        name: name.into(),
        fetch,
        builds,
    };
    let census = |servers: Vec<SetupServer>, calls: Option<usize>| {
        Some(Census {
            servers,
            calls,
            left: None,
            nodes: 0,
        })
    };
    let sheet =
        |mode: SetupMode, servers: bool, explain: bool, census: Option<Census>| ProjectSetup {
            language: "English".into(),
            mode,
            root: root.clone(),
            servers,
            servers_declined: false,
            explain,
            census,
            no_code: false,
        };
    let two = || {
        vec![
            server("rust-analyzer", Fetch::Download, true),
            server("pyright", Fetch::Install("npm".into()), false),
        ]
    };
    use SetupMode::{Explain, Manage, Open};
    let states: Vec<(&str, ProjectSetup)> = vec![
        (
            "manage-ready",
            sheet(Manage, true, false, census(vec![], Some(5))),
        ),
        (
            "manage-ticked",
            sheet(Manage, true, true, census(vec![], Some(5))),
        ),
        (
            "manage-one",
            sheet(
                Manage,
                true,
                false,
                census(
                    vec![server("rust-analyzer", Fetch::Download, true)],
                    Some(3617),
                ),
            ),
        ),
        (
            "manage-two",
            sheet(Manage, true, true, census(two(), Some(3617))),
        ),
        (
            "manage-unticked",
            sheet(Manage, false, false, census(two(), Some(40))),
        ),
        ("manage-looking", sheet(Manage, true, false, None)),
        (
            "manage-explained",
            sheet(Manage, true, false, census(vec![], Some(0))),
        ),
        (
            "explain",
            sheet(Explain, false, true, census(vec![], Some(5))),
        ),
        (
            "explain-one",
            sheet(Explain, false, true, census(vec![], Some(1))),
        ),
        (
            "explain-many",
            sheet(Explain, false, true, census(vec![], Some(3617))),
        ),
        ("explain-looking", sheet(Explain, false, true, None)),
        (
            "explain-explained",
            sheet(Explain, false, true, census(vec![], Some(0))),
        ),
        (
            "open-two",
            sheet(Open, true, false, census(two(), Some(3617))),
        ),
        ("open-looking", sheet(Open, true, false, None)),
    ];
    for (name, state) in states {
        if state.mode == Open {
            app.pending_consent = Some(root.clone());
        } else {
            app.pending_consent = None;
        }
        app.setup = Some(state);
        shoot(&app, &shots, name);
    }
    app.pending_consent = None;

    // A model Clew has no prices for: no figure, and why behind an ⓘ.
    app.usage.model = "a-model-of-my-own".into();
    app.setup = Some(sheet(Explain, false, true, census(vec![], Some(40))));
    shoot(&app, &shots, "explain-unpriced");
    // The ⓘ is the last mark on the figures' label line: found by scanning
    // would need the layout; it stands right after "Estimated Cost".
    if let Some(at) = {
        crate::fonts::load();
        let mut sim = iced_test::Simulator::with_size(
            iced::Settings {
                default_font: crate::fonts::UI,
                ..Default::default()
            },
            size,
            crate::ui::view(&app),
        );
        use iced_test::selector::Candidate;
        sim.find(|c: Candidate<'_>| match c {
            Candidate::Text {
                content: "Estimated Cost",
                visible_bounds,
                ..
            } => visible_bounds,
            _ => None,
        })
        .ok()
    } {
        crate::ui::tip::warm_now();
        shoot_pointed(
            &app,
            &shots,
            "explain-unpriced-pointed",
            iced::Point::new(at.x + at.width + 4.0 + 8.5, at.center_y()),
        );
    }
    app.setup = Some(sheet(Manage, true, false, census(vec![], Some(40))));
    shoot(&app, &shots, "manage-unpriced");
    // No key: where one is added.
    app.llm_available = false;
    app.setup = Some(sheet(Manage, true, false, census(vec![], Some(40))));
    shoot(&app, &shots, "manage-no-key");
}

/// The sheet before the tour in each of its states, and the two menus that
/// name Explain All and Set Up Project. Over the project `RD_ROOT` (its
/// file `RD_FILE` open), each to a PNG in `RD_SHOT`.
#[test]
#[ignore = "needs RD_ROOT, RD_FILE and RD_SHOT"]
fn probe_the_tour_sheet() {
    use crate::app::setup::{Census, Fetch, SetupServer};
    use crate::app::state::{ConnectionTest, TestFailure};
    use crate::app::tutorial::TourPrep;
    let (Some(root), Ok(file), Some(shots)) = (
        std::env::var_os("RD_ROOT").map(PathBuf::from),
        std::env::var("RD_FILE"),
        std::env::var_os("RD_SHOT").map(PathBuf::from),
    ) else {
        eprintln!("skipped: RD_ROOT, RD_FILE or RD_SHOT is not set");
        return;
    };
    std::fs::create_dir_all(&shots).unwrap();
    super::archpage::probe_light();
    let size = super::archpage::probe_size();
    let mut app = blank_app();
    app.window_width = size.width;
    app.window_height = size.height;
    let root = root.canonicalize().unwrap();
    scan_synchronously(&mut app, root.clone());
    open_synchronously(&mut app, &file, None);
    super::archpage::probe_light();
    while let Some((number, _)) = app.proj.pending_lsp_consent.on_screen() {
        let _ = app.proj.pending_lsp_consent.answer(number);
    }
    app.usage.model = "claude-sonnet-5".into();

    // The menus' rows of the two.
    app.show_app_menu = true;
    shoot(&app, &shots, "menu-app");
    app.show_app_menu = false;
    if !crate::ui::tools_on_strip(&app) {
        app.show_tools_menu = true;
        shoot(&app, &shots, "menu-tools");
        app.show_tools_menu = false;
    }

    let placed = || crate::app::tour_sample::Placed {
        root: root.clone(),
        history: true,
        before_fix: None,
    };
    let sample = |servers: Vec<SetupServer>, calls: Option<usize>| {
        Some(Ok((
            placed(),
            Census {
                servers,
                calls,
                left: None,
                nodes: 0,
            },
        )))
    };
    let pyright = || SetupServer {
        language: "python".into(),
        name: "pyright".into(),
        fetch: Fetch::Install("npm".into()),
        builds: false,
    };
    let prep = |sample, skip_embeddings| TourPrep {
        sample,
        skip_embeddings,
    };
    let failed = || {
        ConnectionTest::Failed(TestFailure::Said(
            "Couldn't reach 127.0.0.1:9 (nothing answered at that address). Check the base URL and your network.".into(),
        ))
    };
    // (name, a key, the model's check, embeddings, the sheet)
    let states: Vec<(&str, bool, ConnectionTest, bool, TourPrep)> = vec![
        (
            "tour-no-key",
            false,
            ConnectionTest::Untried,
            false,
            prep(None, false),
        ),
        (
            "tour-untried",
            true,
            ConnectionTest::Untried,
            true,
            prep(sample(vec![], Some(60)), false),
        ),
        (
            "tour-testing",
            true,
            ConnectionTest::Testing(1),
            true,
            prep(sample(vec![], Some(60)), false),
        ),
        (
            "tour-failed",
            true,
            failed(),
            true,
            prep(sample(vec![], Some(60)), false),
        ),
        (
            "tour-embeddings",
            true,
            ConnectionTest::Answered("m".into()),
            false,
            prep(sample(vec![], Some(60)), false),
        ),
        (
            "tour-ready",
            true,
            ConnectionTest::Answered("m".into()),
            true,
            prep(sample(vec![], Some(60)), false),
        ),
        (
            "tour-skipped",
            true,
            ConnectionTest::Answered("m".into()),
            false,
            prep(sample(vec![pyright()], Some(60)), true),
        ),
        (
            "tour-explained",
            true,
            ConnectionTest::Answered("m".into()),
            true,
            prep(sample(vec![], Some(0)), false),
        ),
        (
            "tour-getting",
            true,
            ConnectionTest::Answered("m".into()),
            true,
            prep(None, false),
        ),
        (
            "tour-broken",
            true,
            ConnectionTest::Answered("m".into()),
            true,
            prep(
                Some(Err("Couldn't write Tea Shop: the disk is full.".into())),
                false,
            ),
        ),
    ];
    for (name, key, check, embeddings, state) in states {
        app.llm_available = key;
        app.embed_available = embeddings;
        app.model_check.result = check;
        app.tour_prep = Some(state);
        shoot(&app, &shots, name);
    }
}

/// The status bar's panel toggle: the panel under the code put away, shown
/// with nothing run, the pointer resting on the toggle each way, and the
/// same with no project open. Over the file `RD_FILE` of the project
/// `RD_ROOT`, each to a PNG in `RD_SHOT`.
#[test]
#[ignore = "needs RD_ROOT, RD_FILE and RD_SHOT"]
fn probe_the_panel_toggle() {
    let (Some(root), Ok(file), Some(shots)) = (
        std::env::var_os("RD_ROOT").map(PathBuf::from),
        std::env::var("RD_FILE"),
        std::env::var_os("RD_SHOT").map(PathBuf::from),
    ) else {
        eprintln!("skipped: RD_ROOT, RD_FILE or RD_SHOT is not set");
        return;
    };
    std::fs::create_dir_all(&shots).unwrap();
    super::archpage::probe_light();
    let size = super::archpage::probe_size();
    let sized = || {
        let mut app = blank_app();
        app.window_width = size.width;
        app.window_height = size.height;
        app
    };
    // The pointer resting on the toggle, its name beside it.
    let rested = |app: &App, name: &str| {
        crate::fonts::load();
        let theme = app.theme();
        let settings = iced::Settings {
            default_font: crate::fonts::UI,
            ..Default::default()
        };
        let at = crate::ui::panel_toggle_rect(app).center();
        crate::ui::tip::warm_now();
        let mut sim = iced_test::Simulator::with_size(settings, size, crate::ui::view(app));
        sim.point_at(at);
        let _ = sim.simulate([iced::Event::Mouse(iced::mouse::Event::CursorMoved {
            position: at,
        })]);
        let shot = sim.snapshot(&theme).expect("a snapshot");
        assert!(shot.matches_image(shots.join(name)).expect("saved"));
    };
    let mut none = sized();
    super::archpage::probe_light();
    shoot(&none, &shots, "none-hidden");
    rested(&none, "none-rested");
    let _ = none.update(Message::Window(WindowMsg::ShowDebugPanel));
    shoot(&none, &shots, "none-shown");

    let mut app = sized();
    scan_synchronously(&mut app, root.canonicalize().unwrap());
    open_synchronously(&mut app, &file, None);
    super::archpage::probe_light();
    while let Some((number, _)) = app.proj.pending_lsp_consent.on_screen() {
        let _ = app.proj.pending_lsp_consent.answer(number);
    }
    shoot(&app, &shots, "hidden");
    rested(&app, "hidden-rested");
    let _ = app.update(Message::Window(WindowMsg::ShowDebugPanel));
    shoot(&app, &shots, "shown");
    rested(&app, "shown-rested");
    // A file with nothing to fake-run in it: the two fake ways faded.
    if let Ok(plain) = std::env::var("RD_PLAIN") {
        open_synchronously(&mut app, &plain, None);
        shoot(&app, &shots, "shown-plain");
    }
}

/// The Files view's search: nothing typed, a name that is a folder's and
/// in files' (`RD_FIND`, else "tests"), the keys resting on the folder
/// found, the folder shown in the tree once picked, and a search that finds
/// nothing. Over the file `RD_FILE` of the project `RD_ROOT`, each to a PNG
/// in `RD_SHOT`.
#[test]
#[ignore = "needs RD_ROOT, RD_FILE and RD_SHOT"]
fn probe_the_files_search() {
    let (Some(root), Ok(file), Some(shots)) = (
        std::env::var_os("RD_ROOT").map(PathBuf::from),
        std::env::var("RD_FILE"),
        std::env::var_os("RD_SHOT").map(PathBuf::from),
    ) else {
        eprintln!("skipped: RD_ROOT, RD_FILE or RD_SHOT is not set");
        return;
    };
    std::fs::create_dir_all(&shots).unwrap();
    super::archpage::probe_light();
    let size = super::archpage::probe_size();
    let mut app = blank_app();
    app.window_width = size.width;
    app.window_height = size.height;
    scan_synchronously(&mut app, root.canonicalize().unwrap());
    open_synchronously(&mut app, &file, None);
    super::archpage::probe_light();
    while let Some((number, _)) = app.proj.pending_lsp_consent.on_screen() {
        let _ = app.proj.pending_lsp_consent.answer(number);
    }
    app.show_left_sidebar = true;
    app.sidebar = SidebarTab::Files;
    let find = std::env::var("RD_FIND").unwrap_or_else(|_| "tests".into());
    shoot(&app, &shots, "empty");
    let _ = app.update(Message::Window(WindowMsg::FileFilterChanged(find.clone())));
    shoot(&app, &shots, "found");
    // The keys on the first row found.
    let first = crate::ui::tree_rows(&app).first().cloned();
    app.tree_focused = true;
    app.tree_ring = true;
    app.proj.tree_cursor = first.as_ref().map(|r| r.rel.clone());
    shoot(&app, &shots, "found-keys");
    // A folder found, picked: shown in the tree.
    if let Some(dir) = crate::ui::tree_rows(&app).into_iter().find(|r| r.dir) {
        let _ = app.update(Message::Project(ProjectMsg::FolderFound(dir.rel)));
        app.tree_focused = true;
        shoot(&app, &shots, "folder-shown");
    }
    app.tree_focused = false;
    let _ = app.update(Message::Window(WindowMsg::FileFilterChanged("src".into())));
    shoot(&app, &shots, "found-src");
    let _ = app.update(Message::Window(WindowMsg::FileFilterChanged(
        "nothing-like-this".into(),
    )));
    shoot(&app, &shots, "nothing");
}

/// The sidebar's two searches, in the states each can be in. Search:
/// nothing typed (`text-empty`), one character (`text-one`), what was found
/// (`text-found`), with its options on and its globs typed (`text-options`),
/// nothing found (`text-none`), a pattern that cannot be read (`text-error`),
/// a search under way (`text-running`), a language server's list in its
/// place (`text-listing`). Semantic search: no model (`sem-unset`), nothing
/// explained (`sem-no-notes`), no index yet (`sem-no-index`), its first
/// build (`sem-first-build`), one that failed (`sem-build-failed`), an
/// index (`sem-indexed`), built again (`sem-rebuilding`), what was found (`sem-found`), a search under way
/// (`sem-searching`), the model gone with results kept (`sem-model-gone`).
/// Over the file `RD_FILE` of the project `RD_ROOT`, each to a PNG in
/// `RD_SHOT`.
#[test]
#[ignore = "needs RD_ROOT, RD_FILE and RD_SHOT"]
fn probe_the_search_views() {
    let (Some(root), Ok(file), Some(shots)) = (
        std::env::var_os("RD_ROOT").map(PathBuf::from),
        std::env::var("RD_FILE"),
        std::env::var_os("RD_SHOT").map(PathBuf::from),
    ) else {
        eprintln!("skipped: RD_ROOT, RD_FILE or RD_SHOT is not set");
        return;
    };
    std::fs::create_dir_all(&shots).unwrap();
    super::archpage::probe_light();
    let size = super::archpage::probe_size();
    let mut app = blank_app();
    app.window_width = size.width;
    app.window_height = size.height;
    let root = root.canonicalize().unwrap();
    scan_synchronously(&mut app, root.clone());
    open_synchronously(&mut app, &file, None);
    super::archpage::probe_light();
    while let Some((number, _)) = app.proj.pending_lsp_consent.on_screen() {
        let _ = app.proj.pending_lsp_consent.answer(number);
    }
    let mut running = Running::new();
    fn settle(app: &mut App, running: &mut Running) {
        while let Next::Said(message) = running.next(Duration::from_millis(900)) {
            running.send(app, *message);
        }
    }
    let find = std::env::var("RD_FIND").unwrap_or_else(|_| "cosine".into());
    app.show_left_sidebar = true;
    app.sidebar = SidebarTab::Search;
    shoot(&app, &shots, "text-empty");
    running.send(
        &mut app,
        Message::Nav(NavMsg::SearchQueryChanged("s".into())),
    );
    shoot(&app, &shots, "text-one");
    running.send(
        &mut app,
        Message::Nav(NavMsg::SearchQueryChanged(find.clone())),
    );
    running.send(&mut app, Message::Nav(NavMsg::SearchSubmitted));
    settle(&mut app, &mut running);
    shoot(&app, &shots, "text-found");
    running.send(
        &mut app,
        Message::Nav(NavMsg::SearchIncludeChanged("src/**".into())),
    );
    running.send(
        &mut app,
        Message::Nav(NavMsg::SearchExcludeChanged("*.md".into())),
    );
    running.send(
        &mut app,
        Message::Nav(NavMsg::SearchToggle(crate::SearchOpt::Case)),
    );
    running.send(
        &mut app,
        Message::Nav(NavMsg::SearchToggle(crate::SearchOpt::WholeWord)),
    );
    settle(&mut app, &mut running);
    shoot(&app, &shots, "text-options");
    running.send(
        &mut app,
        Message::Nav(NavMsg::SearchToggle(crate::SearchOpt::Case)),
    );
    running.send(
        &mut app,
        Message::Nav(NavMsg::SearchToggle(crate::SearchOpt::WholeWord)),
    );
    running.send(
        &mut app,
        Message::Nav(NavMsg::SearchIncludeChanged(String::new())),
    );
    running.send(
        &mut app,
        Message::Nav(NavMsg::SearchExcludeChanged(String::new())),
    );
    running.send(
        &mut app,
        Message::Nav(NavMsg::SearchQueryChanged("nothing-like-this".into())),
    );
    running.send(&mut app, Message::Nav(NavMsg::SearchSubmitted));
    settle(&mut app, &mut running);
    shoot(&app, &shots, "text-none");
    running.send(
        &mut app,
        Message::Nav(NavMsg::SearchToggle(crate::SearchOpt::Regex)),
    );
    running.send(
        &mut app,
        Message::Nav(NavMsg::SearchQueryChanged("fn (".into())),
    );
    running.send(&mut app, Message::Nav(NavMsg::SearchSubmitted));
    settle(&mut app, &mut running);
    shoot(&app, &shots, "text-error");
    running.send(
        &mut app,
        Message::Nav(NavMsg::SearchToggle(crate::SearchOpt::Regex)),
    );
    running.send(
        &mut app,
        Message::Nav(NavMsg::SearchQueryChanged(find.clone())),
    );
    running.send(&mut app, Message::Nav(NavMsg::SearchSubmitted));
    shoot(&app, &shots, "text-running");
    settle(&mut app, &mut running);
    app.proj.search.listing = Some("References to “dot”".into());
    shoot(&app, &shots, "text-listing");
    app.proj.search.listing = None;
    // A list longer than the view, the pointer over it: where its bar is.
    running.send(
        &mut app,
        Message::Nav(NavMsg::SearchQueryChanged("fn".into())),
    );
    running.send(&mut app, Message::Nav(NavMsg::SearchSubmitted));
    settle(&mut app, &mut running);
    shoot_pointed(&app, &shots, "text-long", iced::Point::new(120.0, 400.0));

    // Beside them, the heads they are laid out as.
    app.sidebar = SidebarTab::History;
    shoot(&app, &shots, "history");
    app.sidebar = SidebarTab::Docs;
    shoot(&app, &shots, "docs");
    // Semantic search.
    use crate::explain::Node;
    app.sidebar = SidebarTab::Semantic;
    app.embed_available = false;
    shoot(&app, &shots, "sem-unset");
    app.embed_available = true;
    app.embed_missing.clear();
    shoot(&app, &shots, "sem-no-notes");
    app.proj.explain.running = true;
    shoot(&app, &shots, "sem-no-notes-explaining");
    app.proj.explain.running = false;
    let files: Vec<PathBuf> = app
        .proj
        .project
        .as_ref()
        .unwrap()
        .files
        .iter()
        .map(|f| f.abs.clone())
        .collect();
    for (n, abs) in files.iter().enumerate() {
        app.proj.explain.cache.insert(
            Node::File(abs.clone()),
            explain::Cached {
                calls: Vec::new(),
                summary: [
                    "Compares two vectors by the cosine of the angle between them, after normalising each.",
                    "Reads the stored vectors from disk and checks their dimension.",
                    "Short.",
                ][n % 3]
                    .into(),
                prompt_hash: 1,
                detail: None,
                basis: None, language: None,
            },
        );
    }
    shoot(&app, &shots, "sem-no-index");
    app.proj.building_embeddings = true;
    shoot(&app, &shots, "sem-first-build");
    // A search asked for meanwhile: it waits for the build.
    app.proj.semantic_query = "how are two vectors compared".into();
    app.proj.searching_semantic = true;
    shoot(&app, &shots, "sem-first-build-asked");
    app.proj.semantic_query.clear();
    app.proj.searching_semantic = false;
    app.proj.building_embeddings = false;
    app.proj.embed_build_error = Some(
        "the embedding endpoint at http://emb.test/v1 did not answer (connection refused)".into(),
    );
    shoot(&app, &shots, "sem-build-failed");
    app.proj.embed_build_error = None;
    app.proj.embed_index = crate::embed::Index {
        model: "m".into(),
        base_url: "http://emb.test/v1".into(),
        entries: (0..48)
            .map(|n| crate::embed::Entry {
                node: Node::File(files[n % files.len()].clone()),
                hash: n as u64,
                vec: vec![1.0, 0.0],
            })
            .collect(),
    };
    shoot(&app, &shots, "sem-indexed");
    // Built again: the build holds the index, and its count is still said.
    let held = std::mem::take(&mut app.proj.embed_index);
    app.proj.embed_held = held.entries.len();
    app.proj.building_embeddings = true;
    shoot(&app, &shots, "sem-rebuilding");
    app.proj.building_embeddings = false;
    app.proj.embed_held = 0;
    app.proj.embed_index = held;
    app.proj.semantic_query = "how are two vectors compared".into();
    let mut found: Vec<(Node, f32)> = files
        .iter()
        .take(6)
        .enumerate()
        .map(|(n, abs)| (Node::File(abs.clone()), 0.91 - 0.07 * n as f32))
        .collect();
    found.insert(
        1,
        (
            Node::Function {
                file: files[0].clone(),
                name: "a_function_with_a_rather_long_name_to_cut".into(),
                ordinal: 0,
            },
            0.88,
        ),
    );
    // A note longer than a row has lines for.
    app.proj.explain.cache.insert(
        found[2].0.clone(),
        explain::Cached {
            calls: Vec::new(),
            summary: "Adds every line of the order up, takes the discount off, adds the tax the \
                      buyer's country asks for, rounds to the cent and hands the total back with \
                      the currency it is in, for the checkout page to show."
                .into(),
            prompt_hash: 1,
            detail: None,
            basis: None,
            language: None,
        },
    );
    app.proj.semantic_results = found.clone();
    app.proj.semantic_ran = Some(app.proj.semantic_query.clone());
    shoot(&app, &shots, "sem-found");
    shoot_pointed(
        &app,
        &shots,
        "sem-found-pointed",
        iced::Point::new(120.0, 260.0),
    );
    app.proj.searching_semantic = true;
    shoot(&app, &shots, "sem-searching");
    app.proj.searching_semantic = false;
    // Built again over what was found: the build holds the index.
    let held = std::mem::take(&mut app.proj.embed_index);
    app.proj.embed_held = held.entries.len();
    app.proj.building_embeddings = true;
    shoot(&app, &shots, "sem-found-rebuilding");
    app.proj.building_embeddings = false;
    app.proj.embed_held = 0;
    app.proj.embed_index = held;
    // More than the view holds, the pointer over it: where its bar is.
    app.proj.semantic_results = found.iter().cycle().take(18).cloned().collect();
    shoot_pointed(&app, &shots, "sem-long", iced::Point::new(120.0, 400.0));
    app.proj.semantic_results = found.clone();
    app.embed_available = false;
    app.embed_missing = "The embedding model is not on this computer".into();
    shoot(&app, &shots, "sem-model-gone");
    app.proj.semantic_results.clear();
    shoot(&app, &shots, "sem-model-gone-empty");
    app.embed_available = true;
    app.embed_missing.clear();
    shoot(&app, &shots, "sem-none");
    app.proj.semantic_ran = None;
    app.proj.semantic_error = Some(
        "the embedding endpoint at http://emb.test/v1 did not answer (connection refused)".into(),
    );
    shoot(&app, &shots, "sem-failed");
}

/// The status bar's platform picker, read as built for each platform it
/// lists in turn (`as-0`, `as-1`, …), then its menu open (`menu`). Over the
/// file `RD_FILE` of the project `RD_ROOT`, each to a PNG in `RD_SHOT`.
#[test]
#[ignore = "needs RD_ROOT, RD_FILE and RD_SHOT"]
fn probe_the_platform_picker() {
    let (Some(root), Ok(file), Some(shots)) = (
        std::env::var_os("RD_ROOT").map(PathBuf::from),
        std::env::var("RD_FILE"),
        std::env::var_os("RD_SHOT").map(PathBuf::from),
    ) else {
        eprintln!("skipped: RD_ROOT, RD_FILE or RD_SHOT is not set");
        return;
    };
    std::fs::create_dir_all(&shots).unwrap();
    super::archpage::probe_light();
    let size = super::archpage::probe_size();
    let mut app = blank_app();
    app.window_width = size.width;
    app.window_height = size.height;
    scan_synchronously(&mut app, root.canonicalize().unwrap());
    open_synchronously(&mut app, &file, None);
    super::archpage::probe_light();
    while let Some((number, _)) = app.proj.pending_lsp_consent.on_screen() {
        let _ = app.proj.pending_lsp_consent.answer(number);
    }
    for (n, target) in crate::inactive::Target::presets().into_iter().enumerate() {
        let _ = app.update(Message::Reading(crate::ReadingMsg::TargetSelected(target)));
        app.show_target_menu = false;
        shoot(&app, &shots, &format!("as-{n}"));
    }
    let _ = app.update(Message::Window(WindowMsg::ToggleTargetMenu));
    shoot(&app, &shots, "menu");
}

/// The bottom panel's terminals, in the states its head and its screen can
/// be in: one terminal with what a shell and its programs write (`one`),
/// part of it selected (`selected`), a second beside it (`two`), the runs
/// picked while terminals are open (`runs`), a full-screen program
/// (`full`), scrolled back through what ran off (`scrolled`), with the
/// keyboard, its cursor on a letter (`keys`), one on another machine with
/// its connection lost (`lost`), and with no folder open (`none`). Over the file `RD_FILE` of the project `RD_ROOT`, each to a
/// PNG in `RD_SHOT`.
#[test]
#[ignore = "needs RD_ROOT, RD_FILE and RD_SHOT"]
fn probe_the_terminal() {
    use crate::app::state::PanelKind;
    let (Some(root), Ok(file), Some(shots)) = (
        std::env::var_os("RD_ROOT").map(PathBuf::from),
        std::env::var("RD_FILE"),
        std::env::var_os("RD_SHOT").map(PathBuf::from),
    ) else {
        eprintln!("skipped: RD_ROOT, RD_FILE or RD_SHOT is not set");
        return;
    };
    std::fs::create_dir_all(&shots).unwrap();
    super::archpage::probe_light();
    let size = super::archpage::probe_size();
    let mut bare = blank_app();
    bare.window_width = size.width;
    bare.window_height = size.height;
    bare.show_bottom = true;
    shoot(&bare, &shots, "none");

    let mut app = blank_app();
    app.window_width = size.width;
    app.window_height = size.height;
    scan_synchronously(&mut app, root.canonicalize().unwrap());
    open_synchronously(&mut app, &file, None);
    super::archpage::probe_light();
    while let Some((number, _)) = app.proj.pending_lsp_consent.on_screen() {
        let _ = app.proj.pending_lsp_consent.answer(number);
    }
    let _ = app.update(Message::Terminal(crate::TerminalMsg::New));
    let feed = |app: &App, text: &str| {
        let terminal = app.proj.terminals.shown().expect("a terminal is shown");
        terminal.session.feed(text.replace('\n', "\r\n").as_bytes());
    };
    let prompt = "\x1b[1;32m➜\x1b[0m  \x1b[36mnano-vectordb-rs\x1b[0m \x1b[1;34mgit:(\x1b[31mmain\x1b[34m)\x1b[0m ";
    feed(
        &app,
        &format!(
            "{prompt}ls -la\n\
             total 96\n\
             drwxr-xr-x  12 me  staff   384 Dec  5 13:20 \x1b[1;34m.\x1b[0m\n\
             -rw-r--r--   1 me  staff  1089 Dec  1 09:12 Cargo.toml\n\
             -rwxr-xr-x   1 me  staff   512 Dec  1 09:12 \x1b[1;32mbuild.sh\x1b[0m\n\
             drwxr-xr-x   5 me  staff   160 Dec  1 09:12 \x1b[1;34msrc\x1b[0m\n\
             {prompt}cargo test\n\
             \x1b[1;32m   Compiling\x1b[0m nano-vectordb v0.1.0 (/Users/me/nano-vectordb-rs)\n\
             \x1b[1;33mwarning\x1b[0m\x1b[1m: unused variable: `x`\x1b[0m\n \
             \x1b[1;34m-->\x1b[0m src/lib.rs:12:9\n\
             test tests::it_works ... \x1b[32mok\x1b[0m\n\
             test tests::fails ... \x1b[31mFAILED\x1b[0m\n\
             \x1b[4munderlined\x1b[0m \x1b[3mitalic\x1b[0m \x1b[7m inverse \x1b[0m \x1b[2mdim\x1b[0m \x1b[9mstruck\x1b[0m \x1b[41;97m on red \x1b[0m \x1b[1mbold\x1b[0m\n\
             16:  \x1b[40m  \x1b[41m  \x1b[42m  \x1b[43m  \x1b[44m  \x1b[45m  \x1b[46m  \x1b[47m  \x1b[100m  \x1b[101m  \x1b[102m  \x1b[103m  \x1b[104m  \x1b[105m  \x1b[106m  \x1b[107m  \x1b[0m \x1b[30mk\x1b[31mr\x1b[32mg\x1b[33my\x1b[34mb\x1b[35mm\x1b[36mc\x1b[37mw\x1b[90mK\x1b[91mR\x1b[92mG\x1b[93mY\x1b[94mB\x1b[95mM\x1b[96mC\x1b[97mW\x1b[0m\n\
             256: \x1b[48;5;196m  \x1b[48;5;208m  \x1b[48;5;226m  \x1b[48;5;46m  \x1b[48;5;51m  \x1b[48;5;21m  \x1b[48;5;201m  \x1b[48;5;240m  \x1b[48;5;250m  \x1b[0m \x1b[38;2;255;128;0mtrue colour\x1b[0m\n\
             ┌──────────┬──────────┐\n\
             │ 中文测试 │ ひらがな │\n\
             └──────────┴──────────┘\n\
             {prompt}"
        ),
    );
    shoot(&app, &shots, "one");

    // Part of it selected, as a drag leaves it.
    {
        use alacritty_terminal::index::{Column, Line, Point, Side};
        use alacritty_terminal::selection::{Selection, SelectionType};
        let terminal = app.proj.terminals.shown().unwrap();
        let mut screen = terminal.session.screen.lock();
        let mut selection = Selection::new(
            SelectionType::Simple,
            Point::new(Line(2), Column(4)),
            Side::Left,
        );
        selection.update(Point::new(Line(4), Column(30)), Side::Right);
        screen.selection = Some(selection);
    }
    shoot(&app, &shots, "selected");
    app.proj
        .terminals
        .shown()
        .unwrap()
        .session
        .screen
        .lock()
        .selection = None;

    let _ = app.update(Message::Terminal(crate::TerminalMsg::New));
    feed(
        &app,
        &format!(
            "{prompt}git status\nOn branch main\nnothing to commit, working tree clean\n{prompt}"
        ),
    );
    shoot(&app, &shots, "two");
    // Pressed, it has the keyboard: its cursor a block, here back on a
    // letter of what was typed.
    feed(&app, "cargo test\x1b[4D");
    let inside = iced::Point::new(
        size.width / 2.0,
        size.height - crate::ui::STATUSBAR_H - app.bottom_shown_height() / 2.0,
    );
    shoot_pressed(&app, &shots, "keys", inside);
    app.proj
        .terminals
        .shown()
        .unwrap()
        .session
        .screen
        .lock()
        .selection = None;

    let _ = app.update(Message::Window(WindowMsg::ShowPanel(PanelKind::Runs)));
    shoot(&app, &shots, "runs");
    let _ = app.update(Message::Window(WindowMsg::ShowPanel(PanelKind::Terminals)));

    // A full-screen program: the other screen, a bar across its top and
    // its foot, the cursor a beam.
    let cells = app.proj.terminals.shown().unwrap().session.size();
    let bar = " ".repeat(cells.cols as usize);
    feed(
        &app,
        &format!(
            "\x1b[?1049h\x1b[H\x1b[44;97m{bar}\r  src/lib.rs\x1b[0m\n\
             \x1b[33m  1 \x1b[0m\x1b[35mpub fn\x1b[0m \x1b[34mnew\x1b[0m() -> \x1b[36mSelf\x1b[0m {{\n\
             \x1b[33m  2 \x1b[0m    \x1b[36mSelf\x1b[0m::default()\n\
             \x1b[33m  3 \x1b[0m}}\n\
             \x1b[{rows};1H\x1b[7m{bar}\r NORMAL  src/lib.rs  1:1 \x1b[0m\x1b[2;8H\x1b[6 q",
            rows = cells.rows
        ),
    );
    shoot(&app, &shots, "full");
    feed(&app, "\x1b[?1049l\x1b[2 q");

    // More than the screen holds, then back up through it.
    let many: String = (1..=200)
        .map(|n| format!("line {n} of what ran off the screen\n"))
        .collect();
    feed(&app, &many);
    app.proj
        .terminals
        .shown()
        .unwrap()
        .session
        .screen
        .lock()
        .scroll_display(alacritty_terminal::grid::Scroll::Delta(60));
    shoot(&app, &shots, "scrolled");

    // On another machine, its connection lost: the tab stays and is
    // marked, what `ssh` said under what was on the screen, no cursor.
    let _ = app.update(Message::Terminal(crate::TerminalMsg::Remote {
        stamp: app.stamp(),
        program: String::new(),
        args: Vec::new(),
    }));
    feed(
        &app,
        &format!(
            "{prompt}cargo build\n   Compiling nano-vectordb-rs v0.1.0\n\
             client_loop: send disconnect: Broken pipe\n"
        ),
    );
    let lost = app.proj.terminals.shown().unwrap().tab;
    let _ = app.update(Message::Terminal(crate::TerminalMsg::Told {
        stamp: app.stamp(),
        tab: lost,
        told: crate::backend::terminal::Told::Ended(Some(255)),
    }));
    shoot(&app, &shots, "lost");

    // More terminals than the head has room for: its strip scrolled
    // sideways, the bar it shows with the pointer on it.
    for _ in 0..8 {
        let _ = app.update(Message::Terminal(crate::TerminalMsg::New));
    }
    let on_strip = iced::Point::new(
        size.width / 2.0,
        size.height - crate::ui::STATUSBAR_H - app.bottom_shown_height() + 16.0,
    );
    shoot_pointed(&app, &shots, "many", on_strip);
}
