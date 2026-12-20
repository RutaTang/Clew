//! The runtime, running the test plugins in `fixtures/`: what each kind of
//! answer becomes, what is refused, and what stops a call.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use clew_plugin::manifest::SettingValue;
use clew_plugin::runtime::{
    BlameLine, Block, Cell, Commit, Failure, Hit, Host, Ink, Invocation, Level, Limits, Loaded,
    Look, Outcome, ProjectInfo, Query, Runtime, Symbol,
};
use clew_rules::plugin::{GIT, READ};

/// A project of two files, and a log of what the plugin wrote.
#[derive(Default)]
struct FakeHost {
    log: Mutex<Vec<(Level, String)>>,
    reads: Mutex<Vec<String>>,
    /// The user asks the run to stop this long after it starts.
    stop_after: Option<(Instant, Duration)>,
    /// What the user set the plugin's settings to.
    set: Vec<(&'static str, SettingValue)>,
}

impl Host for FakeHost {
    fn info(&self) -> ProjectInfo {
        ProjectInfo {
            name: "demo".into(),
            files: 2,
            partial: false,
            remote: false,
        }
    }
    fn files(&self) -> Vec<String> {
        vec!["src/main.rs".into(), "README.md".into()]
    }
    fn read(&self, path: &str) -> Result<String, String> {
        self.reads.lock().unwrap().push(path.to_string());
        match path {
            "src/main.rs" => Ok("fn main() {\n    println!(\"hi\");\n}\n".into()),
            _ => Err(format!("no file {path}")),
        }
    }
    fn outline(&self, _path: &str) -> Result<Vec<Symbol>, String> {
        Ok(Vec::new())
    }
    fn search(&self, _query: &Query) -> Result<Vec<Hit>, String> {
        Ok(Vec::new())
    }
    fn git_log(&self, _path: Option<&str>, _limit: u32) -> Result<Vec<Commit>, String> {
        Ok(vec![Commit {
            id: "abc".into(),
            author: "Ada".into(),
            time: 0,
            subject: "First".into(),
        }])
    }
    fn git_blame(&self, _path: &str) -> Result<Vec<BlameLine>, String> {
        Ok(Vec::new())
    }
    fn setting(&self, id: &str) -> Option<SettingValue> {
        let set = self.set.iter().find(|(at, _)| *at == id)?;
        Some(set.1.clone())
    }
    fn log(&self, level: Level, message: &str) {
        self.log.lock().unwrap().push((level, message.to_string()));
    }
    fn stop_asked(&self) -> bool {
        self.stop_after
            .is_some_and(|(started, after)| started.elapsed() >= after)
    }
}

fn fixture(name: &str) -> (Vec<u8>, clew_plugin::Inspected) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join(format!("{name}.wasm"));
    let bytes = std::fs::read(path).unwrap();
    let inspected = clew_plugin::inspect(&bytes).unwrap();
    (bytes, inspected)
}

/// A data folder of the test's own, removed when it ends, a failing
/// test's included.
fn data(name: &str) -> clew_core::testutil::TempDir {
    clew_core::testutil::TempDir::new(&format!("plugin-runtime-{name}"))
}

fn views(runtime: &Runtime) -> Loaded {
    let (bytes, inspected) = fixture("views");
    runtime.load(&bytes, &inspected, READ).unwrap()
}

fn at(file: Option<&str>, line: Option<u32>) -> Invocation {
    Invocation {
        file: file.map(Into::into),
        line,
        selection: None,
        input: None,
    }
}

fn quick() -> Limits {
    Limits {
        deadline: Duration::from_secs(2),
        memory: 64 * 1024 * 1024,
        answer: Limits::COMMAND.answer,
    }
}

/// A plugin's answer is copied out of its memory only up to
/// `Limits::answer`: past it the run fails, said so, rather than Clew
/// copying whatever the plugin names. Its strings may all point at the same
/// bytes, so one within its own memory limit could name gigabytes.
#[test]
fn an_answer_larger_than_clew_takes_fails_and_says_so() {
    let runtime = Runtime::new(None).unwrap();
    let loaded = views(&runtime);
    let small = Limits {
        answer: 64,
        ..quick()
    };
    let failed = loaded
        .run(
            Arc::new(FakeHost::default()),
            "all-blocks",
            &at(Some("src/main.rs"), Some(1)),
            small,
        )
        .unwrap_err();
    assert_eq!(
        failed,
        Failure::Stopped(clew_plugin::runtime::ANSWER_TOO_LARGE.into())
    );
    // The same answer, within the limit, is taken.
    assert!(
        loaded
            .run(
                Arc::new(FakeHost::default()),
                "all-blocks",
                &at(Some("src/main.rs"), Some(1)),
                quick(),
            )
            .is_ok()
    );
}

#[test]
fn permissions_are_read_from_the_code() {
    let (_, views) = fixture("views");
    assert_eq!(views.needs, READ);
    assert_eq!(views.permissions(), ["read"]);
    assert_eq!(views.manifest.commands.len(), 13);
    let (_, git) = fixture("git-log");
    assert_eq!(git.needs, GIT);
    assert!(
        !git.imports
            .iter()
            .any(|i| i.starts_with("clew:plugin/project")),
        "a plugin that never reads files does not import project: {:?}",
        git.imports
    );
}

#[test]
fn a_plugin_is_not_linked_without_what_it_needs() {
    let runtime = Runtime::new(None).unwrap();
    let (bytes, inspected) = fixture("git-log");
    let refused = runtime.load(&bytes, &inspected, READ).err().unwrap();
    assert!(refused.contains("git"), "{refused}");
    let loaded = runtime.load(&bytes, &inspected, GIT).unwrap();
    let said = loaded
        .run(
            Arc::new(FakeHost::default()),
            "latest",
            &at(None, None),
            quick(),
        )
        .unwrap();
    assert_eq!(said, Outcome::Say("First by Ada".into()));
}

