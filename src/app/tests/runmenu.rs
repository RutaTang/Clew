//! Run's menu (`app::runchoice`): what the strip's Run and Debug list
//! where a project has more than one thing to run, a row run with what
//! the reader gives it — whatever file is being read — and a configuration
//! added beside a row, changed and removed.

use super::*;
use crate::app::runchoice::{Choice, EditOf, RunField, RunTarget};
use crate::app::runplan::RunPlan;
use clew_core::cargorun::TargetKind;

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

const MANIFEST: &str =
    "[package]\nname = \"shop\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n";

/// A project of `files`, read with them in it, what is kept for its runs
/// kept in this window alone.
fn project(tag: &str, files: &[(&str, &str)]) -> (App, PathBuf) {
    let mut app = scanned_app(tag);
    let root = app.proj.project.as_ref().unwrap().root.clone();
    for (rel, text) in files {
        write(&root, rel, text);
    }
    std::fs::create_dir_all(root.join("data")).unwrap();
    scan_synchronously(&mut app, root.clone());
    app.proj.derived_dir = None;
    (app, root)
}

/// A Cargo package of two programs and an example, its `src/main.rs`
/// being read.
fn shop(tag: &str) -> (App, PathBuf) {
    let (mut app, root) = project(
        tag,
        &[
            ("Cargo.toml", MANIFEST),
            ("src/main.rs", "fn main() {}\n"),
            ("src/bin/report.rs", "fn main() {}\n"),
            ("examples/demo.rs", "fn main() {}\n"),
        ],
    );
    open_synchronously(&mut app, "src/main.rs", None);
    (app, root)
}

/// The strip's Run, or its Debug, pressed.
fn choose(app: &mut App, debug: bool) -> Task<Message> {
    app.update(Message::Debug(DebugMsg::Choose { debug }))
}

fn send(app: &mut App, message: DebugMsg) {
    let _ = app.update(Message::Debug(message));
}

/// The rows of the menu on screen: what each is called, what is said
/// after it, and the group it is listed in.
fn rows(app: &App) -> Vec<(&str, &str, u8)> {
    let chooser = app.proj.run_chooser.as_ref().expect("the menu is up");
    chooser
        .rows
        .iter()
        .map(|r| (r.label.as_str(), r.detail.as_str(), r.group))
        .collect()
}

fn row(app: &App, label: &str) -> Choice {
    let chooser = app.proj.run_chooser.as_ref().expect("the menu is up");
    chooser
        .rows
        .iter()
        .find(|r| r.label == label)
        .unwrap_or_else(|| panic!("no row {label} in {:?}", rows(app)))
        .clone()
}

/// The row called `label` pressed.
fn pick(app: &mut App, label: &str, no_debug: bool) -> Task<Message> {
    let row = row(app, label);
    app.update(Message::Debug(DebugMsg::RunChoice {
        target: row.target,
        config: row.config,
        no_debug,
    }))
}

/// The gear at the end of the row called `label` pressed.
fn configure(app: &mut App, label: &str) {
    let row = row(app, label);
    send(
        app,
        DebugMsg::Configure {
            target: row.target,
            config: row.config,
        },
    );
}

fn typed(app: &mut App, field: RunField, value: &str) {
    send(app, DebugMsg::ConfigField(field, value.into()));
}

/// The run on screen ended, as its adapter says it has.
fn end(app: &mut App) {
    let _ = app.update(Message::Debug(DebugMsg::DapEvent {
        stamp: app.transport_stamp(),
        run: app.debug_run,
        event: dap::DapEvent::Terminated,
    }));
}

/// What the run on screen is of, and what it was started with.
fn started(app: &App) -> (String, Vec<String>, PathBuf) {
    let session = app.debug.session.as_ref().expect("a run");
    (
        session
            .program
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned(),
        session.args.clone(),
        session.cwd.clone(),
    )
}

/// The strip's Run on a package of several programs asks which: the one
/// the file being read is compiled in first, then the package's others —
/// its examples said to be examples. Nothing runs until a row is pressed;
/// the button pressed again puts the menu away, and Debug's lists the same
/// rows. The shortcut on a library's module — which named no program, and
/// said only that there were several — opens the menu too.
#[test]
fn the_strips_run_lists_what_there_is_to_run() {
    let (mut app, _) = shop("runmenu-rows");
    let _ = choose(&mut app, false);
    assert!(app.debug.session.is_none(), "asked first: nothing has run");
    assert!(!app.proj.run_chooser.as_ref().unwrap().debug);
    assert_eq!(
        rows(&app),
        [("shop", "", 0), ("report", "", 1), ("demo example", "", 1)]
    );
    let _ = choose(&mut app, false);
    assert!(app.proj.run_chooser.is_none(), "pressed again: put away");

    // Debug's, taking the place of Run's.
    let _ = choose(&mut app, false);
    let _ = choose(&mut app, true);
    let chooser = app.proj.run_chooser.as_ref().expect("Debug's menu");
    assert!(chooser.debug);
    assert!(
        chooser.rows.iter().all(|r| r.debugs),
        "a debugger runs each"
    );
    assert_eq!(rows(&app).len(), 3);
    send(&mut app, DebugMsg::ChooserClose);
    assert!(app.proj.run_chooser.is_none());

    // A library's module, compiled in neither program: Run by its
    // shortcut has nothing to name, and asks.
    open_synchronously(&mut app, "src/lib.rs", None);
    send(&mut app, DebugMsg::Run);
    assert!(app.debug.session.is_none(), "{}", app.status);
    let labels: Vec<&str> = rows(&app).iter().map(|r| r.0).collect();
    assert_eq!(labels, ["shop", "report", "demo example"]);
}

