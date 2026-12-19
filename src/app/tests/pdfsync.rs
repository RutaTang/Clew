//! A document's source and the PDF made of it, kept at one place
//! (`app::documents::sync`): where the system draws a PDF.

use super::*;
use crate::app::documents::sync::{OnPage, Synced};
use crate::editor::media::{Body, Pdf};
use crate::editor::pdf;
use iced::Size;

/// A paper of two files and its own commands, and a file that is no part of
/// it.
pub(crate) const FILES: &[(&str, &str)] = &[
    (
        "main.tex",
        r"\documentclass{article}
\usepackage{commands}
\begin{document}
\section{Introduction}
Every harmonic series grows without bound, however slowly it does.
\input{proofs}
\section{Notes}
Nothing here was known to the ancients in so many words.
\end{document}
",
    ),
    (
        "proofs.tex",
        r"\section{Proofs}
A compact set of the line is closed and bounded.

The interval between zero and one has no countable cover.
",
    ),
    (
        "commands.sty",
        r"\ProvidesPackage{commands}
\RequirePackage{mathtools}
\setlength{\parindent}{0pt}
\newcommand{\reals}{\mathbb{R}}
",
    ),
    ("plot.py", "def plot():\n    return 1\n"),
];

/// Its pages, as they are printed. The last is numbered by its class.
pub(crate) const PAGES: [&str; 3] = [
    "# 1 Introduction\nEvery harmonic series grows without bound, however slowly it does.",
    "# 2 Proofs\nA compact set of the line is closed and bounded.\n\
     The interval between zero and one has no countable cover.",
    "# 3 Notes\nNothing here was known to the ancients in so many words.",
];

/// The room the panes have: less than a page is high.
const ROOM: Size = Size::new(600.0, 400.0);

/// The paper, `files` of it, with its PDF made.
fn paper(tag: &str) -> App {
    let (app, root) = calls_project(tag, FILES, true);
    std::fs::write(root.join("main.pdf"), pdf::written(&PAGES)).unwrap();
    app
}

/// Hand the window what `task` gives, and each pane its room, until all is at
/// rest.
fn go(app: &mut App, mut task: Task<Message>) {
    loop {
        drive(app, task, |m| {
            matches!(
                m,
                Message::Editor(
                    EditorMsg::FileLoaded { .. }
                        | EditorMsg::PageMade { .. }
                        | EditorMsg::PdfOpened { .. }
                        | EditorMsg::PdfPageDrawn { .. }
                        | EditorMsg::LookedUp { .. }
                )
            )
        });
        let unmeasured = app.proj.panes.iter().position(|v| {
            v.as_ref().is_some_and(|v| match &v.media {
                Some(media) => media.room.is_none() && matches!(media.body, Body::Pdf(_)),
                None => !v.viewport_measured,
            })
        });
        let Some(pane) = unmeasured else { return };
        task = match &app.proj.panes[pane].as_ref().unwrap().media {
            Some(_) => app.update(Message::Editor(EditorMsg::MediaRoom { pane, room: ROOM })),
            None => app.update(Message::Editor(EditorMsg::ViewMeasured {
                pane,
                height: ROOM.height,
            })),
        };
    }
}

fn send(app: &mut App, msg: EditorMsg) {
    let task = app.update(Message::Editor(msg));
    go(app, task);
}

fn sync(app: &mut App, msg: SyncMsg) {
    send(app, EditorMsg::Sync(msg));
}

fn open(app: &mut App, rel: &str) {
    let (rel, line) = (rel.to_string(), None);
    send(app, EditorMsg::OpenRel { rel, line });
    dismiss_overlays(app);
}

/// Where `words` are written in `file`: the line and the column, from 0.
pub(crate) fn of(file: &str, words: &str) -> (usize, usize) {
    let (_, text) = FILES.iter().find(|(name, _)| *name == file).unwrap();
    let lines = text.lines().enumerate();
    let mut found = lines.filter_map(|(line, text)| Some((line, text.find(words)?)));
    found.next().expect("words of the file")
}