#[test]
fn a_view_comes_back_checked() {
    let runtime = Runtime::new(None).unwrap();
    let loaded = views(&runtime);
    let Outcome::Show(view) = loaded
        .run(
            Arc::new(FakeHost::default()),
            "all-blocks",
            &at(None, None),
            quick(),
        )
        .unwrap()
    else {
        panic!("not a view");
    };
    assert_eq!(view.title, "Every block");
    assert_eq!(view.blocks.len(), 11);
    let Block::Items(items) = &view.blocks[3] else {
        panic!()
    };
    assert_eq!(items[0].at.as_ref().unwrap().path, "src/lib.rs");
    assert_eq!(items[0].tag_icon.as_deref(), Some("globe"));
    assert_eq!(items[0].icon.as_deref(), Some("table"));
    assert_eq!(
        (items[1].icon.as_deref(), items[1].level),
        (None, Some(Level::Warning)),
        "an icon Clew does not have is none"
    );
    assert!(
        items[1].at.is_none(),
        "a place outside the project is dropped"
    );
    let Block::Table(table) = &view.blocks[5] else {
        panic!()
    };
    assert_eq!(table.rows[0].cells, ["a", "1"].map(Cell::from));
    let [name, none] = &table.rows[1].cells[..] else {
        panic!()
    };
    assert_eq!((name.look, name.level), (Look::Plain, Some(Level::Error)));
    assert_eq!(
        (none.look, none.icon.as_deref()),
        (Look::Icon, Some("minus"))
    );
    let [kind, count] = &table.rows[2].cells[..] else {
        panic!()
    };
    assert_eq!((kind.look, count.look), (Look::Tag, Look::Quiet));
    assert_eq!(count.icon, None, "an icon Clew does not have is none");
    let Block::Chart(chart) = &view.blocks[8] else {
        panic!()
    };
    assert_eq!(
        (chart.title.as_str(), chart.total.as_str()),
        ("Requests", "3 in all")
    );
    let bars = chart.bars.iter().map(|b| (b.label.as_str(), b.value));
    assert_eq!(bars.collect::<Vec<_>>(), [("13:00", 1.0), ("14:00", 2.0)]);
    let Block::Diagram(diagram) = &view.blocks[9] else {
        panic!()
    };
    // The card of no group is left out, and the lines follow the others.
    let cards = diagram.cards.iter();
    let cards = cards.map(|c| {
        (
            c.title.as_str(),
            c.group,
            c.at.is_some(),
            c.action.is_some(),
        )
    });
    assert_eq!(
        cards.collect::<Vec<_>>(),
        [
            ("send", 0, true, false),
            ("pay", 0, false, false),
            ("invoices", 1, false, true)
        ]
    );
    let lines = diagram.lines.iter();
    let lines = lines.map(|l| (l.from, l.to, l.label.as_str()));
    assert_eq!(
        lines.collect::<Vec<_>>(),
        [(0, 2, "Read"), (1, 2, "Insert")]
    );
    assert_eq!(diagram.about, Some(2));
    let Block::Stats(stats) = &view.blocks[10] else {
        panic!()
    };
    let stats = stats.iter().map(|s| {
        let said = (s.value.as_str(), s.label.as_str());
        (said, s.icon.as_deref(), s.level, s.action.is_some())
    });
    assert_eq!(
        stats.collect::<Vec<_>>(),
        [
            (("12", "Tables"), Some("table"), None, true),
            (("Down", "Storage"), None, Some(Level::Error), false)
        ]
    );
}

#[test]
fn each_kind_of_answer() {
    let runtime = Runtime::new(None).unwrap();
    let loaded = views(&runtime);
    let host = Arc::new(FakeHost::default());
    let run = |command: &str| {
        loaded.run(
            host.clone(),
            command,
            &at(Some("src/main.rs"), Some(1)),
            quick(),
        )
    };
    assert!(
        matches!(run("open").unwrap(), Outcome::Open(l) if l.path == "src/main.rs" && l.line == 7)
    );
    assert_eq!(
        run("say").unwrap(),
        Outcome::Say("Said in two lines".into())
    );
    assert_eq!(
        run("refuse").unwrap_err(),
        Failure::Plugin("I will not".into())
    );
    assert_eq!(
        run("read").unwrap(),
        Outcome::Say("src/main.rs has 3 lines, 2 files in demo".into())
    );
    assert!(
        host.log
            .lock()
            .unwrap()
            .iter()
            .any(|(level, m)| *level == Level::Info && m == "read src/main.rs")
    );
    let escape = run("escape").unwrap_err();
    assert!(
        matches!(&escape, Failure::Plugin(why) if why.contains("not a path in the project")),
        "{escape:?}"
    );
    assert!(
        !host.reads.lock().unwrap().iter().any(|p| p.contains("..")),
        "the host never saw a path out of the project"
    );
}

/// A plugin that sleeps waits in the host, where the deadline does not
/// reach: it was never stopped, and held its run — and every run after
/// it — for good. Its waits end at the deadline, which it has then used
/// up; a short one is slept whole.
#[test]
fn a_call_that_sleeps_is_stopped_at_its_deadline() {
    let runtime = Runtime::new(None).unwrap();
    let loaded = views(&runtime);
    let limits = Limits {
        deadline: Duration::from_millis(300),
        memory: 64 * 1024 * 1024,
        answer: Limits::COMMAND.answer,
    };
    let started = Instant::now();
    let stopped = loaded
        .run(
            Arc::new(FakeHost::default()),
            "sleep",
            &at(None, None),
            limits,
        )
        .unwrap_err();
    assert!(matches!(&stopped, Failure::TimedOut(_)), "{stopped:?}");
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    assert!(
        matches!(
            loaded.run(Arc::new(FakeHost::default()), "nap", &at(None, None), limits),
            Ok(Outcome::Say(ref slept)) if slept == "true"
        ),
        "a short sleep was cut"
    );
}

#[test]
fn a_run_the_user_stops_ends_at_once_asleep_or_busy() {
    let runtime = Runtime::new(None).unwrap();
    let loaded = views(&runtime);
    for (command, line) in [("sleep", None), ("spin", Some(1))] {
        let host = FakeHost {
            stop_after: Some((Instant::now(), Duration::from_millis(200))),
            ..FakeHost::default()
        };
        let started = Instant::now();
        let stopped = loaded
            .run(Arc::new(host), command, &at(None, line), Limits::COMMAND)
            .unwrap_err();
        assert_eq!(
            stopped,
            Failure::Stopped(clew_plugin::runtime::STOPPED_BY_USER.into()),
            "{command}"
        );
        // Well before its 30 s deadline.
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "{command}: {:?}",
            started.elapsed()
        );
    }
}

