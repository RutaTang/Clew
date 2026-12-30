//! The Statistics page's bar of the languages, the Search view's files
//! over their matches, the Docs list's files, the margin's call rows, a
//! kind's chip and a weak spot's question.

use super::*;

/// Every container `sim` draws that is `high` high: where it is.
pub(super) fn boxes_high(sim: &mut Sim<'_>, high: f32) -> Vec<Rectangle> {
    use iced_test::selector::Candidate;
    let found = Arc::new(std::sync::Mutex::new(Vec::new()));
    let into = found.clone();
    let _ = sim.find(move |c: Candidate<'_>| -> Option<()> {
        if let Candidate::Container {
            visible_bounds: Some(bounds),
            ..
        } = c
            && (bounds.height - high).abs() < 0.01
        {
            into.lock().unwrap().push(bounds);
        }
        None
    });
    found.lock().unwrap().clone()
}

/// The Statistics page's bar of the languages has a stretch for each,
/// however little of the code it is, with room between one and the next,
/// and round ends. A language with a ten-thousandth of the code had a
/// stretch a tenth of a point wide, in the table and nowhere in the bar,
/// and the stretches ran into one flat band. The tables under it are
/// numbers alone: a bar after each share, and after each of the largest
/// files' lines, was drawn and taken out ("what does this progress bar
/// mean?", "seems not necessary").
#[test]
fn the_stats_pages_bar_shows_every_language_apart() {
    crate::fonts::load();
    let mut app = reader_app();
    let lang = |name: &str, code: usize| crate::stats::LangStat {
        name: name.into(),
        files: 1,
        code,
        comments: 0,
        blanks: 0,
    };
    app.proj.stats.report = Some(crate::stats::StatsReport {
        totals: clew_protocol::Totals {
            files: 3,
            code: 100_011,
            ..Default::default()
        },
        langs: vec![lang("Rust", 100_000), lang("Shell", 10), lang("CSS", 1)],
        data: Vec::new(),
        top_files: vec![clew_protocol::FileStat {
            rel: "src/main.rs".into(),
            lang: "Rust".into(),
            code: 800,
            lines: 800,
        }],
        skipped: 0,
    });
    app.proj.stats.showing = true;
    let mut sim = iced_test::Simulator::with_size(
        Default::default(),
        Size::new(1200.0, 800.0),
        crate::ui::pane_area(&app),
    );
    let right = |r: Rectangle| r.x + r.width;
    // The bar itself (and what holds it, as wide), then its three
    // stretches from the left.
    let mut parts = boxes_high(&mut sim, 8.0);
    parts.sort_by(|a, b| a.x.total_cmp(&b.x).then(b.width.total_cmp(&a.width)));
    let bar = parts[0];
    let stretches: Vec<Rectangle> = parts
        .iter()
        .copied()
        .filter(|part| part.width < bar.width - 0.5)
        .collect();
    assert_eq!(stretches.len(), 3, "{parts:?}");
    assert!(
        (stretches[0].x - bar.x).abs() < 0.5 && (right(stretches[2]) - right(bar)).abs() < 0.5,
        "from end to end of {bar:?}: {stretches:?}"
    );
    for pair in stretches.windows(2) {
        assert!(
            (pair[1].x - right(pair[0]) - 2.0).abs() < 0.5,
            "two points apart: {pair:?}"
        );
    }
    assert!(
        stretches.iter().all(|stretch| stretch.width >= 2.0),
        "each wide enough to be seen: {stretches:?}"
    );
    assert!(stretches[0].width > 0.95 * bar.width, "{stretches:?}");
    // No bar in the tables: nothing as thin as one was.
    assert!(shows(&mut sim, "100.0%") && shows(&mut sim, "800"));
    assert!(boxes_high(&mut sim, 4.0).is_empty());
}

