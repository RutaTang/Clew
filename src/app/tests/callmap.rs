//! The Call Graph's map: functions and who calls whom, which of them a
//! large project draws, and its calls checked with the language servers
//! without being asked.

use super::*;

/// A shop of two files: `main` builds a cart and totals it, the total
/// prices and taxes — and one function nothing calls, which calls nothing.
const SHOP: &[(&str, &str)] = &[
    (
        "src/cart.rs",
        "pub struct Cart;\n\nimpl Cart {\n    pub fn new() -> Cart {\n        Cart\n    }\n\n    \
         pub fn total(&self) -> u32 {\n        price() + tax()\n    }\n}\n\nfn price() -> u32 {\n    \
         1\n}\n\nfn tax() -> u32 {\n    2\n}\n\nfn lonely() {}\n",
    ),
    (
        "src/main.rs",
        "mod cart;\nuse cart::Cart;\n\nfn main() {\n    let cart = Cart::new();\n    \
         cart.total();\n}\n",
    ),
];

/// The Call Graph open on `files`, built and laid out.
fn call_map(tag: &str, files: &[(&str, &str)]) -> (App, PathBuf) {
    let (mut app, root) = calls_project(tag, files, true);
    app.graph_mode = true;
    let opened = app.update(Message::Graph(GraphMsg::OpenOverlay(Overlay::ProjectCalls)));
    settle_graphs(&mut app, opened);
    (app, root)
}

/// The Call Graph draws functions, each named as it is called from outside
/// its owner, an arrow from each to what it calls. It drew the files — an
/// arrow where a function of one called one of another — the import map
/// over again, which said of no function who calls it. A function found is
/// itself, and opens where it is defined; one that neither calls nor is
/// called is not on it.
#[test]
fn the_call_graph_draws_functions_and_who_calls_whom() {
    let (mut app, root) = call_map("callmap-functions", SHOP);
    let layout = app.proj.graph_layout.clone().expect("a map");
    let mut names: Vec<&str> = layout.nodes.iter().map(|n| n.label.as_str()).collect();
    names.sort_unstable();
    assert_eq!(
        names,
        ["Cart::new", "Cart::total", "main", "price", "tax"],
        "the functions that call or are called, and no file"
    );
    let at = |name: &str| names_at(&layout, name);
    let calls = |from: &str, to: &str| layout.edges.contains(&(at(from), at(to)));
    assert!(calls("main", "Cart::new") && calls("main", "Cart::total"));
    assert!(calls("Cart::total", "price") && calls("Cart::total", "tax"));
    assert!(
        !calls("price", "Cart::total"),
        "an arrow runs from the caller"
    );
    assert_eq!(layout.total, 5, "all of them drawn");
    // Found by its name, and opened where it is defined.
    let _ = app.update(Message::Graph(GraphMsg::Search("total".into())));
    let pick = app.proj.graph_pick.as_ref().expect("found");
    assert_eq!(pick.label, "Cart::total");
    assert!(matches!(
        pick.open.as_deref(),
        Some(Message::Graph(GraphMsg::OverlayOpenAt { abs, line: 8 })) if *abs == root.join("src/cart.rs")
    ));
    // Said beside the title, a node picked or not: what is drawn, a chip
    // each — and no word of how the calls are known.
    let drawn = crate::ui::calls_drawn(&app).expect("a map of it");
    assert_eq!(
        (
            drawn.functions.as_str(),
            drawn.calls.as_str(),
            drawn.partial
        ),
        ("5 functions", "4 call edges", false)
    );
    app.window_width = 1200.0;
    app.window_height = 800.0;
    let mut sim = iced_test::simulator(crate::ui::project_graph_modal(&app, Overlay::ProjectCalls));
    for said in ["5 functions", "4 call edges"] {
        assert!(sim.find(said).is_ok(), "{said}");
    }
    for unsaid in ["Calls matched by name", "5 functions, 4 call edges"] {
        assert!(sim.find(unsaid).is_err(), "{unsaid}");
    }
}

/// A project opened again has its Call Graph where it was: every function
/// at the same place, its arrows between the same ones. Each opening gave
/// the map its functions in another order, and so another arrangement of a
/// project nothing had changed in.
#[test]
fn the_call_graph_is_arranged_the_same_every_time() {
    let files: Vec<(String, String)> = (0..8)
        .map(|k| {
            let calls = (k + 1) % 8;
            (
                format!("src/part_{k}.rs"),
                format!(
                    "use crate::part_{calls}::low_{calls};\n\npub fn top_{k}() {{\n    low_{k}();\n    \
                     low_{calls}();\n}}\n\npub fn low_{k}() {{}}\n"
                ),
            )
        })
        .chain([(
            "src/lib.rs".to_string(),
            (0..8).map(|k| format!("mod part_{k};\n")).collect(),
        )])
        .collect();
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(rel, text)| (rel.as_str(), text.as_str()))
        .collect();
    let drawn = || {
        let (app, _) = call_map("callmap-same-arrangement", &files);
        let layout = app.proj.graph_layout.clone().expect("a map");
        let nodes: Vec<(String, f32, f32)> = layout
            .nodes
            .iter()
            .map(|n| (n.label.clone(), n.x, n.y))
            .collect();
        (nodes, layout.edges.clone())
    };
    let first = drawn();
    assert_eq!(first.0.len(), 16, "precondition: every function drawn");
    assert_eq!(first.1.len(), 16, "precondition: and every call");
    for again in 1..4 {
        assert_eq!(drawn(), first, "opened again, {again}");
    }
}