#[test]
fn a_call_that_never_ends_is_stopped_at_its_deadline() {
    let runtime = Runtime::new(None).unwrap();
    let loaded = views(&runtime);
    let started = Instant::now();
    let stopped = loaded
        .run(
            Arc::new(FakeHost::default()),
            "spin",
            &at(None, Some(1)),
            Limits {
                deadline: Duration::from_millis(300),
                memory: 64 * 1024 * 1024,
                answer: Limits::COMMAND.answer,
            },
        )
        .unwrap_err();
    assert!(
        matches!(&stopped, Failure::TimedOut(_)) && stopped.to_string().contains("took longer"),
        "{stopped:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    // The next call starts afresh.
    assert!(
        loaded
            .run(
                Arc::new(FakeHost::default()),
                "say",
                &at(None, None),
                quick()
            )
            .is_ok()
    );
}

#[test]
fn a_call_that_takes_too_much_memory_is_stopped() {
    let runtime = Runtime::new(None).unwrap();
    let loaded = views(&runtime);
    let stopped = loaded
        .run(
            Arc::new(FakeHost::default()),
            "hog",
            &at(None, None),
            quick(),
        )
        .unwrap_err();
    assert!(
        matches!(&stopped, Failure::OutOfMemory(64))
            && stopped.to_string().contains("more than 64 MB"),
        "{stopped:?}"
    );
}

#[test]
fn a_panic_is_told_in_its_own_words() {
    let runtime = Runtime::new(None).unwrap();
    let loaded = views(&runtime);
    let stopped = loaded
        .run(
            Arc::new(FakeHost::default()),
            "panic",
            &at(None, Some(3)),
            quick(),
        )
        .unwrap_err();
    assert!(
        matches!(&stopped, Failure::Crashed(why) if why.contains("index out of bounds") && why.contains("src/lib.rs")),
        "{stopped:?}"
    );
}

#[test]
fn printing_a_lot_is_kept_in_part_and_never_fails() {
    let runtime = Runtime::new(None).unwrap();
    let loaded = views(&runtime);
    let host = Arc::new(FakeHost::default());
    // 20 000 lines, written in place (`Capture` as the WASI stream): well
    // inside the quick deadline. Through wasmtime's default stream, each
    // write went to a task of its own and back — 1.5 s of the 2.
    assert_eq!(
        loaded
            .run(host.clone(), "chatter", &at(None, None), quick())
            .unwrap(),
        Outcome::Nothing
    );
    let log = host.log.lock().unwrap();
    let stdout = log.iter().find(|(l, _)| *l == Level::Info).unwrap();
    assert!(stdout.1.starts_with("line 0 of"));
    assert!(stdout.1.len() <= 64 * 1024);
    // Cut at a line's end, and said: it ended mid-line with no word.
    assert!(
        stdout.1.ends_with("of a plugin that prints too much"),
        "{}",
        &stdout.1[stdout.1.len() - 60..]
    );
    assert!(
        log.iter()
            .any(|(l, m)| *l == Level::Warning && m == "output past the first 64 KiB was left out")
    );
    assert!(
        log.iter()
            .any(|(l, m)| *l == Level::Warning && m == "done printing")
    );
}

#[test]
fn a_plugin_keeps_its_own_store_between_calls() {
    let dir = data("store");
    let runtime = Runtime::new(Some(dir.to_path_buf())).unwrap();
    let loaded = views(&runtime);
    let host: Arc<dyn Host> = Arc::new(FakeHost::default());
    for n in 1..=3 {
        assert_eq!(
            loaded
                .run(host.clone(), "store", &at(None, None), quick())
                .unwrap(),
            Outcome::Say(format!("run {n}"))
        );
    }
    assert!(
        clew_plugin::runtime::store_dir(&dir, "views")
            .unwrap()
            .is_dir()
    );
    // Tried, a build of the same id has a store of its own: it starts
    // empty, does not see or change the installed plugin's, and is gone
    // with the trial. Nor is its compiled code kept.
    let compiled = |dir: &std::path::Path| {
        std::fs::read_dir(dir.join("plugins/compiled"))
            .map(|d| d.count())
            .unwrap_or(0)
    };
    let before = compiled(&dir);
    let (bytes, inspected) = fixture("views");
    let trial = runtime.load_trial(&bytes, &inspected, READ).unwrap();
    for n in 1..=2 {
        assert_eq!(
            trial
                .run(host.clone(), "store", &at(None, None), quick())
                .unwrap(),
            Outcome::Say(format!("run {n}"))
        );
    }
    drop(trial);
    assert!(
        std::fs::read_dir(dir.join("plugins/tries"))
            .map(|d| d.count() == 0)
            .unwrap_or(true),
        "the trial's store is gone"
    );
    assert_eq!(compiled(&dir), before, "no compiled copy kept");
    assert_eq!(
        loaded
            .run(host.clone(), "store", &at(None, None), quick())
            .unwrap(),
        Outcome::Say("run 4".into()),
        "the installed plugin's store was not touched"
    );
    // Without a data folder there is nowhere to keep it, and the plugin is told.
    let bare = Runtime::new(None).unwrap();
    let refused = views(&bare)
        .run(host, "store", &at(None, None), quick())
        .unwrap_err();
    assert!(matches!(refused, Failure::Plugin(_)));
}

/// What a plugin keeps has a format, and its number is saved with it: what
/// an earlier version saved is brought along a step at a time, and what a
/// later one saved is neither read nor written over. In its first format it
/// is saved as it is, whatever its bytes are.
#[test]
fn what_a_plugin_keeps_has_a_format() {
    let dir = data("kept");
    let runtime = Runtime::new(Some(dir.to_path_buf())).unwrap();
    let loaded = views(&runtime);
    let host: Arc<dyn Host> = Arc::new(FakeHost::default());
    let run = |command: &str, input: Option<&str>| {
        let mut context = at(None, None);
        context.input = input.map(str::to_string);
        loaded.run(host.clone(), command, &context, quick())
    };
    let say = |said: &str| Outcome::Say(said.into());
    let store = clew_plugin::runtime::store_dir(&dir, "views").unwrap();
    let (runs, note) = (store.join("72756e73.bin"), store.join("6e6f7465.bin"));

    // Its first version's, through both steps, and then its own.
    run("store", None).unwrap();
    assert_eq!(run("store", None).unwrap(), say("run 2"));
    assert_eq!(std::fs::read(&runs).unwrap(), b"2");
    assert_eq!(run("kept-runs", None).unwrap(), say("runs: 2"));
    assert_eq!(std::fs::read(&runs).unwrap(), b"clew-format 3\nruns: 2");
    assert_eq!(run("kept-runs", None).unwrap(), say("runs: 2"));
    // Its second's, through the step that is left.
    std::fs::write(&runs, "clew-format 2\n5 runs").unwrap();
    assert_eq!(run("kept-runs", None).unwrap(), say("runs: 5"));
    // One a step cannot bring along is said to be, and left as it is.
    std::fs::write(&runs, "clew-format 2\nfive").unwrap();
    let Failure::Plugin(why) = run("kept-runs", None).unwrap_err() else {
        panic!("not the plugin's own words");
    };
    assert_eq!(why, "\"runs\" cannot be read: no runs in it");
    assert_eq!(std::fs::read(&runs).unwrap(), b"clew-format 2\nfive");
    // A later version's is neither read nor written over.
    let later = "clew-format 4\n[5]";
    std::fs::write(&runs, later).unwrap();
    for command in ["kept-runs", "runs-again"] {
        let Failure::Plugin(why) = run(command, None).unwrap_err() else {
            panic!("not the plugin's own words");
        };
        assert_eq!(why, "\"runs\" was saved by a later version of this plugin");
        assert_eq!(std::fs::read_to_string(&runs).unwrap(), later);
    }

    assert_eq!(run("note", Some("mine")).unwrap(), say("mine"));
    assert_eq!(std::fs::read(&note).unwrap(), b"mine");
    // Bytes that begin as a later format does are still its own. (What is
    // said is said on one line.)
    let said = later.replace('\n', " ");
    assert_eq!(run("note", Some(later)).unwrap(), say(&said));
    assert_eq!(
        std::fs::read(&note).unwrap(),
        [b"clew-format 1\n", later.as_bytes()].concat()
    );
}

#[test]
fn a_graph_comes_back_checked() {
    let runtime = Runtime::new(None).unwrap();
    let loaded = views(&runtime);
    let graph = loaded
        .graph(Arc::new(FakeHost::default()), "pair", quick())
        .unwrap();
    assert_eq!(graph.nodes.len(), 2);
    assert_eq!(
        graph.edges.len(),
        1,
        "the edge to a node there is not is dropped"
    );
    assert_eq!(graph.nodes[0].at.as_ref().unwrap().path, "a.rs");
}

#[test]
fn compiled_code_is_cached_and_loads_fast() {
    let dir = data("cache");
    let (bytes, inspected) = fixture("views");
    let runtime = Runtime::new(Some(dir.to_path_buf())).unwrap();
    runtime.load(&bytes, &inspected, READ).unwrap();
    let compiled = dir.join("plugins").join("compiled");
    let cached: Vec<_> = std::fs::read_dir(&compiled).unwrap().flatten().collect();
    assert_eq!(cached.len(), 1);
    let again = Runtime::new(Some(dir.to_path_buf())).unwrap();
    let started = Instant::now();
    let loaded = again.load(&bytes, &inspected, READ).unwrap();
    let took = started.elapsed();
    assert!(
        loaded
            .run(
                Arc::new(FakeHost::default()),
                "say",
                &at(None, None),
                quick()
            )
            .is_ok()
    );
    assert!(took < Duration::from_secs(2), "{took:?}");
    // A damaged cache entry is compiled again, not trusted. (Replaced as
    // Clew replaces it, by a rename: a loaded plugin maps the file it was
    // loaded from, and writing into that file in place would pull its code
    // out from under it.)
    drop(loaded);
    let damaged = compiled.join("damaged");
    std::fs::write(&damaged, b"not compiled code").unwrap();
    std::fs::rename(&damaged, cached[0].path()).unwrap();
    let third = Runtime::new(Some(dir.to_path_buf())).unwrap();
    assert!(
        third
            .load(&bytes, &inspected, READ)
            .unwrap()
            .run(
                Arc::new(FakeHost::default()),
                "say",
                &at(None, None),
                quick()
            )
            .is_ok()
    );
    again.sweep_compiled(&[]);
    assert_eq!(std::fs::read_dir(&compiled).unwrap().count(), 0);
}

#[test]
fn calls_run_in_parallel() {
    let runtime = Runtime::new(None).unwrap();
    let loaded = Arc::new(views(&runtime));
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let loaded = loaded.clone();
            std::thread::spawn(move || {
                loaded
                    .run(
                        Arc::new(FakeHost::default()),
                        "all-blocks",
                        &at(None, None),
                        quick(),
                    )
                    .is_ok()
            })
        })
        .collect();
    assert!(threads.into_iter().all(|t| t.join().unwrap()));
}