/// The Search view heads a file's matches with the file as the Progress
/// view names one — its name, then the folder it is in — with how many
/// matches at the row's end, and each match's line under that number, at
/// its own row's end. The file's row opens it at its first match. A file
/// was its whole path in small grey print, dimmer than its matches and
/// clipped at the panel's edge before its name; a folder too long for the
/// row lets its middle go.
#[test]
fn the_search_view_names_each_file_over_its_matches() {
    crate::fonts::load();
    let mut app = reader_app();
    app.proj.search.ran = true;
    let hit = |rel: &str, line: usize, preview: &str| crate::search::SearchHit {
        abs: PathBuf::from("/nonexistent/clew-ui-test").join(rel),
        rel: rel.into(),
        line,
        preview: preview.into(),
    };
    let deep = "a_rather_long_folder_name/and_another_one_below_it/deep/cart.rs";
    app.proj.search.hits = vec![
        hit("src/shop/tax.rs", 3, "fn rate() {"),
        hit("src/shop/tax.rs", 1204, "fn rate_of() {"),
        hit("lib.rs", 7, "use rate;"),
        hit(deep, 9, "rate();"),
    ];
    let width = app.sidebar_width;
    let view = || {
        iced_test::Simulator::with_size(
            Default::default(),
            Size::new(width, 600.0),
            crate::ui::sidebar::search_tab(&app),
        )
    };
    let mut sim = view();
    let at = |sim: &mut Sim<'_>, words: &str| {
        text_at(sim, |t| t == words, 0).unwrap_or_else(|| panic!("{words}"))
    };
    let right = |r: Rectangle| r.x + r.width;
    assert!(!shows(&mut sim, "src/shop/tax.rs"), "the path as one word");
    let (name, folder, count) = (
        at(&mut sim, "tax.rs"),
        at(&mut sim, "src/shop"),
        at(&mut sim, "2"),
    );
    assert!(
        folder.x > right(name) && right(folder) < count.x,
        "name, folder, count: {name:?} {folder:?} {count:?}"
    );
    assert!(
        (folder.center_y() - name.center_y()).abs() < 2.0
            && (count.center_y() - name.center_y()).abs() < 2.0,
        "on one line: {name:?} {folder:?} {count:?}"
    );
    // Each match's line at its row's end, under its file's count; the
    // rows one under another.
    let (first, second) = (at(&mut sim, "3"), at(&mut sim, "1204"));
    assert!(
        (right(first) - right(count)).abs() < 0.5 && (right(second) - right(count)).abs() < 0.5,
        "the numbers end on one edge: {count:?} {first:?} {second:?}"
    );
    assert!(count.y < first.y && first.y < second.y);
    assert!(right(count) < width - 10.0, "inside the row: {count:?}");
    // A file at the project's top has no folder to say; one deep in it is
    // whole, its folder's middle let go.
    let top = at(&mut sim, "lib.rs");
    assert!((top.x - name.x).abs() < 0.5, "names on one edge");
    let cart = at(&mut sim, "cart.rs");
    let cut = text_at(
        &mut sim,
        |t| t.starts_with("a_rather") && t.contains('…') && t.ends_with("deep"),
        0,
    )
    .expect("the folder, its middle let go");
    assert!(cut.x > right(cart) && right(cut) < at(&mut sim, "1").x);
    drop(sim);
    // A file's row opens it at its first match.
    let sent = click(view(), "tax.rs");
    assert!(
        sent.iter().any(|m| matches!(
            m,
            Message::Editor(EditorMsg::OpenHit { abs, line: 3, .. })
                if abs.ends_with("src/shop/tax.rs")
        )),
        "{sent:?}"
    );
    let sent = click(view(), "1204");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Editor(EditorMsg::OpenHit { line: 1204, .. }))),
        "{sent:?}"
    );
}

/// The Docs list names a file as the sidebar's other lists do — its icon,
/// its name, then the folder it is in — where it had the file's whole path
/// in grey, with no mark of what it was beside a Files view that has one
/// for every file. A module is no file, and keeps its path. A press on the
/// file's name still opens it.
#[test]
fn the_docs_list_names_a_file_by_its_name_and_folder() {
    crate::fonts::load();
    let mut app = reader_app();
    app.proj.docs.files = vec![
        doc_file("src/shop/tax.rs", &[("rate", true)]),
        doc_file("lib.rs", &[("open", true)]),
    ];
    let width = app.sidebar_width;
    fn view(app: &App, width: f32) -> Sim<'_> {
        iced_test::Simulator::with_size(
            Default::default(),
            Size::new(width, 600.0),
            crate::ui::docs_stats::docs_tab(app),
        )
    }
    let right = |r: Rectangle| r.x + r.width;
    let at = |sim: &mut Sim<'_>, words: &str| {
        text_at(sim, |t| t == words, 0).unwrap_or_else(|| panic!("{words}"))
    };
    let mut sim = view(&app, width);
    assert!(!shows(&mut sim, "src/shop/tax.rs"), "the path as one word");
    let (name, folder, top) = (
        at(&mut sim, "tax.rs"),
        at(&mut sim, "src/shop"),
        at(&mut sim, "lib.rs"),
    );
    assert!(
        folder.x > right(name) && (folder.center_y() - name.center_y()).abs() < 2.0,
        "its folder after its name: {name:?} {folder:?}"
    );
    assert!((name.x - top.x).abs() < 0.5, "names on one edge");
    drop(sim);
    let sent = click(view(&app, width), "tax.rs");
    assert!(
        sent.iter().any(|m| matches!(
            m,
            Message::Docs(DocsMsg::ToggleFile(rel)) if rel == "src/shop/tax.rs"
        )),
        "{sent:?}"
    );
    // By module: its path, with no file's icon before it — a file's name
    // stands an icon's room further in.
    app.docs_view.by_module = true;
    let mut sim = view(&app, width);
    let module = text_at(&mut sim, |t| t.contains("tax"), 0).expect("the module");
    assert!(
        name.x > module.x + 14.0,
        "an icon's room before a file's name: {module:?} {name:?}"
    );
    assert!(!shows(&mut sim, "tax.rs"), "a module named as a file");
}

