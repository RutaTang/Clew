//! Formulas where they are read: in a markdown file, in an answer, in a
//! note — the words round them, the line they stand on, and what is drawn.

use super::*;
use crate::PreparedSeg;
use crate::app::formulas::Known;
use crate::formula::{self, Formula};
use crate::ui::mathtext::{self, Setting};
use iced::advanced::renderer::{Headless, Style};
use iced::widget::markdown::{Bullet, Item};
use iced::widget::text::{LineHeight, Span, Wrapping};

/// A renderer of `backend`'s: the GPU's, or one that draws in software.
/// `None` where this machine has none.
fn drawing_with(backend: &str) -> Option<iced::Renderer> {
    crate::app::tests::isolated_data_dir();
    crate::fonts::load();
    iced_test::futures::futures::executor::block_on(<iced::Renderer as Headless>::new(
        crate::fonts::UI,
        Pixels(16.0),
        Some(backend),
    ))
}

/// `page` drawn in black on white in a window of `size`, `scale` of the
/// screen's pixels to one of its own: each pixel's ink, row by row, from 0 to
/// 255, and how many there are in a row.
fn ink(
    page: Element<'_, Message>,
    size: Size,
    scale: f32,
    renderer: &mut iced::Renderer,
) -> (Vec<u8>, usize) {
    ink_under(None, page, size, scale, renderer)
}

/// [`ink`], the cursor at `over`.
fn ink_under(
    over: Option<Point>,
    page: Element<'_, Message>,
    size: Size,
    scale: f32,
    renderer: &mut iced::Renderer,
) -> (Vec<u8>, usize) {
    let mut ui = UserInterface::build(page, size, Cache::default(), renderer);
    let style = Style {
        text_color: iced::Color::BLACK,
    };
    let theme = crate::theme::app_theme();
    let cursor = over.map_or(mouse::Cursor::Unavailable, mouse::Cursor::Available);
    if let Some(position) = over {
        let moved = Event::Mouse(mouse::Event::CursorMoved { position });
        let _ = ui.update(
            &[moved],
            cursor,
            renderer,
            &mut clipboard::Null,
            &mut Vec::new(),
        );
    }
    ui.draw(renderer, &theme, &style, cursor);
    let pixels = Size::new((size.width * scale) as u32, (size.height * scale) as u32);
    let drawn = renderer.screenshot(pixels, scale, iced::Color::WHITE);
    let ink = drawn.chunks_exact(4).map(|p| 255 - p[0]).collect();
    (ink, pixels.width as usize)
}

/// The rows with ink in them between the columns `from` and `to`: the first
/// and the last, where a pixel is at least half ink, and the ink of the row
/// under the last.
fn rows_of(ink: &(Vec<u8>, usize), from: usize, to: usize) -> (usize, usize, u8) {
    let (ink, wide) = ink;
    let darkest = |row: usize| {
        ink[row * wide + from..row * wide + to]
            .iter()
            .max()
            .copied()
    };
    let rows: Vec<usize> = (0..ink.len() / wide)
        .filter(|row| darkest(*row) >= Some(128))
        .collect();
    let (first, last) = (rows[0], rows[rows.len() - 1]);
    (first, last, darkest(last + 1).unwrap_or(0))
}

/// Words of `size` on lines `line` pixels tall, in the colour of what they
/// are in.
fn setting(size: f32, line: f32) -> Setting {
    Setting {
        size,
        line: LineHeight::Absolute(line.into()),
        code: 13.0,
        color: None,
        wrapping: Wrapping::WordOrGlyph,
        centered: false,
        apart: None,
    }
}

/// `words`, the formulas in them between dollars, as iced's reader hands them
/// on: each the word that stands for it.
fn spans(words: &str) -> Vec<Span<'static, String>> {
    let parts = words.split('$').enumerate();
    let words = parts.map(|(i, part)| match i % 2 {
        0 => part.to_string(),
        _ => Formula::new(part, true).word(),
    });
    vec![Span::new(words.collect::<String>())]
}

/// An app that has typeset every formula in `words`.
fn having_typeset(words: &str) -> App {
    let mut app = reader_app();
    let _ = app.prepare_segments(words);
    app.settle_formulas();
    app
}

