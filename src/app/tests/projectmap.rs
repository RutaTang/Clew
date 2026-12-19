//! Project Graphs' dialog: what a picked node's panel says of it and of
//! the nodes it is linked with — every arrow of its graph, drawn on the
//! map or not — what the map and the list say beside the title, what the
//! list has rows for, and what its search finds.

use super::*;

fn node(label: &str, kind: &str, file: &str, line: usize, detail: &str) -> clew_protocol::MapNode {
    clew_protocol::MapNode {
        label: label.into(),
        kind: kind.into(),
        file: file.into(),
        line,
        detail: detail.into(),
        fields: Vec::new(),
    }
}

fn arrow(from: usize, to: usize, label: &str) -> clew_protocol::MapEdge {
    clew_protocol::MapEdge {
        from,
        to,
        label: label.into(),
        fields: Vec::new(),
    }
}

fn graph(
    id: &str,
    nodes: Vec<clew_protocol::MapNode>,
    edges: Vec<clew_protocol::MapEdge>,
) -> clew_protocol::ProjectMap {
    clew_protocol::ProjectMap {
        id: id.into(),
        title: id.into(),
        description: String::new(),
        nodes,
        edges,
    }
}

/// A trait three types implement — one of them derives it too — and a
/// trait of another crate, defined in no file, two of them derive.
fn traits() -> clew_protocol::ProjectMap {
    graph(
        "traits",
        vec![
            node(
                "Handler",
                "trait",
                "src/handler.rs",
                12,
                "impl for Cart at src/cart.rs:40\nsealed",
            ),
            node("Debug", "trait", "", 0, ""),
            node("Cart", "type", "src/cart.rs", 3, ""),
            node("Till", "type", "src/till.rs", 8, ""),
            node("Line", "type", "src/cart.rs", 20, ""),
        ],
        vec![
            arrow(2, 0, "impl"),
            arrow(2, 0, "derive"),
            arrow(3, 0, "impl"),
            arrow(4, 0, "impl"),
            arrow(2, 1, "derive"),
            arrow(3, 1, "derive"),
            // An arrow from a node to itself is no link to another.
            arrow(0, 0, "impl"),
        ],
    )
}

/// A hub that leads to `leaves` others: more than a map draws.
fn star(leaves: usize) -> clew_protocol::ProjectMap {
    let mut nodes = vec![node("hub", "module", "src/lib.rs", 1, "")];
    let mut edges = Vec::new();
    for k in 0..leaves {
        nodes.push(node(&format!("leaf{k}"), "item", "src/lib.rs", k + 2, ""));
        edges.push(arrow(0, k + 1, "pub"));
    }
    graph("star", nodes, edges)
}

/// Project Graphs open on `maps`, the first of them laid out.
fn graphs(tag: &str, maps: Vec<clew_protocol::ProjectMap>) -> (App, PathBuf) {
    let mut app = scanned_app(tag);
    let root = app.proj.project.as_ref().unwrap().root.clone();
    // Read, as far as the app knows: opening the dialog reads none.
    app.proj.maps_rev = Some(app.proj.registry.revision());
    app.proj.core_maps = Arc::new(maps.clone());
    app.proj.maps = Arc::new(maps);
    app.graph_mode = true;
    let opened = app.update(Message::Graph(GraphMsg::OpenOverlay(Overlay::ProjectMaps)));
    settle_graphs(&mut app, opened);
    app.window_width = 1200.0;
    app.window_height = 800.0;
    (app, root)
}

fn at(layout: &crate::graphlayout::Layout, label: &str) -> usize {
    layout
        .nodes
        .iter()
        .position(|n| n.label == label)
        .unwrap_or_else(|| panic!("no node of {label}"))
}

fn said(list: &[crate::ui::Linked]) -> Vec<(&str, &str, Option<&str>)> {
    list.iter()
        .map(|l| (l.name.as_str(), l.place.as_str(), l.takes.as_deref()))
        .collect()
}

fn dialog(app: &App) -> iced_test::Simulator<'_, Message> {
    iced_test::Simulator::with_size(
        Default::default(),
        iced::Size::new(app.window_width, app.window_height),
        crate::ui::project_graph_modal(app, Overlay::ProjectMaps),
    )
}