/// A row of the margin's Calls tab is its mark, its name, and where it is,
/// on one centre line: the mark an icon (a flask for a test, an arrow for
/// a call), not the font's "←" before a name in the accent. Set from their
/// tops, the smaller words of the place rode high beside the name ("text
/// are not aligned center").
#[test]
fn a_call_flow_row_sets_its_name_and_place_on_one_line() {
    crate::fonts::load();
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let call = |name: &str, file: &str, callers: Vec<usize>, callees: Vec<usize>| {
        clew_protocol::CallGraphNode {
            name: name.into(),
            kind: "function".into(),
            file: file.into(),
            line: 12,
            callers,
            callees,
        }
    };
    app.proj.project_calls.graph = std::sync::Arc::new(
        crate::projectcalls::ProjectCallGraph::from_wire(
            clew_protocol::CallGraph {
                nodes: vec![
                    call("work", "src/lib.rs", vec![1], vec![2]),
                    call("start", "src/main.rs", vec![], vec![0]),
                    call("finish", "src/shop/tax.rs", vec![0], vec![]),
                ],
            },
            |rel| root.join(rel),
        )
        .expect("a call graph"),
    );
    let node = crate::explain::Node::Function {
        file: root.join("src/lib.rs"),
        name: "work".into(),
        ordinal: 0,
    };
    app.right_width = 320.0;
    let mut sim = sim_elem(
        container(iced::widget::Column::with_children(
            crate::ui::call_flow_rows(&app, &node),
        ))
        .width(app.right_width)
        .into(),
    );
    assert!(text_at(&mut sim, |t| t == "←" || t == "→", 0).is_none());
    for (name, place) in [("start", "src/main.rs"), ("finish", "src/shop/tax.rs")] {
        let name_at = text_at(&mut sim, |t| t == name, 0).unwrap_or_else(|| panic!("{name}"));
        let place_at = text_at(&mut sim, |t| t == place, 0).unwrap_or_else(|| panic!("{place}"));
        assert!(
            place_at.x > name_at.x + name_at.width,
            "its place after {name}: {name_at:?} {place_at:?}"
        );
        assert!(
            (place_at.center_y() - name_at.center_y()).abs() < 0.75,
            "on one centre line: {name_at:?} {place_at:?}"
        );
    }
}

/// The smallest container `sim` draws that holds `inside`: the chip a
/// word stands on.
fn box_round(sim: &mut Sim<'_>, inside: Rectangle) -> Option<Rectangle> {
    use iced_test::selector::Candidate;
    let found = Arc::new(std::sync::Mutex::new(Vec::<Rectangle>::new()));
    let into = found.clone();
    let _ = sim.find(move |c: Candidate<'_>| -> Option<()> {
        if let Candidate::Container {
            visible_bounds: Some(bounds),
            ..
        } = c
            && bounds.x <= inside.x + 0.01
            && bounds.y <= inside.y + 0.01
            && bounds.x + bounds.width >= inside.x + inside.width - 0.01
            && bounds.y + bounds.height >= inside.y + inside.height - 0.01
        {
            into.lock().unwrap().push(bounds);
        }
        None
    });
    let found = found.lock().unwrap();
    found
        .iter()
        .copied()
        .min_by(|a, b| (a.width * a.height).total_cmp(&(b.width * b.height)))
}

/// The picture of `element` alone, `size` large, on white.
fn alone(element: Element<'_, Message>, size: Size) -> Vec<u8> {
    use iced::advanced::renderer::{Headless, Style};
    let mut renderer = renderer();
    let mut ui = UserInterface::build(element, size, Cache::default(), &mut renderer);
    let style = Style {
        text_color: iced::Color::BLACK,
    };
    let theme = crate::theme::app_theme();
    ui.draw(&mut renderer, &theme, &style, mouse::Cursor::Unavailable);
    let px = Size::new(size.width as u32, size.height as u32);
    renderer.screenshot(px, 1.0, iced::Color::WHITE)
}

