//! The roadmap page (`app::roadpage`): the project's parts as stops to
//! read and the roads between them, a click into each down to a file's
//! own symbols, and how far the reader is — what is ticked as understood,
//! as the Progress view counts it.

use super::*;
use crate::RoadMsg;
use crate::roadmap::{Kind, Map, Reading, State, Step, Weight};

/// A Python project of two packages, `web` using `data`, each of two
/// files with functions to read through: scanned, indexed, its imports
/// resolved. Small enough that its files are the stops.
fn two_packages(tag: &str) -> App {
    packages(tag, 0)
}

/// The same with six more files in each package: too many to show at
/// once, so the packages are the stops.
fn two_big_packages(tag: &str) -> App {
    packages(tag, 6)
}

/// The two packages, `more` files added to each: a function apiece, each
/// using a file of its own package.
fn packages(tag: &str, more: usize) -> App {
    let mut app = scanned_app(tag);
    let root = app.proj.project.as_ref().unwrap().root.clone();
    // Nothing but the two packages to read.
    std::fs::remove_file(root.join("src/lib.rs")).unwrap();
    for dir in ["src/web", "src/data"] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
    }
    for (rel, text) in [
        ("src/web/__init__.py", ""),
        (
            "src/web/views.py",
            "from ..data import orders\nfrom . import forms\n\n\ndef show():\n    return orders.load()\n\n\ndef index():\n    return show()\n",
        ),
        (
            "src/web/forms.py",
            "from ..data import users\n\n\ndef form():\n    return users.find()\n",
        ),
        ("src/data/__init__.py", ""),
        (
            "src/data/orders.py",
            "from . import users\n\n\ndef load():\n    return users.find()\n",
        ),
        (
            "src/data/users.py",
            "LIMIT = 2\n\n\ndef find():\n    return LIMIT\n\n\ndef drop():\n    return 0\n",
        ),
    ] {
        std::fs::write(root.join(rel), text).unwrap();
    }
    for i in 0..more {
        std::fs::write(
            root.join(format!("src/web/page_{i}.py")),
            format!("from . import forms\n\n\ndef page_{i}():\n    return forms.form()\n"),
        )
        .unwrap();
        std::fs::write(
            root.join(format!("src/data/table_{i}.py")),
            format!("from . import users\n\n\ndef table_{i}():\n    return users.find()\n"),
        )
        .unwrap();
    }
    index_again(&mut app);
    app
}

/// Scan the project again and index it, its imports resolved.
fn index_again(app: &mut App) {
    let root = app.proj.project.as_ref().unwrap().root.clone();
    scan_synchronously(app, root.clone());
    let files = app.proj.project.as_ref().unwrap().files.clone();
    let indexed = app.update(Message::Watch(WatchMsg::SymbolIndexDone {
        stamp: app.stamp(),
        indexed: index::build_indexed(&root, files),
    }));
    settle_imports(app, indexed);
}

/// The level shown and how far the reader is along it.
fn shown(app: &App) -> (Arc<Map>, Reading) {
    let map = app.proj.road.map.clone().expect("a level");
    let reading = app.road_reading().expect("a reading of it");
    (map, reading)
}

/// The stop named `name` on the level shown.
fn stop(app: &App, name: &str) -> usize {
    let map = app.proj.road.map.as_ref().expect("a level");
    map.stops
        .iter()
        .position(|s| s.name == name)
        .unwrap_or_else(|| panic!("no {name} in {map:?}"))
}

/// Tick, or untick, the symbol `symbol` of `rel` as the outline does.
fn tick(app: &mut App, rel: &str, symbol: &str) {
    let _ = app.update(Message::Reading(ReadingMsg::NoteToggleUnderstood {
        rel: rel.into(),
        symbol: symbol.into(),
    }));
}

/// Tick everything read through in the file `rel`.
fn tick_file(app: &mut App, rel: &str) {
    let outline = app.project_outline();
    let file = outline
        .files
        .iter()
        .find(|f| f.rel == rel)
        .unwrap_or_else(|| panic!("no {rel} in the outline"));
    for symbol in file.symbols.iter().filter(|s| s.read_through) {
        tick(app, rel, &symbol.key);
    }
}