/// A picked node's panel says what kind of node it is, and lists what
/// leads to it and what it leads to: one row for each node, with what the
/// arrows between the two say under it — two arrows are one row that says
/// both — and what its graph says of it, but for the lines its rows say.
/// It said the node's name and place, and listed its arrows with nothing
/// under them.
#[test]
fn a_picked_nodes_panel_says_what_its_arrows_are() {
    crate::fonts::load();
    let (mut app, root) = graphs("projectmap-panel", vec![traits()]);
    let layout = app.proj.graph_layout.clone().expect("a map");
    let links = |label: &str| {
        crate::ui::node_links(&app, Overlay::ProjectMaps, &layout, at(&layout, label))
    };
    let handler = links("Handler");
    assert_eq!(handler.kind.as_deref(), Some("trait"));
    assert_eq!(handler.name.as_deref(), Some("Handler"));
    assert_eq!(
        said(&handler.from),
        [
            ("Cart", "src/cart.rs:3", Some("impl, derive")),
            ("Line", "src/cart.rs:20", Some("impl")),
            ("Till", "src/till.rs:8", Some("impl")),
        ]
    );
    assert!(handler.to.is_empty(), "its arrow to itself is no link");
    // "impl for Cart at …" is Cart's row; "sealed" is no row's.
    assert_eq!(handler.said.as_deref(), Some("sealed"));
    let cart = links("Cart");
    assert_eq!(
        said(&cart.to),
        [
            ("Debug", "", Some("derive")),
            ("Handler", "src/handler.rs:12", Some("impl, derive")),
        ]
    );
    // Each on the map is picked in turn; it opens where it is defined.
    let row = &cart.to[1];
    assert_eq!(row.node, Some(at(&layout, "Handler")));
    assert_eq!(
        (row.file.clone(), row.line),
        (root.join("src/handler.rs"), 12)
    );

    let pick = crate::ui::node_pick(&layout, Overlay::ProjectMaps, at(&layout, "Handler"))
        .expect("a node is picked");
    let _ = app.update(Message::Graph(GraphMsg::Picked(Some(pick))));
    let mut sim = dialog(&app);
    for words in [
        "trait",
        "src/handler.rs:12",
        "sealed",
        "LINKED FROM",
        "impl, derive",
        "Open Code",
    ] {
        assert!(sim.find(words).is_ok(), "the panel says {words}");
    }
    assert!(
        sim.find("LINKS TO").is_err(),
        "a list of none is not headed"
    );
}

/// A node defined in no file — a trait of another crate — is picked as
/// any other: what it is linked with is what there is to read of it. Its
/// panel keeps Open code, which opens nothing. It could not be clicked.
#[test]
fn a_node_defined_in_no_file_is_picked_and_opens_nothing() {
    crate::fonts::load();
    let (mut app, _) = graphs("projectmap-no-file", vec![traits()]);
    let layout = app.proj.graph_layout.clone().expect("a map");
    let debug = at(&layout, "Debug");
    let pick = crate::ui::node_pick(&layout, Overlay::ProjectMaps, debug).expect("it is picked");
    assert!(pick.open.is_none(), "and opens nothing");
    assert!(crate::ui::node_open_message(&layout, Overlay::ProjectMaps, debug).is_none());
    let _ = app.update(Message::Graph(GraphMsg::Picked(Some(pick))));
    assert!(app.proj.graph_pick.is_some());
    let links = crate::ui::node_links(&app, Overlay::ProjectMaps, &layout, debug);
    assert_eq!(
        said(&links.from),
        [
            ("Cart", "src/cart.rs:3", Some("derive")),
            ("Till", "src/till.rs:8", Some("derive")),
        ]
    );
    let (targets, _) = crate::ui::heard::gather_all_of(|| {
        crate::ui::project_graph_modal(&app, Overlay::ProjectMaps)
    });
    let mut sim = dialog(&app);
    assert!(sim.find("Open Code").is_ok(), "the way in stays");
    assert!(
        !targets.iter().any(|t| t.shown == "Open Code"),
        "and is not to be pressed"
    );
    assert!(targets.iter().any(|t| t.shown == "Cart"), "its rows are");
}