/// A kind's chip wears the colour the code has for that kind — its word
/// in it, its ground a faint wash of it — so that down a list a type is
/// told from a function as in the code; a kind the code has no colour for
/// is grey. Grey on every row, the list had lost that.
#[test]
fn a_kinds_chip_wears_the_colour_of_its_kind() {
    crate::fonts::load();
    let size = Size::new(80.0, 24.0);
    // The chip's ground, left of its word and clear of its round corner.
    let ground = |word: &str, kind: &str| {
        let picture = alone(crate::ui::chrome::kind_chip(word, kind), size);
        let at = 4 * (8 * size.width as usize + 2);
        [picture[at], picture[at + 1], picture[at + 2]]
    };
    // How far from grey that is.
    let tint = |of: [u8; 3]| of.iter().max().unwrap() - of.iter().min().unwrap();
    let (a_type, a_function, a_variable) = (
        ground("struct", "struct"),
        ground("fn", "function"),
        ground("var", "variable"),
    );
    assert!(tint(a_type) > 6, "a type's: {a_type:?}");
    assert!(tint(a_function) > 6, "a function's: {a_function:?}");
    assert_ne!(a_type, a_function, "a type's and a function's");
    // (One kind of type is coloured as another: the code's own colours.)
    assert_eq!(a_type, ground("enum", "enum"));
    assert!(
        tint(a_variable) <= 2,
        "no colour of its own: {a_variable:?}"
    );
}

/// Every kind's chip fits the column the trees keep for it before a name
/// — the Outline, Progress, the Docs list — so no name begins further in
/// than the one over it, and no chip is cut.
#[test]
fn every_kinds_chip_fits_the_trees_column() {
    crate::fonts::load();
    // Each word a kind is said with: the index's, the docs', a document's.
    let words = [
        "fn", "meth", "class", "struct", "enum", "union", "trait", "iface", "impl", "mod", "macro",
        "const", "static", "variant", "var", "field", "prop", "type", "table", "view", "trig",
        "thm", "ex", "inst", "ind", "ctor", "axiom", "event", "error", "rule", "suite", "test",
        "cell", "sym", "use", "§", "def", "asm", "rem", "exer", "proof", "alg", "slide", "fig",
        "tab", "code", "eq", "work", "env", "label",
    ];
    for word in words {
        let wide = crate::ui::chrome::kind_chip_width(word);
        assert!(
            wide <= crate::ui::chrome::KIND_COLUMN,
            "{word}: {wide} in {}",
            crate::ui::chrome::KIND_COLUMN
        );
    }
    // (And the column is no wider than its widest chip needs.)
    let widest = words
        .iter()
        .map(|word| crate::ui::chrome::kind_chip_width(word))
        .fold(0.0, f32::max);
    assert!(crate::ui::chrome::KIND_COLUMN - widest < 3.0, "{widest}");
}

/// What kind of thing a row names stands after its name on a small chip:
/// in the Glossary, and in Go to Symbol. It was a bare word, loose after
/// every name.
#[test]
fn a_kind_stands_on_a_chip_after_its_name() {
    crate::fonts::load();
    // On its chip: a container a little wider than the word, on the
    // name's own middle line, after the name.
    let on_a_chip = |sim: &mut Sim<'_>, name: &str, kind: &str| {
        let name_at = text_at(sim, |t| t == name, 0).unwrap_or_else(|| panic!("{name}"));
        let kind_at = text_at(sim, |t| t == kind, 0).unwrap_or_else(|| panic!("{kind}"));
        let chip = box_round(sim, kind_at).unwrap_or_else(|| panic!("{kind}: on no chip"));
        let beside = chip.width - kind_at.width;
        assert!(
            (8.0..=13.0).contains(&beside) && chip.height <= kind_at.height + 4.0,
            "{kind}: {chip:?} round {kind_at:?}"
        );
        assert!(
            chip.x >= name_at.x + name_at.width
                && (chip.center_y() - name_at.center_y()).abs() < 1.5,
            "{kind} after {name}: {name_at:?} {chip:?}"
        );
        // No wider than its row keeps room for (which is measured to
        // the whole pixel above, with a point to spare).
        let kept = crate::ui::chrome::kind_chip_width(kind);
        assert!(
            chip.width <= kept + 0.01 && kept - chip.width < 2.5,
            "{kind}: {chip:?} round {kind_at:?}, room for {kept}"
        );
    };

    // The Glossary: a type's term.
    let mut app = reader_app();
    app.proj.docs.files = vec![clew_protocol::DocFile {
        doc: String::new(),
        rel: "src/net.rs".into(),
        items: vec![clew_protocol::DocItem {
            name: "Client".into(),
            kind: "struct".into(),
            signature: "struct Client".into(),
            doc: "A connection to one server.".into(),
            line: 4,
            public: true,
            children: Vec::new(),
            refs: Vec::new(),
        }],
        terms: Vec::new(),
    }];
    app.proj.docs.generation += 1;
    let _ = app.update(Message::Glossary(GlossaryMsg::Open));
    on_a_chip(&mut sim_of(&app), "Client", "struct");
    let _ = app.update(Message::Glossary(GlossaryMsg::Close));

    // Go to Symbol: a method.
    let root = app.proj.project.as_ref().unwrap().root.clone();
    app.proj.symbol_index = Arc::new(vec![crate::index::SymbolEntry {
        owner: None,
        name: "connect".into(),
        kind: "method".into(),
        rel: "src/net.rs".into(),
        abs: root.join("src/net.rs"),
        line: 9,
        end_line: 20,
        is_test: false,
        entry: None,
    }]);
    app.proj.finder.open = true;
    app.proj.finder.results = vec![0];
    app.proj.finder.mode = crate::finder::FinderMode::Symbols;
    on_a_chip(&mut sim_of(&app), "connect", "meth");
}