/// Shown, the page covers the code with the project's parts as stops: what
/// uses leads to what it uses, each stop counts what is read through in
/// it, and nothing read, reading starts at the top with the rest ahead.
/// Another page put up puts it away.
#[test]
fn the_page_shows_the_parts_as_stops_to_read() {
    let mut app = two_big_packages("road-page-parts");
    let _ = app.update(Message::Overview(OverviewMsg::Show));
    let _ = app.update(Message::Road(RoadMsg::Show));
    assert!(app.proj.road.showing);
    assert!(!app.proj.overview.showing, "it covers the overview");
    assert!(matches!(ui::pane_cover(&app), Some(ui::PaneCover::Roadmap)));
    let (map, reading) = shown(&app);
    assert_eq!(app.proj.road.trail.len(), 1);
    let (web, data) = (stop(&app, "web"), stop(&app, "data"));
    assert!(
        map.roads.iter().any(|e| e.from == web && e.to == data),
        "web leads to data: {map:?}"
    );
    assert_eq!(map.stops[web].total, 9, "show, index, form, six pages");
    assert_eq!(
        map.stops[data].total, 9,
        "load, find, drop, six tables: not LIMIT"
    );
    assert_eq!(map.stops[web].kind, Kind::Part);
    assert_eq!(map.order.first(), Some(&web));
    assert_eq!(reading.state[web], State::Open);
    assert_eq!(reading.state[data], State::Ahead);
    assert_eq!(reading.next, Some(web));
    assert_eq!(reading.ticked(&map), (0, 18));

    // The architecture page and it put each other away.
    let _ = app.update(Message::Arch(ArchMsg::Show));
    assert!(app.proj.arch.showing && !app.proj.road.showing);
    let _ = app.update(Message::Road(RoadMsg::Show));
    assert!(app.proj.road.showing && !app.proj.arch.showing);
    let _ = app.update(Message::Road(RoadMsg::Close));
    assert!(!app.proj.road.showing);
    assert!(!app.zooms_road_page());
}

/// A project of a few files shows the files themselves, each a stop, in
/// place of the two packages that hold them: what uses leads to what it
/// uses across the packages, a file with nothing to read through is no
/// stop, and a click goes straight into a file's symbols.
#[test]
fn a_small_projects_files_are_its_stops() {
    let mut app = two_packages("road-page-small");
    let _ = app.update(Message::Road(RoadMsg::Show));
    let (map, reading) = shown(&app);
    let mut names: Vec<&str> = map.stops.iter().map(|s| s.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["forms.py", "orders.py", "users.py", "views.py"]);
    assert!(map.stops.iter().all(|s| s.kind == Kind::File));
    let at = |name: &str| stop(&app, name);
    let (views, forms, orders, users) = (
        at("views.py"),
        at("forms.py"),
        at("orders.py"),
        at("users.py"),
    );
    let road = |from: usize, to: usize| map.roads.iter().any(|e| e.from == from && e.to == to);
    assert!(road(views, orders) && road(views, forms), "{map:?}");
    assert!(road(orders, users) && road(forms, users), "{map:?}");
    assert_eq!(map.rows.len(), 3, "views, what it uses, what they use");
    assert_eq!(map.order.first(), Some(&views));
    assert_eq!(reading.next, Some(views));
    assert_eq!(reading.ticked(&map), (0, 6));

    let _ = app.update(Message::Road(RoadMsg::Enter(views)));
    assert_eq!(app.proj.road.trail.len(), 2);
    let (map, _) = shown(&app);
    let names: Vec<&str> = map.stops.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["show", "index"]);
    let _ = app.update(Message::Road(RoadMsg::Up(0)));
    assert!(app.proj.road.path.is_empty());
    assert_eq!(shown(&app).0.stops.len(), 4);
}