/// With one thing to run there is nothing to ask: the strip's Run runs
/// it, as the shortcut does. What it is given is set from its run's
/// header, and Run Again — or Debug — starts it with that.
#[test]
fn one_thing_to_run_runs_at_once() {
    let (mut app, root) = project(
        "runmenu-one",
        &[("Cargo.toml", MANIFEST), ("src/main.rs", "fn main() {}\n")],
    );
    open_synchronously(&mut app, "src/main.rs", None);
    let _ = choose(&mut app, false);
    assert!(app.proj.run_chooser.is_none(), "nothing to choose between");
    assert_eq!(started(&app).0, "shop");
    assert!(app.debug.no_debug);
    assert_eq!(started(&app).1, [""; 0]);

    send(&mut app, DebugMsg::ConfigureRan);
    let edit = app.proj.run_edit.as_ref().expect("its settings");
    assert!(matches!(edit.of, EditOf::Own));
    assert_eq!(edit.label, "shop");
    typed(&mut app, RunField::Args, "--since 2024");
    typed(&mut app, RunField::Cwd, "data");
    typed(&mut app, RunField::Env, "PORT=9");
    send(&mut app, DebugMsg::ConfigSave);
    assert!(app.proj.run_edit.is_none());
    assert!(app.proj.run_chooser.is_none(), "no menu comes up");

    end(&mut app);
    send(&mut app, DebugMsg::Again);
    assert_eq!(
        started(&app),
        (
            "shop".into(),
            vec!["--since".to_string(), "2024".into()],
            root.join("data")
        )
    );
    assert_eq!(app.debug.ran.as_ref().unwrap().given.env, "PORT=9");

    end(&mut app);
    let _ = choose(&mut app, true);
    assert!(app.proj.run_chooser.is_none());
    assert!(!app.debug.no_debug, "debugged");
    assert_eq!(started(&app).1, ["--since", "2024"]);
}

/// A row runs its program whatever file is being read, the menu gone as
/// it starts — Run's without the debugger, Debug's with it — and Run
/// Again runs that row again from any file.
#[test]
fn a_row_runs_its_program_whatever_is_being_read() {
    let (mut app, _) = shop("runmenu-pick");
    let _ = choose(&mut app, false);
    let _ = pick(&mut app, "report", true);
    assert!(app.proj.run_chooser.is_none(), "gone as the run starts");
    assert_eq!(started(&app).0, "report");
    assert!(app.debug.no_debug);
    assert!(
        matches!(&app.debug.plan, Some(RunPlan::Cargo { target, test: None })
            if target.kind == TargetKind::Bin("report".into())),
        "{:?}",
        app.debug.plan
    );

    end(&mut app);
    let _ = choose(&mut app, true);
    let _ = pick(&mut app, "demo example", false);
    assert!(!app.debug.no_debug);
    let example = |app: &App| {
        matches!(&app.debug.plan, Some(RunPlan::Cargo { target, test: None })
            if target.kind == TargetKind::Example("demo".into()))
    };
    assert!(example(&app), "{:?}", app.debug.plan);

    end(&mut app);
    open_synchronously(&mut app, "notes.txt", None);
    send(&mut app, DebugMsg::Again);
    assert!(example(&app), "{:?}", app.debug.plan);
    assert_eq!(started(&app).0, "the demo example");
}

