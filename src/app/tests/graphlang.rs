//! The languages a graph shows: what its filter lists, several ticked at
//! a time, and what its map, the counts beside its title, its list and
//! its search hold of the ones ticked.

use super::*;

/// A shop in three languages that know nothing of one another: three Rust
/// files — `main` declares the other two and uses the cart, which uses the
/// tax — two TypeScript ones, the shop importing its line, and two Python
/// ones, the report importing its table. A function calls another in each,
/// and each has two types.
const THREE: &[(&str, &str)] = &[
    (
        "src/main.rs",
        "mod cart;\nmod tax;\nuse cart::Cart;\n\nfn main() {\n    let _ = cart::total();\n}\n",
    ),
    (
        "src/cart.rs",
        "use crate::tax::rate;\n\npub struct Cart {\n    pub tax: crate::tax::Tax,\n}\n\n\
         pub fn total() -> u32 {\n    rate()\n}\n",
    ),
    (
        "src/tax.rs",
        "pub struct Tax;\n\npub fn rate() -> u32 {\n    2\n}\n",
    ),
    (
        "web/shop.ts",
        "import { Line, priced } from './line';\n\nexport class Basket {\n  lines: Line[] = [];\n}\n\n\
         export function checkout(): number {\n  return priced();\n}\n",
    ),
    (
        "web/line.ts",
        "export class Line {}\n\nexport function priced(): number {\n  return 1;\n}\n",
    ),
    (
        "tools/report.py",
        "from .table import render\n\n\nclass Report:\n    pass\n\n\ndef write():\n    return render()\n",
    ),
    (
        "tools/table.py",
        "class Table:\n    pass\n\n\ndef render():\n    return 1\n",
    ),
];

/// The graph `overlay` open on the project, its map laid out.
fn open(app: &mut App, overlay: Overlay) {
    app.graph_mode = true;
    app.window_width = 1200.0;
    app.window_height = 800.0;
    let opened = app.update(Message::Graph(GraphMsg::OpenOverlay(overlay)));
    settle_graphs(app, opened);
}

/// `lang` ticked in the graphs' filter, or unticked — every language with
/// `None` — and the map open laid out anew.
fn tick(app: &mut App, lang: Option<&'static str>) {
    let ticked = app.update(Message::Graph(GraphMsg::ToggleLanguage(lang)));
    settle_graphs(app, ticked);
}

/// What the filter of the graph `overlay` lists, each with whether it is
/// ticked.
fn rows(app: &App, overlay: Overlay) -> Vec<(String, bool)> {
    crate::ui::language_rows(app, overlay)
        .into_iter()
        .map(|(said, ticked, _)| (said, ticked))
        .collect()
}

fn row(said: &str, ticked: bool) -> (String, bool) {
    (said.to_string(), ticked)
}

/// What the map draws, by its nodes' labels, sorted.
fn drawn(app: &App) -> Vec<String> {
    let layout = app.proj.graph_layout.as_ref().expect("a map");
    let mut labels: Vec<String> = layout.nodes.iter().map(|n| n.label.clone()).collect();
    labels.sort();
    labels
}

fn dialog(app: &App, overlay: Overlay) -> iced_test::Simulator<'_, Message> {
    iced_test::Simulator::with_size(
        Default::default(),
        iced::Size::new(app.window_width, app.window_height),
        crate::ui::project_graph_modal(app, overlay),
    )
}

/// What a press of the graph's filter sends, where it can be pressed.
fn filter_press(app: &App, overlay: Overlay) -> Option<Message> {
    crate::ui::heard::gather_of(|| crate::ui::project_graph_modal(app, overlay))
        .into_iter()
        .find(|target| target.title == "Languages")
        .map(|target| target.message)
}