/// What is ticked as understood — in the outline, the Progress view, or
/// on the page itself — is what the map counts: a stop begun opens the
/// way past it, one read through is read, and the next stop moves on.
#[test]
fn what_is_ticked_is_what_the_map_counts() {
    let mut app = two_big_packages("road-page-ticks");
    let _ = app.update(Message::Road(RoadMsg::Show));
    let (web, data) = (stop(&app, "web"), stop(&app, "data"));
    let rev = app.proj.road.map_rev;

    // One of web's nine ticked: begun, and the way to data open.
    tick(&mut app, "src/web/views.py", "show");
    let (map, reading) = shown(&app);
    assert_eq!(reading.done[web], 1);
    assert_eq!(reading.state[web], State::Started);
    assert_eq!(reading.state[data], State::Open);
    assert_eq!(reading.next, Some(web), "what is begun is finished first");
    assert_eq!(reading.ticked(&map), (1, 18));
    assert_eq!(
        app.proj.road.map_rev, rev,
        "the map is the same one: only how far the reader is changed"
    );

    // All of web: read, and data is next.
    tick(&mut app, "src/web/views.py", "index");
    tick_file(&mut app, "src/web/forms.py");
    for i in 0..6 {
        tick_file(&mut app, &format!("src/web/page_{i}.py"));
    }
    let (_, reading) = shown(&app);
    assert_eq!(reading.done[web], 9);
    assert_eq!(reading.state[web], State::Read);
    assert_eq!(reading.next, Some(data));

    // A tick taken off: no longer read.
    tick(&mut app, "src/web/forms.py", "form");
    let (_, reading) = shown(&app);
    assert_eq!(reading.state[web], State::Started);
    assert_eq!(reading.next, Some(web));
}

/// A click goes into a stop: a part's files, then a file's own symbols,
/// each a stop ticked from the page; the trail grows, Back and the trail
/// lead out a level at a time.
#[test]
fn a_stop_is_gone_into_down_to_a_files_symbols() {
    let mut app = two_big_packages("road-page-levels");
    let _ = app.update(Message::Road(RoadMsg::Show));
    let data = stop(&app, "data");
    let _ = app.update(Message::Road(RoadMsg::Point(Some(data))));
    assert_eq!(app.proj.road.pointed, Some(data));

    // Into data: its files, orders and the tables using users.
    let _ = app.update(Message::Road(RoadMsg::Enter(data)));
    assert_eq!(app.proj.road.path.len(), 1);
    assert_eq!(app.proj.road.trail.len(), 2);
    assert_eq!(app.proj.road.pointed, None, "a new level points at nothing");
    let (map, reading) = shown(&app);
    let (orders, users) = (stop(&app, "orders.py"), stop(&app, "users.py"));
    assert!(map.stops.iter().all(|s| s.kind == Kind::File), "{map:?}");
    assert!(
        map.roads.iter().any(|e| e.from == orders && e.to == users),
        "{map:?}"
    );
    assert_eq!((map.stops[orders].total, map.stops[users].total), (1, 2));
    assert_eq!(reading.next, Some(orders));

    // Into users.py: find and drop, and not the constant beside them.
    let _ = app.update(Message::Road(RoadMsg::Enter(users)));
    assert_eq!(app.proj.road.trail.len(), 3);
    assert_eq!(
        app.proj.road.trail.last().map(String::as_str),
        Some("users.py")
    );
    assert!(matches!(
        app.proj.road.path.last(),
        Some(Step::File(rel)) if rel == "src/data/users.py"
    ));
    let (map, reading) = shown(&app);
    let names: Vec<&str> = map.stops.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["find", "drop"]);
    assert!(map.stops.iter().all(|s| s.kind == Kind::Symbol));
    assert_eq!(reading.state, [State::Open, State::Open]);

    // Ticked from the page: the note is the outline's own.
    let find = stop(&app, "find");
    let _ = app.update(Message::Road(RoadMsg::Tick(find)));
    assert!(
        notes::find(&app.proj.notes, "src/data/users.py", "find").is_some_and(|n| n.understood)
    );
    let (_, reading) = shown(&app);
    assert_eq!(reading.state[find], State::Read);
    assert_eq!(reading.next, Some(stop(&app, "drop")));
    // Its code opens at its own line; a symbol has no level of its own.
    assert_eq!(
        app.road_opens_at(find),
        Some(("src/data/users.py".to_string(), Some(4)))
    );
    let _ = app.update(Message::Road(RoadMsg::Enter(find)));
    assert_eq!(app.proj.road.trail.len(), 3, "nowhere to go into");

    // Back, a level at a time; then by the trail to the whole project.
    let _ = app.update(Message::Reading(ReadingMsg::GoBack));
    assert_eq!(app.proj.road.trail.len(), 2);
    let (_, reading) = shown(&app);
    assert_eq!(reading.done[stop(&app, "users.py")], 1);
    let _ = app.update(Message::Road(RoadMsg::Up(0)));
    assert!(app.proj.road.path.is_empty());
    let (_, reading) = shown(&app);
    assert_eq!(reading.done[stop(&app, "data")], 1);
}

