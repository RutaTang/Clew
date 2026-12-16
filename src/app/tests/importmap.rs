//! The Import Graph's dialog: what a picked file's panel says of its
//! imports, what the map and the list say beside the title, and what the
//! list's search finds.

use super::*;

/// A shop of four files: `main` declares the other three and uses two of
/// them, the cart prices and taxes, and pricing and tax use one another —
/// a cycle. Two of them import `std`, one `serde`.
const SHOP: &[(&str, &str)] = &[
    (
        "src/main.rs",
        "mod cart;\nmod pricing;\nmod tax;\nuse cart::Cart;\nuse pricing::{Rate, price};\n\n\
         fn main() {\n    let _ = (Cart, Rate, price());\n}\n",
    ),
    (
        "src/cart.rs",
        "use crate::tax::*;\nuse crate::pricing::price;\nuse std::fmt;\n\npub struct Cart;\n\n\
         pub fn total() -> u32 {\n    price() + rate()\n}\n",
    ),
    (
        "src/pricing.rs",
        "use crate::tax::rate;\nuse serde::Serialize;\nuse std::fmt;\n\npub struct Rate;\n\n\
         pub fn price() -> u32 {\n    rate()\n}\n",
    ),
    (
        "src/tax.rs",
        "use crate::pricing::Rate;\n\npub fn rate() -> u32 {\n    let _ = Rate;\n    2\n}\n",
    ),
];

/// The Import Graph open on `files`, resolved and laid out.
fn import_map(tag: &str, files: &[(&str, &str)]) -> (App, PathBuf) {
    let (mut app, root) = calls_project(tag, files, true);
    app.graph_mode = true;
    let opened = app.update(Message::Graph(GraphMsg::OpenOverlay(
        Overlay::ProjectImports,
    )));
    settle_graphs(&mut app, opened);
    app.window_width = 1200.0;
    app.window_height = 800.0;
    (app, root)
}

/// The node of the file named `name`.
fn file_at(layout: &crate::graphlayout::Layout, name: &str) -> usize {
    layout
        .nodes
        .iter()
        .position(|n| n.file.file_name().is_some_and(|f| f == name))
        .unwrap_or_else(|| panic!("no node of {name}"))
}

/// `layout` without the files named `gone`: a map of a part of a project.
fn without(layout: &crate::graphlayout::Layout, gone: &[&str]) -> crate::graphlayout::Layout {
    let kept: Vec<usize> = (0..layout.nodes.len())
        .filter(|&i| {
            !gone
                .iter()
                .any(|name| layout.nodes[i].file.file_name().is_some_and(|f| f == *name))
        })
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
        crate::ui::project_graph_modal(app, Overlay::ProjectImports),
    )
}

fn said(list: &[crate::ui::Linked]) -> Vec<(&str, &str, Option<&str>)> {
    list.iter()
        .map(|l| (l.name.as_str(), l.place.as_str(), l.takes.as_deref()))
        .collect()
}