/// The gear at a row's end sets what its program is given: its arguments,
/// the folder it runs in, its environment. The row says the arguments
/// after its name, and every way of running that program — its row, the
/// shortcut, its `main`'s ▶ — starts it with them; another row's program
/// is given nothing of them. Changed from the run's header, Run Again
/// starts it with what is set by then; emptied, nothing is kept.
#[test]
fn what_a_row_is_given_reaches_its_run() {
    let (mut app, root) = shop("runmenu-given");
    let given = |app: &App| {
        let (name, args, cwd) = started(app);
        (name, args.join(" "), cwd)
    };
    let _ = choose(&mut app, false);
    configure(&mut app, "shop");
    assert!(app.proj.run_chooser.is_none(), "the sheet in its place");
    let edit = app.proj.run_edit.as_ref().expect("the row's settings");
    assert!(matches!(edit.of, EditOf::Own));
    assert_eq!(edit.label, "shop");
    typed(&mut app, RunField::Args, " --since 2024 ");
    typed(&mut app, RunField::Cwd, "data");
    typed(&mut app, RunField::Env, "PORT=9");
    send(&mut app, DebugMsg::ConfigSave);
    assert!(app.proj.run_edit.is_none());
    assert!(
        app.proj.run_chooser.is_none(),
        "the menu is not shown again"
    );
    let _ = choose(&mut app, false);
    assert_eq!(
        rows(&app),
        [
            ("shop", "--since 2024", 0),
            ("report", "", 1),
            ("demo example", "", 1)
        ],
        "the next Run's menu says what the row is given"
    );
    let with = (
        "shop".to_string(),
        "--since 2024".to_string(),
        root.join("data"),
    );

    let _ = pick(&mut app, "shop", true);
    assert_eq!(given(&app), with);
    assert_eq!(app.debug.ran.as_ref().unwrap().given.env, "PORT=9");
    end(&mut app);

    let _ = choose(&mut app, false);
    let _ = pick(&mut app, "report", true);
    assert_eq!(started(&app).1, [""; 0], "report is given nothing");
    assert_ne!(started(&app).2, root.join("data"));
    end(&mut app);

    send(&mut app, DebugMsg::Run);
    assert_eq!(given(&app), with, "by the shortcut");
    end(&mut app);

    send(
        &mut app,
        DebugMsg::RunMain {
            line: 1,
            no_debug: true,
        },
    );
    assert_eq!(given(&app), with, "by its main's ▶");
    end(&mut app);

    // From the run's header, while another file is read.
    open_synchronously(&mut app, "notes.txt", None);
    send(&mut app, DebugMsg::ConfigureRan);
    let edit = app.proj.run_edit.as_ref().expect("the run's settings");
    assert_eq!(edit.given.args, "--since 2024");
    typed(&mut app, RunField::Args, "--all");
    typed(&mut app, RunField::Cwd, "");
    send(&mut app, DebugMsg::ConfigSave);
    assert!(app.proj.run_chooser.is_none(), "no menu was up");
    send(&mut app, DebugMsg::Again);
    assert_eq!(started(&app).0, "shop");
    assert_eq!(started(&app).1, ["--all"]);
    assert_ne!(started(&app).2, root.join("data"));
    end(&mut app);

    // Cancelled, nothing typed is kept; emptied and saved, nothing is.
    send(&mut app, DebugMsg::ConfigureRan);
    typed(&mut app, RunField::Args, "--never");
    send(&mut app, DebugMsg::ConfigCancel);
    assert_eq!(app.proj.run_kept.len(), 1);
    assert_eq!(app.proj.run_kept[0].given.args, "--all");
    send(&mut app, DebugMsg::ConfigureRan);
    typed(&mut app, RunField::Args, "");
    typed(&mut app, RunField::Env, " ");
    send(&mut app, DebugMsg::ConfigSave);
    assert_eq!(app.proj.run_kept, []);
}

/// The sheet a row's gear or the menu's + opens takes the menu's place,
/// and the menu is not shown again as it closes, however it is closed:
/// what was asked of the menu was the sheet, not a run.
#[test]
fn the_menu_stays_away_as_its_sheet_closes() {
    let (mut app, _) = shop("runmenu-sheet-closes");
    for debug in [false, true] {
        let _ = choose(&mut app, debug);
        configure(&mut app, "shop");
        assert!(app.proj.run_edit.is_some());
        assert!(app.proj.run_chooser.is_none(), "the sheet in its place");
        send(&mut app, DebugMsg::ConfigCancel);
        assert!(app.proj.run_edit.is_none());
        assert!(app.proj.run_chooser.is_none(), "cancelled: {debug}");

        let _ = choose(&mut app, debug);
        send(&mut app, DebugMsg::ConfigNew);
        assert!(app.proj.run_edit.is_some());
        send(&mut app, DebugMsg::ConfigCancel);
        assert!(app.proj.run_chooser.is_none(), "a new one cancelled");
    }
    assert_eq!(app.proj.run_kept, [], "nothing typed, nothing kept");
}