/// A click in the code.
fn click(app: &mut App, pane: usize, (line, col): (usize, usize)) {
    send(app, EditorMsg::PaneFocused(pane));
    send(app, EditorMsg::SelectStart { pane, line, col });
    send(app, EditorMsg::SelectEnd);
}

/// A click on the PDF in `pane`.
fn press(app: &mut App, pane: usize, at: OnPage) {
    sync(app, SyncMsg::Pressed { pane, at });
    send(app, EditorMsg::PaneFocused(pane));
}

/// What begins line `line` of page `page` as [`pdf::written`] sets it.
pub(crate) fn begins(page: usize, line: usize) -> OnPage {
    let down = match line {
        0 => 92,
        _ => 92 + 26 + 17 * (line - 1),
    };
    OnPage {
        page,
        x: 76.0 / 612.0,
        y: (down as f32 - 4.0) / 792.0,
    }
}

fn shown<'a>(app: &'a App) -> Vec<&'a str> {
    let panes = &app.proj.panes[..if app.proj.split { 2 } else { 1 }];
    let rel = |v: &'a Option<Viewer>| v.as_ref().map_or("", |v| v.rel.as_str());
    panes.iter().map(rel).collect()
}

fn pdf_in(app: &App, pane: usize) -> &Pdf {
    let v = app.proj.panes[pane].as_ref().expect("a file");
    match &v.media.as_ref().expect("a PDF").body {
        Body::Pdf(pdf) => pdf,
        other => panic!("{other:?}"),
    }
}

/// The page and the line of it, as [`begins`] numbers them, that is marked.
fn marked(app: &App, pane: usize) -> Option<(usize, usize)> {
    let mark = pdf_in(app, pane).mark?;
    let on = |line: &usize| {
        let y = begins(mark.page, *line).y;
        mark.line.top < y && y < mark.line.bottom
    };
    Some((mark.page, (0..4).find(on).expect("on a line")))
}

fn scroll(app: &App, pane: usize) -> f32 {
    app.proj.panes[pane].as_ref().unwrap().scroll_y
}

fn caret(app: &App, pane: usize) -> (usize, usize) {
    let v = app.proj.panes[pane].as_ref().unwrap();
    v.caret.expect("a caret")
}