/// A formula stands on the baseline of the words beside it to the pixel, its
/// foot as sharp as theirs, wherever its paragraph falls: in text of every
/// size, on every line, on one made taller by another formula, on a doubled
/// screen and on a plain one, drawn by the GPU or in software. It stood a
/// pixel under it, and soft, on some lines.
#[test]
fn a_formula_stands_on_its_lines_baseline() {
    // A block that stands on the formula's baseline, beside letters with
    // flat feet: in a line, and in the line after it.
    let block = "$\\rule{1.5em}{0.6em}$";
    let tall = "$\\dfrac{\\dfrac{1}{2}}{\\dfrac{3}{4}}$";
    let lines = [
        format!("HH {block}\nHH {block}"),
        format!("HH {block}\nHH {block} {tall}"),
    ];
    let app = having_typeset(&format!("{block} {tall}"));
    let mut drawn = 0;
    for backend in ["wgpu", "tiny-skia"] {
        let Some(mut renderer) = drawing_with(backend) else {
            continue;
        };
        drawn += 1;
        let software = matches!(renderer, iced::Renderer::Secondary(_));
        // In software iced draws a picture from the pixel its corner is in;
        // Clew has it on the nearest of the window's own.
        let scales: &[f32] = if software { &[1.0] } else { &[1.0, 2.0] };
        for &scale in scales {
            for (size, line) in [(16.0, 24.0), (13.5, 21.59375), (13.0, 20.140625)] {
                let downs = [0.0, 0.25, 0.3, 0.5, 0.75, 7.359375];
                for (down, words) in downs
                    .iter()
                    .flat_map(|down| lines.iter().map(move |words| (*down, words)))
                {
                    let page = iced::widget::column![
                        space().height(down),
                        mathtext::paragraph(
                            &app.formulas,
                            spans(words),
                            setting(size, line),
                            |url| Message::Content(ContentMsg::OpenLink(url)),
                        )
                    ];
                    let at = format!("{backend}, {scale}x, {size} on {line}, {down} down");
                    let window = Size::new(140.0, 130.0);
                    let page = ink(page.into(), window, scale, &mut renderer);
                    // The letters' columns, and the block's.
                    let dots = |at: f32| (at * scale) as usize;
                    let letters = rows_of(&page, 0, dots(size * 1.2));
                    let block = rows_of(&page, dots(size * 2.2), dots(size * 2.8));
                    assert_eq!(letters.1, block.1, "{at}: the feet of the second line");
                    assert!(block.2 < 16, "{at}: a soft foot, {}", block.2);
                }
            }
        }
    }
    assert!(drawn > 0, "nothing to draw with");
}

/// A formula's number is at the right edge of what it is read in, apart from
/// the formula: and there still where the formula is too long for it, and is
/// scrolled.
#[test]
fn a_formulas_number_is_always_in_sight() {
    let mut renderer = drawing_with("tiny-skia").expect("software to draw with");
    let long = format!("x {} \\tag{{7}}", "+ x ".repeat(30));
    for (tex, width) in [("x \\tag{7}", 400.0), (&long, 400.0), (&long, 90.0)] {
        let app = having_typeset(&format!("$${tex}$$"));
        let page = mathtext::paragraph(
            &app.formulas,
            vec![Span::new(Formula::new(tex, false).word())],
            setting(16.0, 24.0),
            |url| Message::Content(ContentMsg::OpenLink(url)),
        );
        let (ink, wide) = ink(page, Size::new(width, 60.0), 1.0, &mut renderer);
        let inked = |column: usize| ink.iter().skip(column).step_by(wide).any(|ink| *ink > 64);
        // From the right: what there is up to a gap wider than a letter's.
        let last = (0..wide).rev().find(|column| inked(*column));
        let last = last.expect("a number");
        let first = (8..=last)
            .rev()
            .find(|column| inked(*column) && (1..=8).all(|by| !inked(column - by)));
        let first = first.expect("a gap before the number");
        assert!(wide - last < 10, "{tex} in {width}: it ends at {last}");
        let number = last - first;
        assert!(
            (10..40).contains(&number),
            "{tex} in {width}: {number} wide"
        );
    }
}

/// The longest line drawn across `ink`: its row, and the columns it goes from
/// and to.
fn longest_line(ink: &(Vec<u8>, usize)) -> (usize, usize, usize) {
    let (ink, wide) = ink;
    let mut longest = (0, 0, 0);
    for (row, pixels) in ink.chunks_exact(*wide).enumerate() {
        let mut from = 0;
        for (column, ink) in pixels.iter().enumerate() {
            if *ink < 64 {
                from = column + 1;
            } else if column - from > longest.2 - longest.1 {
                longest = (row, from, column);
            }
        }
    }
    longest
}