/// A picked file's panel names the files that import it and the files it
/// imports, each by its name and its folder — once: by the map's label
/// and its path a row said `cart.rs` and then `src/cart.rs` — and under
/// each what the import takes, in the import's own words: the names a
/// `use` brings in, `*` for a glob, a declaration as `mod name`. A file
/// of a cycle says, first, which files it is in one with.
#[test]
fn a_picked_files_panel_says_what_each_import_takes() {
    crate::fonts::load();
    let (mut app, _) = import_map("importmap-panel", SHOP);
    let layout = app.proj.graph_layout.clone().expect("a map");
    let pricing = file_at(&layout, "pricing.rs");
    let links = crate::ui::node_links(&app, Overlay::ProjectImports, &layout, pricing);
    assert_eq!(
        said(&links.from),
        [
            ("cart.rs", "src", Some("price")),
            ("main.rs", "src", Some("mod pricing, Rate, price")),
            ("tax.rs", "src", Some("Rate")),
        ]
    );
    assert_eq!(said(&links.to), [("tax.rs", "src", Some("rate"))]);
    assert_eq!(said(&links.cycle), [("tax.rs", "src", None)]);
    assert!(
        links.from.iter().all(|l| l.node.is_some()),
        "all on the map"
    );
    // A glob, and a file that only declares another.
    let tax = crate::ui::node_links(
        &app,
        Overlay::ProjectImports,
        &layout,
        file_at(&layout, "tax.rs"),
    );
    assert_eq!(
        said(&tax.from),
        [
            ("cart.rs", "src", Some("tax::*")),
            ("main.rs", "src", Some("mod tax")),
            ("pricing.rs", "src", Some("rate")),
        ]
    );
    // A file in no cycle has no such list.
    let cart = crate::ui::node_links(
        &app,
        Overlay::ProjectImports,
        &layout,
        file_at(&layout, "cart.rs"),
    );
    assert!(cart.cycle.is_empty());

    let pick = crate::ui::node_pick(&layout, Overlay::ProjectImports, pricing).unwrap();
    let _ = app.update(Message::Graph(GraphMsg::Picked(Some(pick))));
    let mut sim = dialog(&app);
    for shown in [
        "pricing.rs",
        "Rust",
        "IN A CYCLE WITH",
        "IMPORTED BY",
        "IMPORTS",
        "mod pricing, Rate, price",
        "rate",
        "Open Code",
    ] {
        assert!(sim.find(shown).is_ok(), "{shown} is not in the panel");
    }
    for unsaid in ["src/pricing.rs", "src/cart.rs", "src/tax.rs"] {
        assert!(sim.find(unsaid).is_err(), "{unsaid}: a name said twice");
    }
    // A row picks its file, and the camera goes to it.
    let _ = sim.click("cart.rs");
    let sent: Vec<Message> = sim.into_messages().collect();
    assert!(
        sent.iter().any(|m| matches!(
            m,
            Message::Graph(GraphMsg::GoTo(p)) if p.label == "cart.rs"
        )),
        "{sent:?}"
    );
}

/// The panel of a file on a map of a part of the project names every
/// file that imports it, drawn or not: the map's arrows alone said of a
/// file ninety import that the forty-five it drew do, where the list a
/// click away said ninety. One the map left out opens — an importer at
/// its import of the file, an imported file as the reader left it.
#[test]
fn a_panel_names_the_files_the_map_left_out() {
    crate::fonts::load();
    let (mut app, root) = import_map("importmap-left-out", SHOP);
    let whole = app.proj.graph_layout.clone().expect("a map");
    let part = without(&whole, &["cart.rs", "tax.rs"]);
    assert_eq!(part.nodes.len(), 2);
    app.proj.graph_layout = Some(part.clone());
    app.proj.graph_layout_rev = crate::ui::next_layout_rev();
    let pricing = file_at(&part, "pricing.rs");
    let links = crate::ui::node_links(&app, Overlay::ProjectImports, &part, pricing);
    let drawn = |list: &[crate::ui::Linked]| -> Vec<(String, bool, usize)> {
        list.iter()
            .map(|l| (l.name.clone(), l.node.is_some(), l.line))
            .collect()
    };
    assert_eq!(
        drawn(&links.from),
        [
            // Its import of pricing is its second line.
            ("cart.rs".to_string(), false, 2),
            ("main.rs".to_string(), true, 2),
            ("tax.rs".to_string(), false, 1),
        ]
    );
    assert_eq!(drawn(&links.to), [("tax.rs".to_string(), false, 0)]);

    let pick = crate::ui::node_pick(&part, Overlay::ProjectImports, pricing).unwrap();
    let _ = app.update(Message::Graph(GraphMsg::Picked(Some(pick))));
    let press = |app: &App, row: &str| -> Vec<Message> {
        let mut sim = dialog(app);
        let _ = sim.click(row);
        sim.into_messages().collect()
    };
    let sent = press(&app, "cart.rs");
    assert!(
        sent.iter().any(|m| matches!(
            m,
            Message::Graph(GraphMsg::OverlayOpenAt { abs, line: 2 }) if *abs == root.join("src/cart.rs")
        )),
        "{sent:?}"
    );
    // The first row of that name: the file it is in a cycle with.
    let sent = press(&app, "tax.rs");
    assert!(
        sent.iter().any(|m| matches!(
            m,
            Message::Graph(GraphMsg::OverlayOpenImports(f)) if *f == root.join("src/tax.rs")
        )),
        "{sent:?}"
    );
}