/// The toggle over a source alone brings its PDF up beside it, at what is
/// printed of the caret's place; the PDF then goes wherever the caret does,
/// where that is out of view. What is printed nowhere moves nothing.
#[test]
fn the_pdf_follows_the_caret() {
    let mut app = paper("pdfsync-follows");
    open(&mut app, "main.tex");
    click(&mut app, 0, of("main.tex", "here was"));
    assert_eq!(app.synced(), Some(Synced::Off));

    sync(&mut app, SyncMsg::Toggle);
    assert_eq!(shown(&app), ["main.tex", "main.pdf"]);
    assert_eq!(app.synced(), Some(Synced::On));
    assert_eq!(app.proj.active, 0, "the reader stays in the source");
    assert_eq!(marked(&app, 1), Some((2, 1)));
    let pdf = pdf_in(&app, 1);
    let mark = pdf.mark.unwrap();
    let line = pdf.y_of(ROOM.width, (2, mark.line.top));
    let over = line - scroll(&app, 1);
    assert!((over - ROOM.height / 3.0).abs() < 1.0, "{over}");
    // "here": the second word of the line, not the line's first.
    assert!(mark.word.left > mark.line.left + 0.05, "{mark:?}");
    assert!(mark.word.right < mark.line.left + 0.12, "{mark:?}");

    // To its heading, which is in view: marked, and no more.
    let before = scroll(&app, 1);
    click(&mut app, 0, of("main.tex", "Notes"));
    assert_eq!(marked(&app, 1), Some((2, 0)));
    assert_eq!(scroll(&app, 1), before);

    // To the first page, which is not.
    click(&mut app, 0, of("main.tex", "Every"));
    assert_eq!(marked(&app, 1), Some((0, 1)));
    assert!(scroll(&app, 1) < 100.0, "{}", scroll(&app, 1));

    // Scrolled away by its reader, it is there again for another press on
    // the same word.
    app.proj.panes[1].as_mut().unwrap().scroll_y = 900.0;
    click(&mut app, 0, of("main.tex", "Every"));
    assert_eq!(marked(&app, 1), Some((0, 1)));
    assert!(scroll(&app, 1) < 100.0, "{}", scroll(&app, 1));

    // Another of its files opened there is followed as well: to where it is
    // read, and to the caret. Its commands are printed nowhere; a file that
    // is none of them has nothing to be kept with.
    open(&mut app, "proofs.tex");
    assert_eq!(marked(&app, 1), Some((1, 0)));
    assert!(scroll(&app, 1) > 400.0, "{}", scroll(&app, 1));
    click(&mut app, 0, of("proofs.tex", "interval"));
    assert_eq!(marked(&app, 1), Some((1, 2)));
    let before = scroll(&app, 1);
    open(&mut app, "commands.sty");
    click(&mut app, 0, of("commands.sty", "mathtools"));
    assert_eq!(app.synced(), Some(Synced::On));
    assert_eq!(marked(&app, 1), None);
    assert_eq!(scroll(&app, 1), before);
    open(&mut app, "plot.py");
    assert_eq!(app.synced(), None);
    assert_eq!(pdf_in(&app, 1).mark, None);

    // Pressed again, it is off: neither goes where the other does.
    open(&mut app, "main.tex");
    click(&mut app, 0, of("main.tex", "here was"));
    assert_eq!(app.synced(), Some(Synced::On));
    assert_eq!(marked(&app, 1), Some((2, 1)));
    sync(&mut app, SyncMsg::Toggle);
    assert_eq!(app.synced(), Some(Synced::Off));
    assert_eq!(pdf_in(&app, 1).mark, None);
    let before = scroll(&app, 1);
    let every = of("main.tex", "Every");
    click(&mut app, 0, every);
    press(&mut app, 1, begins(1, 1));
    assert_eq!(
        (scroll(&app, 1), pdf_in(&app, 1).mark, caret(&app, 0)),
        (before, None, every)
    );
}

/// Brought together, the two are where the one that is read is read: at its
/// caret, or with that scrolled out of view, where the view is. The caret is
/// followed from there.
#[test]
fn they_are_brought_together_where_one_is_read() {
    let mut app = paper("pdfsync-read");
    open(&mut app, "main.tex");
    click(&mut app, 0, of("main.tex", "Every"));
    let notes = of("main.tex", "Notes").0 as f32;
    let height = app.line_height();
    let v = app.proj.panes[0].as_mut().unwrap();
    (v.scroll_y, v.viewport_h) = (notes * height, 3.0 * height);
    sync(&mut app, SyncMsg::Toggle);
    assert_eq!(app.synced(), Some(Synced::On));
    assert_eq!(marked(&app, 1), Some((2, 1)));
    assert_eq!(caret(&app, 0), of("main.tex", "Every"), "it stays");

    // The PDF made again is marked at the same place.
    let (file, body) = (app.proj.panes[1].as_ref().unwrap().abs.clone(), &PAGES[1..]);
    let bytes = pdf::written(body);
    let task = app.refresh_file_data(&file, 100, clew_protocol::FileBody::Pdf { bytes });
    go(&mut app, task);
    assert_eq!(marked(&app, 1), Some((1, 1)));

    // Just opened, at its beginning: the first of it that is printed. With
    // nothing that is, the PDF asked for is there, and nothing is said.
    let first = [
        ("main.tex", Some((0, 0))),
        ("proofs.tex", Some((1, 0))),
        ("commands.sty", None),
    ];
    for (rel, at) in first {
        let mut app = paper("pdfsync-read-first");
        app.sync_pdf = false;
        open(&mut app, rel);
        let before = app.status.clone();
        sync(&mut app, SyncMsg::GoToPdf);
        assert_eq!(shown(&app), [rel, "main.pdf"]);
        assert_eq!(marked(&app, 1), at, "{rel}");
        assert_eq!(app.status, before);
    }
}