/// The + beside the menu's heading adds a configuration of the program of
/// the first row, under a name of its own: listed under that row, what it
/// runs said after its name, kept for the project, and run with its own
/// settings. Its gear changes it — Run Again then runs it as it now is —
/// or removes it.
#[test]
fn a_configuration_is_added_changed_and_removed() {
    use crate::app::runchoice::load;
    let (mut app, _) = shop("runmenu-config");
    let store = clew_core::testutil::TempDir::new("runmenu-config-kept");
    app.proj.derived_dir = Some(store.path().to_path_buf());

    let _ = choose(&mut app, true);
    send(&mut app, DebugMsg::ConfigNew);
    let edit = app.proj.run_edit.as_ref().expect("a new configuration");
    assert!(matches!(edit.of, EditOf::New));
    assert_eq!(edit.label, "shop");
    assert_eq!(edit.name, "");
    typed(&mut app, RunField::Name, " fast ");
    typed(&mut app, RunField::Args, "--fast --workers 8");
    send(&mut app, DebugMsg::ConfigSave);
    assert!(
        app.proj.run_chooser.is_none(),
        "the menu is not shown again"
    );
    let _ = choose(&mut app, true);
    assert_eq!(
        rows(&app),
        [
            ("shop", "", 0),
            ("fast", "shop --fast --workers 8", 0),
            ("report", "", 1),
            ("demo example", "", 1)
        ]
    );
    let kept = app.proj.run_kept.clone();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].name.as_deref(), Some("fast"));
    assert_eq!(load(store.path()).unwrap(), kept, "kept for the project");
    let id = kept[0].id;

    let _ = pick(&mut app, "fast", true);
    assert_eq!(started(&app).0, "shop");
    assert_eq!(started(&app).1, ["--fast", "--workers", "8"]);
    assert_eq!(app.debug.ran.as_ref().unwrap().config, Some(id));
    end(&mut app);
    // The program's own row is given nothing of it.
    let _ = choose(&mut app, false);
    let _ = pick(&mut app, "shop", true);
    assert_eq!(started(&app).1, [""; 0]);
    end(&mut app);

    // Read again as the project is opened.
    app.proj.run_kept.clear();
    app.restore_run_kept();
    assert_eq!(app.proj.run_kept, kept);

    // Changed by its gear: its name, and what it is given.
    let _ = choose(&mut app, false);
    let _ = pick(&mut app, "fast", true);
    end(&mut app);
    let _ = choose(&mut app, false);
    configure(&mut app, "fast");
    let edit = app.proj.run_edit.as_ref().expect("its settings");
    assert!(matches!(edit.of, EditOf::Config(of) if of == id));
    assert_eq!((edit.name.as_str(), edit.label.as_str()), ("fast", "shop"));
    typed(&mut app, RunField::Name, "quick");
    typed(&mut app, RunField::Args, "--quick");
    send(&mut app, DebugMsg::ConfigSave);
    let _ = choose(&mut app, false);
    assert_eq!(rows(&app)[1], ("quick", "shop --quick", 0));
    send(&mut app, DebugMsg::ChooserClose);
    send(&mut app, DebugMsg::Again);
    assert_eq!(started(&app).1, ["--quick"], "as it now is");
    end(&mut app);

    // A name left empty: it goes by what it runs.
    let _ = choose(&mut app, false);
    send(&mut app, DebugMsg::ConfigNew);
    typed(&mut app, RunField::Env, "SLOW=1");
    send(&mut app, DebugMsg::ConfigSave);
    let _ = choose(&mut app, false);
    assert_eq!(rows(&app)[2], ("shop", "SLOW=1", 0));

    // Removed where it is set. The run it started keeps its program's
    // own settings to show.
    configure(&mut app, "quick");
    send(&mut app, DebugMsg::ConfigRemove);
    assert!(app.proj.run_edit.is_none());
    assert!(app.proj.run_chooser.is_none(), "nor after Remove");
    let _ = choose(&mut app, false);
    let labels: Vec<&str> = rows(&app).iter().map(|r| r.0).collect();
    assert_eq!(labels, ["shop", "shop", "report", "demo example"]);
    assert_eq!(load(store.path()).unwrap(), app.proj.run_kept);
    assert!(app.proj.run_kept.iter().all(|k| k.id != id));
    assert!(
        matches!(app.ran_row(), Some((RunTarget::Cargo { name, .. }, None)) if name == "shop"),
        "{:?}",
        app.ran_row()
    );
}

const LAUNCH: &str = r#"{
  // As VS Code writes it.
  "configurations": [
    {"name": "Serve", "type": "debugpy", "request": "launch",
     "program": "${workspaceFolder}/main.py", "args": ["--port", "8080"]},
    {"name": "Attach", "type": "debugpy", "request": "attach",
     "connect": {"host": "localhost", "port": 5678}},
    {"name": "Tool", "type": "debugpy", "request": "launch",
     "program": "${workspaceFolder}/tool.py"},
  ]
}"#;

/// A launch file's configurations that launch a program are rows by name,
/// the one Run would pick for the file being read first; the file itself
/// has its row after them. A configuration's row runs it whatever is
/// being read, the file's row runs the file with nothing of the launch
/// file, and a configuration's gear opens no sheet: it is set in its file.
#[test]
fn a_launch_files_configurations_are_rows_by_name() {
    let (mut app, _) = project(
        "runmenu-launch",
        &[
            ("main.py", "print('main')\n"),
            ("tool.py", "print('tool')\n"),
            (".vscode/launch.json", LAUNCH),
        ],
    );
    open_synchronously(&mut app, "main.py", None);
    let _ = choose(&mut app, false);
    assert_eq!(
        rows(&app),
        [("Serve", "", 0), ("Tool", "", 0), ("main.py", "", 1)]
    );
    let _ = pick(&mut app, "Tool", true);
    assert!(
        app.debug.session.is_some(),
        "no run started: {}",
        app.status
    );
    assert_eq!(started(&app).0, "tool.py", "{}", app.status);
    assert_eq!(app.debug.ran.as_ref().unwrap().launch, Some(1));
    end(&mut app);

    let _ = choose(&mut app, false);
    let _ = pick(&mut app, "Serve", true);
    assert_eq!(started(&app).0, "main.py");
    assert_eq!(started(&app).1, ["--port", "8080"]);
    end(&mut app);

    // The file by itself: nothing of the launch file.
    let _ = choose(&mut app, false);
    let _ = pick(&mut app, "main.py", true);
    assert_eq!(started(&app).0, "main.py");
    assert_eq!(started(&app).1, [""; 0]);
    end(&mut app);

    // The shortcut runs what the launch file names for the file read.
    open_synchronously(&mut app, "tool.py", None);
    let _ = choose(&mut app, false);
    assert_eq!(
        rows(&app),
        [("Tool", "", 0), ("Serve", "", 0), ("tool.py", "", 1)]
    );
    send(&mut app, DebugMsg::Run);
    assert!(app.proj.run_chooser.is_none());
    assert_eq!(started(&app).0, "tool.py");
    end(&mut app);

    let _ = choose(&mut app, false);
    configure(&mut app, "Serve");
    assert!(app.proj.run_edit.is_none(), "set in its file");
    assert!(app.proj.run_chooser.is_none());
}