/// The Import Graph of a project of three languages lists each in its
/// filter, the one with the most files first, under all of them; with
/// some ticked, its map draws their files, the chips beside its title
/// count them, its list ranks them and its search finds among them. It
/// drew a proof and its paper as one map, with nothing between the two.
#[test]
fn the_import_graph_shows_the_languages_ticked() {
    crate::fonts::load();
    let imports = Overlay::ProjectImports;
    let (mut app, _) = calls_project("graphlang-imports", THREE, true);
    open(&mut app, imports);
    assert_eq!(
        rows(&app, imports),
        [
            row("All Languages", true),
            row("Rust", false),
            row("Python", false),
            row("TypeScript", false),
        ]
    );
    assert_eq!(drawn(&app).len(), 7);
    let chips = |app: &App| -> Vec<String> {
        crate::ui::imports_drawn(app)
            .expect("a map of it")
            .into_iter()
            .map(|count| count.words)
            .collect()
    };
    assert_eq!(chips(&app), ["7 files", "5 imports", "0 cycles"]);

    // One ticked, then a second with it.
    tick(&mut app, Some("typescript"));
    assert_eq!(app.graph_only(imports).0, ["typescript"]);
    assert_eq!(drawn(&app), ["line.ts", "shop.ts"]);
    assert_eq!(chips(&app), ["2 files", "1 import", "0 cycles"]);
    tick(&mut app, Some("python"));
    assert_eq!(
        rows(&app, imports),
        [
            row("All Languages", false),
            row("Rust", false),
            row("Python", true),
            row("TypeScript", true),
        ]
    );
    assert_eq!(drawn(&app), ["line.ts", "report.py", "shop.ts", "table.py"]);
    assert_eq!(chips(&app), ["4 files", "2 imports", "0 cycles"]);

    // Their list, and what its search finds.
    let _ = app.update(Message::Graph(GraphMsg::OverlayViewToggle));
    assert!(!app.graph_mode, "precondition: the list");
    assert_eq!(
        crate::ui::listed(&app, imports).expect("a list of it"),
        ["4 files", "2 imports", "0 external packages", "0 cycles"]
    );
    {
        let mut list = dialog(&app, imports);
        assert!(list.find("line.ts").is_ok() && list.find("table.py").is_ok());
        assert!(
            list.find("tax.rs").is_err(),
            "a file of a language unticked"
        );
    }
    let found = |app: &App| -> Vec<String> {
        let ranks = app.import_ranks_shown();
        crate::ui::imports_found(app)
            .files
            .iter()
            .map(|&at| {
                let name = ranks.all[at].path.file_name().unwrap();
                name.to_string_lossy().into_owned()
            })
            .collect()
    };
    let _ = app.update(Message::Graph(GraphMsg::Search("ca".into())));
    assert!(found(&app).is_empty(), "cart.rs is Rust's");
    let _ = app.update(Message::Graph(GraphMsg::Search("li".into())));
    assert_eq!(found(&app), ["line.ts"]);

    // One unticked again; then every language.
    tick(&mut app, Some("typescript"));
    assert_eq!(drawn(&app), ["report.py", "table.py"]);
    assert!(found(&app).is_empty(), "line.ts is unticked");
    let _ = app.update(Message::Graph(GraphMsg::Search("ca".into())));
    tick(&mut app, None);
    assert_eq!(rows(&app, imports)[0], row("All Languages", true));
    assert_eq!(found(&app), ["cart.rs"]);
    assert_eq!(
        crate::ui::listed(&app, imports).expect("a list of it")[0],
        "7 files"
    );
    assert_eq!(drawn(&app).len(), 7);
}

