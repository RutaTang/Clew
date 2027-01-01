//! The Type Graph's dialog: what a picked type's panel says of it and of
//! the types it is related to, what the map and the list say beside the
//! title, what the list's search finds — and what Explain All is asked
//! about each type.

use super::*;

/// A shop of nine types in two files: a cart that extends a base and
/// implements an interface — which extends another — and holds lines, an
/// owner and, through a method, a rate and a receipt; a line that points
/// back at its cart; and a till that holds a cart in a field and hands it
/// back from a method.
const SHOP: &[(&str, &str)] = &[
    (
        "web/shop.ts",
        "/** A cart of the shop. It holds the lines a customer picked. */\n\
         export class Cart extends Base implements Sellable {\n\
         \x20 lines: Line[] = [];\n\
         \x20 owner?: Customer;\n\
         \x20 total(rate: Rate): Receipt { return new Receipt(); }\n\
         }\n\
         export class Base {}\n\
         export interface Named {}\n\
         export interface Sellable extends Named { price(rate: Rate): number }\n\
         export class Line { cart?: Cart }\n\
         export class Rate {}\n\
         export class Receipt {}\n\
         export class Till {\n\
         \x20 drawer: number = 0;\n\
         \x20 open?: Cart;\n\
         \x20 last(): Cart { return this.open!; }\n\
         }\n",
    ),
    ("web/people.ts", "export class Customer {}\n"),
];

/// The Type Graph open on `files`, its API index read and its map laid
/// out.
fn type_map(tag: &str, files: &[(&str, &str)]) -> (App, PathBuf) {
    let (mut app, root) = calls_project(tag, files, true);
    let listed = app.proj.project.as_ref().unwrap().files.clone();
    let _ = app.apply_docs(super::screen_tour::api_docs(&root, &listed));
    app.proj.docs.rev = app.proj.registry.revision();
    app.graph_mode = true;
    let opened = app.update(Message::Graph(GraphMsg::OpenOverlay(Overlay::ProjectTypes)));
    settle_graphs(&mut app, opened);
    app.window_width = 1200.0;
    app.window_height = 800.0;
    (app, root)
}

/// The node of the type named `name`.
fn type_at(layout: &crate::graphlayout::Layout, name: &str) -> usize {
    layout
        .nodes
        .iter()
        .position(|n| n.label == name)
        .unwrap_or_else(|| panic!("no node of {name}"))
}

/// `layout` without the types named `gone`: a map of a part of a project.
fn without(layout: &crate::graphlayout::Layout, gone: &[&str]) -> crate::graphlayout::Layout {
    let kept: Vec<usize> = (0..layout.nodes.len())
        .filter(|&i| !gone.contains(&layout.nodes[i].label.as_str()))
        .collect();
    let now = |i: usize| kept.iter().position(|&k| k == i);
    crate::graphlayout::Layout {
        nodes: kept.iter().map(|&i| layout.nodes[i].clone()).collect(),
        edges: layout
            .edges
            .iter()
            .filter_map(|&(a, b)| Some((now(a)?, now(b)?)))
            .collect(),
        total: layout.total,
        origin: Vec::new(),
    }
}

fn dialog(app: &App) -> iced_test::Simulator<'_, Message> {
    iced_test::Simulator::with_size(
        Default::default(),
        iced::Size::new(app.window_width, app.window_height),
        crate::ui::project_graph_modal(app, Overlay::ProjectTypes),
    )
}

fn said(list: &[crate::ui::Linked]) -> Vec<(&str, &str, Option<&str>)> {
    list.iter()
        .map(|l| (l.name.as_str(), l.place.as_str(), l.takes.as_deref()))
        .collect()
}

fn pick(app: &mut App, name: &str) {
    let layout = app.proj.graph_layout.clone().expect("a map");
    let pick = crate::ui::node_pick(&layout, Overlay::ProjectTypes, type_at(&layout, name))
        .expect("a type opens");
    let _ = app.update(Message::Graph(GraphMsg::Picked(Some(pick))));
}