/// A stop's code opens where reading it goes on: the first of what is
/// read through in it that is not ticked. Opening it leaves the page for
/// the code.
#[test]
fn a_stops_code_opens_at_what_is_not_read() {
    let mut app = two_big_packages("road-page-open");
    let _ = app.update(Message::Road(RoadMsg::Show));
    let data = stop(&app, "data");
    let first = app.road_opens_at(data).expect("somewhere to open");
    let key = {
        let outline = app.project_outline();
        let file = outline.files.iter().find(|f| f.rel == first.0).unwrap();
        let symbol = file
            .symbols
            .iter()
            .find(|s| Some(s.line) == first.1)
            .unwrap();
        symbol.key.clone()
    };
    tick(&mut app, &first.0, &key);
    let second = app.road_opens_at(data).expect("somewhere to open");
    assert_ne!(first, second, "past what is ticked");
    assert!(second.1.is_some());

    let _ = app.update(Message::Road(RoadMsg::Open(data)));
    assert!(!app.proj.road.showing, "the code is what is shown");
}

/// The level shown follows the project: a function written into a file
/// and indexed is counted, with no press of anything.
#[test]
fn the_map_follows_the_project_as_it_changes() {
    let mut app = two_big_packages("road-page-follows");
    let _ = app.update(Message::Road(RoadMsg::Show));
    let data = stop(&app, "data");
    assert_eq!(shown(&app).0.stops[data].total, 9);
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let users = root.join("src/data/users.py");
    let mut text = std::fs::read_to_string(&users).unwrap();
    text.push_str("\n\ndef count():\n    return 3\n");
    std::fs::write(&users, text).unwrap();
    let changed = app.on_files_changed(vec![users]);
    settle(&mut app, changed);
    let data = stop(&app, "data");
    assert_eq!(shown(&app).0.stops[data].total, 10);
}

/// A card says what its file is for once the file is explained, the page
/// shown the while and nothing pressed: the map follows the explanations
/// as it follows the code. It kept saying where the file is.
#[test]
fn a_card_says_what_its_file_is_for_once_it_is_explained() {
    let mut app = two_packages("road-page-explained");
    let _ = app.update(Message::Road(RoadMsg::Show));
    let users = stop(&app, "users.py");
    assert_eq!(shown(&app).0.stops[users].about, None);
    let root = app.proj.project.as_ref().unwrap().root.clone();
    app.explain_cache_mut().insert(
        clew_core::explain::Node::File(root.join("src/data/users.py")),
        clew_core::explain::Cached {
            calls: Vec::new(),
            summary: "Finds a `user` by id.".into(),
            prompt_hash: 1,
            detail: None,
            basis: None,
            language: None,
        },
    );
    // Anything at all happening: the map is looked at again.
    let _ = app.update(Message::Road(RoadMsg::Point(None)));
    let users = stop(&app, "users.py");
    assert_eq!(
        shown(&app).0.stops[users].about.as_deref(),
        Some("Finds a user by id."),
        "in plain words"
    );
}