/// A map of a part of a large graph keeps a hub with what it leads to,
/// says beside the title how much of the graph it draws, and a picked
/// node's panel lists every arrow of the graph: the ones to nodes the map
/// leaves out too, which open where they are. The map's own arrows said
/// of a module that led to two hundred that it led to the few drawn.
#[test]
fn a_map_of_a_part_of_a_graph_still_lists_every_arrow() {
    let leaves = crate::graphlayout::MAX_LAYOUT_NODES + 40;
    let (app, root) = graphs("projectmap-part", vec![star(leaves)]);
    let layout = app.proj.graph_layout.clone().expect("a map");
    assert_eq!(layout.nodes.len(), crate::graphlayout::MAX_LAYOUT_NODES);
    assert_eq!(layout.total, leaves + 1);
    let hub = at(&layout, "hub");
    assert_eq!(
        layout.origin[hub], 0,
        "each node knows its place in the graph"
    );
    assert_eq!(
        layout.edges.len(),
        layout.nodes.len() - 1,
        "the hub is drawn with what it leads to"
    );
    let links = crate::ui::node_links(&app, Overlay::ProjectMaps, &layout, hub);
    assert_eq!(links.to.len(), leaves);
    let (drawn, left_out): (Vec<_>, Vec<_>) = links.to.iter().partition(|l| l.node.is_some());
    assert_eq!(drawn.len(), layout.nodes.len() - 1);
    assert_eq!(left_out.len(), leaves + 1 - layout.nodes.len());
    assert!(
        left_out
            .iter()
            .all(|l| l.file == root.join("src/lib.rs") && l.line > 1),
        "one off the map opens where it is"
    );
    let counts: Vec<String> = crate::ui::maps_drawn(&app)
        .expect("counts")
        .into_iter()
        .map(|count| count.words)
        .collect();
    assert_eq!(
        counts,
        [
            format!("{} of {} nodes", layout.nodes.len(), leaves + 1),
            format!("{} arrows", layout.nodes.len() - 1),
        ]
    );
}

/// The list of a graph small enough to list whole: its nodes by kind, the
/// kind of the most linked node first and each kind's most linked first,
/// a row each — its name, where it is, and at its end how it is linked:
/// how many lead to it, and what it leads to. Its search finds every node
/// in place of them, and says so where it finds none.
#[test]
fn the_list_is_rows_by_kind_and_its_search_finds_every_node() {
    crate::fonts::load();
    let routes = graph(
        "routes",
        vec![
            node("GET /teas", "route", "app.py", 4, "Flask"),
            node("list_teas", "handler", "app.py", 5, ""),
            node("GET /cups", "route", "", 0, ""),
        ],
        vec![arrow(0, 1, "handled by")],
    );
    let (mut app, root) = graphs("projectmap-list", vec![traits(), routes]);
    app.graph_mode = false;
    assert!(crate::ui::list_is_searched(Overlay::ProjectMaps));
    let listed = crate::ui::map_listed(&app, 0);
    assert_eq!(listed.from, [3, 2, 0, 0, 0]);
    assert_eq!(listed.to, [0, 0, 2, 2, 1]);
    assert!(listed.most_from.is_empty() && listed.most_to.is_empty());
    // Line leads to Handler alone, by its fourth arrow: what its row says.
    assert_eq!(listed.only, [None, None, None, None, Some(3)]);
    let kinds: Vec<(&str, &[usize])> = listed
        .kinds
        .iter()
        .map(|(kind, ids, _)| (kind.as_str(), ids.as_slice()))
        .collect();
    assert_eq!(kinds, [("trait", &[0, 1][..]), ("type", &[2, 3, 4][..])]);
    let mut sim = dialog(&app);
    for words in [
        "TRAIT",
        "TYPE",
        "src/handler.rs:12",
        "linked from 3",
        "links to 2",
        // The one node a node leads to, after what the arrow says.
        "impl → Handler",
    ] {
        assert!(sim.find(words).is_ok(), "the list says {words}");
    }
    // A row a node: what its graph says of it is in its panel.
    assert!(sim.find("sealed").is_err());
    drop(sim);
    let (targets, _) = crate::ui::heard::gather_all_of(|| crate::ui::project_maps_body(&app));
    assert!(
        targets.iter().any(|t| t.shown == "Handler"
            && matches!(
                &t.message,
                Message::Graph(GraphMsg::OverlayOpenAt { abs, line: 12 }) if *abs == root.join("src/handler.rs")
            )),
        "a row opens where its node is defined"
    );
    assert!(
        !targets.iter().any(|t| t.shown == "Debug"),
        "one defined in no file is no row to press"
    );

    // Its search: a name that starts with the query before one that holds
    // it, then a node whose file's path does.
    let _ = app.update(Message::Graph(GraphMsg::Search("cart".into())));
    assert_eq!(*crate::ui::maps_found(&app, 0), [2, 4]);
    let mut sim = dialog(&app);
    assert!(sim.find("Cart").is_ok() && sim.find("Line").is_ok());
    assert!(sim.find("TRAIT").is_err(), "in place of its sections");
    assert!(sim.find("Till").is_err());
    drop(sim);
    let _ = app.update(Message::Graph(GraphMsg::Search("no such node".into())));
    assert!(dialog(&app).find("No Matches").is_ok());

    // A search typed over one graph is not the next one's.
    let picked = app.update(Message::Graph(GraphMsg::SelectMap("routes".into())));
    settle_graphs(&mut app, picked);
    assert!(app.graph_search.is_empty());
    let mut sim = dialog(&app);
    for words in [
        "ROUTE",
        "HANDLER",
        "handled by → list_teas",
        "linked from 1",
    ] {
        assert!(sim.find(words).is_ok(), "the routes' list says {words}");
    }
}

