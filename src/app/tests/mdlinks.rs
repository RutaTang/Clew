//! Markdown files in the Import Graph: a link from a page to another file
//! of the project is an arrow there, and nothing else reads it as an
//! import.

use super::*;
use crate::imports::{EdgeKind, Target};

/// Notes beside a small program. The README links to the guide, to the
/// `docs` folder (its README), to the program's entry, to a page that is
/// not there, to the web and to a place in itself; the docs' README links
/// to the guide without its extension and back; the guide links to a file
/// from the project's top, and back.
const NOTES: &[(&str, &str)] = &[
    (
        "README.md",
        "# Shop\n\nRead the [guide](docs/guide.md#start) and the [docs](docs/).\n\
         It starts in [main](src/main.rs). See [more](missing.md),\n\
         [the site](https://example.com/shop.md) and [the top](#shop).\n",
    ),
    (
        "docs/README.md",
        "# Docs\n\nThe [guide](guide) and [home](../README.md).\n",
    ),
    (
        "docs/guide.md",
        "# Guide\n\nThe rate is in [tax](/src/tax.rs). Back [home](../README.md).\n",
    ),
    (
        "src/main.rs",
        "mod tax;\n\nfn main() {\n    let _ = tax::rate();\n}\n",
    ),
    ("src/tax.rs", "pub fn rate() -> u32 {\n    2\n}\n"),
];

/// A page's links to files of the project are its imports — resolved from
/// its folder, from the project's top, to a page named without its
/// extension and to a folder's README — and a link that names no file is
/// kept as one that leads nowhere. They are links, not dependencies: pages
/// that link to each other are no cycle, and a file a page links to is
/// reached from it, not imported by it.
#[test]
fn a_pages_links_are_its_imports() {
    let (app, root) = calls_project("mdlinks-graph", NOTES, true);
    let g = &app.proj.import_graph;
    let at = |rel: &str| root.join(rel);
    let internal = |rel: &str| -> Vec<PathBuf> {
        g.imports(&at(rel))
            .iter()
            .filter_map(|edge| match &edge.target {
                Target::Internal(to) => Some(to.clone()),
                _ => None,
            })
            .collect()
    };
    assert_eq!(
        internal("README.md"),
        [at("docs/guide.md"), at("docs/README.md"), at("src/main.rs")]
    );
    assert_eq!(
        internal("docs/README.md"),
        [at("docs/guide.md"), at("README.md")]
    );
    assert_eq!(
        internal("docs/guide.md"),
        [at("src/tax.rs"), at("README.md")]
    );
    let readme = g.imports(&at("README.md"));
    assert!(readme.iter().all(|edge| edge.kind == EdgeKind::Link));
    assert_eq!(readme[0].line, 3, "where the link is written");
    // The page that is not there; the web and the page itself are no files.
    let nowhere: Vec<&Target> = readme
        .iter()
        .map(|edge| &edge.target)
        .filter(|target| !matches!(target, Target::Internal(_)))
        .collect();
    assert_eq!(nowhere, [&Target::Unresolved("missing.md".into())]);

    assert!(g.cycles().is_empty(), "{:?}", g.cycles());
    assert!(app.proj.import_cycles.is_empty());
    // Who imports a file is the code that does; who reaches it, the pages too.
    assert_eq!(g.importers(&at("src/tax.rs")), [at("src/main.rs")]);
    assert_eq!(
        g.reached_from(&at("src/tax.rs")),
        [at("docs/guide.md"), at("src/main.rs")]
    );
    assert!(g.importers(&at("src/main.rs")).is_empty());
    assert_eq!(g.fan_in(&at("README.md")), 2);

    // Nothing of a page is a symbol, and nothing of the program changed.
    assert!(!app.proj.symbol_index_by_file.contains_key(&at("README.md")));
    assert!(
        app.proj
            .symbol_index_by_file
            .contains_key(&at("src/tax.rs"))
    );
}