/// A part gone into holds its files as the part holds them now: one
/// written into it while its level is shown is a stop of it, with no
/// going out and in again. The level kept the files it was gone into
/// with.
#[test]
fn a_file_added_to_a_part_gone_into_is_a_stop_of_it() {
    let mut app = two_big_packages("road-page-added");
    let _ = app.update(Message::Road(RoadMsg::Show));
    let data = stop(&app, "data");
    let _ = app.update(Message::Road(RoadMsg::Enter(data)));
    let before = shown(&app).0.stops.len();
    assert!(
        !shown(&app).0.stops.iter().any(|s| s.name == "audit.py"),
        "not written"
    );
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let audit = root.join("src/data/audit.py");
    std::fs::write(
        &audit,
        "from . import users\n\n\ndef audit():\n    return users.find()\n",
    )
    .unwrap();
    // As the watcher has it: the tree scanned again, the file read.
    let (result, report) = fs_scan::scan_with_report(root.clone());
    let swapped = app.update(Message::Project(ProjectMsg::TreeUpdated {
        stamp: app.stamp(),
        seq: 0,
        result,
        report,
    }));
    settle_imports(&mut app, swapped);
    let (read, _) = watched(&mut app, vec![audit.clone()]);
    assert!(!read.is_empty(), "the new file is read");
    assert!(app.proj.symbol_index_by_file.contains_key(&audit));
    let _ = app.update(Message::Road(RoadMsg::Point(None)));
    assert_eq!(app.proj.road.path.len(), 1, "still inside data");
    let (map, _) = shown(&app);
    assert_eq!(map.stops.len(), before + 1, "{map:?}");
    let (audit, users) = (stop(&app, "audit.py"), stop(&app, "users.py"));
    assert!(
        map.roads.iter().any(|e| e.from == audit && e.to == users),
        "{map:?}"
    );
}

/// The zoom keys zoom the map while the page is shown, a level opening
/// fitted to its frame again.
#[test]
fn the_zoom_is_the_maps_while_the_page_is_shown() {
    let mut app = two_big_packages("road-page-zoom");
    let _ = app.update(Message::Road(RoadMsg::Show));
    assert!(app.zooms_road_page());
    assert!(app.proj.road.zoom.fit);
    let _ = app.update(Message::Road(RoadMsg::Zoom {
        zoom: 2.0,
        about: None,
    }));
    assert_eq!(app.proj.road.zoom.zoom, 2.0);
    assert!(!app.proj.road.zoom.fit);
    let _ = app.update(Message::Road(RoadMsg::ZoomBy {
        factor: 100.0,
        about: None,
    }));
    assert_eq!(app.proj.road.zoom.zoom, ui::ARCH_MAX_ZOOM);
    let data = stop(&app, "data");
    let _ = app.update(Message::Road(RoadMsg::Enter(data)));
    assert!(app.proj.road.zoom.fit, "a level opens fitted to its frame");
}

/// The model's answer to the planning asked for last, for the level
/// `key`, landed.
fn planned(app: &mut App, key: &str, result: Result<String, String>) {
    let stamp = app.stamp();
    let seq = app.proj.road.seq;
    let _ = app.update(Message::Road(RoadMsg::Planned {
        stamp,
        seq,
        key: key.into(),
        hash: incremental::content_hash(b"prompt"),
        result,
    }));
}