/// A package's scripts are rows after its programs. No debugger runs one:
/// its row stays in Debug's menu, said not to be debugged, and in Run's
/// it runs as the script does from the command bar.
#[test]
fn a_packages_scripts_are_rows_no_debugger_runs() {
    let (mut app, _) = project(
        "runmenu-scripts",
        &[
            ("main.js", "console.log('main')\n"),
            (
                "package.json",
                r#"{"name": "shop", "scripts": {"start": "node main.js", "lint": "eslint ."}}"#,
            ),
        ],
    );
    open_synchronously(&mut app, "main.js", None);
    let _ = choose(&mut app, true);
    assert_eq!(
        rows(&app),
        [
            ("main.js", "", 0),
            ("npm run start", "", 3),
            ("npm run lint", "", 3)
        ]
    );
    let chooser = app.proj.run_chooser.as_ref().unwrap();
    let debugs: Vec<bool> = chooser.rows.iter().map(|r| r.debugs).collect();
    assert_eq!(debugs, [true, false, false]);
    let _ = choose(&mut app, false);
    let _ = pick(&mut app, "npm run lint", true);
    assert!(app.proj.run_chooser.is_none());
    assert!(
        matches!(&app.debug.plan, Some(RunPlan::Remote {
            task: clew_protocol::ProjectTask::PackageScript { dir, script },
            ..
        }) if dir.is_empty() && script == "lint"),
        "{:?}",
        app.debug.plan
    );
}

/// What a file is given is what its program gets: a script run for real
/// prints its arguments, the folder it ran in and a variable it was
/// given, set from its run's header and run again.
#[cfg(unix)]
#[test]
fn a_script_gets_what_it_is_given() {
    let (mut app, _) = project(
        "runmenu-sh",
        &[(
            "greet.sh",
            "echo \"args: $*\"\necho \"folder: $(basename \"$PWD\")\"\necho \"PORT: $PORT\"\n",
        )],
    );
    open_synchronously(&mut app, "greet.sh", None);
    let output = |app: &App| -> String {
        let session = app.debug.session.as_ref().expect("its tab");
        session.output.iter().map(|(_, t)| t.as_str()).collect()
    };
    let task = choose(&mut app, false);
    assert!(app.proj.run_chooser.is_none(), "one thing to run");
    settle(&mut app, task);
    assert!(output(&app).contains("args: \n"), "{}", output(&app));
    assert!(output(&app).contains("PORT: \n"), "{}", output(&app));

    send(&mut app, DebugMsg::ConfigureRan);
    assert_eq!(
        app.proj.run_edit.as_ref().expect("its settings").label,
        "greet.sh"
    );
    typed(&mut app, RunField::Args, "--since 'last year'");
    typed(&mut app, RunField::Cwd, "data");
    typed(&mut app, RunField::Env, "PORT=9");
    send(&mut app, DebugMsg::ConfigSave);
    let task = app.update(Message::Debug(DebugMsg::Again));
    settle(&mut app, task);
    let said = output(&app);
    assert!(said.contains("args: --since last year\n"), "{said}");
    assert!(said.contains("folder: data\n"), "{said}");
    assert!(said.contains("PORT: 9\n"), "{said}");
}

const CART_TESTS: &str = "#[test]\nfn adds_a_line() {\n    assert_eq!(1 + 1, 2);\n}\n\n#[test]\nfn totals() {\n    assert!(true);\n}\n";

/// The caret on 0-based `line` of the file being read.
fn caret(app: &mut App, line: usize) {
    app.active_viewer_mut().unwrap().caret = Some((line, 4));
}

/// The one test a run runs, by its name.
fn test_run(app: &App) -> Option<String> {
    match &app.debug.plan {
        Some(RunPlan::Cargo {
            test: Some(test), ..
        }) => Some(test.name.clone()),
        _ => None,
    }
}

/// The test the caret is in is the menu's first row, Run's and Debug's:
/// called as its run is, over the row of its file, and run alone — the
/// menu listed the file and the package's programs, and the test being
/// read was to be run from its margin or the code's own menu. The row
/// follows the caret: another test, another row; in no test, none. The
/// menu's + adds a configuration of the file's row, not of it.
#[test]
fn the_test_the_caret_is_in_is_the_menus_first_row() {
    let (mut app, _) = project(
        "runmenu-caret-test",
        &[
            ("Cargo.toml", MANIFEST),
            ("src/main.rs", "fn main() {}\n"),
            ("src/bin/report.rs", "fn main() {}\n"),
            ("tests/cart.rs", CART_TESTS),
        ],
    );
    open_synchronously(&mut app, "tests/cart.rs", None);
    // In no test: the file, then the package's programs, as before.
    let _ = choose(&mut app, false);
    let without: Vec<String> = rows(&app).iter().map(|r| r.0.to_string()).collect();
    assert!(
        !without.iter().any(|l| l == "adds_a_line" || l == "totals"),
        "{without:?}"
    );
    send(&mut app, DebugMsg::ChooserClose);

    // In a test: its row first, with its file's.
    caret(&mut app, 2);
    let _ = choose(&mut app, false);
    let listed = rows(&app);
    assert_eq!(listed[0], ("adds_a_line", "", 0), "{listed:?}");
    assert_eq!(listed[1].2, 0, "its file's row is with it: {listed:?}");
    let labels: Vec<String> = listed.iter().map(|r| r.0.to_string()).collect();
    assert_eq!(labels[1..], without[..], "the rows there were, after it");
    let first = row(&app, "adds_a_line");
    assert!(
        matches!(&first.target, RunTarget::Test { rel, line: 3, .. } if rel == "tests/cart.rs"),
        "{:?}",
        first.target
    );
    assert!(first.debugs && !first.target.takes_configurations());
    let chooser = app.proj.run_chooser.clone().unwrap();
    assert_eq!(
        app.new_config_row(&chooser.rows).map(|r| r.label.clone()),
        Some(without[0].clone()),
        "the + is the file's"
    );
    // Pressed: that test alone, without the debugger.
    let _ = pick(&mut app, "adds_a_line", true);
    assert!(app.proj.run_chooser.is_none(), "gone as the run starts");
    assert_eq!(test_run(&app).as_deref(), Some("adds_a_line"));
    assert!(app.debug.no_debug);
    end(&mut app);

    // The caret in another test: that one's row, in Debug's menu too.
    caret(&mut app, 7);
    let _ = choose(&mut app, true);
    assert_eq!(rows(&app)[0].0, "totals");
    let _ = pick(&mut app, "totals", false);
    assert_eq!(test_run(&app).as_deref(), Some("totals"));
    assert!(!app.debug.no_debug);
    end(&mut app);

    // Another file read: the row was of the one that was.
    open_synchronously(&mut app, "src/main.rs", None);
    let _ = choose(&mut app, false);
    assert!(
        rows(&app).iter().all(|r| r.0 != "totals"),
        "{:?}",
        rows(&app)
    );
}