/// A picked type's panel says what kind of type it is and what its doc
/// comment says of it, and lists what it inherits apart from what it uses
/// — "Extends" a class, "Implements" an interface, and from the other
/// side "Extended By" and "Implemented By" — each type by its name and
/// its file's name, once; under a type used, the members that name it, a
/// method told by its brackets. The one list of every arrow said a base
/// among the fields' types, and each row `src/shop.ts:12`.
#[test]
fn a_picked_types_panel_says_how_each_type_is_related() {
    use crate::ui::Kin;
    crate::fonts::load();
    let (mut app, _) = type_map("typemap-panel", SHOP);
    let layout = app.proj.graph_layout.clone().expect("a map");
    let links = |name: &str| {
        crate::ui::node_links(&app, Overlay::ProjectTypes, &layout, type_at(&layout, name))
    };
    let cart = links("Cart");
    assert_eq!(cart.kind.as_deref(), Some("class"));
    assert_eq!(
        cart.doc.as_deref(),
        Some("A cart of the shop. It holds the lines a customer picked.")
    );
    let kin = |links: &crate::ui::NodeLinks| -> Vec<(Kin, Vec<String>)> {
        links
            .kin
            .iter()
            .map(|(kin, list)| (*kin, list.iter().map(|l| l.name.clone()).collect()))
            .collect()
    };
    assert_eq!(
        kin(&cart),
        [
            (Kin::Extends, vec!["Base".to_string()]),
            (Kin::Implements, vec!["Sellable".to_string()]),
        ]
    );
    assert!(
        cart.kin
            .iter()
            .flat_map(|(_, list)| list)
            .all(|l| l.takes.is_none()),
        "a base is named by the declaration, which the heading says"
    );
    assert_eq!(
        said(&cart.to),
        [
            ("Customer", "people.ts", Some("owner")),
            ("Line", "shop.ts", Some("lines")),
            ("Rate", "shop.ts", Some("total()")),
            ("Receipt", "shop.ts", Some("total()")),
        ]
    );
    assert_eq!(
        said(&cart.from),
        [
            ("Line", "shop.ts", Some("cart")),
            ("Till", "shop.ts", Some("open, last()")),
        ]
    );
    // From the other side of each inheritance.
    assert_eq!(
        kin(&links("Base")),
        [(Kin::ExtendedBy, vec!["Cart".to_string()])]
    );
    assert_eq!(
        kin(&links("Sellable")),
        [
            (Kin::ImplementedBy, vec!["Cart".to_string()]),
            (Kin::Extends, vec!["Named".to_string()]),
        ]
    );
    assert_eq!(links("Sellable").kind.as_deref(), Some("interface"));
    assert_eq!(links("Customer").doc, None, "no comment, nothing said");

    // As the dialog draws it.
    pick(&mut app, "Cart");
    let mut sim = dialog(&app);
    for shown in [
        "class",
        "TypeScript",
        "A cart of the shop. It holds the lines a customer picked.",
        "EXTENDS",
        "IMPLEMENTS",
        "USED BY",
        "USES",
        "people.ts",
        "open, last()",
        "total()",
    ] {
        assert!(sim.find(shown).is_ok(), "the panel does not say {shown:?}");
    }
    for gone in ["web/shop.ts:10", "EXTENDED BY", "IMPLEMENTED BY"] {
        assert!(sim.find(gone).is_err(), "the panel says {gone:?}");
    }
}