/// The Import Graph draws the pages with the code, each link an arrow, and
/// its filter lists Markdown as a language of the project: ticked alone,
/// the notes and the links between them are what is shown.
#[test]
fn the_import_graph_draws_pages_and_their_links() {
    crate::fonts::load();
    let imports = Overlay::ProjectImports;
    let (mut app, root) = calls_project("mdlinks-map", NOTES, true);
    app.graph_mode = true;
    app.window_width = 1200.0;
    app.window_height = 800.0;
    let opened = app.update(Message::Graph(GraphMsg::OpenOverlay(imports)));
    settle_graphs(&mut app, opened);
    let files = |app: &App| -> Vec<String> {
        let layout = app.proj.graph_layout.as_ref().expect("a map");
        let mut files: Vec<String> = layout
            .nodes
            .iter()
            .map(|node| {
                let rel = node.file.strip_prefix(&root).unwrap();
                rel.to_string_lossy().replace('\\', "/")
            })
            .collect();
        files.sort();
        files
    };
    assert_eq!(
        files(&app),
        [
            "README.md",
            "docs/README.md",
            "docs/guide.md",
            "src/main.rs",
            "src/tax.rs"
        ]
    );
    // Seven links between files, and the program's one import.
    let edges = |app: &App| app.proj.graph_layout.as_ref().unwrap().edges.len();
    assert_eq!(edges(&app), 8);
    let rows: Vec<(String, bool)> = crate::ui::language_rows(&app, imports)
        .into_iter()
        .map(|(said, ticked, _)| (said, ticked))
        .collect();
    assert_eq!(
        rows,
        [
            ("All Languages".to_string(), true),
            ("Markdown".to_string(), false),
            ("Rust".to_string(), false),
        ]
    );

    let ticked = app.update(Message::Graph(GraphMsg::ToggleLanguage(Some("markdown"))));
    settle_graphs(&mut app, ticked);
    assert_eq!(
        files(&app),
        ["README.md", "docs/README.md", "docs/guide.md"]
    );
    assert_eq!(edges(&app), 5, "the links among the pages");
    let chips: Vec<String> = crate::ui::imports_drawn(&app)
        .expect("a map of it")
        .into_iter()
        .map(|count| count.words)
        .collect();
    assert_eq!(chips, ["3 files", "5 imports", "0 cycles"]);

    // The Call Graph is the program's: one language, nothing to filter.
    let opened = app.update(Message::Graph(GraphMsg::OpenOverlay(Overlay::ProjectCalls)));
    settle_graphs(&mut app, opened);
    assert_eq!(app.graph_languages(Overlay::ProjectCalls), ["rust"]);
    assert!(crate::ui::language_rows(&app, Overlay::ProjectCalls).is_empty());
    assert!(app.graph_only(Overlay::ProjectCalls).is_all());
}

/// A link pressed on a page opens what the graph's arrow goes to: a page
/// named without its extension, and a folder's README.
#[test]
fn a_pressed_link_opens_what_its_arrow_reaches() {
    let (app, root) = calls_project("mdlinks-press", NOTES, true);
    let opens = |url: &str| app.resolve_project_link(url).map(|(file, _)| file);
    assert_eq!(opens("docs/guide.md"), Some(root.join("docs/guide.md")));
    assert_eq!(opens("docs/guide#start"), Some(root.join("docs/guide.md")));
    assert_eq!(opens("docs"), Some(root.join("docs/README.md")));
    assert_eq!(opens("docs/"), Some(root.join("docs/README.md")));
    assert_eq!(opens("src/tax.rs"), Some(root.join("src/tax.rs")));
}

/// What is read beside a file when a question is asked of it, and what a
/// document is part of, ask who imports it: a page that links to a chapter
/// is not the book the chapter belongs to.
#[test]
fn a_page_that_links_to_a_chapter_is_not_its_document() {
    let (app, root) = calls_project(
        "mdlinks-book",
        &[
            (
                "README.md",
                "# Book\n\nThe [first chapter](chapters/one.tex) and the [book](book.tex).\n",
            ),
            (
                "book.tex",
                "\\documentclass{book}\n\\begin{document}\n\\input{chapters/one}\n\\end{document}\n",
            ),
            ("chapters/one.tex", "\\chapter{One}\nText.\n"),
        ],
        true,
    );
    let g = &app.proj.import_graph;
    let chapter = root.join("chapters/one.tex");
    assert_eq!(g.importers(&chapter), [root.join("book.tex")]);
    assert_eq!(
        g.reached_from(&chapter),
        [root.join("README.md"), root.join("book.tex")]
    );
    assert_eq!(
        crate::app::documents::whole::main_of(g, &chapter, None),
        Some(root.join("book.tex"))
    );
    assert!(g.cycles().is_empty());
}