/// With a launch file, its configurations are what Run runs with nothing
/// chosen: the caret's test stands over them, a line between.
#[test]
fn the_carets_test_stands_over_a_launch_files_configurations() {
    let (mut app, _) = project(
        "runmenu-caret-test-launch",
        &[
            ("Cargo.toml", MANIFEST),
            ("src/main.rs", "fn main() {}\n"),
            ("tests/cart.rs", CART_TESTS),
            (
                ".clew/launch.json",
                r#"{"configurations": [{"name": "Serve", "type": "lldb", "request": "launch", "program": "target/debug/shop"}]}"#,
            ),
        ],
    );
    open_synchronously(&mut app, "tests/cart.rs", None);
    caret(&mut app, 2);
    let _ = choose(&mut app, false);
    let listed = rows(&app);
    assert_eq!(listed[0].0, "adds_a_line", "{listed:?}");
    assert_eq!(listed[1].0, "Serve", "{listed:?}");
    assert_ne!(listed[0].2, listed[1].2, "a line between them");
}

/// A library has no program: with the caret in one of its tests, that
/// test is the one thing there is to run, and Run runs it — the strip's
/// button and the shortcut alike. It said there was nothing to run, and to
/// right-click the test. In no test, it still says so.
#[test]
fn run_in_a_librarys_test_runs_the_test() {
    let lib = "pub fn two() -> u32 {\n    2\n}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn adds() {\n        assert_eq!(super::two(), 2);\n    }\n}\n";
    let (mut app, _) = project(
        "runmenu-library-test",
        &[("Cargo.toml", MANIFEST), ("src/lib.rs", lib)],
    );
    open_synchronously(&mut app, "src/lib.rs", None);
    // In no test: nothing to run, said.
    caret(&mut app, 1);
    send(&mut app, DebugMsg::Run);
    assert!(app.debug.session.is_none());
    assert!(app.status.contains("library"), "{}", app.status);

    // In the test: the shortcut runs it.
    caret(&mut app, 8);
    send(&mut app, DebugMsg::Run);
    assert_eq!(test_run(&app).as_deref(), Some("adds"), "{}", app.status);
    assert!(app.debug.no_debug);
    end(&mut app);

    // And the strip's Debug, with nothing to ask.
    let _ = choose(&mut app, true);
    assert!(app.proj.run_chooser.is_none(), "one thing to run: no menu");
    assert_eq!(test_run(&app).as_deref(), Some("adds"));
    assert!(!app.debug.no_debug);
}