/// A link is underlined as one, its code, its formula and its bold with the
/// rest of its words, wherever the cursor is on it; and the line through
/// words struck out goes through their formula. Each of them was a link of its
/// own to the cursor, and a formula's letters, which are not painted, had no
/// line at all.
#[test]
fn a_line_along_words_goes_on_through_their_formulas() {
    let app = having_typeset("$x+y$ $\\dfrac{\\dfrac{1}{2}}{\\dfrac{3}{4}}$");
    let formula = Formula::new("x+y", true).word();
    let url = "https://example.com".to_string();
    let code = || Span::new("code").font(crate::fonts::CODE).size(13.0);
    let bold = || Span::new(" HH").font(crate::fonts::UI_SEMIBOLD);
    let linked = vec![
        Span::new("H "),
        Span::new("HH ").link(url.clone()),
        code().link(url.clone()),
        Span::new(format!(" {formula}")).link(url.clone()),
        bold().link(url),
        Span::new(" HHH"),
    ];
    let struck = vec![
        Span::new("H "),
        Span::new(format!("HH {formula}")).strikethrough(true),
        bold().strikethrough(true),
        Span::new(" HHH"),
    ];
    let mut renderer = drawing_with("tiny-skia").expect("software to draw with");
    let mut line = |over: Option<Point>, spans: &[Span<'static, String>]| {
        let page = mathtext::paragraph(&app.formulas, spans.to_vec(), setting(16.0, 24.0), |url| {
            Message::Content(ContentMsg::OpenLink(url))
        });
        let ink = ink_under(over, page, Size::new(260.0, 90.0), 1.0, &mut renderer);
        (longest_line(&ink), rows_of(&ink, 0, 11))
    };
    // Nowhere near it, nothing is underlined; on any part of it, all is, a
    // little under its letters' feet.
    let ((_, from, to), _) = line(Some(Point::new(250.0, 80.0)), &linked);
    assert!(to - from < 20, "a line from {from} to {to}");
    let ((row, from, to), letters) = line(Some(Point::new(25.0, 12.0)), &linked);
    assert!(to - from > 100, "a line from {from} to {to}");
    assert!(
        (letters.1 + 1..letters.1 + 4).contains(&row),
        "{row}, the letters' feet at {}",
        letters.1
    );
    for over in [50.0, 88.0, to as f32 - 4.0] {
        let (under, _) = line(Some(Point::new(over, 12.0)), &linked);
        assert_eq!(under, (row, from, to), "over {over}");
    }
    // As it is on a line a formula beside it makes taller.
    let mut taller = linked.clone();
    let tall = Formula::new("\\dfrac{\\dfrac{1}{2}}{\\dfrac{3}{4}}", true);
    taller.push(Span::new(format!(" {}", tall.word())));
    let mut whole = ((0, 0, 0), (0, 0, 0));
    for down in [20.0, 30.0, 40.0] {
        let under = line(Some(Point::new(25.0, down)), &taller);
        if under.0.2 - under.0.1 > 100 {
            whole = under;
        }
    }
    let ((lower, left, right), feet) = whole;
    assert_eq!((left, right), (from, to));
    assert_eq!(lower - feet.1, row - letters.1);
    // Struck out: through the middle of the letters.
    let ((row, from, to), letters) = line(None, &struck);
    assert!(to - from > 70, "a line from {from} to {to}");
    assert!(
        (letters.0 + 2..letters.1 - 2).contains(&row),
        "{row}, the letters from {} to {}",
        letters.0,
        letters.1
    );
}

/// A formula in a link is part of it: the cursor is a link's over it, as over
/// the words on either side.
#[test]
fn a_formula_in_a_link_is_pressed_with_it() {
    let app = having_typeset("$x+y$");
    let page = || {
        let words = format!("HHH {} HHH", Formula::new("x+y", true).word());
        let link = Span::new(words).link("https://example.com".to_string());
        mathtext::paragraph(
            &app.formulas,
            vec![link, Span::new(" HHHH")],
            setting(16.0, 24.0),
            |url| Message::Content(ContentMsg::OpenLink(url)),
        )
    };
    let places = [10.0, 58.0, 100.0, 160.0].map(|x| Point::new(x, 12.0));
    use mouse::Interaction::{None as Nothing, Pointer};
    assert_eq!(
        cursors(page(), Size::new(300.0, 24.0), &places),
        [Pointer, Pointer, Pointer, Nothing]
    );
}

/// The cells of a table's row are level with each other: words beside a tall
/// formula stood at the row's top, the formula's own middle far below them.
#[test]
fn a_tables_cells_are_level() {
    let mut app = reader_app();
    let tall = "$\\dfrac{\\dfrac{1}{2}}{\\dfrac{3}{4}}$";
    let said = format!("| H | H |\n| --- | --- |\n| HH | {tall} |\n");
    let (answer, _) = app.prepare_segments(&said);
    app.settle_formulas();
    let mut renderer = drawing_with("tiny-skia").expect("software to draw with");
    let table = iced::widget::Column::with_children(super::super::render_answer(&app, &answer));
    let (ink, wide) = ink(table.into(), Size::new(300.0, 130.0), 1.0, &mut renderer);
    // Under the line beneath the headings.
    let (line, ..) = longest_line(&(ink.clone(), wide));
    let body = (ink[(line + 3) * wide..].to_vec(), wide);
    let middle = |from: usize, to: usize| {
        let (first, last, _) = rows_of(&body, from, to);
        (first + last) as f32 / 2.0
    };
    let columns: Vec<usize> = (0..wide)
        .filter(|column| {
            body.0
                .iter()
                .skip(*column)
                .step_by(wide)
                .any(|ink| *ink > 128)
        })
        .collect();
    let gap = columns.windows(2).max_by_key(|pair| pair[1] - pair[0]);
    let gap = gap.expect("two columns");
    let words = middle(columns[0], gap[0] + 1);
    let formula = middle(gap[1], columns[columns.len() - 1] + 1);
    assert!(
        (words - formula).abs() <= 3.0,
        "the words' middle at {words}, the formula's at {formula}"
    );
}