/// A large graph's list names a dozen of each kind — its most linked —
/// and how many more there are; one of a single kind, which has no kinds
/// to tell its arrows' ends apart, is ranked by them as the Type Graph
/// is. It listed four hundred nodes, each with its arrows as lines of
/// text under it.
#[test]
fn a_large_graphs_list_names_the_most_linked() {
    // Two kinds: three hundred items a module makes public.
    let listed = crate::ui::map_arranged(&star(300));
    assert!(listed.several);
    assert!(listed.most_from.is_empty() && listed.most_to.is_empty());
    let kinds: Vec<(&str, usize, usize)> = listed
        .kinds
        .iter()
        .map(|(kind, ids, left_out)| (kind.as_str(), ids.len(), *left_out))
        .collect();
    assert_eq!(kinds, [("module", 1, 0), ("item", 12, 288)]);
    assert!(
        listed.only.iter().all(Option::is_none),
        "the hub leads to many, a leaf to none"
    );

    // One kind: a chain of components, the first rendering every other.
    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    for k in 0..300 {
        nodes.push(node(&format!("c{k:03}"), "component", "app.jsx", k + 1, ""));
        if k > 0 {
            edges.push(arrow(0, k, ""));
            edges.push(arrow(k, 299 - (k % 2), ""));
        }
    }
    let listed = crate::ui::map_arranged(&graph("components", nodes, edges));
    assert!(!listed.several);
    assert!(listed.kinds.is_empty(), "ranked, not listed by kind");
    assert_eq!(
        listed.most_to.first(),
        Some(&0),
        "the one that leads to most"
    );
    assert_eq!(listed.most_to.len(), 12);
    assert_eq!(listed.most_from.len(), 12);
    assert!(
        [298, 299].contains(&listed.most_from[0]),
        "the ones most others lead to: {:?}",
        listed.most_from
    );
}