/// A weak spot's question to the AI is an icon at its row's end, named
/// "Ask Why" where the pointer rests, in the square of the page's × and
/// straight under it. The two words were written out at the end of every
/// row, a column of them down the page.
#[test]
fn a_weak_spots_question_is_an_icon_under_the_close() {
    use clew_core::weakspots::{Reason, Spot};
    let mut app = reader_app();
    app.proj.weak.showing = true;
    app.proj.weak.files = 2;
    let spot = |name: &str, line: usize| Spot {
        rel: "src/load.rs".into(),
        name: name.into(),
        kind: "function".into(),
        line,
        end_line: line + 90,
        score: 20,
        reasons: vec![Reason::Long(87)],
    };
    app.proj.weak.spots = Some(Arc::new(vec![spot("load", 4), spot("store", 120)]));
    let mut sim = sim_of(&app);
    assert!(!shows(&mut sim, "Ask Why"), "written out");
    let names = ["load", "store"].map(|name| text_at(&mut sim, |t| t == name, 0).expect(name));
    // The squares at the page's right edge: the ×, then a question a row.
    let side = crate::ui::chrome::CLOSE_SIDE;
    let squares: Vec<Rectangle> = boxes_high(&mut sim, side)
        .into_iter()
        .filter(|b| (b.width - side).abs() < 0.01)
        .collect();
    let edge = squares.iter().map(|b| b.x).fold(f32::MIN, f32::max);
    let mut column: Vec<Rectangle> = squares
        .into_iter()
        .filter(|b| (b.x - edge).abs() < 0.01)
        .collect();
    column.sort_by(|a, b| a.y.total_cmp(&b.y));
    column.dedup_by(|a, b| (a.y - b.y).abs() < 0.01);
    assert_eq!(column.len(), 3, "the × and a question a row: {column:?}");
    // Each in the middle of its row: level with what lies between the
    // spot's name and its reasons under it.
    for (name, ask) in names.iter().zip(&column[1..]) {
        let middle = ask.center_y();
        assert!(
            name.y < middle && middle < name.y + 44.0,
            "on its row: {name:?} {ask:?}"
        );
    }
    drop(sim);
    // Pressed, each asks of its own spot.
    let asks: Vec<Message> = crate::ui::heard::gather_of(|| crate::ui::view(&app))
        .into_iter()
        .filter(|t| t.title == "Ask Why")
        .map(|t| t.message)
        .collect();
    assert!(
        matches!(
            asks.as_slice(),
            [
                Message::Weak(crate::WeakMsg::AskWhy(0)),
                Message::Weak(crate::WeakMsg::AskWhy(1)),
            ]
        ),
        "{asks:?}"
    );
    let at = Point::new(column[2].center_x(), column[2].center_y());
    let mut sim = sim_of(&app);
    sim.point_at(at);
    let _ = sim.simulate(iced_test::simulator::click());
    let sent = sent_by(sim);
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Weak(crate::WeakMsg::AskWhy(1)))),
        "{sent:?}"
    );
}