/// What an import takes, by its language: a Rust `use`'s last name — a
/// glob's with the module it reads — and nothing for one of the module
/// itself; a Python name read out of a package's own file; nothing where
/// the import is a way to the file. Said in a line as the language
/// writes it, the names passed on in one `pub use`.
#[test]
fn an_import_says_what_it_takes_where_its_text_does() {
    use crate::imports::{Edge, EdgeKind, Target};
    use crate::ui::Taken;
    let taken = |lang: &str, specifier: &str, kind: EdgeKind, target: &str| {
        let target = PathBuf::from(target);
        let edge = Edge {
            target: Target::Internal(target.clone()),
            specifier: specifier.into(),
            line: 1,
            kind,
        };
        crate::ui::import_taken(Some(lang), &edge, &target)
    };
    let name = |name: &str| Some(Taken::Name(name.into()));
    let model = "/p/src/app/model.rs";
    for (specifier, kind, target, takes) in [
        (
            "crate::app::model::AskTurn",
            EdgeKind::Use,
            model,
            name("AskTurn"),
        ),
        ("crate::app::model", EdgeKind::Use, model, None),
        ("crate::app", EdgeKind::Use, "/p/src/app/mod.rs", None),
        (
            "crate::app::prelude::*",
            EdgeKind::Use,
            "/p/src/app/prelude.rs",
            name("prelude::*"),
        ),
        (
            "super::*",
            EdgeKind::Enclosing,
            "/p/src/app.rs",
            name("super::*"),
        ),
        (
            "model",
            EdgeKind::ModDecl,
            model,
            Some(Taken::Mod("model".into())),
        ),
        (
            "pub model::AskTurn",
            EdgeKind::Reexport,
            model,
            Some(Taken::Reexport("AskTurn".into())),
        ),
    ] {
        assert_eq!(taken("rust", specifier, kind, target), takes, "{specifier}");
    }
    assert_eq!(
        taken(
            "python",
            "shop:payments",
            EdgeKind::Use,
            "/p/shop/__init__.py"
        ),
        name("payments")
    );
    for (lang, specifier, target) in [
        ("python", "shop:payments", "/p/shop/payments.py"),
        ("python", ".sibling", "/p/shop/sibling.py"),
        ("typescript", "./util", "/p/src/util.ts"),
        ("go", "example.com/shop/cart", "/p/cart/cart.go"),
    ] {
        assert_eq!(taken(lang, specifier, EdgeKind::Use, target), None);
    }

    let names = |n: usize| -> Vec<Taken> { (0..n).map(|i| Taken::Name(format!("n{i}"))).collect() };
    assert_eq!(crate::ui::taken_said(&[]), None);
    assert_eq!(
        crate::ui::taken_said(&[
            Taken::Reexport("arch_home".into()),
            Taken::Name("Role".into()),
            Taken::Mod("archpage".into()),
            Taken::Reexport("arch_zoom".into()),
        ])
        .as_deref(),
        Some("mod archpage, Role, pub use {arch_home, arch_zoom}")
    );
    assert_eq!(
        crate::ui::taken_said(&[Taken::Reexport("arch_home".into())]).as_deref(),
        Some("pub use arch_home")
    );
    // One more than the line holds is named: "+1" took its room.
    assert_eq!(
        crate::ui::taken_said(&names(7)).as_deref(),
        Some("n0, n1, n2, n3, n4, n5, n6")
    );
    assert_eq!(
        crate::ui::taken_said(&names(9)).as_deref(),
        Some("n0, n1, n2, n3, n4, n5, +3")
    );
}