/// Two nodes of one name are told apart on the map by where they are,
/// which is the map's label for each (`Layout (web/…)`): its panel is of
/// the graph's node all the same, under the graph's own name for it — its
/// place is said as its place. And a node that is its file says what
/// Explain All wrote of that file: nothing is asked of a model for it.
#[test]
fn a_panel_is_of_the_graphs_node_under_its_own_name() {
    crate::fonts::load();
    let pages = graph(
        "routes",
        vec![
            node("PAGE /", "route", "web/main.jsx", 1, "React Router"),
            node("Layout", "handler", "web/Layout.jsx", 4, ""),
            node("PAGE /admin", "route", "admin/main.jsx", 9, ""),
            node("Layout", "handler", "admin/Layout.jsx", 4, ""),
        ],
        vec![arrow(0, 1, "handled by"), arrow(2, 3, "handled by")],
    );
    let (mut app, root) = graphs("projectmap-names", vec![pages]);
    let layout = app.proj.graph_layout.clone().expect("a map");
    let admin = layout
        .nodes
        .iter()
        .position(|n| n.file == root.join("admin/Layout.jsx"))
        .expect("its node");
    assert_ne!(layout.nodes[admin].label, "Layout", "told apart on the map");
    let links = crate::ui::node_links(&app, Overlay::ProjectMaps, &layout, admin);
    assert_eq!(links.name.as_deref(), Some("Layout"));
    assert_eq!(links.kind.as_deref(), Some("handler"));
    assert_eq!(
        said(&links.from),
        [("PAGE /admin", "admin/main.jsx:9", Some("handled by"))]
    );
    // The route at its file's top is its file to Explain All; the handler
    // at a line of its own is neither a type nor a function it knows.
    assert_eq!(links.explained, None);
    let route = at(&layout, "PAGE /");
    let links = crate::ui::node_links(&app, Overlay::ProjectMaps, &layout, route);
    let file = explain::Node::File(root.join("web/main.jsx"));
    assert_eq!(links.explained, Some(file.clone()));
    assert_eq!(links.said.as_deref(), Some("React Router"));
    app.proj.explain.cache.insert(
        file,
        explain::Cached {
            calls: Vec::new(),
            summary: "Mounts the shop's pages.".into(),
            prompt_hash: 1,
            detail: None,
            basis: None,
            language: None,
        },
    );
    let pick = crate::ui::node_pick(&layout, Overlay::ProjectMaps, route).expect("a pick");
    let _ = app.update(Message::Graph(GraphMsg::Picked(Some(pick))));
    let mut sim = dialog(&app);
    for words in ["Mounts the shop's pages.", "React Router", "LINKS TO"] {
        assert!(sim.find(words).is_ok(), "the panel says {words}");
    }
}

/// A row of the panel says, after what its arrow says, what its node is:
/// the first sentence of what Explain All wrote of it — of a node that is
/// something it explains, and has. Forty rows that each said `impl` named
/// what implements a trait, and said of none what it is. A node it has
/// written nothing of says its arrow's word alone; none is asked for.
#[test]
fn a_panels_row_says_what_its_node_is_where_explain_all_has() {
    crate::fonts::load();
    let api = graph(
        "api",
        vec![
            node("shop", "module", "src/lib.rs", 1, ""),
            node("shop::cart", "module", "src/cart.rs", 1, ""),
            node("shop::till", "module", "src/till.rs", 1, ""),
            node("serde", "crate", "", 0, ""),
        ],
        vec![
            arrow(0, 1, "pub use"),
            arrow(0, 2, "pub use"),
            arrow(0, 3, "pub use"),
        ],
    );
    let (mut app, root) = graphs("projectmap-explained", vec![api]);
    let layout = app.proj.graph_layout.clone().expect("a map");
    let hub = at(&layout, "shop");
    let links = crate::ui::node_links(&app, Overlay::ProjectMaps, &layout, hub);
    let explained: Vec<_> = links
        .to
        .iter()
        .map(|l| (l.name.as_str(), l.explained.clone()))
        .collect();
    assert_eq!(
        explained,
        [
            // Defined in no file: nothing Explain All explains.
            ("serde", None),
            (
                "shop::cart",
                Some(explain::Node::File(root.join("src/cart.rs")))
            ),
            (
                "shop::till",
                Some(explain::Node::File(root.join("src/till.rs")))
            ),
        ]
    );
    app.proj.explain.cache.insert(
        explain::Node::File(root.join("src/cart.rs")),
        explain::Cached {
            calls: Vec::new(),
            summary: "Holds what a shopper has picked, `Line` by `Line`, until the till takes \
                      it. It also prices it."
                .into(),
            prompt_hash: 1,
            detail: None,
            basis: None,
            language: None,
        },
    );
    let pick = crate::ui::node_pick(&layout, Overlay::ProjectMaps, hub).expect("a pick");
    let _ = app.update(Message::Graph(GraphMsg::Picked(Some(pick))));
    let mut sim = dialog(&app);
    // The summary's first sentence, plain, on a line of its own: what the
    // arrow says is beside the row's name, no mark run between the two.
    assert!(
        sim.find("Holds what a shopper has picked, Line by Line, until the till takes it.")
            .is_ok(),
        "the explained row"
    );
    // Not the rest of it; and the rows nothing is written of say the
    // arrow's word alone.
    assert!(sim.find("It also prices it.").is_err());
    let alone = sim
        .find(|c: iced_test::selector::Candidate<'_>| match c {
            iced_test::selector::Candidate::Text {
                content: "pub use", ..
            } => Some(()),
            _ => None,
        })
        .is_ok();
    assert!(alone, "an unexplained row says its arrow");
}