/// Read as its page, a paper has its parts on it: a press on a block of one
/// leads the PDF to it, and one on the PDF marks the block, the page on
/// screen staying. To go to the source is to go to the file it is in.
#[test]
fn a_page_is_kept_with_the_pdf_block_by_block() {
    let mut app = paper("pdfsync-page");
    open(&mut app, "main.tex");
    send(&mut app, EditorMsg::ToggleMarkdownSource(0));
    let page = |app: &App| {
        let v = app.proj.panes[0].as_ref().unwrap();
        v.shows_page().expect("its page").clone()
    };
    // (Drawn, it would say so itself: all of it is in view.)
    let v = app.proj.panes[0].as_ref().unwrap();
    v.page.seen.set(crate::editor::mddoc::Seen {
        foot: page(&app).items(),
        ..Default::default()
    });
    let block = |app: &App, (file, words): (&str, &str)| {
        let of_another = (file != "main.tex").then_some(file);
        let item = page(app).item_at(of_another, of(file, words).0 + 1);
        item.expect("a block")
    };
    let press_block = |app: &mut App, at: (&str, &str)| {
        let (pane, item) = (0, block(app, at));
        send(app, EditorMsg::PagePressed { pane, item });
    };
    let compact = ("proofs.tex", "A compact");
    press_block(&mut app, compact);
    sync(&mut app, SyncMsg::Toggle);
    assert_eq!(shown(&app), ["main.tex", "main.pdf"]);
    assert_eq!(marked(&app, 1), Some((1, 1)));
    press_block(&mut app, ("main.tex", "Nothing"));
    assert_eq!(marked(&app, 1), Some((2, 1)));
    press_block(&mut app, ("proofs.tex", "The interval"));
    assert_eq!(marked(&app, 1), Some((1, 2)));

    // The other way. The PDF stays as it is, and the page the one shown.
    let stops = app.proj.history.current_path().len();
    let before = scroll(&app, 1);
    for (at, words) in [
        (begins(1, 1), compact),
        (begins(0, 1), ("main.tex", "Every")),
        (begins(1, 2), ("proofs.tex", "The interval")),
    ] {
        press(&mut app, 1, at);
        assert_eq!(shown(&app), ["main.tex", "main.pdf"]);
        assert_eq!(app.proj.active, 1);
        let gone_to = app.proj.panes[0].as_ref().unwrap().page.gone_to;
        assert_eq!(gone_to, Some(block(&app, words)), "{words:?}");
        let y = begins(at.page, 0).y;
        assert_eq!(marked(&app, 1).map(|(page, _)| page), Some(at.page), "{y}");
        assert_eq!(scroll(&app, 1), before);
    }
    assert_eq!(app.proj.history.current_path().len(), stops);

    sync(&mut app, SyncMsg::GoToSource);
    assert_eq!(shown(&app), ["proofs.tex", "main.pdf"]);
    assert_eq!(app.proj.active, 0);
}