/// The Call Graph's list has the map's search: what is typed finds the
/// graph's functions — by the name the map gives them, one the map does
/// not draw among them — each a row of the list, in place of its rankings.
/// It had none: a function was found on the list by reading it.
#[test]
fn the_call_graphs_list_finds_functions() {
    let (mut app, _) = call_map("callmap-list-search", SHOP);
    let _ = app.update(Message::Graph(GraphMsg::OverlayViewToggle));
    assert!(!app.graph_mode, "precondition: the list");
    app.window_width = 1200.0;
    app.window_height = 800.0;
    let graph = app.proj.project_calls.graph.clone();
    let found = |app: &App| -> Vec<String> {
        crate::ui::calls_found(app, &graph)
            .iter()
            .map(|&id| graph.node(id).name.clone())
            .collect()
    };
    assert!(found(&app).is_empty(), "nothing typed, nothing found");
    {
        let mut list =
            iced_test::simulator(crate::ui::project_graph_modal(&app, Overlay::ProjectCalls));
        assert!(list.find("MOST CALLED (UNIQUE NAMES)").is_ok());
    }
    // By its owner, as the map names it; the function nothing calls, which
    // the map leaves out, is found too.
    let _ = app.update(Message::Graph(GraphMsg::Search("cart::".into())));
    assert_eq!(found(&app), ["new", "total"], "as often called: by name");
    let _ = app.update(Message::Graph(GraphMsg::Search("LONE".into())));
    assert_eq!(found(&app), ["lonely"]);
    {
        let mut list =
            iced_test::simulator(crate::ui::project_graph_modal(&app, Overlay::ProjectCalls));
        assert!(list.find("lonely").is_ok());
        assert!(list.find("0 callers").is_ok());
        assert!(
            list.find("MOST CALLED (UNIQUE NAMES)").is_err(),
            "the rankings under what was found"
        );
    }
    let _ = app.update(Message::Graph(GraphMsg::Search("zzz".into())));
    let mut list =
        iced_test::simulator(crate::ui::project_graph_modal(&app, Overlay::ProjectCalls));
    assert!(list.find("No Matches").is_ok());
}

/// The Call Graph's list says how many functions and calls it holds as
/// its map says what it draws: a chip each, beside the title, where the
/// map's are. An accent sentence headed the list — the same counts said
/// another way a click from the map's, in the colour of something to
/// press.
#[test]
fn the_call_graphs_list_counts_in_chips_beside_its_title() {
    use iced_test::selector::Candidate;
    let (mut app, _) = call_map("callmap-list-chips", SHOP);
    app.window_width = 1200.0;
    app.window_height = 700.0;
    let at = |app: &App, want: &'static str| {
        let mut sim = iced_test::Simulator::with_size(
            Default::default(),
            iced::Size::new(1200.0, 700.0),
            crate::ui::project_graph_modal(app, Overlay::ProjectCalls),
        );
        sim.find(move |c: Candidate<'_>| match c {
            Candidate::Text {
                content, bounds, ..
            } if content == want => Some(bounds),
            _ => None,
        })
        .ok()
    };
    let drawn = at(&app, "5 functions").expect("the map's chip");
    let _ = app.update(Message::Graph(GraphMsg::OverlayViewToggle));
    assert!(!app.graph_mode, "precondition: the list");
    // The function nothing calls is listed, and not drawn.
    assert_eq!(
        crate::ui::listed(&app, Overlay::ProjectCalls).expect("a list of it"),
        ["6 functions", "4 call edges"]
    );
    let listed = at(&app, "6 functions").expect("the list's chip");
    assert_eq!(
        (listed.x, listed.y, listed.height),
        (drawn.x, drawn.y, drawn.height),
        "where the map's is"
    );
    assert!(at(&app, "4 call edges").is_some());
    assert!(at(&app, "6 functions, 4 call edges").is_none());
}