/// While the part of the languages just ticked is worked out, the Import
/// Graph's list is of the part it showed — it was the whole project's for
/// that moment, between two narrowed lists — and of the whole project
/// once every language is shown again.
#[test]
fn the_list_keeps_its_part_while_the_next_is_worked_out() {
    crate::fonts::load();
    let imports = Overlay::ProjectImports;
    let (mut app, _) = calls_project("graphlang-between", THREE, true);
    open(&mut app, imports);
    assert_eq!(app.import_ranks_shown().files, 7);
    tick(&mut app, Some("typescript"));
    assert_eq!(app.import_ranks_shown().files, 2);
    let shown = app.import_ranks_id();
    // A second language, its part not yet landed.
    let coming = app.update(Message::Graph(GraphMsg::ToggleLanguage(Some("python"))));
    assert_eq!(app.graph_only(imports).0, ["python", "typescript"]);
    assert_eq!(app.import_ranks_shown().files, 2, "the part it showed");
    assert_eq!(app.import_ranks_id(), shown);
    settle_graphs(&mut app, coming);
    assert_eq!(app.import_ranks_shown().files, 4);
    assert_ne!(app.import_ranks_id(), shown, "another part's places");
    // All of them: the project's, at once.
    let all = app.update(Message::Graph(GraphMsg::ToggleLanguage(None)));
    assert_eq!(app.import_ranks_shown().files, 7);
    assert_eq!(app.import_ranks_id(), 0);
    settle_graphs(&mut app, all);
    assert_eq!(app.import_ranks_shown().files, 7);
}

/// The filter is an icon of the graph's header, after Fit to View's, named
/// where the pointer rests: its list opens by a press, and stays open as languages are
/// ticked in it, one after another — a drop-down that closed at each
/// could tick one.
#[test]
fn the_filter_stays_open_as_languages_are_ticked() {
    use crate::app::pickers::PickerMsg;
    crate::fonts::load();
    let imports = Overlay::ProjectImports;
    let (mut app, _) = calls_project("graphlang-filter", THREE, true);
    open(&mut app, imports);
    {
        let mut shut = dialog(&app, imports);
        assert!(shut.find("All Languages").is_err(), "its list is shut");
        assert!(shut.find("Rust").is_err());
    }
    let press = filter_press(&app, imports).expect("the filter is pressed");
    let _ = app.update(press);
    assert!(app.picker.is_some(), "its list is open");
    let listed: Vec<&str> = app
        .picker
        .as_ref()
        .unwrap()
        .picks
        .iter()
        .map(|(said, _)| said.as_str())
        .collect();
    assert_eq!(listed, ["All Languages", "Rust", "Python", "TypeScript"]);
    // Python, then TypeScript: rows 2 and 3.
    for at in [2, 3] {
        let ticked = app.update(Message::Picker(PickerMsg::Pick(at)));
        settle_graphs(&mut app, ticked);
        assert!(app.picker.is_some(), "open after row {at}");
        // The window drawn again, it is the same list: not one to put
        // away as stale.
        let _ = crate::ui::view(&app);
        app.drop_stale_picker();
        assert!(app.picker.is_some(), "still the window's after row {at}");
    }
    assert_eq!(app.graph_only(imports).0, ["python", "typescript"]);
    assert_eq!(drawn(&app), ["line.ts", "report.py", "shop.ts", "table.py"]);
    // All of them, from the same list.
    let all = app.update(Message::Picker(PickerMsg::Pick(0)));
    settle_graphs(&mut app, all);
    assert!(app.graph_only(imports).is_all() && app.picker.is_some());
    let _ = app.update(Message::Picker(PickerMsg::Close));
    assert!(app.picker.is_none());
}