/// The header is the same over every graph of the project, in a window
/// that has it on one line and in one that sets its controls on a second:
/// the search stands where it stood, and what turns a map and what colours
/// it keep their places over a graph that lies flat — a schema's tables —
/// faded, and pressing nothing. Left out over the tables, that one graph's
/// header had room on its first line for the search the others' set on
/// their second, at the dialog's other side: picked after the schema, a
/// graph looked as if it had no search.
#[test]
fn the_header_is_the_same_over_every_graph() {
    use iced_test::selector::Candidate;
    crate::fonts::load();
    let mut tables = graph(
        "schema",
        vec![node("users", "table", "db/schema.sql", 1, "")],
        Vec::new(),
    );
    tables.nodes[0].fields = vec![clew_protocol::MapField {
        name: "id".into(),
        ..Default::default()
    }];
    let (mut app, _root) = graphs("projectmap-header", vec![traits(), tables]);
    let pick = |app: &mut App, id: &str| {
        let picked = app.update(Message::Graph(GraphMsg::SelectMap(id.into())));
        settle_graphs(app, picked);
    };
    let places = |app: &App| {
        let mut sim = dialog(app);
        let field = sim
            .find(|c: Candidate<'_>| match c {
                Candidate::TextInput { bounds, .. } => Some((bounds.x, bounds.y)),
                _ => None,
            })
            .expect("the search");
        let mut word = |want: &'static str| {
            sim.find(move |c: Candidate<'_>| match c {
                Candidate::Text {
                    content, bounds, ..
                } if content == want => Some((bounds.x, bounds.y)),
                _ => None,
            })
            .unwrap_or_else(|_| panic!("no {want}"))
        };
        [field, word("2D"), word("3D"), word("Heat"), word("List")]
    };
    let mut lines = Vec::new();
    for width in [1400.0, 900.0] {
        app.window_width = width;
        pick(&mut app, "traits");
        let over_nodes = places(&app);
        pick(&mut app, "schema");
        // To half a point: the side in effect is set in a heavier face,
        // and its word is a hair wider in its half.
        for (tables, nodes) in places(&app).iter().zip(&over_nodes) {
            assert!(
                (tables.0 - nodes.0).abs() < 0.5 && (tables.1 - nodes.1).abs() < 0.5,
                "at {width}: {tables:?} {nodes:?}"
            );
        }
        // The search on the title's line, or under it.
        lines.push(over_nodes[0].1 < over_nodes[4].1 + 20.0);
    }
    assert_eq!(lines, [true, false], "one line, then two");
    // Over the tables they press nothing; over nodes they do.
    let pressed = |app: &App, word: &'static str| {
        let mut sim = dialog(app);
        let _ = sim.click(word);
        sim.into_messages().collect::<Vec<_>>()
    };
    for word in ["3D", "Heat"] {
        assert!(pressed(&app, word).is_empty(), "{word} over tables");
    }
    pick(&mut app, "traits");
    app.graph_3d = false;
    assert!(matches!(
        pressed(&app, "3D").as_slice(),
        [Message::Graph(GraphMsg::Toggle3D)]
    ));
    assert!(matches!(
        pressed(&app, "Heat").as_slice(),
        [Message::Graph(GraphMsg::ToggleHeat)]
    ));
}