/// The panel lists every type the picked one is related to, whatever the
/// map draws: one the map leaves out is a row all the same, without a
/// node — it opens in the code, a type the picked one uses where it is
/// declared, a type that uses the picked one at the member that names
/// it.
#[test]
fn the_panel_lists_types_the_map_leaves_out() {
    let (app, root) = type_map("typemap-off-map", SHOP);
    let whole = app.proj.graph_layout.clone().expect("a map");
    let part = without(&whole, &["Till", "Customer", "Base"]);
    let cart = crate::ui::node_links(&app, Overlay::ProjectTypes, &part, type_at(&part, "Cart"));
    let drawn = |list: &[crate::ui::Linked]| -> Vec<(String, bool, usize)> {
        list.iter()
            .map(|l| (l.name.clone(), l.node.is_some(), l.line))
            .collect()
    };
    assert_eq!(
        drawn(&cart.to),
        [
            ("Customer".to_string(), false, 1),
            ("Line".to_string(), true, 10),
            ("Rate".to_string(), true, 11),
            ("Receipt".to_string(), true, 12),
        ]
    );
    // The till's `open`, the first of its members that names the cart.
    assert_eq!(
        drawn(&cart.from),
        [
            ("Line".to_string(), true, 10),
            ("Till".to_string(), false, 15)
        ]
    );
    let off: Vec<&crate::ui::Linked> = cart.from.iter().filter(|l| l.node.is_none()).collect();
    assert_eq!(off[0].file, root.join("web/shop.ts"));
    let bases: Vec<(String, bool)> = cart
        .kin
        .iter()
        .flat_map(|(_, list)| list)
        .map(|l| (l.name.clone(), l.node.is_some()))
        .collect();
    assert_eq!(
        bases,
        [("Base".to_string(), false), ("Sellable".to_string(), true)]
    );
    // On the whole map, each is a node to go to.
    let cart = crate::ui::node_links(&app, Overlay::ProjectTypes, &whole, type_at(&whole, "Cart"));
    assert!(cart.from.iter().chain(&cart.to).all(|l| l.node.is_some()));
}

/// What the map draws is said beside its title, as the Import Graph's is:
/// its types — of how many, where it draws a part of them — the relations
/// between them and how many of those are inheritance. The list says the
/// project's.
#[test]
fn the_map_and_the_list_say_what_they_hold_beside_the_title() {
    let (mut app, _) = type_map("typemap-chips", SHOP);
    let words = |app: &App| -> Vec<(String, bool)> {
        crate::ui::types_drawn(app)
            .expect("a map")
            .into_iter()
            .map(|count| (count.words, count.tip.is_some()))
            .collect()
    };
    assert_eq!(
        words(&app),
        [
            ("9 types".to_string(), false),
            ("10 relations".to_string(), false),
            ("3 inheritance links".to_string(), false),
        ]
    );
    // A map of a part of the project: which part, under the pointer.
    let whole = app.proj.graph_layout.clone().expect("a map");
    app.proj.graph_layout = Some(without(&whole, &["Base", "Till"]));
    app.proj.graph_layout_rev = crate::ui::next_layout_rev();
    assert_eq!(
        words(&app),
        [
            ("7 of 9 types".to_string(), true),
            ("8 relations".to_string(), false),
            ("2 inheritance links".to_string(), false),
        ]
    );
    // The list: every type of the project.
    assert_eq!(
        crate::ui::listed(&app, Overlay::ProjectTypes).expect("a list"),
        ["9 types", "10 relations", "3 inheritance links"]
    );
    // No map of another graph's.
    app.proj.graph_layout_for = Some(Overlay::ProjectImports);
    assert!(crate::ui::types_drawn(&app).is_none());
}