/// A picture is drawn on as many of the screen's pixels as it was made of,
/// wherever it stands: one of no whole number of them lost the row and the
/// column in its middle every other time, and a formula's strokes broke
/// there.
#[test]
fn a_vector_picture_is_drawn_pixel_for_pixel() {
    // Two lines, neither at the pace of the pixels: a row or a column left
    // out moves what is after it.
    let svg = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 96 96'>\
               <path d='M4 4L92 48M4 92L48 4' stroke='#000' stroke-width='5'/></svg>";
    let handle = iced::widget::svg::Handle::from_memory(svg.as_bytes());
    let Some(mut renderer) = drawing_with("wgpu") else {
        // In software a picture always was.
        return;
    };
    let window = Size::new(48.0, 48.0);
    let mut drawn = |side: f32, x: f32, y: f32| {
        let picture = iced::widget::svg(handle.clone()).width(side).height(side);
        let page = container(picture).padding(iced::Padding {
            left: x,
            top: y,
            ..iced::Padding::ZERO
        });
        ink(page.into(), window, 2.0, &mut renderer)
    };
    // 43 pixels of the screen's a side, from its corner.
    let whole = drawn(21.5, 0.0, 0.0);
    for side in [21.05, 21.2, 21.45] {
        for (x, y) in [(0.0, 0.0), (0.2, 0.3), (3.25, 5.75), (7.4, 2.6)] {
            let (picture, wide) = drawn(side, x, y);
            let (right, down) = ((2.0 * x + 0.001).round(), (2.0 * y + 0.001).round());
            let (right, down) = (right as usize, down as usize);
            for row in 0..43 {
                for column in 0..43 {
                    let at = (row + down) * wide + column + right;
                    let (is, was) = (picture[at], whole.0[row * wide + column]);
                    assert!(
                        is.abs_diff(was) <= 8,
                        "{side} at {x}, {y}: {is} for {was} in row {row}, column {column}"
                    );
                }
            }
        }
    }
}

/// How tall an answer is, drawn `width` wide.
fn height_of(app: &App, answer: &[PreparedSeg], width: f32) -> f32 {
    let answer = iced::widget::Column::with_children(super::super::render_answer(app, answer));
    let mut answer: Element<'_, Message> = answer.width(width).into();
    let mut tree = iced::advanced::widget::Tree::new(&answer);
    let room = iced::advanced::layout::Limits::new(Size::ZERO, Size::new(width, f32::INFINITY));
    let laid_out = answer.as_widget_mut().layout(&mut tree, &renderer(), &room);
    laid_out.size().height
}

/// An answer with formulas in its lines is as tall as its words are: set as
/// pieces side by side, what did not fit beside the first of them was a
/// column a letter wide, pages tall, and the answer a blank with a few words
/// in it.
#[test]
fn an_answer_with_formulas_is_as_tall_as_its_words() {
    let said = "**The typography follows the same logic.** Each object is introduced as a \
                fixed symbol with its own ambient structure ($T$ with its order, $M$ with its \
                $A$, $P$ with $F$), and only then combined into $Q$, with `formalization.md` \
                the base layer of it all.\n\n\
                - $T$ is ordered, so $F$ only grows and nothing that is known is forgotten.\n\
                - $M$ is adapted: each $M$ is known by then, whatever comes after it.\n";
    let mut app = reader_app();
    let (answer, _) = app.prepare_segments(said);
    let (plain, _) = app.prepare_segments(&said.replace('$', ""));
    let words = height_of(&app, &plain, 370.0);
    assert!(words < 260.0, "{words}");
    // On their way, too: what is written of them keeps their room.
    for typeset in [false, true] {
        if typeset {
            app.settle_formulas();
        }
        let height = height_of(&app, &answer, 370.0);
        let line = crate::ui::answer_line_px();
        assert!(
            (height - words).abs() <= 2.0 * line,
            "{height} tall, {words} without its formulas (typeset: {typeset})"
        );
    }
}

/// The card over a formula alone is as wide as the formula: it was as wide as
/// a card gets, over the code beside it, the formula small in its middle. One
/// that says more is as wide as its words need.
#[test]
fn a_formulas_card_is_as_wide_as_it() {
    use iced_test::selector::Candidate;
    let mut app = reader_app();
    let mut wide = |said: &str| {
        let (prepared, _) = app.prepare_segments(said);
        app.settle_formulas();
        let hover = crate::HoverState {
            prepared,
            ..super::hover_at(10.0, 10.0)
        };
        let card = crate::ui::hover_tooltip(&app, &hover, 0.0);
        let mut sim = iced_test::Simulator::with_size(iced::Settings::default(), WINDOW, card);
        sim.find(|c: Candidate<'_>| match c {
            Candidate::Scrollable { bounds, .. } => Some(bounds.width),
            _ => None,
        })
        .expect("a card")
    };
    let short = wide("$$x \\ge 0$$");
    assert!((30.0..120.0).contains(&short), "{short}");
    let long = wide("$$x_1 + x_2 + x_3 + x_4 + x_5 + x_6 \\ge 0$$");
    assert!(long > 2.0 * short && long < 400.0, "{long}");
    // No wider than any card, the formula scrolled in it; and words beside
    // the formula have the card there was.
    let most =
        wide("$$x \\ge 0$$\n\nand the words that are said of it, which go on for long enough.");
    assert!(most > long, "{most}");
    assert!(wide(&format!("$$x = {}y$$", "y + ".repeat(80))) <= most);
}