/// The Import Graph's map says beside its title what it draws, as the
/// Call Graph's does: its files — of how many, where it draws a part of
/// the project's, and which those are under the pointer — the imports
/// between them, and the cycles. It said nothing: a map of 160 of a
/// project's 532 files read as the whole project.
#[test]
fn the_import_map_says_what_it_draws_beside_its_title() {
    crate::fonts::load();
    let (mut app, _) = import_map("importmap-chips", SHOP);
    let layout = app.proj.graph_layout.clone().expect("a map");
    let words = |app: &App| -> Vec<(String, bool)> {
        crate::ui::imports_drawn(app)
            .expect("a map of it")
            .into_iter()
            .map(|count| (count.words, count.tip.is_some()))
            .collect()
    };
    assert_eq!(
        words(&app),
        [
            ("4 files".to_string(), false),
            (format!("{} imports", layout.edges.len()), false),
            ("1 cycle".to_string(), false),
        ]
    );
    {
        let mut sim = dialog(&app);
        for chip in ["4 files", "1 cycle"] {
            assert!(sim.find(chip).is_ok(), "{chip} is not beside the title");
        }
    }
    // A map of a part of them.
    let part = without(&layout, &["cart.rs", "tax.rs"]);
    assert_eq!(part.edges.len(), 1, "main.rs imports pricing.rs");
    app.proj.graph_layout = Some(part);
    assert_eq!(
        words(&app),
        [
            ("2 of 4 files".to_string(), true),
            ("1 import".to_string(), false),
            ("1 cycle".to_string(), false),
        ]
    );
}

/// The Import Graph's list: its counts in the title's chips, in plain
/// words ("7 imports", not "7 internal edges"); its two rankings headed
/// in plain words too; a cycle's files rows as any of the list's, each
/// opened by a press — a cycle was a line of bare names joined by arrows,
/// in the warning's colour, that no press opened; and the external
/// packages a row each, the one the most files import first.
#[test]
fn the_import_list_is_said_in_plain_words_and_rows() {
    crate::fonts::load();
    let (mut app, root) = import_map("importmap-list", SHOP);
    let _ = app.update(Message::Graph(GraphMsg::OverlayViewToggle));
    assert!(!app.graph_mode, "precondition: the list");
    let edges = app.proj.import_graph.internal_edge_count();
    assert_eq!(
        crate::ui::listed(&app, Overlay::ProjectImports).expect("a list of it"),
        [
            "4 files".to_string(),
            format!("{edges} imports"),
            "2 external packages".to_string(),
            "1 cycle".to_string(),
        ]
    );
    assert_eq!(
        app.proj.import_ranks.externals,
        [("std".to_string(), 2), ("serde".to_string(), 1)]
    );
    let mut list = dialog(&app);
    for shown in [
        "IMPORT CYCLES",
        "MOST IMPORTED",
        "IMPORTS THE MOST",
        "EXTERNAL PACKAGES",
        "std",
        "serde",
        "imported by 2",
    ] {
        assert!(list.find(shown).is_ok(), "{shown} is not in the list");
    }
    for unsaid in [
        "MOST DEPENDED-ON (FAN-IN)",
        "MOST DEPENDENCIES (FAN-OUT)",
        "serde, std",
        "↺ pricing.rs → tax.rs",
        "↺ tax.rs → pricing.rs",
    ] {
        assert!(list.find(unsaid).is_err(), "{unsaid}");
    }
    // The first row of a file of the cycle is the cycle's own: pressed,
    // it opens the file.
    let cycle = &app.proj.import_cycles[0];
    let first = cycle[0].file_name().unwrap().to_string_lossy().into_owned();
    let _ = list.click(first.as_str());
    let sent: Vec<Message> = list.into_messages().collect();
    assert!(
        sent.iter().any(|m| matches!(
            m,
            Message::Graph(GraphMsg::OverlayOpenImports(f)) if *f == root.join("src").join(&first)
        )),
        "{sent:?}"
    );
}