/// A press on the PDF puts the caret where what is pressed is written, in the
/// file it is written in, and that word is marked there; the reader goes on
/// reading the PDF, which stays as it is. One beside the text is a press on
/// the pane and no more.
#[test]
fn the_code_follows_a_press_on_the_pdf() {
    let mut app = paper("pdfsync-pressed");
    open(&mut app, "main.tex");
    click(&mut app, 0, of("main.tex", "Every"));
    sync(&mut app, SyncMsg::Toggle);
    let stops = app.proj.history.current_path().len();
    assert_eq!(app.word_beside(0), None, "its caret is seen");

    // In the same file: no stop on the way.
    press(&mut app, 1, begins(2, 1));
    assert_eq!(shown(&app), ["main.tex", "main.pdf"]);
    assert_eq!(app.proj.active, 1);
    let (line, col) = of("main.tex", "Nothing");
    assert_eq!(caret(&app, 0), (line, col));
    assert_eq!(app.word_beside(0), Some((line, (col, col + 7))));
    assert_eq!(app.word_beside(1), None);
    assert_eq!(marked(&app, 1), Some((2, 1)));
    assert_eq!(scroll(&app, 1), 0.0, "the PDF stays as it is");
    assert_eq!(app.proj.history.current_path().len(), stops);

    // In another: one, to come back by.
    let over = OnPage {
        x: 120.0 / 612.0,
        ..begins(1, 2)
    };
    press(&mut app, 1, over);
    assert_eq!(shown(&app), ["proofs.tex", "main.pdf"]);
    assert_eq!(app.proj.active, 1);
    let interval = of("proofs.tex", "interval");
    assert_eq!(caret(&app, 0), interval);
    assert_eq!(marked(&app, 1), Some((1, 2)));
    assert_eq!(scroll(&app, 1), 0.0);
    assert_eq!(app.proj.history.current_path().len(), stops + 1);

    // In the margin: nothing.
    let beside = OnPage {
        x: 0.02,
        ..begins(0, 1)
    };
    press(&mut app, 1, beside);
    assert_eq!(shown(&app), ["proofs.tex", "main.pdf"]);
    assert_eq!(caret(&app, 0), interval);
    assert_eq!(marked(&app, 1), Some((1, 2)));
    let (line, col) = interval;
    assert_eq!(app.word_beside(0), Some((line, (col, col + 8))));

    // The caret moved from there is followed again.
    click(&mut app, 0, of("proofs.tex", "compact"));
    assert_eq!(marked(&app, 1), Some((1, 1)));
    assert!(scroll(&app, 1) > 400.0);
    assert_eq!(app.word_beside(0), None);
}

/// With the two not kept together a press with the command key, and Go to
/// Source and Go to PDF, go there all the same: what was gone to is marked
/// until the caret is elsewhere.
#[test]
fn one_is_gone_to_from_the_other_whenever_it_is_asked() {
    let mut app = paper("pdfsync-asked");
    app.sync_pdf = false;
    open(&mut app, "proofs.tex");
    click(&mut app, 0, of("proofs.tex", "compact"));
    assert_eq!(app.source_has_pdf(0), Some(true));

    // The PDF comes up beside it.
    sync(&mut app, SyncMsg::GoToPdf);
    assert_eq!(shown(&app), ["proofs.tex", "main.pdf"]);
    assert_eq!((app.proj.active, app.synced()), (0, Some(Synced::Off)));
    assert_eq!(marked(&app, 1), Some((1, 1)));
    assert!(scroll(&app, 1) > 400.0);
    click(&mut app, 0, of("proofs.tex", "interval"));
    assert_eq!(pdf_in(&app, 1).mark, None, "the caret is elsewhere");
    sync(&mut app, SyncMsg::GoToPdf);
    assert_eq!(marked(&app, 1), Some((1, 2)));

    // With the command key, the reader goes to the source.
    app.modifiers = keyboard::Modifiers::COMMAND;
    press(&mut app, 1, begins(0, 1));
    app.modifiers = keyboard::Modifiers::empty();
    assert_eq!(shown(&app), ["main.tex", "main.pdf"]);
    assert_eq!(caret(&app, 0), of("main.tex", "Every"));
    assert_eq!(marked(&app, 1), Some((0, 1)));

    // From a page's menu, opened beside the text: the nearest of it.
    let at = OnPage {
        x: 0.02,
        ..begins(1, 2)
    };
    let (x, y) = (700.0, 2000.0);
    sync(&mut app, SyncMsg::Menu { pane: 1, at, x, y });
    let menu = app.proj.sync.menu.expect("a menu");
    assert_eq!((menu.x, menu.y), (x, y - scroll(&app, 1)), "in the window");
    assert_eq!(app.proj.active, 1);
    assert!(app.pdf_has_source(1));
    sync(&mut app, SyncMsg::GoToSource);
    assert!(app.proj.sync.menu.is_none());
    assert_eq!(shown(&app), ["proofs.tex", "main.pdf"]);
    assert_eq!(app.proj.active, 0);
    assert_eq!(caret(&app, 0), of("proofs.tex", "The interval"));

    // What is printed nowhere, and written nowhere, is said to be so.
    open(&mut app, "commands.sty");
    click(&mut app, 0, of("commands.sty", "mathtools"));
    sync(&mut app, SyncMsg::GoToPdf);
    assert_eq!(app.status, "Not in the PDF");
}