#[test]
fn a_manifest_that_hides_a_permission_is_refused() {
    let (bytes, _) = fixture("views");
    let honest = b"permissions = [\"read\"]";
    let at = bytes
        .windows(honest.len())
        .position(|w| w == honest)
        .expect("the manifest lists read");
    let mut lying = bytes.clone();
    lying[at..at + honest.len()].copy_from_slice(b"permissions = []      ");
    let refused = clew_plugin::inspect(&lying).unwrap_err();
    assert!(refused.contains("does not list \"read\""), "{refused}");
}

// -- clew:plugin 0.2: sidebar views, and rows that run an action ---------------

/// A plugin's sidebar view is built by the id its plugin.toml lists it
/// under, for the file being read; its rows carry what they run when
/// pressed, checked as the rest of the view is.
#[test]
fn a_sidebar_view_is_built_and_its_rows_say_what_they_run() {
    use clew_plugin::runtime::Action;
    let (_, inspected) = fixture("views");
    assert_eq!(inspected.api, clew_plugin::inspect::Api::V0_5);
    let listed: Vec<(&str, &str)> = inspected
        .manifest
        .views
        .iter()
        .map(|v| (v.id.as_str(), v.icon()))
        .collect();
    assert_eq!(
        listed,
        [
            ("tables", "database"),
            ("nothing", "plug"),
            ("broken", "bolt")
        ]
    );
    let keyed = inspected.manifest.command("all-blocks").unwrap();
    assert_eq!(keyed.key.as_deref(), Some("cmd+alt+b"));
    assert_eq!(keyed.icon.as_deref(), Some("chart"));

    let data = data("sidebar-view");
    let runtime = Runtime::new(Some(data.to_path_buf())).unwrap();
    let (bytes, inspected) = fixture("views");
    let loaded = runtime.load(&bytes, &inspected, READ).unwrap();
    let build = |file: Option<&str>| {
        loaded
            .view(Arc::new(FakeHost::default()), "tables", file, quick())
            .unwrap()
    };
    let view = build(Some("src/main.rs"));
    assert_eq!(view.title, "Tables");
    let Block::Tree(rows) = &view.blocks[1] else {
        panic!("{:?}", view.blocks)
    };
    let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(titles, ["public", "users", "orders", "schema", "plain"]);
    assert_eq!(rows[0].action, None);
    assert_eq!(
        rows[1].action,
        Some(Action {
            command: "table".into(),
            input: Some("users".into()),
            ask: None,
            only_shows: false,
        })
    );
    assert_eq!(rows[3].at.as_ref().unwrap().path, "src/lib.rs");
    assert_eq!(
        rows[4].action, None,
        "an action naming no command is left out, and its row stays"
    );
    // Left out, and said so in the plugin's log, where whoever wrote
    // it looks for why the row does nothing.
    let host = Arc::new(FakeHost::default());
    loaded.view(host.clone(), "tables", None, quick()).unwrap();
    let said: Vec<String> = host
        .log
        .lock()
        .unwrap()
        .iter()
        .filter(|(level, _)| matches!(level, Level::Warning))
        .map(|(_, line)| line.clone())
        .collect();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].starts_with("an action was left out: an action names a command by an id"),
        "{said:?}"
    );
    // Told what is being read, as a command is.
    let Block::Items(reading) = &view.blocks[2] else {
        panic!()
    };
    assert_eq!(reading[0].title, "Reading src/main.rs");
    let Block::Items(reading) = &build(None).blocks[2] else {
        panic!()
    };
    assert_eq!(reading[0].title, "Reading nothing");
    // Rows a search finds, their other words with them.
    let Block::Index(index) = &view.blocks[3] else {
        panic!("{:?}", view.blocks)
    };
    assert_eq!(index.prompt, "Search Tables");
    let index = &index.items;
    assert_eq!(index[0].words, "bills");
    assert_eq!(index[0].ink, Some(Ink::Red));
    assert_eq!(
        index[1].link.as_deref(),
        Some("https://example.com/invoices")
    );
    let asks = index[2].action.as_ref().and_then(|a| a.ask.as_deref());
    assert_eq!(asks, Some("Table"));

    // A row's action runs its command — one plugin.toml need not list —
    // with what the row gives it; the page it shows has rows that run on.
    let run = |command: &str, input: &str| {
        loaded.run(
            Arc::new(FakeHost::default()),
            command,
            &Invocation {
                input: Some(input.into()),
                ..at(None, None)
            },
            quick(),
        )
    };
    assert!(inspected.manifest.command("table").is_none());
    let Outcome::Show(table) = run("table", "users").unwrap() else {
        panic!()
    };
    assert_eq!(table.title, "Table users");
    let Block::Table(t) = &table.blocks[1] else {
        panic!()
    };
    assert_eq!(
        t.rows[1].action,
        Some(Action {
            command: "row".into(),
            input: Some("users/2".into()),
            ask: None,
            only_shows: true,
        })
    );
    let Outcome::Show(row) = run("row", "users/2").unwrap() else {
        panic!()
    };
    assert_eq!(row.title, "Row users/2");
    // What the command did shows in the view, built again.
    let Block::Facts(facts) = &build(None).blocks[0] else {
        panic!()
    };
    assert_eq!(
        (facts[0].name.as_str(), facts[0].value.as_str()),
        ("Opened", "1")
    );
}