/// The Call Graph likewise: the functions of the languages ticked, the
/// calls between them, and its rankings of them.
#[test]
fn the_call_graph_shows_the_languages_ticked() {
    crate::fonts::load();
    let calls = Overlay::ProjectCalls;
    let (mut app, _) = calls_project("graphlang-calls", THREE, true);
    open(&mut app, calls);
    assert_eq!(
        rows(&app, calls),
        [
            row("All Languages", true),
            row("Rust", false),
            row("Python", false),
            row("TypeScript", false),
        ]
    );
    assert_eq!(
        drawn(&app),
        [
            "checkout", "main", "priced", "rate", "render", "total", "write"
        ]
    );
    let listed = |app: &App| crate::ui::listed(app, calls).expect("a list of it");
    assert_eq!(listed(&app), ["7 functions", "4 call edges"]);

    tick(&mut app, Some("typescript"));
    tick(&mut app, Some("python"));
    assert_eq!(drawn(&app), ["checkout", "priced", "render", "write"]);
    assert_eq!(listed(&app), ["4 functions", "2 call edges"]);
    let summary = crate::ui::calls_summarized(&app);
    let names = |ids: &[(usize, usize)]| -> Vec<String> {
        let g = &app.proj.project_calls.graph;
        ids.iter().map(|&(id, _)| g.node(id).name.clone()).collect()
    };
    assert_eq!(names(&summary.hubs), ["priced", "render"]);
    assert_eq!(names(&summary.uncalled), ["checkout", "write"]);
    let _ = app.update(Message::Graph(GraphMsg::OverlayViewToggle));
    {
        let mut list = dialog(&app, calls);
        assert!(list.find("priced").is_ok() && list.find("render").is_ok());
        assert!(
            list.find("rate").is_err(),
            "a function of a language unticked"
        );
    }
    let found = |app: &App| -> Vec<String> {
        let g = &app.proj.project_calls.graph;
        crate::ui::calls_found(app, g)
            .iter()
            .map(|&id| g.node(id).name.clone())
            .collect()
    };
    let _ = app.update(Message::Graph(GraphMsg::Search("tot".into())));
    assert!(found(&app).is_empty(), "total is Rust's");
    tick(&mut app, Some("rust"));
    assert_eq!(found(&app), ["total"]);
    assert_eq!(listed(&app), ["7 functions", "4 call edges"]);
    assert!(
        !app.graph_only(calls).is_all(),
        "each ticked, not none: the rows stay ticked"
    );
}

/// And the Type Graph: the types of the languages ticked and what relates
/// two of them.
#[test]
fn the_type_graph_shows_the_languages_ticked() {
    crate::fonts::load();
    let types = Overlay::ProjectTypes;
    let (mut app, root) = calls_project("graphlang-types", THREE, true);
    let files = app.proj.project.as_ref().unwrap().files.clone();
    let _ = app.apply_docs(super::screen_tour::api_docs(&root, &files));
    app.proj.docs.rev = app.proj.registry.revision();
    open(&mut app, types);
    let offered: Vec<String> = rows(&app, types)
        .into_iter()
        .map(|(said, _)| said)
        .collect();
    assert_eq!(offered[0], "All Languages");
    assert!(offered.contains(&"Rust".to_string()) && offered.contains(&"TypeScript".to_string()));
    let all = drawn(&app);
    for name in ["Basket", "Cart", "Line", "Tax"] {
        assert!(all.contains(&name.to_string()), "{name} of {all:?}");
    }
    let listed = |app: &App| crate::ui::listed(app, types).expect("a list of it");

    tick(&mut app, Some("rust"));
    assert_eq!(drawn(&app), ["Cart", "Tax"]);
    assert_eq!(listed(&app)[..2], ["2 types", "1 relation"]);
    tick(&mut app, Some("typescript"));
    assert_eq!(drawn(&app), ["Basket", "Cart", "Line", "Tax"]);
    assert_eq!(listed(&app)[..2], ["4 types", "2 relations"]);
    tick(&mut app, Some("typescript"));
    let _ = app.update(Message::Graph(GraphMsg::OverlayViewToggle));
    {
        let mut list = dialog(&app, types);
        assert!(list.find("Tax").is_ok());
        assert!(list.find("Line").is_err(), "a type of a language unticked");
    }
    let found = |app: &App| -> Vec<String> {
        let g = &app.proj.type_graph;
        crate::ui::types_found(app)
            .iter()
            .map(|&id| g.nodes[id].name.clone())
            .collect()
    };
    let _ = app.update(Message::Graph(GraphMsg::Search("a".into())));
    assert_eq!(found(&app), ["Cart", "Tax"], "Basket is TypeScript's");
}