/// The formulas of prepared text, in their order, each as it is written.
fn formulas_in(segs: &[PreparedSeg]) -> Vec<String> {
    fn walk(items: &[Item], found: &mut Vec<String>) {
        let style = crate::theme::markdown_settings().style;
        for item in items {
            match item {
                Item::Paragraph(text) | Item::Heading(_, text) => {
                    for span in text.spans(style).iter() {
                        let formulas = formula::parted(&span.text).into_iter();
                        let formulas = formulas.filter_map(Formula::of_word);
                        found.extend(formulas.map(|formula| formula.written()));
                    }
                }
                Item::List { bullets, .. } => {
                    for bullet in bullets {
                        let (Bullet::Point { items } | Bullet::Task { items, .. }) = bullet;
                        walk(items, found);
                    }
                }
                Item::Quote(items) => walk(items, found),
                _ => {}
            }
        }
    }
    let mut found = Vec::new();
    for seg in segs {
        if let PreparedSeg::Markdown(items) = seg {
            walk(items, &mut found);
        }
    }
    found
}

/// A doc comment's mathematics (`$…$`, as Mathlib's doc comments write
/// it) is typeset on the API Docs page as it is in a hover: prepared once
/// the page is shown, the comments with none left to the markdown widget.
#[test]
fn a_doc_pages_mathematics_is_typeset() {
    let mut app = reader_app();
    let item = |name: &str, doc: &str| clew_protocol::DocItem {
        name: name.into(),
        kind: "theorem".into(),
        signature: format!("theorem {name} : True"),
        line: 1,
        doc: doc.into(),
        public: true,
        children: Vec::new(),
        refs: Default::default(),
    };
    let mut top = item(
        "abs_tendsto",
        "The limit $\\lim_{x\\to+\\infty}|x|=+\\infty$, for \\$5.",
    );
    top.children = vec![
        item("plain", "Costs $5 and $10 with tax."),
        item("shown", "Displayed:\n\n$$\\sum_{i=0}^n i$$\n"),
    ];
    let mut entries = Vec::new();
    crate::app::tasks::flatten_doc(&top, 0, true, &mut entries);
    assert!(entries[0].doc_math.is_some(), "inline mathematics");
    assert!(entries[1].doc_math.is_none(), "money is prose");
    assert!(entries[2].doc_math.is_some(), "a displayed formula");
    app.proj.docs.page = Some(crate::DocPage {
        rel: "Basic.lean".into(),
        entries,
    });
    // Prepared by the update after the page is shown, once.
    let _ = app.update(Message::Noop);
    let page = app.proj.docs.page.as_ref().unwrap();
    assert!(page.entries.iter().all(|e| e.doc_math.is_none()));
    let found: Vec<Vec<String>> = page
        .entries
        .iter()
        .map(|entry| formulas_in(&entry.doc_rich))
        .collect();
    assert_eq!(
        found,
        [
            vec!["$\\lim_{x\\to+\\infty}|x|=+\\infty$".to_string()],
            vec![],
            vec!["$$\\sum_{i=0}^n i$$".to_string()]
        ]
    );
    // The page is laid out with them, its heading where it was.
    let mut sim = sim_elem(super::super::docs_page(&app, page));
    assert!(shows(&mut sim, "abs_tendsto"));
}