/// What a graph's node is to Explain All is found among the project's
/// types, which are known as the Type Graph knows them: built as Project
/// Graphs opens, and again as the docs they are read from arrive under
/// it. Built only where the Type Graph had been opened, a trait's panel
/// said what was written of it in one session and nothing in the next.
#[test]
fn project_graphs_know_the_projects_types_unasked() {
    let (mut app, _root) = graphs("projectmap-types", vec![traits()]);
    assert_eq!(
        app.proj.type_graph_key,
        Some((app.proj.docs.generation, app.proj.structure_rev)),
        "built as the dialog opened"
    );
    let item = |name: &str| clew_protocol::DocItem {
        name: name.into(),
        kind: "struct".into(),
        signature: format!("struct {name}"),
        doc: String::new(),
        line: 3,
        public: true,
        children: Vec::new(),
        refs: Vec::new(),
    };
    let _ = app.apply_docs(vec![clew_protocol::DocFile {
        doc: String::new(),
        rel: "src/cart.rs".into(),
        items: vec![item("Cart")],
        terms: Vec::new(),
    }]);
    assert_eq!(app.proj.type_graph.node_count(), 1, "and as its docs came");
}

/// A shop in Rust: an order that derives two traits of another crate and
/// implements one of the project's.
const RUST_SHOP: &[(&str, &str)] = &[
    (
        "src/price.rs",
        "/// What has a price.\npub trait Priced {\n    fn price(&self) -> u32;\n}\n",
    ),
    (
        "src/order.rs",
        "use crate::price::Priced;\n\n/// An order of the shop.\n#[derive(Debug, Clone)]\n\
         pub struct Order {\n    pub total: u32,\n}\n\nimpl Priced for Order {\n    \
         fn price(&self) -> u32 {\n        self.total\n    }\n}\n",
    ),
];