/// The list's rankings are headed in plain words, as the Import Graph's
/// are, and its search finds every type of the project, best first: a
/// name that is the query, then one that starts with it, then one that
/// holds it, then one whose file's path does — the most related first
/// among each.
#[test]
fn the_list_is_searched_and_headed_as_the_import_graphs_is() {
    crate::fonts::load();
    let (mut app, _) = type_map("typemap-list", SHOP);
    app.graph_mode = false;
    assert!(crate::ui::list_is_searched(Overlay::ProjectTypes));
    {
        let mut sim = dialog(&app);
        for shown in [
            "MOST USED",
            "BASE TYPES",
            "USES THE MOST",
            "used by 2",
            "uses 4",
        ] {
            assert!(sim.find(shown).is_ok(), "the list does not say {shown:?}");
        }
        assert!(sim.find("Find in the Graph").is_ok(), "no search");
    }
    let found = |app: &mut App, query: &str| -> Vec<String> {
        let _ = app.update(Message::Graph(GraphMsg::Search(query.to_string())));
        let g = app.proj.type_graph.clone();
        crate::ui::types_found(app)
            .iter()
            .map(|&id| g.nodes[id].name.clone())
            .collect()
    };
    assert_eq!(found(&mut app, "CART"), ["Cart"]);
    // Two that start with it, the more related first; then those that
    // hold it.
    assert_eq!(
        found(&mut app, "r"),
        ["Rate", "Receipt", "Cart", "Customer"]
    );
    // By its file's path.
    assert_eq!(found(&mut app, "people"), ["Customer"]);
    {
        let mut sim = dialog(&app);
        assert!(sim.find("Customer").is_ok());
        assert!(sim.find("MOST USED").is_err(), "the rankings, with a query");
    }
    assert!(found(&mut app, "zzz").is_empty());
    assert!(dialog(&app).find("No Matches").is_ok());
}

/// The list's rankings are of the project's own types: those of a library
/// kept in its tree and of its tests' fixtures are in none of them — they
/// led each, the most used and the most inherited from — and the search
/// finds them all the same.
#[test]
fn the_rankings_are_of_the_projects_own_types() {
    crate::fonts::load();
    let mut files = SHOP.to_vec();
    files.push((
        "vendor/text/glyphs.ts",
        "export class Glyph {}\n\
         export class Run { first?: Glyph }\n\
         export class Face { shown?: Glyph }\n\
         export class Atlas { kept?: Glyph }\n\
         export class Shaper { last?: Glyph }\n",
    ));
    files.push((
        "tests/fixtures/priced.ts",
        "export interface Priced {}\n\
         export class Tea implements Priced {}\n\
         export class Cup implements Priced {}\n\
         export class Pot implements Priced {}\n",
    ));
    let (mut app, _) = type_map("typemap-own", &files);
    app.graph_mode = false;
    let g = app.proj.type_graph.clone();
    let glyph = g.nodes.iter().position(|t| t.name == "Glyph").unwrap();
    assert_eq!(g.used_by(glyph), 4, "the most used of all");
    {
        let mut sim = dialog(&app);
        for own in ["MOST USED", "Cart", "BASE TYPES", "Sellable"] {
            assert!(sim.find(own).is_ok(), "the list does not say {own:?}");
        }
        for brought in ["Glyph", "Run", "Priced", "Tea"] {
            assert!(sim.find(brought).is_err(), "{brought} is ranked");
        }
    }
    let _ = app.update(Message::Graph(GraphMsg::Search("glyph".into())));
    assert!(dialog(&app).find("Glyph").is_ok(), "the search finds it");
    let _ = app.update(Message::Graph(GraphMsg::Search("priced".into())));
    assert!(dialog(&app).find("Priced").is_ok(), "the search finds it");
}