/// A markdown file's formulas are asked for as it is opened; till they come,
/// a file just opened is held back, and what is written of a formula keeps
/// its room unpainted. Typeset, a formula has its room among the words round
/// it and is drawn there, its TeX no longer on the page nor the word that
/// stood for it. What is not TeX is shown as it is written. And the file is
/// looked through for formulas once.
#[test]
fn a_documents_formulas_are_typeset_where_they_stand() {
    let mut app = crate::app::tests::scanned_app_with(
        "document-formulas",
        &[(
            "notes.md",
            "Let $x^2$ be, and\n\n$$ \\int_0^1 f $$\n\nbut $$ \\notacommand{x} $$ is none.\n",
        )],
    );
    crate::app::tests::open_synchronously(&mut app, "notes.md", None);
    let doc = app
        .active_viewer()
        .and_then(|viewer| viewer.md.clone())
        .expect("a document");
    assert_eq!(doc.math.len(), 3);
    assert!(app.formulas.mostly_coming(&doc), "typeset before asked for");
    let known = |app: &App, at: usize| match app.formulas.known(&doc.math[at]) {
        Known::Coming => "coming",
        Known::Typeset(_) => "typeset",
        Known::Unread => "unread",
    };
    assert_eq!([0, 1, 2].map(|at| known(&app, at)), ["coming"; 3]);
    // The first paragraph's words, as they are set.
    let first = match &doc.blocks[0].items[0] {
        Item::Paragraph(words) => words.spans(crate::theme::markdown_settings().style),
        other => panic!("{other:#?}"),
    };
    let first = mathtext::parted(first.to_vec());
    let set = |app: &App| mathtext::with_rooms(&app.formulas, first.clone(), setting(16.0, 24.0));
    let (spans, drawn) = set(&app);
    let said: Vec<&str> = spans.iter().map(|span| span.text.as_ref()).collect();
    assert_eq!(said, ["Let ", "$x^2$", " be, and"]);
    assert_eq!(spans[1].color, Some(iced::Color::TRANSPARENT));
    assert!(drawn.is_empty(), "drawn before it is typeset");
    app.settle_formulas();
    assert!(!app.formulas.mostly_coming(&doc));
    assert_eq!(
        [0, 1, 2].map(|at| known(&app, at)),
        ["typeset", "typeset", "unread"]
    );
    // Looked through once more, with nothing left to ask for: noted.
    let _ = app.update(Message::Tick);
    assert!(doc.math_done.get());

    let (spans, drawn) = set(&app);
    let [before, room, after] = spans.as_slice() else {
        panic!("{spans:#?}");
    };
    assert_eq!(
        (before.text.as_ref(), after.text.as_ref()),
        ("Let ", " be, and")
    );
    assert!(!room.text.is_empty() && room.text.chars().all(|letter| letter == 'l'));
    assert_eq!(room.color, Some(iced::Color::TRANSPARENT));
    assert_eq!(room.link, None, "a formula's room is no link to press");
    let [formula] = drawn.as_slice() else {
        panic!("{} formulas drawn", drawn.len());
    };
    assert_eq!(formula.span, 1);
    assert!(formula.typeset.width > 0.5 && formula.typeset.height > 0.5);

    let mut sim = sim_elem(super::super::document::document(&app, &doc));
    for gone in ["x^2", "\\int", &doc.math[0].word()] {
        assert!(!shows(&mut sim, gone), "{gone:?} is on the page");
    }
    assert!(
        shows(&mut sim, "$$\\notacommand{x}$$"),
        "what is not TeX is not shown as written"
    );
}

/// What the cursor is at each of `places` over `page`, in a window of `size`.
fn cursors(page: Element<'_, Message>, size: Size, places: &[Point]) -> Vec<mouse::Interaction> {
    let mut renderer = renderer();
    let mut ui = UserInterface::build(page, size, Cache::default(), &mut renderer);
    let over = |at: &Point| {
        let moved = Event::Mouse(mouse::Event::CursorMoved { position: *at });
        let (state, _) = ui.update(
            &[moved],
            mouse::Cursor::Available(*at),
            &mut renderer,
            &mut clipboard::Null,
            &mut Vec::new(),
        );
        match state {
            iced_test::runtime::user_interface::State::Updated {
                mouse_interaction, ..
            } => mouse_interaction,
            outdated => panic!("{outdated:?}"),
        }
    };
    places.iter().map(over).collect()
}

/// A link is under the cursor where its words are, not where its line has
/// none: beside a line that broke in the middle of a link, and on both sides
/// of a centred one, the cursor was a button's over nothing, the link
/// underlined.
#[test]
fn a_link_is_where_its_words_are() {
    use iced::advanced::graphics::text::Paragraph;
    use iced::advanced::text::{self, Paragraph as _};
    use mouse::Interaction::{None as Nothing, Pointer};
    crate::app::tests::isolated_data_dir();
    crate::fonts::load();
    let room = 300.0;
    for centered in [false, true] {
        let spans = vec![
            Span::new("On "),
            Span::new("a link that is broken in two incomprehensibilities of it")
                .link("https://example.com".to_string()),
            Span::new(" and more words."),
        ];
        let align_x = match centered {
            true => text::Alignment::Center,
            false => text::Alignment::Default,
        };
        // The same paragraph, to see where its lines lie.
        let paragraph = Paragraph::with_spans(text::Text {
            content: spans.as_slice(),
            bounds: Size::new(room, f32::INFINITY),
            size: 16.0.into(),
            line_height: text::LineHeight::Absolute(24.0.into()),
            font: crate::fonts::UI,
            align_x,
            align_y: iced::alignment::Vertical::Top,
            shaping: text::Shaping::Advanced,
            wrapping: text::Wrapping::Word,
        });
        let parts = paragraph.span_bounds(1);
        assert!(parts.len() > 1, "the link is not broken: {parts:?}");
        let words = iced::widget::rich_text(spans)
            .size(16)
            .line_height(LineHeight::Absolute(24.0.into()))
            .align_x(align_x)
            .on_link_click(|url| Message::Content(ContentMsg::OpenLink(url)));
        let widest = paragraph.min_bounds().width;
        let page = container(words).width(room);
        let mut places = Vec::new();
        let mut expected = Vec::new();
        for part in &parts {
            let y = part.center_y();
            places.push(Point::new(part.center_x(), y));
            expected.push(Pointer);
            // Beside it on its line, where the paragraph has room but this
            // line has no more words.
            let after = part.x + part.width + 4.0;
            if after < widest && part.y < parts[parts.len() - 1].y {
                places.push(Point::new(after, y));
                expected.push(Nothing);
            }
            if centered && part.x > 4.0 && part.y > parts[0].y {
                places.push(Point::new(part.x - 3.0, y));
                expected.push(Nothing);
            }
        }
        assert!(expected.contains(&Nothing), "no empty room: {parts:?}");
        let window = Size::new(room, 200.0);
        let cursors = cursors(page.into(), window, &places);
        assert_eq!(cursors, expected, "centred: {centered}, at {places:?}");
    }
}