/// A row of the panel says why its arrow is there, where Explain All
/// wrote that: a type is asked what it has each arrow that starts at it
/// for — the traits it derives and implements — in the one prompt that
/// asks what it is, and the reason is kept in its entry under the arrow,
/// as its graph names it. Read from the type's side and from the trait's.
/// The rows `derive` beside `Debug`, `Serialize` and `Deserialize` said
/// nothing under them: a trait of another crate is nothing Explain All
/// explains, and a row said only what its node is. An arrow it wrote no
/// reason for says what its node is, as before.
#[test]
fn a_panels_row_says_why_its_arrow_is_there_where_explain_all_has() {
    crate::fonts::load();
    let (mut app, root) = calls_project("projectmap-arrow-why", RUST_SHOP, true);
    let listed = app.proj.project.as_ref().unwrap().files.clone();
    let _ = app.apply_docs(super::screen_tour::api_docs(&root, &listed));
    app.proj.docs.rev = app.proj.registry.revision();
    // The graph as the dialog reads it, from the project's files.
    let maps: Vec<clew_protocol::ProjectMap> = clew_core::maps::build(&root, &listed)
        .into_iter()
        .filter(|map| map.id == "rust.traits")
        .collect();
    assert_eq!(maps.len(), 1, "the project has traits");
    app.proj.maps_rev = Some(app.proj.registry.revision());
    app.proj.core_maps = Arc::new(maps.clone());
    app.proj.maps = Arc::new(maps);
    app.graph_mode = true;
    let opened = app.update(Message::Graph(GraphMsg::OpenOverlay(Overlay::ProjectMaps)));
    settle_graphs(&mut app, opened);
    app.window_width = 1200.0;
    app.window_height = 800.0;

    // What Explain All is asked of the order: its arrows, numbered.
    let files: Vec<PathBuf> = listed.iter().map(|f| f.abs.clone()).collect();
    let inputs =
        crate::app::tasks::gather_explain_inputs(files, root.clone(), &explain::Cache::new())
            .expect("the project is there");
    let order = inputs
        .types
        .iter()
        .find(|t| t.name == "Order")
        .expect("the order is asked about");
    let arrows: Vec<(&str, &str, &str, PathBuf)> = order
        .links
        .iter()
        .map(|l| {
            (
                l.word.as_str(),
                l.to.as_str(),
                l.kind.as_str(),
                l.file.clone(),
            )
        })
        .collect();
    assert_eq!(
        arrows,
        [
            ("derive", "Clone", "trait", PathBuf::new()),
            ("derive", "Debug", "trait", PathBuf::new()),
            ("impl", "Priced", "trait", root.join("src/price.rs")),
        ]
    );
    // A trait starts no arrow: nothing more is asked of it.
    let priced = inputs.types.iter().find(|t| t.name == "Priced").unwrap();
    assert!(priced.links.is_empty(), "{:?}", priced.links);

    // The pass, a model standing in: one answer for the type and its arrows.
    let mut pass = explain::Pass::new(inputs, explain::Cache::new());
    let mut asked = String::new();
    while let Some(jobs) = pass.next_level() {
        for job in jobs {
            let answer = if job.prompt.starts_with("The struct `Order`") {
                asked = job.prompt.clone();
                "An order of the shop, with what it comes to.\n\nUSES:\n\
                 1: copied into the receipt the till prints\n\
                 2: printed in the till's log when a sale fails\n\
                 3: so the till totals it with every other `Priced` thing"
            } else {
                "Something of the shop."
            };
            pass.complete(&job, answer.to_string());
        }
    }
    assert!(
        asked.contains(
            "1. derive `Clone` (trait)\n2. derive `Debug` (trait)\n\
             3. impl `Priced` (trait, `src/price.rs`)"
        ),
        "{asked}"
    );
    let (cache, failed) = pass.finish();
    assert_eq!(failed, 0);
    app.proj.explain.cache = cache.into();

    // The order's panel: each trait, with what the order has it for.
    let layout = app.proj.graph_layout.clone().expect("a map");
    let order = at(&layout, "Order");
    let links = crate::ui::node_links(&app, Overlay::ProjectMaps, &layout, order);
    let why: Vec<(&str, Option<&str>, Option<&str>)> = links
        .to
        .iter()
        .map(|l| (l.name.as_str(), l.takes.as_deref(), l.why.as_deref()))
        .collect();
    let mut sorted = why.clone();
    sorted.sort();
    assert_eq!(
        sorted,
        [
            (
                "Clone",
                Some("derive"),
                Some("copied into the receipt the till prints")
            ),
            (
                "Debug",
                Some("derive"),
                Some("printed in the till's log when a sale fails")
            ),
            (
                "Priced",
                Some("impl"),
                // Plain words: the reason's code marks go.
                Some("so the till totals it with every other Priced thing")
            ),
        ]
    );
    // The trait's panel: the order, with what the order implements it for.
    let priced = at(&layout, "Priced");
    let links = crate::ui::node_links(&app, Overlay::ProjectMaps, &layout, priced);
    let from: Vec<(&str, Option<&str>)> = links
        .from
        .iter()
        .map(|l| (l.name.as_str(), l.why.as_deref()))
        .collect();
    assert_eq!(
        from,
        [(
            "Order",
            Some("so the till totals it with every other Priced thing")
        )]
    );

    // On the screen, under the row's name and its arrow's word.
    let pick = crate::ui::node_pick(&layout, Overlay::ProjectMaps, order).expect("a pick");
    let _ = app.update(Message::Graph(GraphMsg::Picked(Some(pick))));
    {
        let mut sim = dialog(&app);
        for said in [
            "copied into the receipt the till prints",
            "printed in the till's log when a sale fails",
            "so the till totals it with every other Priced thing",
        ] {
            assert!(sim.find(said).is_ok(), "{said}");
        }
    }
    // Of the trait, picked: the order's reason, not what the order is.
    let pick = crate::ui::node_pick(&layout, Overlay::ProjectMaps, priced).expect("a pick");
    let _ = app.update(Message::Graph(GraphMsg::Picked(Some(pick))));
    let mut sim = dialog(&app);
    assert!(
        sim.find("so the till totals it with every other Priced thing")
            .is_ok()
    );
    assert!(
        sim.find("An order of the shop, with what it comes to.")
            .is_err()
    );
}