/// Explain All is asked about each type: what it is, from its doc
/// comment, its declaration and its members' — and what it uses each type
/// of the project for, those the panel lists under "Uses", each with the
/// members that name it. Not its bases, which the declaration names.
#[test]
fn explain_all_is_asked_about_each_type_and_what_it_uses() {
    let (app, root) = type_map("typemap-asked", SHOP);
    let files: Vec<PathBuf> = app
        .proj
        .project
        .as_ref()
        .unwrap()
        .files
        .iter()
        .map(|f| f.abs.clone())
        .collect();
    let inputs =
        crate::app::tasks::gather_explain_inputs(files, root.clone(), &explain::Cache::new())
            .expect("the project is there");
    assert_eq!(inputs.types.len(), 9);
    let cart = inputs
        .types
        .iter()
        .find(|t| t.name == "Cart")
        .expect("the cart is asked about");
    assert_eq!(cart.file, root.join("web/shop.ts"));
    assert_eq!((cart.kind.as_str(), cart.ordinal), ("class", 0));
    assert_eq!(
        cart.text,
        "A cart of the shop. It holds the lines a customer picked.\n\
         export class Cart extends Base implements Sellable\n  \
         lines: Line[] = []\n  owner?: Customer\n  total(rate: Rate): Receipt"
    );
    let uses: Vec<(String, &str, &str)> = cart
        .uses
        .iter()
        .map(|used| {
            (
                format!(
                    "{}:{}",
                    clew_core::rel_string(used.key.0.strip_prefix(&root).unwrap()),
                    used.key.1
                ),
                used.kind.as_str(),
                used.through.as_str(),
            )
        })
        .collect();
    assert_eq!(
        uses,
        [
            ("web/people.ts:Customer".to_string(), "class", "owner"),
            ("web/shop.ts:Line".to_string(), "class", "lines"),
            ("web/shop.ts:Rate".to_string(), "class", "total()"),
            ("web/shop.ts:Receipt".to_string(), "class", "total()"),
        ]
    );
    // The same rows as the panel's: what is asked is what is shown.
    let layout = app.proj.graph_layout.clone().expect("a map");
    let shown = crate::ui::node_links(
        &app,
        Overlay::ProjectTypes,
        &layout,
        type_at(&layout, "Cart"),
    );
    let shown: Vec<&str> = shown.to.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(shown, ["Customer", "Line", "Rate", "Receipt"]);
    // One that uses none is asked about all the same: what it is.
    let customer = inputs.types.iter().find(|t| t.name == "Customer").unwrap();
    assert_eq!(customer.text, "export class Customer");
    assert!(customer.uses.is_empty());
    // A call for each, over the project's functions, files and folders.
    let without_types = explain::Inputs {
        types: Vec::new(),
        ..inputs.clone()
    };
    assert_eq!(
        explain::calls_left(inputs, explain::Cache::new()),
        explain::calls_left(without_types, explain::Cache::new()) + 9
    );
}

/// Once Explain All has said, the panel says it: the type's summary at
/// its top in place of its doc comment's line, and under a type it uses —
/// or a type that uses it — what the use is for, in place of the members
/// that name it. A type whose explanation failed says what it said
/// before.
#[test]
fn an_explained_type_says_what_it_is_and_what_each_use_is_for() {
    crate::fonts::load();
    let (mut app, root) = type_map("typemap-why", SHOP);
    let (shop, people) = (root.join("web/shop.ts"), root.join("web/people.ts"));
    let ty = |file: &Path, name: &str| explain::Node::Type {
        file: file.to_path_buf(),
        name: name.to_string(),
        ordinal: 0,
    };
    let entry = |summary: &str, calls: Vec<explain::CallWhy>| explain::Cached {
        calls,
        summary: summary.to_string(),
        prompt_hash: 1,
        detail: None,
        basis: None,
        language: None,
    };
    let why = |file: &Path, name: &str, why: &str| explain::CallWhy {
        to: explain::call_key(file, name, 0),
        why: why.to_string(),
    };
    let (summary, owner, rung) = (
        "What a customer is buying, until it is paid for.",
        "to know whose cart it is",
        "the cart being rung up",
    );
    app.explain_cache_mut().insert(
        ty(&shop, "Cart"),
        entry(
            "What a `customer` is buying, until it is paid for.",
            vec![why(&people, "Customer", &format!("`{owner}`"))],
        ),
    );
    app.explain_cache_mut().insert(
        ty(&shop, "Till"),
        entry("Takes the money.", vec![why(&shop, "Cart", rung)]),
    );
    pick(&mut app, "Cart");
    {
        let mut sim = dialog(&app);
        // Its summary, the reason for a type it uses, and for one that
        // uses it; a use nothing was written for, by its members.
        for shown in [summary, owner, rung, "lines", "cart"] {
            assert!(sim.find(shown).is_ok(), "the panel does not say {shown:?}");
        }
        for gone in [
            "A cart of the shop. It holds the lines a customer picked.",
            "owner",
            "open, last()",
        ] {
            assert!(sim.find(gone).is_err(), "the panel still says {gone:?}");
        }
    }
    // The till's own panel: the same reason, from its side.
    pick(&mut app, "Till");
    {
        let mut sim = dialog(&app);
        for shown in ["Takes the money.", rung] {
            assert!(sim.find(shown).is_ok(), "the panel does not say {shown:?}");
        }
    }
    // An explanation that failed is none.
    app.explain_cache_mut().insert(
        ty(&shop, "Cart"),
        entry(
            &format!("{}: timeout)", explain::FAILED_SUMMARY_PREFIX),
            vec![why(&people, "Customer", owner)],
        ),
    );
    pick(&mut app, "Cart");
    let mut sim = dialog(&app);
    assert!(sim.find(owner).is_err(), "a failed explanation's reason");
    for shown in [
        "A cart of the shop. It holds the lines a customer picked.",
        "owner",
    ] {
        assert!(sim.find(shown).is_ok(), "the panel does not say {shown:?}");
    }
}