/// The ticks are the project's graphs': the part read in one is the part
/// shown in the next opened. A graph that holds none of the languages
/// ticked shows all it has, and says so; and a graph of one language has
/// its filter in its place, faded, with nothing to tick.
#[test]
fn the_languages_ticked_are_the_next_graphs_too() {
    crate::fonts::load();
    let (mut app, _) = calls_project("graphlang-carried", THREE, true);
    open(&mut app, Overlay::ProjectImports);
    tick(&mut app, Some("rust"));
    assert_eq!(drawn(&app), ["cart.rs", "main.rs", "tax.rs"]);
    open(&mut app, Overlay::ProjectCalls);
    assert_eq!(app.graph_only(Overlay::ProjectCalls).0, ["rust"]);
    assert_eq!(drawn(&app), ["main", "rate", "total"]);

    // A language this project has nothing of.
    app.proj.graph_languages = vec!["go"];
    assert!(app.graph_only(Overlay::ProjectCalls).is_all());
    let relaid = app.refresh_graph_layout();
    settle_graphs(&mut app, relaid);
    assert_eq!(drawn(&app).len(), 7);
    assert_eq!(
        rows(&app, Overlay::ProjectCalls)[0],
        row("All Languages", true)
    );
    // Project Graphs are chosen among by what they are of.
    assert!(rows(&app, Overlay::ProjectMaps).is_empty());

    // One language: nothing to tick.
    let rust: Vec<(&str, &str)> = THREE
        .iter()
        .copied()
        .filter(|(rel, _)| rel.ends_with(".rs"))
        .collect();
    let (mut app, _) = calls_project("graphlang-one", &rust, true);
    for overlay in [Overlay::ProjectImports, Overlay::ProjectCalls] {
        open(&mut app, overlay);
        assert!(rows(&app, overlay).is_empty());
        assert!(filter_press(&app, overlay).is_none(), "nothing to open");
    }
    // Ticks left from another project narrow nothing here.
    app.proj.graph_languages = vec!["rust"];
    assert!(app.graph_only(Overlay::ProjectImports).is_all());
}