/// A function nothing calls says, at its row's end, how many it calls —
/// in words, the word its panel heads them with — and nothing where it
/// calls none. It said "→2", and "→0" on most rows: an arrow to a number,
/// which the reader had to ask the meaning of.
#[test]
fn an_uncalled_function_says_what_it_calls_in_words() {
    let files = [(
        "src/lib.rs",
        "fn leaf() {}\n\nfn one() {}\n\nfn two() {}\n\nfn root() {\n    one();\n    two();\n}\n",
    )];
    let (mut app, _) = call_map("callmap-uncalled-words", &files);
    let _ = app.update(Message::Graph(GraphMsg::OverlayViewToggle));
    assert!(!app.graph_mode, "precondition: the list");
    app.window_width = 1200.0;
    app.window_height = 800.0;
    let mut list =
        iced_test::simulator(crate::ui::project_graph_modal(&app, Overlay::ProjectCalls));
    assert!(list.find("UNCALLED (POSSIBLY DEAD)").is_ok());
    assert!(list.find("root").is_ok());
    assert!(list.find("leaf").is_ok());
    assert!(list.find("calls 2").is_ok());
    for unsaid in ["→2", "→0", "calls 0"] {
        assert!(list.find(unsaid).is_err(), "{unsaid}");
    }
}

/// In a window of a thousand points the map's header keeps its one line,
/// the chips beside its title: the search field gives the room. The chips
/// sent the search and the map's controls to a line of their own.
#[test]
fn the_call_graphs_header_keeps_one_line_in_a_small_window() {
    use iced_test::selector::Candidate;
    let (mut app, _) = call_map("callmap-small-window", SHOP);
    let top_of = |app: &App, width: f32, want: &'static str| {
        let size = iced::Size::new(width, 700.0);
        let mut sim = iced_test::Simulator::with_size(
            Default::default(),
            size,
            crate::ui::project_graph_modal(app, Overlay::ProjectCalls),
        );
        sim.find(move |c: Candidate<'_>| match c {
            Candidate::Text {
                content, bounds, ..
            } if content == want => Some(bounds.y),
            _ => None,
        })
        .unwrap_or_else(|_| panic!("{want} at {width}"))
    };
    for width in [1000.0, 1400.0] {
        app.window_width = width;
        app.window_height = 700.0;
        let (chip, heat) = (
            top_of(&app, width, "5 functions"),
            top_of(&app, width, "Heat"),
        );
        assert!((chip - heat).abs() < 12.0, "{width}: {chip} {heat}");
    }
    // Narrower than they fit in, the controls go under the title — and the
    // chips stay beside it.
    app.window_width = 700.0;
    let (chip, heat) = (
        top_of(&app, 700.0, "5 functions"),
        top_of(&app, 700.0, "Heat"),
    );
    assert!(heat > chip + 12.0, "{chip} {heat}");
}

/// A map that holds a part of the project's functions says of how many.
#[test]
fn a_map_of_a_part_of_the_project_says_of_how_many() {
    let (mut app, _) = call_map("callmap-partial", SHOP);
    app.proj.graph_layout.as_mut().expect("a map").total = 2590;
    let drawn = crate::ui::calls_drawn(&app).expect("a map of it");
    assert_eq!(
        (drawn.functions.as_str(), drawn.partial),
        ("5 of 2,590 functions", true)
    );
}

/// The node of `layout` called `name`.
fn names_at(layout: &crate::graphlayout::Layout, name: &str) -> usize {
    layout
        .nodes
        .iter()
        .position(|n| n.label == name)
        .unwrap_or_else(|| panic!("no {name} on the map"))
}

/// A project of more functions than a map holds is drawn from the top of
/// its largest call tree down, whole and connected, and says of how many.
/// Each of two hundred small programs' `main`s took a place, with three
/// calls between the 160 functions drawn.
#[test]
fn a_large_project_draws_its_largest_call_tree() {
    use crate::graph::projectcalls::{Def, ProjectCallGraph};
    let def = |name: String, file: &str| Def {
        name,
        kind: "function".into(),
        file: PathBuf::from(format!("/p/{file}")),
        line: 1,
    };
    let mut defs: Vec<Def> = Vec::new();
    let mut edges: HashSet<(usize, usize)> = HashSet::new();
    // Two hundred demos, each a `demo` calling its one helper.
    for k in 0..200 {
        defs.push(def(format!("demo_{k}"), "demos.rs"));
        defs.push(def(format!("helper_{k}"), "demos.rs"));
        edges.insert((2 * k, 2 * k + 1));
    }
    // And the program: `run` calls thirty stages, each five steps.
    let run = defs.len();
    defs.push(def("run".into(), "app.rs"));
    for i in 0..30 {
        let stage = defs.len();
        defs.push(def(format!("stage_{i}"), "app.rs"));
        edges.insert((run, stage));
        for j in 0..5 {
            edges.insert((stage, defs.len()));
            defs.push(def(format!("step_{i}_{j}"), "app.rs"));
        }
    }
    let graph = ProjectCallGraph::from_callable_defs(defs, edges);
    let layout =
        crate::app::graph::calls_graph_layout(&graph, Default::default(), &Default::default());
    let most = crate::graphlayout::MAX_LAYOUT_NODES;
    assert_eq!(layout.nodes.len(), most);
    assert_eq!(layout.total, 400 + 181, "of how many");
    let named = |start: &str| {
        layout
            .nodes
            .iter()
            .filter(|n| n.label.starts_with(start))
            .count()
    };
    assert_eq!((named("run"), named("stage_")), (1, 30), "the tree's top");
    assert_eq!(named("step_"), most - 31, "then as far down as it holds");
    assert_eq!(named("demo_") + named("helper_"), 0);
    // Every function drawn but `run` has its caller on the map.
    assert_eq!(layout.edges.len(), most - 1);
}