/// A PDF read alone: its source is brought to what is read of it, in the
/// other half, and the PDF stays as it is and is read on.
#[test]
fn a_pdf_alone_has_its_source_brought_beside_it() {
    for (tag, msg) in [
        ("pdfsync-alone", SyncMsg::Toggle),
        ("pdfsync-alone-go", SyncMsg::GoToSource),
    ] {
        let goes = matches!(msg, SyncMsg::GoToSource);
        let mut app = paper(tag);
        open(&mut app, "main.pdf");
        assert_eq!(shown(&app), ["main.pdf"]);
        assert_eq!(app.synced(), Some(Synced::Off));
        let read = pdf_in(&app, 0).y_of(ROOM.width, (1, 0.0));
        app.proj.panes[0].as_mut().unwrap().scroll_y = read;
        sync(&mut app, msg);
        assert_eq!(shown(&app), ["main.pdf", "proofs.tex"]);
        assert_eq!(app.synced(), Some(Synced::On));
        assert_eq!(app.proj.active, usize::from(goes));
        // What is a third of the way down the view.
        assert_eq!(caret(&app, 1).0, of("proofs.tex", "The interval").0);
        assert_eq!(marked(&app, 0), Some((1, 2)));
        assert_eq!(scroll(&app, 0), read);
    }
}

/// Read at a page that is written nowhere — one its class prints, a list of
/// works — a PDF stays there: the source comes up beside it, and is followed
/// once it is pressed.
#[test]
fn a_pdf_read_where_nothing_is_written_stays_there() {
    let own = "# Affidavit\nSworn before a notary public, dated and stamped.";
    let pages = [PAGES[0], PAGES[1], PAGES[2], own];
    for (tag, beside, msg) in [
        ("pdfsync-own", false, SyncMsg::Toggle),
        ("pdfsync-own-go", false, SyncMsg::GoToSource),
        ("pdfsync-own-beside", true, SyncMsg::Toggle),
    ] {
        let (mut app, root) = calls_project(tag, FILES, true);
        std::fs::write(root.join("main.pdf"), pdf::written(&pages)).unwrap();
        let pane = usize::from(beside);
        if beside {
            open(&mut app, "main.tex");
            click(&mut app, 0, of("main.tex", "Notes"));
            app.sync_pdf = false;
            sync(&mut app, SyncMsg::GoToPdf);
            send(&mut app, EditorMsg::PaneFocused(1));
        } else {
            open(&mut app, "main.pdf");
        }
        let read = pdf_in(&app, pane).y_of(ROOM.width, (3, 0.0));
        app.proj.panes[pane].as_mut().unwrap().scroll_y = read;
        sync(&mut app, msg);
        assert_eq!(app.synced(), Some(Synced::On), "{tag}");
        assert_eq!(shown(&app)[1 - pane], "main.tex", "{tag}");
        assert_eq!(scroll(&app, pane), read, "{tag}");
        // (Where the caret was already, that is marked as before.)
        let at = beside.then_some((2, 0));
        assert_eq!(marked(&app, pane), at, "{tag}");

        click(&mut app, 1 - pane, of("main.tex", "Every"));
        assert_eq!(marked(&app, pane), Some((0, 1)), "{tag}");
        assert!(scroll(&app, pane) < 100.0, "{tag}");
    }
}

/// A PDF made again keeps its place under the reader: what is marked is
/// found anew in it.
#[test]
fn a_pdf_made_again_is_marked_anew_where_it_stands() {
    let mut app = paper("pdfsync-again");
    open(&mut app, "main.tex");
    click(&mut app, 0, of("main.tex", "here was"));
    sync(&mut app, SyncMsg::Toggle);
    assert_eq!(marked(&app, 1), Some((2, 1)));
    let before = scroll(&app, 1);
    let pages = [
        PAGES[0],
        "# A page more\nOf what is new.",
        PAGES[1],
        PAGES[2],
    ];
    let bytes = pdf::written(&pages);
    let file = app.proj.panes[1].as_ref().unwrap().abs.clone();
    let body = clew_protocol::FileBody::Pdf { bytes };
    let task = app.refresh_file_data(&file, 100, body);
    go(&mut app, task);
    assert_eq!(pdf_in(&app, 1).pages.len(), 4);
    assert_eq!(marked(&app, 1), Some((3, 1)));
    assert_eq!(scroll(&app, 1), before);
}