/// In a tree — the Outline, Progress, the Docs list — a kind's chip stands
/// before its name in one column, so the names under one another begin on
/// one line whatever their kinds: after "fn" as after "struct". On a Docs
/// page the chip follows the name, as in the Glossary. In each of them the
/// kind was a bare word in its colour, the one look the Glossary and Go to
/// Symbol no longer had.
#[test]
fn a_trees_kinds_are_chips_in_one_column() {
    use crate::ui::chrome::{KIND_COLUMN, KIND_COLUMN_GAP};
    crate::fonts::load();
    // A row's chip and its name: the `nth` of each in the window.
    let row = |sim: &mut Sim<'_>, word: &str, name: &str, nth: usize| {
        let name_at = text_at(sim, |t| t == name, nth).unwrap_or_else(|| panic!("{name}"));
        let word_at = text_at(sim, |t| t == word, nth).unwrap_or_else(|| panic!("{word}"));
        let chip = box_round(sim, word_at).unwrap_or_else(|| panic!("{word}: on no chip"));
        let beside = chip.width - word_at.width;
        assert!(
            (8.0..=13.0).contains(&beside) && chip.height <= word_at.height + 4.0,
            "{word}: {chip:?} round {word_at:?}"
        );
        assert!(
            (chip.center_y() - name_at.center_y()).abs() < 1.5,
            "{word} beside {name}: {chip:?} {name_at:?}"
        );
        (chip, name_at)
    };
    // In a tree: the chips from one edge, the names from one line, the
    // column and its gap after that edge.
    let in_a_column = |app: &App, what: &str| {
        let mut sim = sim_of(app);
        let (a_type, its_name) = row(&mut sim, "struct", "Cart", 0);
        let (a_function, name) = row(&mut sim, "fn", "total", 0);
        assert!(a_type.width > a_function.width + 10.0, "{what}");
        assert!(
            (a_type.x - a_function.x).abs() < 0.5 && (its_name.x - name.x).abs() < 0.5,
            "{what}: {a_type:?} {its_name:?}, {a_function:?} {name:?}"
        );
        assert!(
            (name.x - a_function.x - KIND_COLUMN - KIND_COLUMN_GAP).abs() < 0.5,
            "{what}: {a_function:?} {name:?}"
        );
    };

    let mut app = reader_app();
    let symbol = |name: &str, kind: &str, line: usize| crate::outline::Symbol {
        name: name.into(),
        kind: kind.into(),
        line,
        end_line: line,
    };
    let viewer = app.proj.panes[0].as_mut().unwrap();
    viewer.symbols = vec![symbol("Cart", "struct", 1), symbol("total", "function", 3)];
    // (Its symbols read, as a file's are once it is highlighted.)
    viewer.highlighted = true;
    app.show_left_sidebar = true;
    app.sidebar = crate::SidebarTab::Outline;
    in_a_column(&app, "the Outline");
    app.sidebar = crate::SidebarTab::Progress;
    in_a_column(&app, "Progress");

    // The Docs list, a file's items shown.
    let item = |name: &str, kind: &str, line: usize| clew_protocol::DocItem {
        name: name.into(),
        kind: kind.into(),
        signature: format!("{kind} {name}"),
        doc: String::new(),
        line,
        public: true,
        children: Vec::new(),
        refs: Vec::new(),
    };
    app.proj.docs.files = vec![clew_protocol::DocFile {
        doc: String::new(),
        rel: "src/lib.rs".into(),
        items: vec![item("Cart", "struct", 1), item("total", "function", 3)],
        terms: Vec::new(),
    }];
    app.proj.docs.generation += 1;
    app.proj.docs.expanded.insert("src/lib.rs".into());
    app.sidebar = crate::SidebarTab::Docs;
    in_a_column(&app, "the Docs list");

    // A Docs page: the chip after the name it tells of.
    app.proj.docs.page = Some(crate::DocPage {
        rel: "src/lib.rs".into(),
        entries: vec![crate::DocEntryView {
            name: "Cart".into(),
            kind: "struct".into(),
            signature: "pub struct Cart".into(),
            line: 1,
            depth: 0,
            doc_items: iced::widget::markdown::parse("What is to be bought.").collect(),
            doc_rich: Default::default(),
            doc_math: None,
        }],
    });
    let mut sim = sim_of(&app);
    let (chip, title) = row(&mut sim, "struct", "Cart", 1);
    assert!(
        title.height > 24.0 && chip.x >= title.x + title.width,
        "after its name: {title:?} {chip:?}"
    );
}