/// What the reader sets for a test — its arguments and its variables; no
/// folder, it runs where Cargo runs it — is the test's by its name: said
/// after it in the menu, given to its run from its row, by Run Test's
/// shortcut and its margin ▶ alike, with the debugger or without, and not
/// to another test's. Its run's header opens the same settings, and Run
/// Again runs it with what they are by then. It took none: the row's gear
/// was off.
#[test]
fn what_a_test_is_given_reaches_its_run() {
    let (mut app, root) = project(
        "runmenu-test-given",
        &[
            ("Cargo.toml", MANIFEST),
            ("src/main.rs", "fn main() {}\n"),
            ("tests/cart.rs", CART_TESTS),
        ],
    );
    open_synchronously(&mut app, "tests/cart.rs", None);
    caret(&mut app, 2);
    let _ = choose(&mut app, false);
    configure(&mut app, "adds_a_line");
    assert!(app.proj.run_chooser.is_none(), "the sheet in its place");
    let edit = app.proj.run_edit.as_ref().expect("the test's settings");
    assert!(matches!(edit.of, EditOf::Own));
    assert_eq!(edit.label, "adds_a_line");
    assert!(!edit.target.takes_folder(), "a test's folder is its tool's");
    typed(&mut app, RunField::Args, " --nocapture ");
    typed(&mut app, RunField::Cwd, "data");
    typed(&mut app, RunField::Env, "RUST_LOG=debug");
    send(&mut app, DebugMsg::ConfigSave);
    assert_eq!(app.proj.run_kept.len(), 1);
    assert_eq!(app.proj.run_kept[0].given.cwd, "", "no folder is kept");

    let _ = choose(&mut app, false);
    assert_eq!(rows(&app)[0], ("adds_a_line", "--nocapture", 0));
    assert_eq!(rows(&app)[1].1, "", "the file's row is given nothing");
    let chooser = app.proj.run_chooser.clone().unwrap();
    assert_eq!(
        app.new_config_row(&chooser.rows).map(|r| r.label.clone()),
        Some(rows(&app)[1].0.to_string()),
        "the + is the file's"
    );
    let _ = pick(&mut app, "adds_a_line", true);
    assert_eq!(test_run(&app).as_deref(), Some("adds_a_line"));
    assert_eq!(started(&app).1, ["--nocapture"]);
    assert_ne!(started(&app).2, root.join("data"));
    assert_eq!(app.debug.ran.as_ref().unwrap().given.env, "RUST_LOG=debug");
    end(&mut app);

    // By the shortcut, the caret in it.
    send(
        &mut app,
        DebugMsg::RunTest {
            line: None,
            no_debug: true,
        },
    );
    assert_eq!(started(&app).1, ["--nocapture"], "by the shortcut");
    end(&mut app);
    // By its margin ▶, the caret elsewhere, under the debugger.
    caret(&mut app, 7);
    send(
        &mut app,
        DebugMsg::RunTest {
            line: Some(2),
            no_debug: false,
        },
    );
    assert_eq!(test_run(&app).as_deref(), Some("adds_a_line"));
    assert_eq!(started(&app).1, ["--nocapture"], "by its ▶");
    assert!(!app.debug.no_debug);
    end(&mut app);
    // The other test is given nothing.
    send(
        &mut app,
        DebugMsg::RunTest {
            line: Some(7),
            no_debug: true,
        },
    );
    assert_eq!(test_run(&app).as_deref(), Some("totals"));
    assert_eq!(started(&app).1, [""; 0]);
    assert!(app.debug.ran.as_ref().unwrap().given.is_empty());
    end(&mut app);

    // From its run's header, and run again.
    send(
        &mut app,
        DebugMsg::RunTest {
            line: Some(2),
            no_debug: true,
        },
    );
    end(&mut app);
    send(&mut app, DebugMsg::ConfigureRan);
    let edit = app.proj.run_edit.as_ref().expect("the run's settings");
    assert_eq!(
        (edit.label.as_str(), edit.given.args.as_str()),
        ("adds_a_line", "--nocapture")
    );
    typed(&mut app, RunField::Args, "--ignored");
    send(&mut app, DebugMsg::ConfigSave);
    send(&mut app, DebugMsg::Again);
    assert_eq!(test_run(&app).as_deref(), Some("adds_a_line"));
    assert_eq!(started(&app).1, ["--ignored"]);
    end(&mut app);

    // Emptied and saved, nothing is kept.
    send(&mut app, DebugMsg::ConfigureRan);
    typed(&mut app, RunField::Args, "");
    typed(&mut app, RunField::Env, "");
    send(&mut app, DebugMsg::ConfigSave);
    assert_eq!(app.proj.run_kept, []);
}

/// What is kept for a test is kept by its file, what it is named through
/// and its name — never the line it was on, which is not written: found
/// again wherever its lines have moved to, and not by a test of its name
/// in another class.
#[test]
fn a_tests_settings_are_kept_by_its_name() {
    use crate::app::runchoice::{Given, Kept};
    let test = |within: &[&str], line: usize| RunTarget::Test {
        rel: "tests/test_cart.py".into(),
        within: within.iter().map(|w| w.to_string()).collect(),
        name: "test_total".into(),
        line,
    };
    let kept = Kept {
        id: 1,
        target: test(&["TestCart"], 12),
        name: None,
        given: Given {
            args: "-s".into(),
            ..Default::default()
        },
    };
    let written = serde_json::to_string(&kept).unwrap();
    assert!(!written.contains("line"), "{written}");
    let read: Kept = serde_json::from_str(&written).unwrap();
    assert!(test(&["TestCart"], 40).kept_as(&read.target), "{read:?}");
    assert!(!test(&["TestOrders"], 12).kept_as(&read.target));
    assert!(!test(&[], 12).kept_as(&read.target));
    let file = RunTarget::File {
        rel: "tests/test_cart.py".into(),
    };
    assert!(file.kept_as(&file) && !file.kept_as(&read.target));
}