/// The Type Graph builds its index by itself: opened before its server is
/// up, it asks the moment the server answers — it waited for a button's
/// press — and, refused while the server still read the project, again
/// once the server has. A build that fails says why on the page.
#[test]
fn the_type_graph_asks_for_its_index_by_itself() {
    use clew_protocol::{ErrorCode, Event};
    let mut app = scanned_app("typemap-unasked");
    // Its index in: a project still read says that first.
    app.proj.indexing = false;
    app.window_width = 1200.0;
    app.window_height = 800.0;
    app.graph_mode = true;
    let says = |app: &App, words: &str| {
        iced_test::simulator(crate::ui::project_graph_modal(app, Overlay::ProjectTypes))
            .find(words)
            .is_ok()
    };
    // No server yet: nothing can be asked, and the page says so.
    let _ = app.update(Message::Graph(GraphMsg::OpenOverlay(Overlay::ProjectTypes)));
    assert!(!app.docs_loading());
    assert!(says(&app, "The Server Isn't Running"));

    // The server answers its handshake: the index is asked for, unasked.
    let mut rx = attach_server(&mut app);
    let _ = app.on_server_ready();
    assert!(took_build_docs(&mut rx), "the index was not asked for");
    assert!(app.docs_loading());
    assert!(says(&app, "Building the API Index…"));

    // Refused for good: said, in the server's words, with nothing to press.
    let asked = app.proj.link.pending_docs.unwrap();
    let _ = app.handle_server_reply(asked, Event::error(ErrorCode::Failed, "the disk is full"));
    assert!(!app.docs_loading());
    assert!(says(&app, "Couldn't Build the API Index"));
    assert!(says(&app, "the disk is full"));
    assert!(!says(&app, "Build the API index"));

    // The server done reading the project again: asked once more.
    app.proj.link.pending_tree_resync = true;
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let _ = app.handle_server_reply(
        app.mint_request_id(),
        Event::Tree {
            root: root.to_string_lossy().into_owned(),
            seq: 1,
            tree: clew_protocol::DirNode {
                dirs: Vec::new(),
                files: Vec::new(),
            },
            files: vec!["src/lib.rs".into()],
            truncated: false,
            tracked_ignored: Vec::new(),
        },
    );
    assert!(
        took_build_docs(&mut rx),
        "the index was not asked for again"
    );
    assert_eq!(app.proj.docs.failed, None, "the old refusal is still said");

    // With the graph closed, nothing is asked on its behalf: an index has
    // come (until one has, the project's own is asked for whenever it may
    // be had — `App::read_docs_ahead`) and gone stale since, which the
    // graph, open, would ask about.
    answer_docs(&mut app, &root, 3);
    let _ = app.update(Message::Graph(GraphMsg::CloseOverlay));
    app.proj.docs.rev = crate::app::docs::DOCS_REV_STALE;
    assert!(!app.docs_fresh());
    while rx.try_recv().is_ok() {}
    let _ = app.on_server_ready();
    assert!(!took_build_docs(&mut rx), "asked for with no graph open");
}