/// A picture that links nowhere is under the magnifier: a press opens it, and
/// it is no button. One that links somewhere is a link.
#[test]
fn a_documents_picture_is_no_button() {
    let mut app = crate::app::tests::scanned_app_with("document-pictures", &[("a.md", "#")]);
    app.show_left_sidebar = false;
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let svg = "<svg xmlns='http://www.w3.org/2000/svg' width='80' height='40'>\
               <rect width='80' height='40' fill='#07c'/></svg>";
    std::fs::write(root.join("plan.svg"), svg).unwrap();
    let source = "![The plan](plan.svg)\n\n[![The plan](plan.svg)](https://example.com)\n";
    let doc = crate::editor::mddoc::parse(source, "a.md");
    let page = super::super::document::document(&app, &doc);
    // The page's margin, and a block's height and the gap under it.
    let places = [32.0, 32.0 + 40.0 + 16.0].map(|y| Point::new(32.0 + 20.0, y + 20.0));
    assert_eq!(
        cursors(page, Size::new(600.0, 400.0), &places),
        [mouse::Interaction::ZoomIn, mouse::Interaction::Pointer]
    );
}

/// The words of prepared text, its formulas left out.
fn words_in(segs: &[PreparedSeg]) -> String {
    fn walk(items: &[Item], said: &mut String) {
        let style = crate::theme::markdown_settings().style;
        for item in items {
            match item {
                Item::Paragraph(text) | Item::Heading(_, text) => {
                    for span in text.spans(style).iter() {
                        let pieces = formula::parted(&span.text).into_iter();
                        said.extend(pieces.filter(|piece| Formula::of_word(piece).is_none()));
                    }
                }
                Item::List { bullets, .. } => {
                    for bullet in bullets {
                        let (Bullet::Point { items } | Bullet::Task { items, .. }) = bullet;
                        walk(items, said);
                    }
                }
                Item::Quote(items) => walk(items, said),
                _ => {}
            }
            said.push('\n');
        }
    }
    let mut said = String::new();
    for seg in segs {
        if let PreparedSeg::Markdown(items) = seg {
            walk(items, &mut said);
        }
    }
    said
}

/// An answer is drawn while it is written as it will look: its formulas
/// typeset, its lists and its bold drawn, never their marks. And when it is
/// whole it stands as it stood, nothing moved but the mark of where it was
/// being written.
#[test]
fn an_answer_being_written_looks_as_it_will() {
    let said = "**What it is.** Let $\\le$ be an order on $T$, see `a.rs`.\n\n\
                - $(\\Omega, \\mathcal{F})$ is **measurable**.\n\n\
                - $M_t$ is adapted, so\n\n  $$\\frac{a}{b}$$\n\n  holds.\n\n\
                | $x$ | `y` |\n| --- | --- |\n| $x^2$ | 4 |\n\n\
                It ends with \\(z\\) here.";
    let mut app = reader_app();
    app.proj.ask_turns.push(crate::app::model::AskTurn {
        stream: 5,
        question: "what?".into(),
        streaming: true,
        ..Default::default()
    });
    let mut ends = Vec::new();
    for word in said.split_inclusive(' ') {
        let _ = app.on_ask_delta(5, word.to_string());
        app.settle_formulas();
        let turn = &app.proj.ask_turns[0];
        assert!(!turn.writing.is_empty(), "{:?}", turn.answer_md);
        let shown = words_in(&turn.answer) + &words_in(&turn.writing);
        for mark in ["$", "\\", "**", "`", "- ", "| "] {
            assert!(!shown.contains(mark), "{mark:?} in {shown:?}");
        }
        ends.push(shown.trim_end().ends_with(crate::richmd::CARET));
    }
    // In a table's row to come the mark is in the table, which is not read
    // here.
    assert!(ends.iter().filter(|at_end| !**at_end).count() < 12);
    let turn = &app.proj.ask_turns[0];
    let drawn: f32 = [&turn.answer, &turn.writing]
        .map(|part| height_of(&app, part, 370.0))
        .iter()
        .sum();
    let _ = app.update(Message::Ask(crate::AskMsg::StreamEnded {
        stamp: app.stamp(),
        stream: 5,
        outcome: clew_protocol::StreamOutcome::Done,
    }));
    let turn = &app.proj.ask_turns[0];
    assert!(turn.writing.is_empty() && !turn.streaming);
    assert_eq!(height_of(&app, &turn.answer, 370.0), drawn);
    assert_eq!(
        formulas_in(&turn.answer),
        [
            "$\\le$",
            "$T$",
            "$(\\Omega, \\mathcal{F})$",
            "$M_t$",
            "$$\\frac{a}{b}$$",
            "$z$"
        ]
    );
}