/// A test's settings reach the command its language's tool is run with: a
/// JavaScript test run for real, by a stand-in for its project's runner,
/// which prints the arguments it got and a variable it was given — the
/// reader's after the runner's own.
#[cfg(unix)]
#[test]
fn a_test_run_by_its_projects_runner_gets_what_it_is_given() {
    use std::os::unix::fs::PermissionsExt;
    let (mut app, root) = project(
        "runmenu-js-test-given",
        &[
            (
                "package.json",
                r#"{"name": "shop", "devDependencies": {"vitest": "^3.0.0"}}"#,
            ),
            (
                "cart.test.ts",
                "import { test } from 'vitest'\n\ntest('adds', () => {\n  // one and one\n})\n",
            ),
            (
                "node_modules/.bin/vitest",
                "#!/bin/sh\necho \"args: $*\"\necho \"MODE: $MODE\"\n",
            ),
            ("node_modules/vitest/package.json", r#"{"name": "vitest"}"#),
        ],
    );
    let runner = root.join("node_modules/.bin/vitest");
    std::fs::set_permissions(&runner, std::fs::Permissions::from_mode(0o755)).unwrap();
    open_synchronously(&mut app, "cart.test.ts", None);
    caret(&mut app, 3);
    let _ = choose(&mut app, false);
    assert_eq!(rows(&app)[0].0, "adds", "{:?}", rows(&app));
    configure(&mut app, "adds");
    typed(&mut app, RunField::Args, "--reporter verbose");
    typed(&mut app, RunField::Env, "MODE=ci");
    send(&mut app, DebugMsg::ConfigSave);
    let task = app.update(Message::Debug(DebugMsg::RunTest {
        line: None,
        no_debug: true,
    }));
    settle(&mut app, task);
    let session = app.debug.session.as_ref().expect("its tab");
    let said: String = session.output.iter().map(|(_, t)| t.as_str()).collect();
    assert!(said.contains("MODE: ci\n"), "{said} / {}", app.status);
    let args = said
        .lines()
        .find_map(|l| l.strip_prefix("args: "))
        .unwrap_or_else(|| panic!("{said}"));
    assert!(args.contains("adds"), "the runner's own first: {args}");
    assert!(args.ends_with("--reporter verbose"), "{args}");
}

/// With Cargo on this machine: a Rust test run for real gets what the
/// reader set for it — its variable, which it prints, and its argument
/// after the test's name, at which its harness names no test.
#[test]
fn live_a_rust_test_gets_what_it_is_given() {
    if clew_core::cargorun::find_cargo().is_none() {
        eprintln!("no cargo here: skipped");
        return;
    }
    let (mut app, _) = project(
        "runmenu-live-test-given",
        &[
            ("Cargo.toml", MANIFEST),
            ("src/lib.rs", "pub fn two() -> u32 {\n    2\n}\n"),
            (
                "tests/mode.rs",
                "#[test]\nfn says_its_mode() {\n    println!(\"MODE={}\", std::env::var(\"MODE\").unwrap_or_default());\n}\n",
            ),
        ],
    );
    open_synchronously(&mut app, "tests/mode.rs", None);
    caret(&mut app, 2);
    let output = |app: &App| -> String {
        let session = app.debug.session.as_ref().expect("its tab");
        session.output.iter().map(|(_, t)| t.as_str()).collect()
    };
    let run = |app: &mut App| {
        let task = app.update(Message::Debug(DebugMsg::RunTest {
            line: None,
            no_debug: true,
        }));
        settle(app, task);
    };
    run(&mut app);
    assert!(output(&app).contains("1 passed"), "{}", output(&app));
    assert!(output(&app).contains("MODE=\n"), "{}", output(&app));
    assert!(
        output(&app).contains("test says_its_mode ..."),
        "{}",
        output(&app)
    );

    send(&mut app, DebugMsg::ConfigureRan);
    assert_eq!(
        app.proj.run_edit.as_ref().expect("its settings").label,
        "says_its_mode"
    );
    typed(&mut app, RunField::Args, "--quiet");
    typed(&mut app, RunField::Env, "MODE=ci");
    send(&mut app, DebugMsg::ConfigSave);
    run(&mut app);
    let said = output(&app);
    assert!(said.contains("MODE=ci"), "{said}");
    assert!(said.contains("1 passed"), "{said}");
    assert!(!said.contains("test says_its_mode ..."), "{said}");
}

/// A Python test's settings are pytest's: its arguments after the test's
/// own node, as after `pytest tests/test_cart.py::test_adds`, a test in a
/// class kept apart from one of its name in another.
#[test]
fn a_python_test_is_given_its_arguments_after_its_node() {
    let (mut app, _) = project(
        "runmenu-pytest-given",
        &[(
            "tests/test_cart.py",
            "class TestCart:\n    def test_adds(self):\n        assert 1 + 1 == 2\n\n\nclass TestOrders:\n    def test_adds(self):\n        assert True\n",
        )],
    );
    open_synchronously(&mut app, "tests/test_cart.py", None);
    caret(&mut app, 2);
    let _ = choose(&mut app, false);
    assert_eq!(rows(&app)[0].0, "test_adds", "{:?}", rows(&app));
    configure(&mut app, "test_adds");
    typed(&mut app, RunField::Args, "-s -x");
    send(&mut app, DebugMsg::ConfigSave);
    let run = |app: &mut App, line: usize| {
        send(
            app,
            DebugMsg::RunTest {
                line: Some(line),
                no_debug: true,
            },
        );
        let args = started(app).1;
        end(app);
        args
    };
    let args = run(&mut app, 2);
    assert!(
        args[0].ends_with("test_cart.py::TestCart::test_adds"),
        "{args:?}"
    );
    assert_eq!(args[1..], ["-s", "-x"], "{args:?}");
    // The other class's test of that name is given nothing.
    let args = run(&mut app, 7);
    assert!(
        args[0].ends_with("test_cart.py::TestOrders::test_adds"),
        "{args:?}"
    );
    assert_eq!(args.len(), 1, "{args:?}");
}