/// The Search view's results are counted for the voice as the reader
/// counts them, each file's matches after the last file's: a file's own
/// row over them is said by its name and is no result. Counted with them,
/// "open the second result" opened the first, and every result after a
/// file was one further off.
#[test]
fn a_searchs_results_are_counted_without_their_files() {
    crate::fonts::load();
    let mut app = reader_app();
    app.proj.search.ran = true;
    let hit = |rel: &str, line: usize| crate::search::SearchHit {
        abs: PathBuf::from("/nonexistent/clew-ui-test").join(rel),
        rel: rel.into(),
        line,
        preview: "rate();".into(),
    };
    app.proj.search.hits = vec![
        hit("src/shop/tax.rs", 3),
        hit("src/shop/tax.rs", 1204),
        hit("lib.rs", 7),
    ];
    let offered = crate::ui::heard::gather_of(|| crate::ui::sidebar::search_tab(&app));
    let opens = |t: &crate::ui::heard::Target| match &t.message {
        Message::Editor(EditorMsg::OpenHit { line, .. }) => Some(*line),
        _ => None,
    };
    let counted: Vec<(usize, usize)> = offered
        .iter()
        .filter_map(|t| Some((t.row?.1, opens(t)?)))
        .collect();
    assert_eq!(counted, [(1, 3), (2, 1204), (3, 7)]);
    let named: Vec<&str> = offered
        .iter()
        .filter(|t| t.row.is_none() && opens(t).is_some())
        .map(|t| t.title.as_str())
        .collect();
    assert_eq!(named, ["src/shop/tax.rs", "lib.rs"]);
}

/// A Docs page's kind goes under a name that fills its line, whole and
/// inside the page: beside it there was no room left, and the chip was
/// drawn past the page's edge — with the end of the name, which goes on
/// to a line more. Beside a short name the chip stays where it was.
#[test]
fn a_docs_pages_kind_goes_under_a_name_that_fills_its_line() {
    crate::fonts::load();
    let app = reader_app();
    let page = |name: &str| crate::DocPage {
        rel: "Mathlib/MeasureTheory/Integral.lean".into(),
        entries: vec![crate::DocEntryView {
            name: name.into(),
            kind: "theorem".into(),
            signature: String::new(),
            line: 1,
            depth: 0,
            doc_items: Vec::new(),
            doc_rich: Default::default(),
            doc_math: None,
        }],
    };
    let width = 420.0;
    let placed = |page: &crate::DocPage, name: &str| {
        let mut sim = iced_test::Simulator::with_size(
            Default::default(),
            Size::new(width, 600.0),
            crate::ui::docs_page(&app, page),
        );
        let name_at = text_at(&mut sim, |t| t == name, 0).expect("the name");
        let word = text_at(&mut sim, |t| t == "thm", 0).expect("the kind");
        let chip = box_round(&mut sim, word).expect("its chip");
        (name_at, chip)
    };
    let long = "MeasureTheory.integral_add_measure_of_aestronglyMeasurable_and_integrable";
    let (name, chip) = placed(&page(long), long);
    let kept = crate::ui::chrome::kind_chip_width("thm");
    assert!(
        chip.x >= 0.0 && chip.x + chip.width <= width && kept - chip.width < 2.5,
        "whole and on the page: {chip:?}, room for {kept}"
    );
    assert!(
        chip.y >= name.y + name.height,
        "under its name: {name:?} {chip:?}"
    );
    assert!(
        name.x + name.width <= width && name.height > 50.0,
        "the name whole, on two lines or more: {name:?}"
    );
    let (name, chip) = placed(&page("integral_add"), "integral_add");
    assert!(
        chip.x >= name.x + name.width && (chip.center_y() - name.center_y()).abs() < 1.5,
        "beside a short name: {name:?} {chip:?}"
    );
}

/// Time Travel's banner sets a commit's time under an author's name that
/// fills the line of a narrow pane: beside it the time had no room, and was
/// set a few letters to a line down the banner. In a pane with room they
/// are on one line, as they were.
#[test]
fn time_travels_banner_sets_its_time_under_a_name_that_fills_the_line() {
    crate::fonts::load();
    let faces = crate::app::faces::Faces::default();
    let commit = crate::git::HistCommit {
        sha: format!("{:040x}", 77),
        author: "Bartholomew Maximilian Featherstonehaugh".into(),
        time: 1_700_000_000,
        subject: "Change".into(),
        path: "src/lib.rs".into(),
    };
    let placed = |width: f32| {
        let mut sim = iced_test::Simulator::with_size(
            Default::default(),
            Size::new(width, 300.0),
            crate::ui::panes::time_travel_banner(&faces, Some(&commit)),
        );
        let name = text_at(&mut sim, |t| t.starts_with("Bartholomew"), 0).expect("the author");
        let time = text_at(&mut sim, |t| t.ends_with("ago"), 0).expect("the time");
        (name, time)
    };
    let (name, time) = placed(250.0);
    assert!(
        time.height < 24.0 && time.width > 40.0 && time.x + time.width <= 250.0,
        "on one line, inside the pane: {time:?}"
    );
    assert!(time.y >= name.y, "after the name: {name:?} {time:?}");
    let (name, time) = placed(900.0);
    assert!(
        time.x >= name.x + name.width && (time.center_y() - name.center_y()).abs() < 2.0,
        "on the name's line: {name:?} {time:?}"
    );
}