/// Lines with code in them are as far apart as lines without any, in a
/// document as in an answer: a document's were set closer, each as tall as the
/// smaller letters of its code.
#[test]
fn lines_with_code_are_as_far_apart_as_the_rest() {
    let app = reader_app();
    let height = |source: &str| {
        let doc = crate::editor::mddoc::parse(source, "a.md");
        let mut page = super::super::document::document(&app, &doc);
        let mut tree = iced::advanced::widget::Tree::new(&page);
        let room = Size::new(500.0, f32::INFINITY);
        let room = iced::advanced::layout::Limits::new(Size::ZERO, room);
        // The page's margins are 32 each.
        page.as_widget_mut()
            .layout(&mut tree, &renderer(), &room)
            .size()
            .height
            - 64.0
    };
    let plain = height(&"some words of it ".repeat(20));
    assert!(plain >= 4.0 * 24.0 && plain % 24.0 == 0.0, "{plain}");
    for words in ["some `words` of it ", "`some` words `of` it ", "`it` "] {
        let height = height(&words.repeat(20));
        assert_eq!(height % 24.0, 0.0, "{words:?}: {height} tall");
    }
}

/// The rows of `ink` with ink in them, as runs one under another: each line
/// of words, each formula on its own.
fn runs_of(ink: &(Vec<u8>, usize)) -> Vec<(usize, usize)> {
    // (In whichever colour the page is drawn: half its darkest and more.)
    let (ink, wide) = ink;
    let most = ink.iter().copied().max().unwrap_or(0).max(2);
    let inked = |row: usize| {
        let row = &ink[row * wide..(row + 1) * wide];
        row.iter().any(|p| *p >= most / 2)
    };
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut began = None;
    for row in 0..=ink.len() / wide {
        match (began, row < ink.len() / wide && inked(row)) {
            (None, true) => began = Some(row),
            (Some(first), false) => {
                runs.push((first, row - 1));
                began = None;
            }
            _ => {}
        }
    }
    runs
}

/// A formula on a line of its own has as much room under it as over it,
/// from letter to letter: from the descenders of the line over it as from
/// the capitals of the line under it, and from that line's baseline as from
/// the small letters of this. So it is wherever it stands: a paragraph of
/// its own, the end of one, the middle of one, the end of a list's item.
///
/// It was set midway between the two lines' boxes, and a line keeps more
/// room over its capitals than under its descenders: it stood 4 nearer the
/// words over it. And one that ended a paragraph had the paragraph's gap
/// under it, 16 on a page and 4 in a list, and 10 over it.
#[test]
fn a_formula_on_its_own_line_is_midway_between_the_letters_round_it() {
    let rule = "$$ \\rule{4em}{1em} $$";
    let letters = [("pp", "HH"), ("HH", "xx")];
    let places = |over: &str, under: &str| {
        [
            ("alone", format!("{over}\n\n{rule}\n\n{under}\n")),
            ("ends", format!("{over}\n{rule}\n\n{under}\n")),
            ("within", format!("{over}\n{rule}\n{under}\n")),
            // (A dot before each item: a number would stand taller than
            // the small letters beside it.)
            ("item", format!("- {over}\n  {rule}\n- {under}\n")),
        ]
    };
    let mut files: Vec<(String, String)> = Vec::new();
    for (over, under) in letters {
        for (place, source) in places(over, under) {
            files.push((format!("{place}-{over}-{under}.md"), source));
        }
    }
    let named: Vec<(&str, &str)> = files
        .iter()
        .map(|(name, source)| (name.as_str(), source.as_str()))
        .collect();
    let mut app = crate::app::tests::scanned_app_with("formula-rooms", &named);
    let mut renderer = drawing_with("tiny-skia").expect("a renderer in software");
    for (name, _) in &files {
        crate::app::tests::open_synchronously(&mut app, name, None);
        app.settle_formulas();
        let doc = app
            .active_viewer()
            .and_then(|viewer| viewer.md.clone())
            .expect("a document");
        let page = super::super::document::document(&app, &doc);
        let drawn = ink(page, Size::new(600.0, 260.0), 1.0, &mut renderer);
        let runs = runs_of(&drawn);
        let [words, formula, more] = runs.as_slice() else {
            panic!("{name}: {runs:?}");
        };
        let (over, under) = (formula.0 - words.1 - 1, more.0 - formula.1 - 1);
        assert!(
            over.abs_diff(under) <= 1,
            "{name}: {over} over it, {under} under it ({runs:?})"
        );
    }
}