/// The route the model plans across a level is what the level is read
/// by: its stages in the panel's order, its first stop the next to read
/// though every road leads to it, each stop with how much it matters and
/// why — kept for the next run. An answer to an older ask is dropped,
/// and one that plans nothing is a failure the page says, the route
/// there was left as it is.
#[test]
fn a_route_planned_is_what_the_level_is_read_by() {
    let mut app = two_packages("road-page-planned");
    let _ = app.update(Message::Road(RoadMsg::Show));
    let (map, reading) = shown(&app);
    assert!(map.stages.is_empty(), "read as the roads lead");
    let (views, forms, orders, users) = (
        stop(&app, "views.py"),
        stop(&app, "forms.py"),
        stop(&app, "orders.py"),
        stop(&app, "users.py"),
    );
    assert_eq!(reading.next, Some(views), "from where the roads start");
    let key = app.proj.road.key();
    assert_eq!(key, "system");
    // What everything uses first, as a teacher would.
    let answer = format!(
        r#"{{"stages": [
            {{"name": "The data", "stops": [
                {{"stop": {}, "weight": "key", "why": "Every request ends in a lookup here."}},
                {{"stop": {}, "weight": "normal", "why": "Orders are loaded through users."}}]}},
            {{"name": "The pages", "stops": [
                {{"stop": {}, "weight": "normal", "why": "Where a request comes in."}},
                {{"stop": {}, "weight": "skim", "why": "One thin form."}}]}}]}}"#,
        users + 1,
        orders + 1,
        views + 1,
        forms + 1,
    );

    // An answer to an older ask: dropped.
    app.proj.road.seq = 2;
    app.proj.road.planning = Some((key.clone(), map.clone()));
    let stamp = app.stamp();
    let _ = app.update(Message::Road(RoadMsg::Planned {
        stamp,
        seq: 1,
        key: key.clone(),
        hash: 0,
        result: Ok(answer.clone()),
    }));
    assert!(!app.proj.road.planned_here());
    assert!(app.proj.road.planning_here(), "still asked for");

    planned(&mut app, &key, Ok(answer));
    assert!(app.proj.road.planned_here());
    assert!(!app.proj.road.planning_here());
    let (map, reading) = shown(&app);
    let stages: Vec<(&str, Vec<&str>)> = map
        .stages
        .iter()
        .map(|s| {
            (
                s.name.as_str(),
                s.stops
                    .iter()
                    .map(|&n| map.stops[n].name.as_str())
                    .collect(),
            )
        })
        .collect();
    assert_eq!(
        stages,
        vec![
            ("The data", vec!["users.py", "orders.py"]),
            ("The pages", vec!["views.py", "forms.py"]),
        ]
    );
    let users = stop(&app, "users.py");
    assert_eq!(reading.next, Some(users), "the route's first");
    assert_eq!(reading.state[users], State::Open, "its way is open");
    assert_eq!(map.stops[users].weight, Weight::Key);
    assert_eq!(
        map.stops[users].why.as_deref(),
        Some("Every request ends in a lookup here.")
    );
    assert_eq!(map.stops[stop(&app, "forms.py")].weight, Weight::Skim);
    // The map is drawn along the route: users, read first, leads to
    // orders, which uses it.
    let orders = stop(&app, "orders.py");
    assert!(
        map.roads.iter().any(|e| e.from == users && e.to == orders),
        "{:?}",
        map.roads
    );
    assert!(!map.roads.iter().any(|e| e.to == users), "{:?}", map.roads);
    let derived = app.proj.derived_dir.clone().expect("a derived dir");
    assert!(
        levels::load::<roadplan::Route>(&derived)
            .unwrap()
            .contains_key(&key),
        "kept for the next run"
    );
    // The route goes on where it was left: users read, orders next.
    tick_file(&mut app, "src/data/users.py");
    assert_eq!(shown(&app).1.next, Some(orders));

    // An answer that plans nothing: a failure, the route there was kept.
    app.proj.road.seq += 1;
    app.proj.road.planning = Some((key.clone(), map.clone()));
    planned(&mut app, &key, Ok(r#"{"stages": []}"#.into()));
    assert!(app.proj.road.failed_here().is_some());
    assert_eq!(shown(&app).0.stages.len(), 2, "what was planned stays");
}

/// Once the project is explained — and a key is set — the route across a
/// level opened is planned unasked, once: a level at a time, the one
/// opened while another was planned in its turn. Not explained, planned
/// already, or failed, it waits for its mark; and a level of one stop has
/// no route to plan.
#[test]
fn a_route_is_planned_unasked_once_the_project_is_explained() {
    let mut app = two_packages("road-page-auto");
    app.llm_available = true;
    app.llm_config_cache = Some(Some(unreachable_llm()));
    let _ = app.update(Message::Road(RoadMsg::Show));
    assert!(
        app.proj.road.planning.is_none(),
        "not explained: not planned"
    );
    assert!(app.road_can_be_planned());

    let root = app.proj.project.as_ref().unwrap().root.clone();
    app.explain_cache_mut().insert(
        explain::Node::File(root.join("src/data/users.py")),
        explain::Cached {
            calls: Vec::new(),
            summary: "Finds users.".into(),
            prompt_hash: 1,
            detail: None,
            basis: None,
            language: None,
        },
    );
    // The first of an Explain All's explanations: planned at its end.
    app.proj.explain.running = true;
    let _ = app.update(Message::Road(RoadMsg::Close));
    let _ = app.update(Message::Road(RoadMsg::Show));
    assert!(app.proj.road.planning.is_none(), "one explanation in");
    app.proj.explain.running = false;
    let _ = app.update(Message::Road(RoadMsg::Close));
    let _ = app.update(Message::Road(RoadMsg::Show));
    assert!(app.proj.road.planning_here(), "explained: planned unasked");
    let system = app.proj.road.key();

    // Gone in while the whole is planned: this level waits its turn.
    let users = stop(&app, "users.py");
    let _ = app.update(Message::Road(RoadMsg::Enter(users)));
    let inside = app.proj.road.key();
    assert_ne!(inside, system, "inside users.py");
    assert!(!app.proj.road.planning_here(), "one level at a time");
    let one = format!(
        r#"{{"stages": [{{"name": "All", "stops": [{{"stop": {}}}]}}]}}"#,
        1
    );
    planned(&mut app, &system, Ok(one));
    assert!(app.proj.road.planning_here(), "then the level shown");

    // It failed: not tried again unasked.
    planned(&mut app, &inside, Err("rate limited".into()));
    assert!(app.proj.road.planning.is_none());
    assert!(app.proj.road.failed_here().is_some());
    let _ = app.update(Message::Road(RoadMsg::Point(None)));
    assert!(
        app.proj.road.planning.is_none(),
        "failed: its mark tries again"
    );
    // Pressed, it does.
    let _ = app.update(Message::Road(RoadMsg::Plan));
    assert!(app.proj.road.planning_here());
    assert!(app.proj.road.failed_here().is_none());
    planned(&mut app, &inside, Err("rate limited".into()));

    // Planned already: not again.
    let _ = app.update(Message::Road(RoadMsg::Up(0)));
    assert_eq!(app.proj.road.key(), system);
    assert!(app.proj.road.planning.is_none(), "planned once");
    assert!(app.proj.road.planned_here());

    // A route kept that names none of the level's stops — planned when
    // the level was of other files — is no route for it: planned anew.
    let (map, _) = shown(&app);
    let mut gone = map.stops[0].clone();
    gone.rel = "src/gone.py".into();
    let other = Map::new("then".into(), vec![gone], Vec::new(), &[]);
    app.proj.road.seq += 1;
    app.proj.road.planning = Some((system.clone(), Arc::new(other)));
    planned(
        &mut app,
        &system,
        Ok(r#"{"stages": [{"name": "Then", "stops": [{"stop": 1}]}]}"#.into()),
    );
    assert!(shown(&app).0.stages.is_empty(), "it leads nowhere here");
    assert!(
        app.proj.road.planning_here(),
        "so the level is planned anew"
    );
}

/// Where the routes kept are a later clew's, none is planned unasked: it
/// could not be kept, and would be paid for at every run. The status line
/// says why. Asked for, it is planned, for this run, and the file is left as
/// it was.
#[test]
fn a_route_is_not_planned_unasked_where_it_cannot_be_kept() {
    let mut app = two_packages("road-page-unkept");
    app.llm_available = true;
    app.llm_config_cache = Some(Some(unreachable_llm()));
    let root = app.proj.project.as_ref().unwrap().root.clone();
    app.explain_cache_mut().insert(
        explain::Node::File(root.join("src/data/users.py")),
        explain::Cached {
            calls: Vec::new(),
            summary: "Finds users.".into(),
            prompt_hash: 1,
            detail: None,
            basis: None,
            language: None,
        },
    );
    let derived = app.proj.derived_dir.clone().expect("a derived dir");
    let store = derived.join("roadmap.json");
    let later = r#"{"format":2,"roads":[]}"#;
    std::fs::write(&store, later).unwrap();
    let _ = app.update(Message::Road(RoadMsg::Show));
    assert!(app.proj.road.planning.is_none(), "it could not be kept");
    assert!(
        app.status
            .contains("from a newer Clew and was left as is (roadmap.json)"),
        "{}",
        app.status
    );

    let _ = app.update(Message::Road(RoadMsg::Plan));
    assert!(app.proj.road.planning_here(), "asked for");
    let key = app.proj.road.key();
    let one = r#"{"stages": [{"name": "All", "stops": [{"stop": 1}]}]}"#;
    planned(&mut app, &key, Ok(one.into()));
    assert!(app.proj.road.planned_here(), "for this run");
    assert!(app.status.contains("couldn't be saved"), "{}", app.status);
    assert_eq!(std::fs::read_to_string(&store).unwrap(), later);
}

/// What the architecture page had written that a level turns on is what
/// the roadmap marks key on it, whatever its route made of the parts:
/// one page's word for it is the other's. Written before the model was
/// asked, the route's own marks stand.
#[test]
fn the_parts_a_level_turns_on_are_the_architectures() {
    let mut app = two_big_packages("road-page-turns-on");
    let _ = app.update(Message::Road(RoadMsg::Show));
    let (map, _) = shown(&app);
    let (web, data) = (stop(&app, "web"), stop(&app, "data"));
    assert_eq!(
        map.stops[data].kind,
        Kind::Part,
        "the packages are the stops"
    );
    let key = app.proj.road.key();
    // The route marks web key, and data one to skim.
    let answer = format!(
        r#"{{"stages": [{{"name": "All", "stops": [
            {{"stop": {}, "weight": "key", "why": "Where a request comes in."}},
            {{"stop": {}, "weight": "skim", "why": "Lookups."}}]}}]}}"#,
        web + 1,
        data + 1,
    );
    app.proj.road.seq += 1;
    app.proj.road.planning = Some((key.clone(), map));
    planned(&mut app, &key, Ok(answer));
    let (map, _) = shown(&app);
    assert_eq!(map.stops[web].weight, Weight::Key, "the route's own mark");
    assert_eq!(map.stops[data].weight, Weight::Skim);

    // The architecture page has it written that the level turns on data.
    let written = |key: Option<Vec<String>>| crate::archhow::Written {
        how: vec!["Requests come in through web.".into()],
        key,
        ..Default::default()
    };
    let mut levels = std::collections::BTreeMap::new();
    levels.insert(crate::archhow::key(&[]), written(Some(vec!["data".into()])));
    app.proj.arch.written = Some(levels.clone());
    app.keep_road_fresh();
    let (map, _) = shown(&app);
    assert_eq!(map.stops[data].weight, Weight::Key, "as that page says");
    assert_eq!(
        map.stops[web].weight,
        Weight::Normal,
        "and only what it says"
    );
    assert_eq!(
        map.stops[data].why.as_deref(),
        Some("Lookups."),
        "the route's reasons are the route's"
    );

    // Written before the model was asked which: the route's marks stand.
    levels.insert(crate::archhow::key(&[]), written(None));
    app.proj.arch.written = Some(levels);
    app.keep_road_fresh();
    let (map, _) = shown(&app);
    assert_eq!(map.stops[web].weight, Weight::Key);
    assert_eq!(map.stops[data].weight, Weight::Skim);
}