/// The Import Graph's list has the map's search, as the Call Graph's has:
/// it finds every file of the graph — its rankings name a dozen each —
/// by name, the best match first, and by a folder over it; and the
/// external packages by name.
#[test]
fn the_import_list_finds_files_and_packages() {
    crate::fonts::load();
    let (mut app, _) = import_map("importmap-list-search", SHOP);
    let _ = app.update(Message::Graph(GraphMsg::OverlayViewToggle));
    assert!(!app.graph_mode, "precondition: the list");
    assert!(crate::ui::list_is_searched(Overlay::ProjectImports));
    let found = |app: &App| -> (Vec<String>, Vec<String>) {
        let ranks = &app.proj.import_ranks;
        let found = crate::ui::imports_found(app);
        (
            found
                .files
                .iter()
                .map(|&at| {
                    let name = ranks.all[at].path.file_name().unwrap();
                    name.to_string_lossy().into_owned()
                })
                .collect(),
            found
                .packages
                .iter()
                .map(|&at| ranks.externals[at].0.clone())
                .collect(),
        )
    };
    assert_eq!(found(&app), (vec![], vec![]), "nothing typed");
    let _ = app.update(Message::Graph(GraphMsg::Search("PRIC".into())));
    assert_eq!(found(&app), (vec!["pricing.rs".to_string()], vec![]));
    {
        let mut list = dialog(&app);
        assert!(list.find("pricing.rs").is_ok());
        assert!(list.find("imported by 3").is_ok(), "who imports it");
        assert!(
            list.find("MOST IMPORTED").is_err(),
            "the rankings under what was found"
        );
    }
    // A name that is the query before one that holds it; then a folder.
    let _ = app.update(Message::Graph(GraphMsg::Search("tax".into())));
    assert_eq!(found(&app).0, ["tax.rs"]);
    let _ = app.update(Message::Graph(GraphMsg::Search("src".into())));
    assert_eq!(found(&app).0.len(), 4, "every file under the folder");
    let _ = app.update(Message::Graph(GraphMsg::Search("ser".into())));
    assert_eq!(found(&app), (vec![], vec!["serde".to_string()]));
    {
        let mut list = dialog(&app);
        assert!(list.find("serde").is_ok());
        assert!(list.find("EXTERNAL PACKAGES").is_ok());
    }
    let _ = app.update(Message::Graph(GraphMsg::Search("zzz".into())));
    assert!(dialog(&app).find("No Matches").is_ok());
}

/// What `file`'s entry would be asked a reason for: each file it imports,
/// by its path under `root`, and how the code wrote it.
fn asked_of(inputs: &explain::Inputs, root: &Path, file: &str) -> Vec<(String, String)> {
    inputs
        .files
        .iter()
        .find(|f| f.path == root.join(file))
        .unwrap_or_else(|| panic!("{file} is not explained"))
        .imports
        .iter()
        .map(|import| {
            (
                clew_core::rel_string(import.file.strip_prefix(root).unwrap()),
                import.written.clone(),
            )
        })
        .collect()
}

/// Explain All is handed, for each file, the files of the project it
/// imports — resolved as the Import Graph resolves them, a crate named
/// from its examples through its manifest — each once, with the
/// statements that bring it in. A `mod` declaration imports nothing: a
/// file only declared is not asked about.
#[test]
fn explain_all_is_told_what_each_file_imports() {
    let (app, root) = import_map("importmap-asked", SHOP);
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
    assert_eq!(
        asked_of(&inputs, &root, "src/main.rs"),
        [
            ("src/cart.rs".to_string(), "use cart::Cart".to_string()),
            (
                "src/pricing.rs".to_string(),
                "use pricing::Rate, use pricing::price".to_string()
            ),
        ],
        "tax.rs is declared, and not imported"
    );
    assert_eq!(
        asked_of(&inputs, &root, "src/cart.rs"),
        [
            (
                "src/pricing.rs".to_string(),
                "use crate::pricing::price".to_string()
            ),
            ("src/tax.rs".to_string(), "use crate::tax::*".to_string()),
        ],
        "std is no file of the project"
    );
    // The same rows as the panel's: what is asked is what is shown.
    let layout = app.proj.graph_layout.clone().expect("a map");
    let cart = crate::ui::node_links(
        &app,
        Overlay::ProjectImports,
        &layout,
        file_at(&layout, "cart.rs"),
    );
    let mut shown: Vec<&str> = cart.to.iter().map(|l| l.name.as_str()).collect();
    shown.sort();
    assert_eq!(shown, ["pricing.rs", "tax.rs"]);

    // A crate used by its name, from outside its `src`.
    let (app, root) = import_map(
        "importmap-asked-crate",
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"shop-kit\"\nversion = \"0.1.0\"\n",
            ),
            (
                "src/lib.rs",
                "pub struct Kit;\npub fn open() -> Kit {\n    Kit\n}\n",
            ),
            (
                "examples/demo.rs",
                "use shop_kit::{Kit, open};\n\nfn main() {\n    let _: Kit = open();\n}\n",
            ),
        ],
    );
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
    assert_eq!(
        asked_of(&inputs, &root, "examples/demo.rs"),
        [(
            "src/lib.rs".to_string(),
            "use shop_kit::Kit, use shop_kit::open".to_string()
        )]
    );
    assert!(asked_of(&inputs, &root, "src/lib.rs").is_empty());
}