/// A function picked on the map has a panel over the map's right side:
/// its name, where it is, Open — and who calls it and what it calls, each
/// a row that picks that function in turn and sends the camera to it. A
/// click on the map sends none: the map stays where it is. The row over
/// the map said what the node's label did. Escape puts the panel away
/// before the map; in a window too small for both, the row is what there
/// is.
#[test]
fn a_picked_function_has_a_panel_of_who_calls_it_and_what_it_calls() {
    crate::fonts::load();
    let (mut app, _) = call_map("callmap-panel", SHOP);
    app.window_width = 1200.0;
    app.window_height = 800.0;
    let layout = app.proj.graph_layout.clone().expect("a map");
    let pick = |name: &str| {
        crate::ui::node_pick(&layout, Overlay::ProjectCalls, names_at(&layout, name)).unwrap()
    };
    let size = iced::Size::new(1200.0, 800.0);
    fn dialog(app: &App, size: iced::Size) -> iced_test::Simulator<'_, Message> {
        iced_test::Simulator::with_size(
            Default::default(),
            size,
            crate::ui::project_graph_modal(app, Overlay::ProjectCalls),
        )
    }
    // Nothing picked: no panel.
    assert!(dialog(&app, size).find("CALLS").is_err());
    let rev = app.graph_focus_rev;
    let _ = app.update(Message::Graph(GraphMsg::Picked(Some(pick("Cart::total")))));
    assert_eq!(app.graph_focus_rev, rev, "clicked on the map: it stays");
    let links = crate::ui::node_links(
        &app,
        Overlay::ProjectCalls,
        &layout,
        names_at(&layout, "Cart::total"),
    );
    let names = |list: &[crate::ui::Linked]| -> Vec<String> {
        list.iter().map(|l| l.name.clone()).collect()
    };
    assert_eq!(names(&links.from), ["main"]);
    assert_eq!(names(&links.to), ["price", "tax"]);
    assert!(links.to.iter().all(|l| l.node.is_some()), "all on the map");
    {
        let mut sim = dialog(&app, size);
        for said in [
            "Cart::total",
            "Rust",
            "src/cart.rs:8",
            "Open Code",
            "CALLED BY",
            "CALLS",
            "main",
            "price",
            "tax",
        ] {
            assert!(sim.find(said).is_ok(), "{said} is not in the panel");
        }
        assert!(sim.find("src/cart.rs:13").is_ok(), "where price is");
    }
    // A row picks its function: the panel is its own now.
    let mut sim = dialog(&app, size);
    let _ = sim.click("price");
    let sent: Vec<Message> = sim.into_messages().collect();
    let picked = sent
        .iter()
        .find_map(|m| match m {
            Message::Graph(GraphMsg::GoTo(p)) => Some(p.label.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no pick in {sent:?}"));
    assert_eq!(picked, "price");
    for m in sent {
        let _ = app.update(m);
    }
    assert_eq!(app.graph_focus_rev, rev + 1, "and the camera goes to it");
    {
        let mut sim = dialog(&app, size);
        assert!(sim.find("CALLED BY").is_ok());
        assert!(sim.find("Cart::total").is_ok(), "its caller");
        // What calls nothing has no list of what it calls.
        assert!(sim.find("CALLS").is_err());
    }
    // Escape: the panel, then the map.
    let escape = crate::ui::escape_message(&app).expect("something to put away");
    assert!(matches!(escape, Message::Graph(GraphMsg::Picked(None))));
    let _ = app.update(escape);
    assert!(app.proj.graph_pick.is_none() && app.proj.overlay.is_some());
    assert_eq!(app.graph_focus_rev, rev + 1, "the map stays as it goes");
    let _ = app.update(crate::ui::escape_message(&app).unwrap());
    assert!(app.proj.overlay.is_none());

    // A small window: the row over the map, and no camera sent.
    let (mut app, _) = call_map("callmap-panel-small", SHOP);
    app.window_width = 900.0;
    app.window_height = 700.0;
    let layout = app.proj.graph_layout.clone().expect("a map");
    let rev = app.graph_focus_rev;
    let total = crate::ui::node_pick(
        &layout,
        Overlay::ProjectCalls,
        names_at(&layout, "Cart::total"),
    )
    .unwrap();
    let _ = app.update(Message::Graph(GraphMsg::Picked(Some(total))));
    assert_eq!(app.graph_focus_rev, rev);
    let mut sim = dialog(&app, iced::Size::new(900.0, 700.0));
    assert!(sim.find("Cart::total").is_ok() && sim.find("Open").is_ok());
    assert!(sim.find("CALLED BY").is_err(), "no panel");
    assert!(matches!(
        crate::ui::escape_message(&app),
        Some(Message::Graph(GraphMsg::CloseOverlay))
    ));
}

/// Back and Forward go along the nodes picked on the map, one after
/// another — by a click on the map, or from a row of the panel — as they
/// do along the files read, which are under the dialog and stay where they
/// are: the node before is picked again and the camera goes to it. A node
/// picked after going back drops the ones ahead; the map put away, there
/// is nowhere to go back to. The panel has the two at its head, always:
/// each pressed only with somewhere to go.
#[test]
fn back_and_forward_go_along_the_nodes_picked() {
    crate::fonts::load();
    let (mut app, _) = call_map("callmap-trail", SHOP);
    app.window_width = 1200.0;
    app.window_height = 800.0;
    let layout = app.proj.graph_layout.clone().expect("a map");
    let pick = |name: &str| {
        crate::ui::node_pick(&layout, Overlay::ProjectCalls, names_at(&layout, name)).unwrap()
    };
    let shown = |app: &App| app.proj.graph_pick.as_ref().map(|p| p.label.clone());
    let ways = |app: &App| (app.can_go_back(), app.can_go_forward());
    let back = || Message::Reading(ReadingMsg::GoBack);
    let forward = || Message::Reading(ReadingMsg::GoForward);
    // What the panel's head offers: Back and Forward, with somewhere to go.
    let offered = |app: &App| -> Vec<String> {
        crate::ui::heard::gather_of(|| crate::ui::project_graph_modal(app, Overlay::ProjectCalls))
            .into_iter()
            .filter(|t| {
                matches!(
                    t.message,
                    Message::Reading(ReadingMsg::GoBack | ReadingMsg::GoForward)
                )
            })
            .map(|t| t.title)
            .collect()
    };
    let trail = |app: &App| (app.proj.history.can_back(), app.proj.history.can_forward());
    let files = trail(&app);
    // How much the dialog draws: of one node, as much whichever of the
    // arrows at its panel's head leads somewhere.
    let drawn = |app: &App| {
        fn count(tree: &iced::advanced::widget::Tree) -> usize {
            1 + tree.children.iter().map(count).sum::<usize>()
        }
        count(&iced::advanced::widget::Tree::new(
            crate::ui::project_graph_modal(app, Overlay::ProjectCalls),
        ))
    };

    assert_eq!(ways(&app), (false, false), "nothing picked yet");
    let _ = app.update(Message::Graph(GraphMsg::Picked(Some(pick("main")))));
    assert_eq!(ways(&app), (false, false), "the first node");
    assert!(offered(&app).is_empty(), "{:?}", offered(&app));
    let main_alone = drawn(&app);
    let _ = app.update(Message::Graph(GraphMsg::GoTo(pick("Cart::total"))));
    let _ = app.update(Message::Graph(GraphMsg::GoTo(pick("price"))));
    // Picked again where it is: no stop of its own.
    let _ = app.update(Message::Graph(GraphMsg::Picked(Some(pick("price")))));
    assert_eq!(ways(&app), (true, false));
    assert_eq!(offered(&app), ["Back"]);

    let rev = app.graph_focus_rev;
    let _ = app.update(back());
    assert_eq!(shown(&app).as_deref(), Some("Cart::total"));
    assert_eq!(app.graph_focus_rev, rev + 1, "and the camera goes to it");
    assert_eq!(ways(&app), (true, true));
    assert_eq!(offered(&app), ["Back", "Forward"]);
    // By its key, as the top bar's arrows are.
    let _ = app
        .run_command_action(crate::keymap::Action::GoBack)
        .expect("Back is taken");
    assert_eq!(shown(&app).as_deref(), Some("main"));
    assert_eq!(ways(&app), (false, true));
    // An arrow with nowhere to go is not pressed, and is there all the
    // same: the first node had the two, and has them now with Forward to
    // press. Left out, the other stood alone at the panel's head.
    assert_eq!(offered(&app), ["Forward"]);
    assert_eq!(drawn(&app), main_alone);
    // No further back: it stays, and the camera with it.
    let rev = app.graph_focus_rev;
    let _ = app.update(back());
    assert_eq!(shown(&app).as_deref(), Some("main"));
    assert_eq!(app.graph_focus_rev, rev);
    let _ = app.update(forward());
    assert_eq!(shown(&app).as_deref(), Some("Cart::total"));

    // A node picked from here: what was ahead is gone.
    let _ = app.update(Message::Graph(GraphMsg::GoTo(pick("tax"))));
    assert_eq!(ways(&app), (true, false));
    let _ = app.update(forward());
    assert_eq!(shown(&app).as_deref(), Some("tax"));
    // Its panel put away, the way back is kept.
    let _ = app.update(Message::Graph(GraphMsg::Picked(None)));
    assert_eq!(shown(&app), None);
    let _ = app.update(back());
    assert_eq!(shown(&app).as_deref(), Some("Cart::total"));

    // The files read are under the dialog: none was stepped to.
    assert_eq!(trail(&app), files);

    // The matches a search goes through are one stop: its last.
    let _ = app.update(Message::Graph(GraphMsg::Search("t".into())));
    let first = shown(&app).expect("a match");
    let _ = app.update(Message::Graph(GraphMsg::SearchStep(true)));
    let second = shown(&app).expect("another");
    assert_ne!(first, second);
    let _ = app.update(back());
    assert_eq!(
        shown(&app).as_deref(),
        Some("Cart::total"),
        "back from the search is to the node before it, not its first match"
    );

    // The map put away: nowhere to go back to on the next.
    let _ = app.update(Message::Graph(GraphMsg::CloseOverlay));
    let opened = app.update(Message::Graph(GraphMsg::OpenOverlay(Overlay::ProjectCalls)));
    settle_graphs(&mut app, opened);
    assert_eq!(ways(&app), (false, false));
}

/// A node gone back to is found on the map as it is laid out now: at
/// another place there, it is picked where it is; no longer on it, it is
/// passed over for the one before.
#[test]
fn going_back_finds_the_node_on_the_map_as_it_is_now() {
    let (mut app, _) = call_map("callmap-trail-relaid", SHOP);
    let layout = app.proj.graph_layout.clone().expect("a map");
    let pick = |name: &str| {
        crate::ui::node_pick(&layout, Overlay::ProjectCalls, names_at(&layout, name)).unwrap()
    };
    for name in ["main", "Cart::total", "price", "tax"] {
        let _ = app.update(Message::Graph(GraphMsg::GoTo(pick(name))));
    }
    // Laid out again: its nodes the other way round, `price` gone.
    let mut relaid = layout.clone();
    relaid.nodes.reverse();
    relaid.nodes.retain(|n| n.label != "price");
    relaid.edges.clear();
    relaid.total = relaid.nodes.len();
    app.proj.graph_layout = Some(relaid.clone());
    let _ = app.update(Message::Reading(ReadingMsg::GoBack));
    let now = app.proj.graph_pick.clone().expect("a node");
    assert_eq!(now.label, "Cart::total", "`price` is passed over");
    assert_eq!(
        now.node,
        names_at(&relaid, "Cart::total"),
        "where it is now"
    );
    let _ = app.update(Message::Reading(ReadingMsg::GoBack));
    assert_eq!(app.proj.graph_pick.as_ref().unwrap().label, "main");
    let _ = app.update(Message::Reading(ReadingMsg::GoForward));
    let _ = app.update(Message::Reading(ReadingMsg::GoForward));
    assert_eq!(
        app.proj.graph_pick.as_ref().unwrap().label,
        "tax",
        "and on, past where `price` was"
    );
}

/// The panel says what the function does, under its name, where Explain
/// All has written it — the summary kept under the key the call graph has
/// for the function — as plain words, its code marks gone. Where there is
/// none, or the pass failed at it, nothing stands in its place.
#[test]
fn a_panel_says_what_explain_all_wrote_of_the_function() {
    crate::fonts::load();
    let (mut app, _) = call_map("callmap-about", SHOP);
    app.window_width = 1200.0;
    app.window_height = 800.0;
    let layout = app.proj.graph_layout.clone().expect("a map");
    let at = names_at(&layout, "Cart::total");
    let pick = crate::ui::node_pick(&layout, Overlay::ProjectCalls, at).unwrap();
    let _ = app.update(Message::Graph(GraphMsg::Picked(Some(pick))));
    let key = crate::ui::node_links(&app, Overlay::ProjectCalls, &layout, at)
        .explained
        .expect("a function is explained as one");
    match &key {
        explain::Node::Function {
            file,
            name,
            ordinal,
        } => {
            assert!(file.ends_with("src/cart.rs"), "{file:?}");
            assert_eq!((name.as_str(), *ordinal), ("total", 0));
        }
        other => panic!("{other:?}"),
    }
    fn says(app: &App, words: &str) -> bool {
        iced_test::Simulator::with_size(
            Default::default(),
            iced::Size::new(1200.0, 800.0),
            crate::ui::project_graph_modal(app, Overlay::ProjectCalls),
        )
        .find(words)
        .is_ok()
    }
    let cached = |summary: &str| explain::Cached {
        calls: Vec::new(),
        summary: summary.into(),
        prompt_hash: 1,
        detail: None,
        basis: None,
        language: None,
    };
    let about = "Adds the price and the tax of the cart.";
    assert!(!says(&app, about), "nothing explained yet");
    app.explain_cache_mut().insert(
        key.clone(),
        cached("Adds the `price` and the `tax` of the cart."),
    );
    assert!(says(&app, about), "what it does, in plain words");
    assert!(says(&app, "CALLS"), "over what it is linked with");
    // A pass that failed at it left no description.
    let failed = format!("{} — timed out)", explain::FAILED_SUMMARY_PREFIX);
    app.explain_cache_mut().insert(key, cached(&failed));
    assert!(!says(&app, &failed));
    assert!(says(&app, "CALLS"));
}

/// Under a row of the panel, why that call is made, where Explain All has
/// said: the caller's reason, kept with the caller's summary — so the one
/// clause stands under the callee in what the caller calls, and under the
/// caller in what calls the callee. A call it gave no reason for has its
/// row as it was.
#[test]
fn a_panel_says_why_a_call_is_made() {
    crate::fonts::load();
    let (mut app, _) = call_map("callmap-why", SHOP);
    app.window_width = 1200.0;
    app.window_height = 800.0;
    let layout = app.proj.graph_layout.clone().expect("a map");
    let key = |app: &App, name: &str| {
        crate::ui::node_links(app, Overlay::ProjectCalls, &layout, names_at(&layout, name))
            .explained
            .unwrap_or_else(|| panic!("{name} is no function"))
    };
    let pick = |app: &mut App, name: &str| {
        let at = names_at(&layout, name);
        let pick = crate::ui::node_pick(&layout, Overlay::ProjectCalls, at).unwrap();
        let _ = app.update(Message::Graph(GraphMsg::Picked(Some(pick))));
    };
    fn says(app: &App, words: &str) -> bool {
        iced_test::Simulator::with_size(
            Default::default(),
            iced::Size::new(1200.0, 800.0),
            crate::ui::project_graph_modal(app, Overlay::ProjectCalls),
        )
        .find(words)
        .is_ok()
    }
    // Why `from` calls `to`, as its summary came with it.
    let explained = |app: &mut App, from: &str, to: &str, why: &str| {
        let (from, to) = (key(app, from), key(app, to));
        let explain::Node::Function {
            file,
            name,
            ordinal,
        } = &to
        else {
            panic!("{to:?}")
        };
        app.explain_cache_mut().insert(
            from,
            explain::Cached {
                calls: vec![explain::CallWhy {
                    to: explain::call_key(file, name, *ordinal),
                    why: why.into(),
                }],
                summary: "What it does.".into(),
                prompt_hash: 1,
                detail: None,
                basis: None,
                language: None,
            },
        );
    };
    let (priced, shown) = (
        "to start from the cart's `price`",
        "to start from the cart's price",
    );
    let totalled = "to print what the cart costs";
    pick(&mut app, "Cart::total");
    assert!(!says(&app, shown) && !says(&app, totalled), "none said yet");
    explained(&mut app, "Cart::total", "price", priced);
    explained(&mut app, "main", "Cart::total", totalled);
    // Its own reason under what it calls; its caller's under its caller.
    assert!(says(&app, shown), "under price, in plain words");
    assert!(says(&app, totalled), "under main");
    assert!(says(&app, "tax"), "a call with no reason keeps its row");
    // From the other end, the same clause: why price is called by it.
    pick(&mut app, "price");
    assert!(says(&app, "CALLED BY"));
    assert!(says(&app, shown), "under Cart::total, which calls it");
    assert!(!says(&app, totalled), "no call of price's");
}

/// The panel of a function on a map of a part of the project names every
/// function it calls, drawn or not: the map's arrows alone said of a stage
/// with five steps that it calls the two the map had room for. One not
/// drawn has no node to go to.
#[test]
fn a_panel_names_the_functions_the_map_left_out() {
    use crate::graph::projectcalls::{Def, ProjectCallGraph};
    let def = |name: String, line: usize| Def {
        name,
        kind: "function".into(),
        file: PathBuf::from("/p/app.rs"),
        line,
    };
    let mut defs: Vec<Def> = Vec::new();
    let mut edges: HashSet<(usize, usize)> = HashSet::new();
    // `run` calls sixty stages, each five steps: more than a map holds.
    defs.push(def("run".into(), 1));
    for i in 0..60 {
        let stage = defs.len();
        defs.push(def(format!("stage_{i}"), defs.len() + 1));
        edges.insert((0, stage));
        for j in 0..5 {
            edges.insert((stage, defs.len()));
            defs.push(def(format!("step_{i}_{j}"), defs.len() + 1));
        }
    }
    let graph = ProjectCallGraph::from_callable_defs(defs, edges);
    let layout =
        crate::app::graph::calls_graph_layout(&graph, Default::default(), &Default::default());
    assert!(layout.nodes.len() < layout.total, "a part of them");
    let mut app = blank_app();
    app.proj.project_calls.graph = Arc::new(graph);
    // A stage the map draws without all of its steps.
    let drawn = |name: &str| layout.nodes.iter().any(|n| n.label == name);
    let stage = (0..60)
        .find(|i| drawn(&format!("stage_{i}")) && (0..5).any(|j| !drawn(&format!("step_{i}_{j}"))))
        .expect("a stage short of steps");
    let links = crate::ui::node_links(
        &app,
        Overlay::ProjectCalls,
        &layout,
        names_at(&layout, &format!("stage_{stage}")),
    );
    assert_eq!(links.from.len(), 1);
    assert_eq!(links.from[0].name, "run");
    assert_eq!(links.to.len(), 5, "every step: {:?}", links.to);
    let left_out: Vec<&crate::ui::Linked> = links.to.iter().filter(|l| l.node.is_none()).collect();
    assert!(!left_out.is_empty(), "some not drawn");
    assert!(left_out.iter().all(|l| !drawn(&l.name)));
    for l in links.to.iter().filter(|l| l.node.is_some()) {
        assert_eq!(layout.nodes[l.node.unwrap()].label, l.name);
    }
}

/// A project whose functions call nothing has no map of calls, and says
/// so: not "Nothing to Show", which read as a project without functions.
#[test]
fn a_project_whose_functions_call_nothing_says_so() {
    let files = [("src/lib.rs", "pub fn one() {}\n\npub fn two() {}\n")];
    let (mut app, _) = call_map("callmap-no-calls", &files);
    assert!(!app.proj.project_calls.graph.is_empty());
    assert!(
        app.proj
            .graph_layout
            .as_ref()
            .is_some_and(|l| l.nodes.is_empty())
    );
    app.window_width = 1200.0;
    app.window_height = 800.0;
    let mut sim = iced_test::simulator(crate::ui::project_graph_modal(&app, Overlay::ProjectCalls));
    assert!(sim.find("No Function Calls Another").is_ok());
    assert!(crate::ui::calls_drawn(&app).is_none());
}

/// The project of the refine tests: one Rust function, two Python ones.
const TWO_LANGUAGES: &[(&str, &str)] = &[
    ("src/lib.rs", "pub fn run() {}\n"),
    ("tool.py", "def a():\n    b()\n\n\ndef b():\n    pass\n"),
];

/// How often `server` was asked to prepare a call hierarchy.
fn prepares(server: &StubServer) -> usize {
    server.asked("textDocument/prepareCallHierarchy")
}

/// Opened, the Call Graph checks its calls with the language servers
/// without being asked, once: a button stood in its header for it, "Check
/// calls with the language server", and then "● LSP-precise". Opened again
/// with the check made, it asks nothing more.
#[tokio::test]
async fn the_call_graph_checks_its_calls_unasked() {
    let (mut app, root) = calls_project("callmap-unasked", TWO_LANGUAGES, true);
    refine_ready(&mut app, &root).await;
    let (python, server) = stub_lsp_server(&root, StubAnswers::Nothing).await;
    app.proj
        .link
        .lsp
        .insert("python".into(), LspSlot::Ready(python));
    let opened = app.update(Message::Graph(GraphMsg::OpenOverlay(Overlay::ProjectCalls)));
    settle_graphs(&mut app, opened);
    assert!(app.proj.project_calls.precise, "{}", app.status);
    assert_eq!(prepares(&server), 2, "each Python function, once");
    assert_eq!(checked_for(&app), ["python", "rust"]);
    {
        let mut header =
            iced_test::simulator(crate::ui::project_graph_modal(&app, Overlay::ProjectCalls));
        assert!(header.find("Check calls with the language server").is_err());
    }
    // Closed and opened again: checked already.
    let _ = app.update(Message::Graph(GraphMsg::CloseOverlay));
    let opened = app.update(Message::Graph(GraphMsg::OpenOverlay(Overlay::ProjectCalls)));
    settle_graphs(&mut app, opened);
    assert_eq!(prepares(&server), 2, "asked again");
}

/// A check with the servers that are ready leaves the other languages'
/// functions off the map, so it waits until they cover the project: with
/// the one server of two running, opening the Call Graph cost a project
/// of two languages the half nobody had opened a file of. It is made as
/// soon as the other server is ready, the map still open.
#[tokio::test]
async fn a_check_waits_for_servers_that_cover_the_project() {
    let (mut app, root) = calls_project("callmap-covers", TWO_LANGUAGES, true);
    refine_ready(&mut app, &root).await;
    let opened = app.update(Message::Graph(GraphMsg::OpenOverlay(Overlay::ProjectCalls)));
    settle_graphs(&mut app, opened);
    let calls = &app.proj.project_calls;
    assert!(
        !calls.precise && calls.refine_progress.is_none(),
        "{}",
        app.status
    );
    assert!(
        app.proj
            .graph_layout
            .as_ref()
            .is_some_and(|l| l.nodes.len() == 2),
        "the Python functions kept"
    );
    // The Python server starts: whichever message comes next finds it.
    let (python, server) = stub_lsp_server(&root, StubAnswers::Nothing).await;
    app.proj
        .link
        .lsp
        .insert("python".into(), LspSlot::Ready(python));
    let next = app.update(Message::Noop);
    settle_graphs(&mut app, next);
    assert!(app.proj.project_calls.precise, "{}", app.status);
    assert_eq!(prepares(&server), 2);
}

/// With no language server running, the Call Graph is the one matched by
/// name, and nothing is said of servers: the button answered "No language
/// server is ready. Open a file to start one, then retry."
#[test]
fn a_call_graph_with_no_server_is_matched_by_name_and_says_no_more() {
    let (app, _) = call_map("callmap-no-server", SHOP);
    let calls = &app.proj.project_calls;
    assert!(!calls.precise && calls.refine_progress.is_none());
    assert!(calls.check_due, "made once a server is ready");
    assert!(!app.status.contains("server"), "{}", app.status);
}