/// A view with nothing to show says so in its own words, which is its
/// answer and not a failure; one that crashes is a failure, as a command's
/// is; one the plugin does not have is the plugin's to refuse.
#[test]
fn a_view_with_nothing_to_show_says_so_and_one_that_crashes_fails() {
    let runtime = Runtime::new(None).unwrap();
    let loaded = views(&runtime);
    let build = |view: &str| loaded.view(Arc::new(FakeHost::default()), view, None, quick());
    assert_eq!(
        build("nothing").unwrap_err(),
        Failure::Plugin("No Tables".into())
    );
    assert!(matches!(build("broken").unwrap_err(), Failure::Crashed(_)));
    assert_eq!(
        build("no-such").unwrap_err(),
        Failure::Plugin("no view no-such".into())
    );
    // A plugin that writes no `view` has none.
    let (bytes, inspected) = fixture("git-log");
    let git = runtime.load(&bytes, &inspected, GIT).unwrap();
    assert_eq!(
        git.view(Arc::new(FakeHost::default()), "tables", None, quick())
            .unwrap_err(),
        Failure::Plugin("this plugin has no view \"tables\"".into())
    );
}

// -- clew:plugin 0.3: settings of the plugin's own ------------------------------

/// A plugin is told what its settings are set to: their defaults until the
/// user changes them, and again where what was set is nothing this version
/// takes. One it does not list is said in its log.
#[test]
fn a_plugin_reads_what_its_settings_are_set_to() {
    let runtime = Runtime::new(None).unwrap();
    let loaded = views(&runtime);
    let said = |set: Vec<(&'static str, SettingValue)>| {
        let host = Arc::new(FakeHost {
            set,
            ..Default::default()
        });
        let outcome = loaded.run(host.clone(), "settings", &at(None, None), quick());
        let warned: Vec<String> = host
            .log
            .lock()
            .unwrap()
            .iter()
            .map(|l| l.1.clone())
            .collect();
        assert_eq!(
            warned,
            ["plugin.toml lists no text or choice [[setting]] \"no-such\""]
        );
        match outcome.unwrap() {
            Outcome::Say(words) => words,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(said(Vec::new()), "hello, 20 rows of \"\" by size");
    assert_eq!(
        said(vec![
            ("greet", SettingValue::Switch(false)),
            ("limit", SettingValue::Number(7)),
            ("owner", SettingValue::Text("Ada".into())),
            ("order", SettingValue::Text("name".into())),
        ]),
        "7 rows of \"Ada\" by name"
    );
    assert_eq!(
        said(vec![
            ("limit", SettingValue::Number(1000)),
            ("order", SettingValue::Text("age".into())),
        ]),
        "hello, 20 rows of \"\" by size"
    );
}

// -- clew:plugin 0.5: panels side by side, and blocks for numbers -----------------

/// A page of panels comes as its plugin wrote it: what heads it, its rows
/// and their columns, and each block for numbers with all it was given.
#[test]
fn a_page_of_panels_comes_as_it_was_written() {
    use clew_plugin::runtime::{Shape, all_blocks};
    let runtime = Runtime::new(None).unwrap();
    let loaded = views(&runtime);
    let host = Arc::new(FakeHost::default());
    let run = |command: &str| loaded.run(host.clone(), command, &at(None, None), quick());
    let Outcome::Show(view) = run("board").unwrap() else {
        panic!("not a view")
    };
    assert_eq!(
        (view.title.as_str(), view.note.as_str()),
        ("Moutai", "600519.SH, Liquor")
    );
    let [Block::Index(search)] = &view.blocks[..] else {
        panic!("{:?}", view.blocks)
    };
    assert_eq!(
        (search.prompt.as_str(), search.items.len()),
        ("Search Stocks", 2)
    );
    let board = view.board.as_ref().expect("has one");
    assert_eq!(board.rows[3].columns[0].panels[0].search, "Search Movers");
    let choices: Vec<(&str, bool)> = board
        .choices
        .iter()
        .map(|c| (c.title.as_str(), c.chosen))
        .collect();
    assert_eq!(choices, [("Day", true), ("Week", false)]);
    let tools: Vec<(&str, bool, bool)> = board
        .tools
        .iter()
        .map(|t| (t.icon.as_str(), t.on, t.ready))
        .collect();
    assert_eq!(tools, [("star", true, true), ("next", false, false)]);
    let shape: Vec<(u32, Vec<usize>)> = board
        .rows
        .iter()
        .map(|row| {
            (
                row.tall,
                row.columns.iter().map(|c| c.panels.len()).collect(),
            )
        })
        .collect();
    assert_eq!(
        shape,
        [
            (0, vec![1]),
            (420, vec![1, 2]),
            (0, vec![1]),
            (0, vec![1]),
            (0, vec![1])
        ]
    );
    let blocks: Vec<&Block> = all_blocks(&view).skip(1).collect();
    let [
        Block::Figure(figure),
        Block::Plot(plot),
        Block::Profile(profile),
        Block::Ranges(ranges),
        Block::Tiles(tiles),
        Block::Table(table),
        Block::Empty(empty),
    ] = blocks.as_slice()
    else {
        panic!("{blocks:?}")
    };
    assert_eq!(
        (figure.ink, figure.facts[1].ink),
        (Some(Ink::Green), Some(Ink::Red))
    );
    let price = &plot.panes[0];
    assert_eq!(
        (price.share, price.rules[0].title.as_str()),
        (3, "Limit Up")
    );
    let candles = &price.series[0];
    assert_eq!(
        (candles.shape, candles.ink, candles.falling),
        (Shape::Candles, Ink::Red, Ink::Green)
    );
    assert_eq!((candles.opens[2], candles.values[2]), (12.5, 12.0));
    assert!(price.series[1].values[0].is_nan());
    assert_eq!((candles.joined, price.series[1].joined), (false, true));
    assert_eq!(
        plot.panes[1].series[0].inks,
        [Ink::Red, Ink::Red, Ink::Green]
    );
    assert_eq!((plot.marks[0].at, plot.span), (1, 1));
    assert_eq!(profile.steps.len(), 2);
    assert_eq!((ranges[0].low.as_str(), ranges[0].at), ("10.0", 0.25));
    assert_eq!((tiles.groups.len(), tiles.tall), (1, 200));
    assert_eq!(tiles.tiles[1].action.as_ref().unwrap().command, "say");
    assert_eq!(table.sorted, Some(2));
    let cells = &table.rows[0].cells;
    assert_eq!((cells[0].look, cells[1].trend.len()), (Look::Strong, 3));
    assert_eq!((cells[2].bar, cells[2].number), (Some(-0.4), Some(-4.0)));
    assert_eq!(
        table.rows[1].link.as_deref(),
        Some("https://example.com/moutai")
    );
    assert_eq!(empty.icon.as_deref(), Some("news"));
}

/// A plugin is told what language to write in, and knows the time.
#[test]
fn a_plugin_knows_the_language_and_the_time() {
    let runtime = Runtime::new(None).unwrap();
    let loaded = views(&runtime);
    let host = Arc::new(FakeHost::default());
    let run = |command: &str| loaded.run(host.clone(), command, &at(None, None), quick());
    assert_eq!(run("language").unwrap(), Outcome::Say(host.language()));
    let Outcome::Say(said) = run("clock").unwrap() else {
        panic!()
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    assert!(said.parse::<u64>().unwrap().abs_diff(now) < 60, "{said}");
}

// -- clew:plugin 0.4, as Clew 0.11 to 0.13 built plugins for it ------------------

/// A plugin built for 0.4 runs as it did: its cells drawn as they say, its
/// icons, stats, chart and diagram, and what it connects to by the same
/// rule; what came later is not there.
#[test]
fn plugins_built_for_0_4_run_as_they_did() {
    use clew_plugin::runtime::Action;
    let data = data("api-0-4");
    let runtime = Runtime::new(Some(data.to_path_buf())).unwrap();
    let (bytes, inspected) = fixture("api-0.4/views");
    assert_eq!(inspected.api, clew_plugin::inspect::Api::V0_4);
    assert!(inspected.exports.iter().all(|e| e.ends_with("@0.4.0")));
    assert!(
        runtime.load(&bytes, &inspected, 0).is_err(),
        "not without read"
    );
    let loaded = runtime.load(&bytes, &inspected, READ).unwrap();
    let host = Arc::new(FakeHost {
        set: vec![("limit", SettingValue::Number(7))],
        ..Default::default()
    });
    let run = |command: &str| {
        loaded.run(
            host.clone(),
            command,
            &at(Some("src/main.rs"), Some(2)),
            quick(),
        )
    };
    assert_eq!(
        run("read").unwrap(),
        Outcome::Say("src/main.rs has 3 lines, 2 files in demo".into())
    );
    assert_eq!(run("store").unwrap(), Outcome::Say("run 1".into()));
    assert!(matches!(run("settings").unwrap(), Outcome::Say(said) if said.contains("7 rows")));
    let Outcome::Show(view) = run("all-blocks").unwrap() else {
        panic!("not a view");
    };
    assert!(view.board.is_none() && view.note.is_empty());
    assert_eq!(view.blocks.len(), 11);
    let Block::Items(items) = &view.blocks[3] else {
        panic!("{:?}", view.blocks)
    };
    assert_eq!(items[0].tag_icon.as_deref(), Some("globe"));
    assert_eq!((items[0].ink, items[0].words.as_str()), (None, ""));
    let Block::Table(table) = &view.blocks[5] else {
        panic!("{:?}", view.blocks)
    };
    let looks: Vec<Look> = table.rows[1..]
        .iter()
        .flat_map(|r| r.cells.iter().map(|c| c.look))
        .collect();
    assert_eq!(looks, [Look::Plain, Look::Icon, Look::Tag, Look::Quiet]);
    assert!(matches!(&view.blocks[8], Block::Chart(c) if c.bars.len() == 2));
    assert!(matches!(&view.blocks[9], Block::Diagram(d) if d.cards.len() == 3));
    assert!(matches!(&view.blocks[10], Block::Stats(s) if s.len() == 2));
    let view = loaded
        .view(host.clone(), "tables", Some("src/main.rs"), quick())
        .unwrap();
    let Block::Tree(rows) = &view.blocks[1] else {
        panic!("{:?}", view.blocks)
    };
    let action = Action {
        command: "table".into(),
        input: Some("users".into()),
        ask: None,
        only_shows: false,
    };
    assert_eq!(rows[1].action, Some(action));
    let graph = loaded.graph(host.clone(), "pair", Limits::GRAPH).unwrap();
    assert_eq!((graph.nodes.len(), graph.edges.len()), (2, 1));

    let (bytes, git) = fixture("api-0.4/git-log");
    assert_eq!(git.needs, GIT);
    let loaded = runtime.load(&bytes, &git, GIT).unwrap();
    assert_eq!(
        loaded
            .run(host.clone(), "latest", &at(None, None), quick())
            .unwrap(),
        Outcome::Say("First by Ada".into())
    );

    let (bytes, service) = fixture("api-0.4/service");
    assert!(
        runtime.load(&bytes, &service, 0).is_err(),
        "not without network"
    );
    let loaded = runtime.load(&bytes, &service, service.needs).unwrap();
    assert_eq!(
        loaded
            .run(host, "connect", &at(None, None), quick())
            .unwrap(),
        Outcome::Say("not connected".into())
    );
}

// -- clew:plugin 0.3, as Clew 0.10 built plugins for it --------------------------

/// A plugin built for 0.3 runs as it did: its permissions by the same rule,
/// its settings, its views and the actions of its rows; a table's cells,
/// which were text alone, are drawn plain.
#[test]
fn plugins_built_for_0_3_run_as_they_did() {
    use clew_plugin::runtime::Action;
    let data = data("api-0-3");
    let runtime = Runtime::new(Some(data.to_path_buf())).unwrap();
    let (bytes, inspected) = fixture("api-0.3/views");
    assert_eq!(inspected.api, clew_plugin::inspect::Api::V0_3);
    assert!(inspected.exports.iter().all(|e| e.ends_with("@0.3.0")));
    assert!(
        runtime.load(&bytes, &inspected, 0).is_err(),
        "not without read"
    );
    let loaded = runtime.load(&bytes, &inspected, READ).unwrap();
    let host = Arc::new(FakeHost {
        set: vec![("limit", SettingValue::Number(7))],
        ..Default::default()
    });
    let run = |command: &str| {
        loaded.run(
            host.clone(),
            command,
            &at(Some("src/main.rs"), Some(2)),
            quick(),
        )
    };
    assert_eq!(
        run("read").unwrap(),
        Outcome::Say("src/main.rs has 3 lines, 2 files in demo".into())
    );
    assert_eq!(run("store").unwrap(), Outcome::Say("run 1".into()));
    assert!(matches!(run("settings").unwrap(), Outcome::Say(said) if said.contains("7 rows")));
    let Outcome::Show(view) = run("all-blocks").unwrap() else {
        panic!("not a view");
    };
    assert_eq!(view.blocks.len(), 8);
    let Block::Table(table) = &view.blocks[5] else {
        panic!()
    };
    assert_eq!(table.rows[0].cells, ["a", "1"].map(Cell::from));
    assert_eq!(table.rows[0].cells[0].look, Look::Plain);
    let Block::Items(items) = &view.blocks[3] else {
        panic!()
    };
    assert_eq!(
        (items[0].tag.as_deref(), &items[0].tag_icon),
        (Some("tag"), &None)
    );
    let view = loaded
        .view(host.clone(), "tables", Some("src/main.rs"), quick())
        .unwrap();
    let Block::Tree(rows) = &view.blocks[1] else {
        panic!("{:?}", view.blocks)
    };
    let action = Action {
        command: "table".into(),
        input: Some("users".into()),
        ask: None,
        only_shows: false,
    };
    assert_eq!(rows[1].action, Some(action));
    let graph = loaded.graph(host.clone(), "pair", Limits::GRAPH).unwrap();
    assert_eq!((graph.nodes.len(), graph.edges.len()), (2, 1));

    let (bytes, git) = fixture("api-0.3/git-log");
    assert_eq!(git.needs, GIT);
    assert!(runtime.load(&bytes, &git, READ).is_err());
    let loaded = runtime.load(&bytes, &git, GIT).unwrap();
    assert_eq!(
        loaded
            .run(host, "latest", &at(None, None), quick())
            .unwrap(),
        Outcome::Say("First by Ada".into())
    );
}

// -- clew:plugin 0.2, as Clew 0.9 built plugins for it ---------------------------

/// A plugin built for 0.2 runs as it did: its permissions by the same
/// rule, its views and the actions of its rows, and what it asks of Clew.
#[test]
fn plugins_built_for_0_2_run_as_they_did() {
    use clew_plugin::runtime::Action;
    let data = data("api-0-2");
    let runtime = Runtime::new(Some(data.to_path_buf())).unwrap();
    let (bytes, inspected) = fixture("api-0.2/views");
    assert_eq!(inspected.api, clew_plugin::inspect::Api::V0_2);
    assert!(inspected.exports.iter().all(|e| e.ends_with("@0.2.0")));
    assert!(inspected.manifest.settings.is_empty());
    assert!(
        runtime.load(&bytes, &inspected, 0).is_err(),
        "not without read"
    );
    let loaded = runtime.load(&bytes, &inspected, READ).unwrap();
    let host = Arc::new(FakeHost::default());
    let run = |command: &str| {
        loaded.run(
            host.clone(),
            command,
            &at(Some("src/main.rs"), Some(2)),
            quick(),
        )
    };
    assert_eq!(
        run("read").unwrap(),
        Outcome::Say("src/main.rs has 3 lines, 2 files in demo".into())
    );
    assert_eq!(run("store").unwrap(), Outcome::Say("run 1".into()));
    assert_eq!(run("store").unwrap(), Outcome::Say("run 2".into()));
    assert!(matches!(run("all-blocks").unwrap(), Outcome::Show(v) if v.blocks.len() == 8));
    assert!(matches!(run("panic").unwrap_err(), Failure::Crashed(_)));
    let view = loaded
        .view(host.clone(), "tables", Some("src/main.rs"), quick())
        .unwrap();
    let Block::Tree(rows) = &view.blocks[1] else {
        panic!("{:?}", view.blocks)
    };
    assert_eq!(
        rows[1].action,
        Some(Action {
            command: "table".into(),
            input: Some("users".into()),
            ask: None,
            only_shows: false,
        })
    );
    let graph = loaded.graph(host.clone(), "pair", Limits::GRAPH).unwrap();
    assert_eq!((graph.nodes.len(), graph.edges.len()), (2, 1));

    let (bytes, git) = fixture("api-0.2/git-log");
    assert_eq!(git.needs, GIT);
    assert!(runtime.load(&bytes, &git, READ).is_err());
    let loaded = runtime.load(&bytes, &git, GIT).unwrap();
    assert_eq!(
        loaded
            .run(host, "latest", &at(None, None), quick())
            .unwrap(),
        Outcome::Say("First by Ada".into())
    );
}

// -- clew:plugin 0.1, as Clew 0.6 to 0.8 built plugins for it -------------------

/// The two test plugins as they were built for `clew:plugin@0.1.0`.
fn built_for_0_1(name: &str) -> (Vec<u8>, clew_plugin::Inspected) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/api-0.1")
        .join(format!("{name}.wasm"));
    let bytes = std::fs::read(path).unwrap();
    let inspected = clew_plugin::inspect(&bytes).unwrap();
    (bytes, inspected)
}

/// A plugin built for 0.1 is still a plugin: inspected as one, its
/// permissions read from its code by the same rule, and loaded only with
/// what it needs.
#[test]
fn plugins_built_for_0_1_are_inspected_and_linked_by_their_permissions() {
    let (bytes, views) = built_for_0_1("views");
    assert_eq!(views.api, clew_plugin::inspect::Api::V0_1);
    assert_eq!(views.needs, READ);
    assert_eq!(views.manifest.commands.len(), 13);
    assert!(views.manifest.views.is_empty());
    assert!(
        views.exports.iter().all(|e| e.ends_with("@0.1.0")),
        "{:?}",
        views.exports
    );
    let runtime = Runtime::new(None).unwrap();
    assert!(runtime.load(&bytes, &views, 0).is_err(), "not without read");

    let (bytes, git) = built_for_0_1("git-log");
    assert_eq!(git.api, clew_plugin::inspect::Api::V0_1);
    assert_eq!(git.needs, GIT);
    let refused = runtime.load(&bytes, &git, READ).err().unwrap();
    assert!(refused.contains("git"), "{refused}");
    let loaded = runtime.load(&bytes, &git, GIT).unwrap();
    let said = loaded
        .run(
            Arc::new(FakeHost::default()),
            "latest",
            &at(None, None),
            quick(),
        )
        .unwrap();
    assert_eq!(said, Outcome::Say("First by Ada".into()));
}

/// Run, it answers as it did: every kind of block, a place, words, a
/// refusal, what it reads of the project, its store, its graph — and stops
/// where today's are stopped. Its rows run nothing, and it has no sidebar
/// view.
#[test]
fn plugins_built_for_0_1_run_as_they_did() {
    let data = data("api-0-1");
    let runtime = Runtime::new(Some(data.to_path_buf())).unwrap();
    let (bytes, inspected) = built_for_0_1("views");
    let loaded = runtime.load(&bytes, &inspected, READ).unwrap();
    let host = Arc::new(FakeHost::default());
    let run = |command: &str| {
        loaded.run(
            host.clone(),
            command,
            &at(Some("src/main.rs"), Some(2)),
            quick(),
        )
    };

    let Outcome::Show(view) = run("all-blocks").unwrap() else {
        panic!("not a view");
    };
    assert_eq!(view.title, "Every block");
    assert_eq!(view.blocks.len(), 8);
    let Block::Items(items) = &view.blocks[3] else {
        panic!()
    };
    assert_eq!(items[0].detail.as_deref(), Some("its detail"));
    assert_eq!(items[0].at.as_ref().unwrap().path, "src/lib.rs");
    assert_eq!(items[0].action, None);
    assert!(items[1].at.is_none(), "checked as today's are");
    let Block::Tree(tree) = &view.blocks[4] else {
        panic!()
    };
    assert_eq!((tree[1].depth, tree[1].title.as_str()), (1, "child"));
    let Block::Table(table) = &view.blocks[5] else {
        panic!()
    };
    assert_eq!(table.columns, ["Name", "Count"]);
    assert_eq!(table.rows[0].cells, ["a", "1"].map(Cell::from));
    assert_eq!(table.rows[0].action, None);
    assert!(matches!(&view.blocks[2], Block::Notice(n) if n.level == Level::Warning));

    assert!(
        matches!(run("open").unwrap(), Outcome::Open(at) if at.path == "src/main.rs" && at.line == 7)
    );
    assert_eq!(
        run("say").unwrap(),
        Outcome::Say("Said in two lines".into())
    );
    assert_eq!(
        run("refuse").unwrap_err(),
        Failure::Plugin("I will not".into())
    );
    // What it asks of Clew is answered: the project read, and logged.
    assert_eq!(
        run("read").unwrap(),
        Outcome::Say("src/main.rs has 3 lines, 2 files in demo".into())
    );
    assert_eq!(*host.reads.lock().unwrap(), ["src/main.rs"]);
    assert!(
        host.log
            .lock()
            .unwrap()
            .contains(&(Level::Info, "read src/main.rs".into()))
    );
    // And refused as today's is: a path outside the project.
    assert!(
        matches!(run("escape").unwrap_err(), Failure::Plugin(why) if why.contains("not a path in the project"))
    );
    // Its store keeps what it saves.
    assert_eq!(run("store").unwrap(), Outcome::Say("run 1".into()));
    assert_eq!(run("store").unwrap(), Outcome::Say("run 2".into()));
    // Stopped at its limits.
    assert!(matches!(run("spin").unwrap_err(), Failure::TimedOut(_)));
    assert!(matches!(run("panic").unwrap_err(), Failure::Crashed(_)));

    let graph = loaded.graph(host.clone(), "pair", Limits::GRAPH).unwrap();
    assert_eq!(graph.nodes.len(), 2);
    assert_eq!(graph.edges.len(), 1, "the dangling edge is dropped");
    assert_eq!(graph.edges[0].label, "uses");

    // Built before plugins had sidebar views.
    assert_eq!(
        loaded.view(host, "tables", None, quick()).unwrap_err(),
        Failure::Plugin(clew_plugin::runtime::NO_VIEWS.into())
    );
}