/// Under a row of a picked file's panel, why the one file imports the
/// other — the importing file's reason, as Explain All wrote it with that
/// file's summary — on the list of what imports it and on the list of
/// what it imports alike. An import nothing has explained says what it
/// takes, as before; so does one whose file's explanation failed.
#[test]
fn an_explained_import_says_what_it_is_for() {
    crate::fonts::load();
    let (mut app, root) = import_map("importmap-why", SHOP);
    let layout = app.proj.graph_layout.clone().expect("a map");
    let (cart, pricing) = (root.join("src/cart.rs"), root.join("src/pricing.rs"));
    let reason = "to price each line of the cart";
    let entry = |summary: &str, calls: Vec<explain::CallWhy>| explain::Cached {
        calls,
        summary: summary.to_string(),
        prompt_hash: 1,
        detail: None,
        basis: None,
        language: None,
    };
    let why = |file: &Path, why: &str| explain::CallWhy {
        to: explain::call_key(file, "", 0),
        why: why.to_string(),
    };
    app.explain_cache_mut().insert(
        explain::Node::File(cart.clone()),
        entry(
            "Holds the cart.",
            vec![why(&pricing, &format!("`{reason}`"))],
        ),
    );
    assert_eq!(
        explain::file_key(&pricing),
        (pricing.clone(), String::new(), 0)
    );

    // pricing.rs picked: cart.rs imports it, for that reason.
    let pick = crate::ui::node_pick(
        &layout,
        Overlay::ProjectImports,
        file_at(&layout, "pricing.rs"),
    )
    .unwrap();
    let _ = app.update(Message::Graph(GraphMsg::Picked(Some(pick))));
    {
        let mut sim = dialog(&app);
        for shown in [reason, "mod pricing, Rate, price", "Rate"] {
            assert!(sim.find(shown).is_ok(), "the panel does not say {shown:?}");
        }
        assert!(
            sim.find("price").is_err(),
            "the names it takes, under the reason it is taken for"
        );
    }
    // cart.rs picked: it imports pricing.rs, for the same reason; tax.rs,
    // which it wrote none for, by what it takes.
    let pick = crate::ui::node_pick(
        &layout,
        Overlay::ProjectImports,
        file_at(&layout, "cart.rs"),
    )
    .unwrap();
    let _ = app.update(Message::Graph(GraphMsg::Picked(Some(pick))));
    {
        let mut sim = dialog(&app);
        for shown in [reason, "tax::*"] {
            assert!(sim.find(shown).is_ok(), "the panel does not say {shown:?}");
        }
    }
    // A file whose explanation failed gives no reason.
    app.explain_cache_mut().insert(
        explain::Node::File(cart.clone()),
        entry(
            &format!("{}: timeout)", explain::FAILED_SUMMARY_PREFIX),
            vec![why(&pricing, reason)],
        ),
    );
    let mut sim = dialog(&app);
    assert!(sim.find(reason).is_err(), "a failed explanation's reason");
    assert!(sim.find("price").is_ok(), "what it takes, said again");
}