/// A chapter that can be compiled alone is kept with the book's PDF, where
/// it has none of its own: the book's is the one that is there.
#[test]
fn a_chapter_with_a_class_is_kept_with_the_book() {
    let files = [
        (
            "main.tex",
            "\\documentclass{book}\n\\usepackage{subfiles}\n\\begin{document}\n\
             \\chapter{Before}\nEvery harmonic series grows without bound.\n\
             \\subfile{parts/sets}\n\\end{document}\n",
        ),
        (
            "parts/sets.tex",
            "\\documentclass[../main]{subfiles}\n\\begin{document}\n\\chapter{Sets}\n\
             A compact set of the line is closed and bounded.\n\\end{document}\n",
        ),
    ];
    let sets = "# 2 Sets\nA compact set of the line is closed and bounded.";
    let book = [
        "# 1 Before\nEvery harmonic series grows without bound.",
        sets,
    ];
    for alone in [false, true] {
        let (mut app, root) = calls_project("pdfsync-chapter", &files, true);
        std::fs::write(root.join("main.pdf"), pdf::written(&book)).unwrap();
        if alone {
            std::fs::write(root.join("parts/sets.pdf"), pdf::written(&[sets])).unwrap();
        }
        open(&mut app, "parts/sets.tex");
        assert_eq!(app.synced(), Some(Synced::Off));
        click(&mut app, 0, (3, 12));
        sync(&mut app, SyncMsg::Toggle);
        let pdf = if alone { "parts/sets.pdf" } else { "main.pdf" };
        assert_eq!(shown(&app), ["parts/sets.tex", pdf]);
        assert_eq!(app.synced(), Some(Synced::On));
        let page = if alone { 0 } else { 1 };
        assert_eq!(marked(&app, 1), Some((page, 1)));
    }
}

/// What the control, the menus and the palette have to offer: nothing over
/// what is no document's, and nothing to press of one with no PDF.
#[test]
fn only_a_document_with_a_pdf_is_kept_with_it() {
    let (mut app, root) = calls_project("pdfsync-offers", FILES, true);
    let rows = |app: &App| -> Vec<String> {
        let rows = app.palette_commands().into_iter();
        rows.map(|row| row.title)
            .filter(|title| title.contains("PDF") || title == "Go to Source")
            .collect()
    };
    open(&mut app, "plot.py");
    assert_eq!((app.synced(), app.source_has_pdf(0)), (None, None));
    assert!(rows(&app).is_empty());
    open(&mut app, "proofs.tex");
    assert_eq!(app.synced(), Some(Synced::NoPdf));
    assert_eq!(app.source_has_pdf(0), Some(false));
    assert!(rows(&app).is_empty());

    // Made by a run, or another program: as the project is read again.
    std::fs::create_dir_all(root.join("build")).unwrap();
    std::fs::write(root.join("build/main.pdf"), pdf::written(&PAGES)).unwrap();
    scan_synchronously(&mut app, root.clone());
    let files = app.proj.project.as_ref().unwrap().files.clone();
    let indexed = app.update(Message::Watch(WatchMsg::SymbolIndexDone {
        stamp: app.stamp(),
        indexed: index::build_indexed(&root, files),
    }));
    settle_imports(&mut app, indexed);
    open(&mut app, "proofs.tex");
    assert_eq!(app.synced(), Some(Synced::Off));
    assert_eq!(rows(&app), ["Sync Code and PDF", "Go to PDF"]);
    open(&mut app, "build/main.pdf");
    assert_eq!(app.synced(), Some(Synced::Off));
    assert_eq!(app.source_has_pdf(0), None);
    assert_eq!(rows(&app), ["Sync Code and PDF", "Go to Source"]);
}