/// Every kind of file's icon beside its name, as a list draws it (14
/// points) and twice as large, on the panel of the light theme and of the
/// dark one: `ICONS_SHOT` names the folder the two pictures go to. Not a
/// test: run by hand, to look at a logo beside the others.
#[test]
#[ignore = "by hand: every file icon drawn to pictures (ICONS_SHOT)"]
fn by_hand_every_file_icon_drawn_to_pictures() {
    use crate::theme;
    use iced::advanced::renderer::{Headless, Style};
    use iced::widget::{Column, Row};
    let Some(dir) = std::env::var_os("ICONS_SHOT").map(std::path::PathBuf::from) else {
        return;
    };
    crate::fonts::load();
    std::fs::create_dir_all(&dir).unwrap();
    let names = [
        "lib.rs",
        "main.py",
        "notes.ipynb",
        "app.ts",
        "index.js",
        "server.go",
        "main.c",
        "main.h",
        "engine.cpp",
        "engine.hpp",
        "Main.java",
        "App.kt",
        "Shop.scala",
        "build.groovy",
        "Program.cs",
        "Lib.fs",
        "index.php",
        "cart.rb",
        "App.swift",
        "View.m",
        "main.zig",
        "Proof.dfy",
        "cart.blood",
        "cart.rt",
        "Totals.antt",
        "Token.sol",
        "Proof.lean",
        "paper.tex",
        "refs.bib",
        "paper.typ",
        "Main.hs",
        "shop.erl",
        "cart.ex",
        "schema.sql",
        "init.lua",
        "main.dart",
        "plot.r",
        "sim.jl",
        "parser.ml",
        "core.clj",
        "Main.elm",
        "tool.nim",
        "cpu.v",
        "script.pl",
        "App.vue",
        "App.svelte",
        "page.astro",
        "run.sh",
        "build.ps1",
        "run.bat",
        "index.html",
        "pom.xml",
        "site.css",
        "site.scss",
        "site.less",
        "guide.md",
        "api.proto",
        "schema.graphql",
        "mod.wasm",
        "data.json",
        "Cargo.toml",
        "Cargo.lock",
        "data.csv",
        "book.xlsx",
        "paper.pdf",
        "logo.png",
        "README.md",
        "Dockerfile",
        ".gitignore",
        "notes.txt",
        "data.xyz",
    ];
    let was = crate::theme::is_light();
    for light in [true, false] {
        crate::theme::set_light(light);
        const ACROSS: usize = 5;
        let cell = |name: &'static str| -> Element<'_, Message> {
            Row::new()
                .push(crate::ui::file_icon::file_icon(name, 14.0, theme::dim()))
                .push(crate::ui::file_icon::file_icon_in(
                    name,
                    14.0,
                    theme::mix(theme::dim(), theme::bg_panel(), 0.45),
                ))
                .push(crate::ui::file_icon::file_icon(name, 28.0, theme::dim()))
                .push(iced::widget::text(name).size(13).color(theme::fg()))
                .spacing(8)
                .align_y(iced::Alignment::Center)
                .width(190)
                .height(34)
                .into()
        };
        let mut sheet = Column::new().padding(12);
        for line in names.chunks(ACROSS) {
            sheet = sheet.push(Row::with_children(line.iter().map(|name| cell(name))));
        }
        let size = Size::new(
            24.0 + 190.0 * ACROSS as f32,
            24.0 + 34.0 * names.len().div_ceil(ACROSS) as f32,
        );
        let mut renderer = renderer();
        let sheet: Element<'_, Message> = sheet.into();
        let mut ui = UserInterface::build(sheet, size, Cache::default(), &mut renderer);
        let theme = crate::theme::app_theme();
        let style = Style {
            text_color: crate::theme::fg(),
        };
        // (An image is drawn from the frame after it was first asked for.)
        for _ in 0..2 {
            ui.draw(&mut renderer, &theme, &style, mouse::Cursor::Unavailable);
        }
        let scale = 2.0;
        let px = Size::new((size.width * scale) as u32, (size.height * scale) as u32);
        let rgba = renderer.screenshot(px, scale, crate::theme::bg_panel());
        let to = dir.join(if light {
            "icons-light.png"
        } else {
            "icons-dark.png"
        });
        iced_test::renderer::graphics::image::Buffer::from_raw(
            px.width,
            px.height,
            iced_test::core::Bytes::from(rgba),
        )
        .expect("a picture the sheet's size")
        .save(&to)
        .expect("saved");
        eprintln!("{}", to.display());
    }
    crate::theme::set_light(was);
}