/// The part of an import graph some languages' files make is that part
/// alone: its files, the imports among them and what they import from
/// outside the project — and no file of another language, though one
/// imports it.
#[test]
fn some_languages_part_of_the_import_graph_is_its_own() {
    let (app, root) = calls_project("graphlang-part", THREE, true);
    let whole = &app.proj.import_graph;
    assert_eq!(whole.files().len(), 7);
    let rust = whole.only(|f| crate::app::language_shown(f) == Some("rust"));
    let names = |g: &imports::ImportGraph| -> Vec<String> {
        g.files()
            .iter()
            .map(|f| f.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    };
    assert_eq!(names(&rust), ["cart.rs", "main.rs", "tax.rs"]);
    assert_eq!(rust.internal_edge_count(), 3);
    assert_eq!(rust.fan_in(&root.join("src/tax.rs")), 2);
    assert!(rust.imports(&root.join("web/shop.ts")).is_empty());
    // What the job finds for the filter, the language with the most first.
    assert_eq!(app.proj.import_languages, ["rust", "python", "typescript"]);
}

/// The graphs of a project of several languages — the folder `LANG_PROBE`
/// names, or the shop of these tests — drawn to PNGs in the directory
/// `LANG_SHOT` names: each as it opens, its filter's list open, and
/// narrowed to the languages `LANG_PICK` names ("python,lean"; the second
/// and third listed, without it), as a map and as a list. Light with
/// `PROBE_LIGHT`, at `PROBE_SIZE`. Not a test of anything: a way to look
/// at it. Without `LANG_SHOT`, it passes.
#[test]
#[ignore = "a probe: writes screenshots to LANG_SHOT"]
fn probe_the_graphs_by_language() {
    let Some(shots) = std::env::var_os("LANG_SHOT").map(PathBuf::from) else {
        eprintln!("skipped: LANG_SHOT is not set");
        return;
    };
    std::fs::create_dir_all(&shots).unwrap();
    let mut app = match std::env::var_os("LANG_PROBE").map(PathBuf::from) {
        Some(root) => {
            let mut app = blank_app();
            scan_synchronously(&mut app, root.canonicalize().unwrap());
            let root = app.proj.project.as_ref().unwrap().root.clone();
            let files = app.proj.project.as_ref().unwrap().files.clone();
            let indexed = app.update(Message::Watch(WatchMsg::SymbolIndexDone {
                stamp: app.stamp(),
                indexed: index::build_indexed(&root, files),
            }));
            settle_imports(&mut app, indexed);
            app
        }
        None => calls_project("graphlang-probe", THREE, true).0,
    };
    // Nothing written is kept: the probe reads, never writes.
    app.proj.derived_dir = None;
    super::archpage::probe_light();
    let size = super::archpage::probe_size();
    crate::fonts::load();
    let shoot = |app: &App, name: &str| {
        let theme = app.theme();
        let mut sim = iced_test::Simulator::with_size(
            iced::Settings {
                default_font: crate::fonts::UI,
                ..Default::default()
            },
            size,
            crate::ui::view(app),
        );
        // A frame, for the map to seed itself as it does when first drawn.
        let _ = sim.simulate([iced::Event::Window(iced::window::Event::RedrawRequested(
            std::time::Instant::now(),
        ))]);
        let shot = sim.snapshot(&theme).expect("a snapshot");
        for old in std::fs::read_dir(&shots).unwrap().flatten() {
            if old.file_name().to_string_lossy().starts_with(name) {
                let _ = std::fs::remove_file(old.path());
            }
        }
        assert!(shot.matches_image(shots.join(name)).expect("saved"));
    };
    for (overlay, tag) in [
        (Overlay::ProjectImports, "imports"),
        (Overlay::ProjectCalls, "calls"),
        (Overlay::ProjectMaps, "maps"),
    ] {
        tick(&mut app, None);
        app.graph_3d = false;
        open(&mut app, overlay);
        app.window_width = size.width;
        app.window_height = size.height;
        let listed = rows(&app, overlay);
        eprintln!("{tag}: {listed:?}");
        shoot(&app, &format!("{tag}-1-all"));
        let Some(press) = filter_press(&app, overlay) else {
            continue;
        };
        // The languages asked for, or the second and third listed.
        let languages = app.graph_languages(overlay);
        let picked: Vec<&'static str> = match std::env::var("LANG_PICK") {
            Ok(pick) => languages
                .iter()
                .copied()
                .filter(|lang| pick.split(',').any(|asked| asked == *lang))
                .collect(),
            Err(_) => languages.iter().copied().skip(1).take(2).collect(),
        };
        let _ = app.update(press);
        shoot(&app, &format!("{tag}-2-list-open"));
        for lang in picked {
            tick(&mut app, Some(lang));
        }
        shoot(&app, &format!("{tag}-3-ticked-open"));
        let _ = app.update(Message::Picker(crate::app::pickers::PickerMsg::Close));
        shoot(&app, &format!("{tag}-4-ticked"));
        // Turned: the spin stands by the switch that brought it.
        let _ = app.update(Message::Graph(GraphMsg::Toggle3D));
        shoot(&app, &format!("{tag}-7-turned"));
        let _ = app.update(Message::Graph(GraphMsg::Toggle3D));
        // Something typed: the steps stand before the filter.
        let _ = app.update(Message::Graph(GraphMsg::Search("e".into())));
        shoot(&app, &format!("{tag}-6-typed"));
        let _ = app.update(Message::Graph(GraphMsg::Search(String::new())));
        let _ = app.update(Message::Graph(GraphMsg::OverlayViewToggle));
        shoot(&app, &format!("{tag}-5-ticked-list"));
        let _ = app.update(Message::Graph(GraphMsg::OverlayViewToggle));
    }
}
