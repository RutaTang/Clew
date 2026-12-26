//! Explanation rendering (markdown/SVG), consent modals, section header.

use super::document::{dropped, items_drop};
use super::heard;
use super::mathtext::{self, Setting};
use super::*;
use crate::app::formulas::Formulas;
use iced::widget::markdown;
// Explicit macro imports shadow the glob from `super`, disambiguating
// iced's column!/row! from the prelude macros of the same name.
use iced::widget::{column, row};

/// Render prepared segments in order: markdown prose through the markdown
/// widget, the formulas in it typeset where they stand (`super::mathtext`),
/// and diagrams as SVGs. Until a background render lands — and for good when
/// the renderer could not draw it — a diagram shows as its source, so nothing
/// ever sits behind a "rendering…" that will not end.
/// Shared by the explanation panel and the architecture overview.
pub(crate) fn render_prepared<'a>(
    app: &'a App,
    segments: &'a [crate::PreparedSeg],
) -> Vec<Element<'a, Message>> {
    render_segments(app, segments, PANEL)
}

/// How wide `segments` are, drawn by [`render_prepared`], where they are one
/// formula alone (`mathtext::width_alone`).
pub(crate) fn width_of_a_formula(app: &App, segments: &[crate::PreparedSeg]) -> Option<f32> {
    let [crate::PreparedSeg::Markdown(items)] = segments else {
        return None;
    };
    let [markdown::Item::Paragraph(text)] = items.as_slice() else {
        return None;
    };
    let settings = (PANEL.settings)(PANEL.size);
    mathtext::width_alone(&app.formulas, &text.spans(settings.style), PANEL.setting())
}

/// [`render_prepared`] where its figures have `room`: a diagram as wide as
/// it was drawn, up to the room, its height following — a walkthrough's
/// step in the sidebar, narrower than the side panel a figure is sized
/// for (where it stood small between two blank bands).
pub(crate) fn render_prepared_in<'a>(
    app: &'a App,
    segments: &'a [crate::PreparedSeg],
    room: f32,
) -> Vec<Element<'a, Message>> {
    render_segments_in(app, segments, PANEL, Some(room))
}

/// [`render_page`] where its figures have `room` ([`render_prepared_in`]):
/// a walkthrough's step in the bottom panel, wider than the side panel.
pub(crate) fn render_page_in<'a>(
    app: &'a App,
    segments: &'a [crate::PreparedSeg],
    room: f32,
) -> Vec<Element<'a, Message>> {
    render_segments_in(app, segments, ANSWER, Some(room))
}

/// [`render_prepared`] as a document is read — a notebook's markdown cell:
/// in a markdown file's type ([`theme::DOCUMENT_SIZE`], a document's
/// headings), as the same words in a `.md` file are. In the prose of an
/// explanation, a notebook's text was set smaller than the file's.
pub(crate) fn render_document<'a>(
    app: &'a App,
    segments: &'a [crate::PreparedSeg],
) -> Vec<Element<'a, Message>> {
    render_segments(app, segments, DOCUMENT)
}

/// [`render_prepared`] in a margin note's type: the design's 13 px, its
/// lines set 1.55 apart.
pub(crate) fn render_note<'a>(
    app: &'a App,
    segments: &'a [crate::PreparedSeg],
) -> Vec<Element<'a, Message>> {
    let note = Prose {
        size: NOTE_SIZE,
        line_height: NOTE_LINE_HEIGHT,
        ..ANSWER
    };
    render_segments(app, segments, note)
}

/// What a note says of the node the explanation follows: what was prepared
/// for it, in a note's type ([`render_note`]) — or, while that node is not
/// explained yet, the words that say so, in the same size and leading but
/// faint, as a placeholder is set. Drawn as an explanation, "Not explained
/// yet." read as one, larger than the card's own title.
pub(crate) fn note_said(app: &App) -> Vec<Element<'_, Message>> {
    let explain = &app.proj.explain;
    let unexplained = !explain.showing_detail
        && explain
            .view
            .as_ref()
            .is_some_and(|n| !explain.cache.contains_key(n));
    if !unexplained {
        return render_note(app, &explain.prepared);
    }
    // The line a note's paragraph sets ([`Prose::paragraph`]).
    let line = (NOTE_SIZE * NOTE_LINE_HEIGHT * 64.0).floor() / 64.0;
    vec![
        text(tr!("Not explained."))
            .size(NOTE_SIZE)
            .line_height(iced::widget::text::LineHeight::Absolute(line.into()))
            .font(crate::fonts::UI)
            .color(theme::dim())
            .wrapping(Wrapping::WordOrGlyph)
            .into(),
    ]
}

/// An answer's type: the design's 13.5 px, its lines set 1.6 apart.
const ANSWER: Prose = Prose {
    size: theme::PROSE_SIZE,
    line_height: 1.6,
    code: PROSE_CODE_SIZE,
    settings: theme::markdown_settings_at,
    depth: 0,
};

/// A panel's, a dialog's, a hover's: an answer's, its lines closer.
const PANEL: Prose = Prose {
    line_height: 1.3,
    ..ANSWER
};

/// A markdown file's, where what is read is a document (`ui::document`).
const DOCUMENT: Prose = Prose::document(theme::DOCUMENT_SIZE, 1.5);

/// How tall a line of an answer's type ([`ANSWER`]) is, in pixels.
#[cfg(test)]
pub(crate) fn answer_line_px() -> f32 {
    ANSWER.line_px()
}

/// [`render_prepared`] in an answer's type ([`ANSWER`]).
pub(crate) fn render_answer<'a>(
    app: &'a App,
    segments: &'a [crate::PreparedSeg],
) -> Vec<Element<'a, Message>> {
    render_segments(app, segments, ANSWER)
}

/// [`render_prepared`] as a page of Clew's own prose is read — the
/// Overview's sections: in an answer's type ([`ANSWER`]), the same words
/// set the same way. In iced's own leading a long paragraph's lines —
/// Chinese above all — sat so close that one line's code chips touched
/// the next's.
pub(crate) fn render_page<'a>(
    app: &'a App,
    segments: &'a [crate::PreparedSeg],
) -> Vec<Element<'a, Message>> {
    render_segments(app, segments, ANSWER)
}

/// A cited path's words held on one line: a path broke after a `/`
/// ("(teashop/" over "pricing.py:32)") and a line number after its `:`.
/// A word joiner after each, which draws nothing — in what is shown
/// only: the link goes where it went. Only a citation (code with a link):
/// other code wraps as it did.
pub(crate) fn held_together<L>(
    mut span: iced::widget::text::Span<'static, L>,
    code: iced::Font,
) -> iced::widget::text::Span<'static, L> {
    // Bold in the interface's face is its semibold, the heaviest Clew
    // carries, as a document's is (`document::words`): asked for bold, the
    // shaper fell back to the code face's, and a note's **words** — the
    // name of each block of an explanation in blocks — stood in JetBrains
    // Mono among Inter.
    if let Some(font) = span.font.as_mut()
        && font.family == crate::fonts::UI.family
        && font.weight == iced::font::Weight::Bold
    {
        font.weight = iced::font::Weight::Semibold;
    }
    if span.link.is_some() && span.font == Some(code) && span.text.contains(['/', '\\', ':']) {
        let mut held = String::with_capacity(span.text.len() + 12);
        for c in span.text.chars() {
            held.push(c);
            if matches!(c, '/' | '\\' | ':') {
                held.push('\u{2060}');
            }
        }
        span.text = held.into();
    }
    span
}

/// Markdown as iced sets it but for its bold words, which are in the
/// interface's semibold ([`held_together`]): a plugin's page, a release's
/// notes, a doc comment. Says the address of a link that is pressed.
pub(crate) fn words(items: &[markdown::Item]) -> Element<'_, markdown::Uri> {
    markdown::view_with(items, theme::markdown_settings(), &Words)
}

/// The viewer of [`words`].
struct Words;

impl<'a> markdown::Viewer<'a, markdown::Uri> for Words {
    fn on_link_click(url: markdown::Uri) -> markdown::Uri {
        url
    }

    fn paragraph(
        &self,
        settings: markdown::Settings,
        text: &markdown::Text,
    ) -> Element<'a, markdown::Uri> {
        let code = settings.style.inline_code_font;
        let spans = text.spans(settings.style);
        let spans = spans.iter().cloned();
        let spans: Vec<_> = spans.map(|span| held_together(span, code)).collect();
        iced::widget::rich_text(spans)
            .on_link_click(Self::on_link_click)
            .size(settings.text_size)
            .into()
    }
}

/// A table as iced sets one, each cell in the middle of its row: its words
/// are level with those beside a formula that makes the row taller. One wider
/// than its room is scrolled sideways under the thin bar a block of code has:
/// iced's own, under every wide table of an answer, was as thick as its lines.
pub(crate) fn table<'a>(
    viewer: &impl markdown::Viewer<'a, Message>,
    settings: markdown::Settings,
    columns: &'a [markdown::Column],
    rows: &'a [markdown::Row],
) -> Element<'a, Message> {
    use iced::widget::table;
    use pulldown_cmark::Alignment;
    let columns = columns.iter().enumerate().map(|(i, column)| {
        let cell = move |row: &'a markdown::Row| match row.cells.get(i) {
            Some(cell) => markdown::view_with(cell, settings, viewer),
            None => text("").into(),
        };
        let header = markdown::view_with(&column.header, settings, viewer);
        let align_x = match column.alignment {
            Alignment::None | Alignment::Left => iced::Left,
            Alignment::Center => iced::alignment::Horizontal::Center,
            Alignment::Right => iced::Right,
        };
        table::column(header, cell)
            .align_x(align_x)
            .align_y(iced::Center)
    });
    let table = table(columns, rows)
        .padding_x(settings.spacing)
        .padding_y(settings.spacing.0 / 2.0)
        .separator_x(0);
    scrollable(table)
        .direction(sideways_scroll())
        .spacing(settings.spacing.0 / 2.0)
        .style(theme::overlay_scrollbar)
        .into()
}

/// A heading as iced sets one, the formulas in it set in its line.
fn heading<'a>(
    formulas: &Formulas,
    settings: markdown::Settings,
    level: &'a markdown::HeadingLevel,
    text: &'a markdown::Text,
    index: usize,
) -> Element<'a, Message> {
    let open = |url| Message::Content(ContentMsg::OpenLink(url));
    let spans = text.spans(settings.style);
    if !mathtext::has_formulas(&spans) {
        return markdown::heading(settings, level, text, index, open);
    }
    let size = match level {
        markdown::HeadingLevel::H1 => settings.h1_size,
        markdown::HeadingLevel::H2 => settings.h2_size,
        markdown::HeadingLevel::H3 => settings.h3_size,
        markdown::HeadingLevel::H4 => settings.h4_size,
        markdown::HeadingLevel::H5 => settings.h5_size,
        markdown::HeadingLevel::H6 => settings.h6_size,
    };
    let setting = Setting {
        size: size.0,
        line: iced::widget::text::LineHeight::default(),
        code: size.0,
        color: None,
        wrapping: Wrapping::default(),
        centered: false,
        apart: None,
    };
    container(mathtext::paragraph(formulas, spans.to_vec(), setting, open))
        .padding(iced::padding::top(if index > 0 {
            settings.text_size.0 / 2.0
        } else {
            0.0
        }))
        .into()
}

/// A margin note's text size: what is read, Clew's prose.
pub(crate) const NOTE_SIZE: f32 = ts::READING;
/// A margin note's line height, relative to its size.
pub(crate) const NOTE_LINE_HEIGHT: f32 = 1.55;
/// Code inside prose, as the design sets it: a size of its own, under the
/// words around it — the panels' body text.
const PROSE_CODE_SIZE: f32 = ts::BODY;

/// Room either side of code in prose, inside its chip: the design's 5 px
/// beside code of [`PROSE_CODE_SIZE`], as an en space (half the size it is
/// set at), and in proportion beside code of another size.
const PROSE_CODE_ROOM: f32 = 10.0;

/// The room itself: an en space, joined to the code by a word joiner. The
/// design's chip is one box, its padding laid out with its code and broken
/// before or after, never inside; a bare space at a line's end hangs past
/// it, uncounted (cosmic-text's way with trailing white space), so the
/// line took up to 5 px more than the design's and wrapped a word later.
const PROSE_CODE_ROOM_TEXT: &str = "\u{2002}\u{2060}";

/// Where a line may break before a chip of code in prose: a zero-width
/// space, ahead of its room. The room holds to the code on both sides,
/// and so to the words either side of it; chips joined by "、" alone
/// (`Request`、`Response`、`Router`…) were one unbreakable run that went
/// to the next line whole, the line before it ending a quarter short.
const BREAK_BEFORE_CODE: &str = "\u{200B}";

/// Whether prose ending in `c` keeps the code after it on its line: an
/// opening bracket or quote does not end a line.
fn holds_next(c: char) -> bool {
    matches!(
        c,
        '(' | '['
            | '{'
            | '"'
            | '\''
            | '“'
            | '‘'
            | '（'
            | '［'
            | '｛'
            | '「'
            | '『'
            | '【'
            | '《'
            | '〈'
            | '〔'
    )
}

/// The design's padding of a chip of code in prose, above and below it.
const PROSE_CODE_PAD_Y: f32 = 1.0;

/// How the markdown widget sets prose (a note, an answer, a document): its
/// paragraphs at their size and line height, the code in them a size smaller
/// on a chip with room of its own either side (a span's padding is drawn, not
/// laid out, so the room is an en space); its lists as a README's are, in
/// proportion; everything else as in any explanation.
#[derive(Clone, Copy)]
pub(crate) struct Prose {
    size: f32,
    line_height: f32,
    /// The size of the code in it.
    code: f32,
    /// What sets the rest of it, at its size: its headings' sizes, the look
    /// of its code and of its links.
    settings: fn(f32) -> markdown::Settings,
    /// How deep in lists it is: a nested list's marker is a ring, then a
    /// square.
    depth: usize,
}

/// The markdown viewer of prose, its formulas set where they stand.
#[derive(Clone, Copy)]
struct Said<'a> {
    prose: Prose,
    formulas: &'a Formulas,
}

impl<'a> markdown::Viewer<'a, Message> for Said<'a> {
    fn on_link_click(url: markdown::Uri) -> Message {
        Message::Content(ContentMsg::OpenLink(url))
    }

    /// A picture is its words on a block's ground, as iced shows one.
    fn image(
        &self,
        settings: markdown::Settings,
        _url: &'a markdown::Uri,
        _title: &'a str,
        alt: &markdown::Text,
    ) -> Element<'a, Message> {
        container(self.paragraph(settings, alt))
            .padding(settings.spacing.0)
            .class(<iced::Theme as markdown::Catalog>::code_block())
            .into()
    }

    fn heading(
        &self,
        settings: markdown::Settings,
        level: &'a markdown::HeadingLevel,
        text: &'a markdown::Text,
        index: usize,
    ) -> Element<'a, Message> {
        heading(self.formulas, settings, level, text, index)
    }

    fn paragraph(
        &self,
        settings: markdown::Settings,
        text: &markdown::Text,
    ) -> Element<'a, Message> {
        let spans = self.prose.spans(
            text.spans(settings.style).iter().cloned(),
            settings.style.inline_code_font,
        );
        mathtext::paragraph(
            self.formulas,
            spans,
            self.prose.setting(),
            Self::on_link_click,
        )
    }

    fn unordered_list(
        &self,
        settings: markdown::Settings,
        bullets: &'a [markdown::Bullet],
    ) -> Element<'a, Message> {
        self.list(settings, bullets, None)
    }

    fn ordered_list(
        &self,
        settings: markdown::Settings,
        start: u64,
        bullets: &'a [markdown::Bullet],
    ) -> Element<'a, Message> {
        self.list(settings, bullets, Some(start))
    }

    fn table(
        &self,
        settings: markdown::Settings,
        columns: &'a [markdown::Column],
        rows: &'a [markdown::Row],
    ) -> Element<'a, Message> {
        table(self, settings, columns, rows)
    }
}

impl<'a> Said<'a> {
    /// A list as a README sets one, in proportion to this type: its markers
    /// in a column of their own, each on its item's first line. iced's own
    /// set a dot in its own leading, off the line it marked, and its items
    /// a paragraph's gap apart.
    fn list(
        self,
        settings: markdown::Settings,
        bullets: &'a [markdown::Bullet],
        start: Option<u64>,
    ) -> Element<'a, Message> {
        use super::document::{LIST_SPACING, list_item, list_mark, marker_gap, marker_width};
        use markdown::Bullet;
        let prose = self.prose;
        let inner = Said {
            prose: Prose {
                depth: prose.depth + 1,
                ..prose
            },
            ..self
        };
        let line = prose.line();
        let line_px = prose.line_px();
        let marker_w = marker_width(prose.size, start.map(|s| s + bullets.len() as u64));
        let items_settings = markdown::Settings {
            spacing: LIST_SPACING.into(),
            ..settings
        };
        Column::with_children(bullets.iter().enumerate().map(|(i, bullet)| {
            let (items, marker): (&'a [markdown::Item], Element<'a, Message>) = match bullet {
                Bullet::Point { items } => (
                    items,
                    text(list_mark(start, i, prose.depth))
                        .size(prose.size)
                        .line_height(line)
                        .into(),
                ),
                Bullet::Task { items, done } => (
                    items,
                    container(
                        iced::widget::checkbox(*done)
                            .size(super::document::task_box_size(prose.size))
                            .style(theme::check),
                    )
                    .height(line_px)
                    .center_y(line_px)
                    .into(),
                ),
            };
            let drop = items_drop(self.formulas, items, settings.style, prose.setting());
            let items = markdown::view_with(items, items_settings, &inner);
            list_item(
                dropped(marker, drop),
                items,
                marker_w,
                marker_gap(prose.size),
            )
        }))
        .spacing(LIST_SPACING)
        .width(Fill)
        .into()
    }
}

impl Prose {
    /// A document's words of `size`, their lines `line_height` of it apart:
    /// the code in them 85% of it, as GitHub sets it.
    pub(crate) const fn document(size: f32, line_height: f32) -> Prose {
        Prose {
            size,
            line_height,
            code: size * 0.85,
            settings: theme::document_markdown_settings_at,
            depth: 0,
        }
    }

    /// How a paragraph of it is set.
    pub(crate) fn setting(self) -> Setting {
        Setting {
            size: self.size,
            line: self.line(),
            code: self.code,
            color: None,
            wrapping: Wrapping::WordOrGlyph,
            centered: false,
            // Known in a list, whose items and their parts are set this
            // far apart; what a paragraph outside one is in sets it.
            apart: (self.depth > 0).then_some(super::document::LIST_SPACING),
        }
    }

    /// Its lines' height in pixels: in the design's renderer's unit of
    /// layout, a 64th of a pixel, rounded down — line after line, a
    /// paragraph's lines fall where the design's do.
    fn line(self) -> iced::widget::text::LineHeight {
        iced::widget::text::LineHeight::Absolute(self.line_px().into())
    }

    /// [`Self::line`], in pixels.
    fn line_px(self) -> f32 {
        (self.size * self.line_height * 64.0).floor() / 64.0
    }

    /// How far inside its line a chip of code is drawn, at its top and at its
    /// bottom. The design's renderer draws an inline code's background around
    /// the code face's ascent and descent from the line's baseline (each
    /// rounded, as it takes them, and the leading over the line's text
    /// floored), its padding out; a span's background here spans its line.
    fn chip_inset(self) -> (f32, f32) {
        let line = self.line_px();
        let (ascent, descent) = ts::INTER.rounded(self.size);
        let baseline = ((line - (ascent + descent)) / 2.0).floor() + ascent;
        let (code_ascent, code_descent) = ts::MONO.rounded(self.code);
        (
            baseline - code_ascent - PROSE_CODE_PAD_Y,
            line - (baseline + code_descent + PROSE_CODE_PAD_Y),
        )
    }

    /// A paragraph's spans as it is set: every span its line height in
    /// pixels (a line takes its height from the spans that state one, so
    /// code, sized apart, would otherwise set the lines it is on closer than
    /// the rest); each code (in `code`, its font) on its chip, with room
    /// either side and a line free to break before it. Within a link that
    /// room is the link's, which is underlined and pressed whole.
    pub(crate) fn spans<L: Clone + PartialEq>(
        self,
        spans: impl IntoIterator<Item = iced::widget::text::Span<'static, L>>,
        code: iced::Font,
    ) -> Vec<iced::widget::text::Span<'static, L>> {
        use iced::widget::text::Span;
        let line = self.line();
        let (inset_top, inset_bottom) = self.chip_inset();
        let room_size = PROSE_CODE_ROOM * self.code / PROSE_CODE_SIZE;
        let room = |text: String| Span::new(text).size(room_size).line_height(line);
        let mut out: Vec<Span<'static, L>> = Vec::new();
        let mut last: Option<char> = None;
        let mut after_code = false;
        for span in spans.into_iter().map(|span| held_together(span, code)) {
            let of_its_link =
                |other: &Span<'static, L>| other.link.is_some() && other.link == span.link;
            if after_code
                && let [.., before, room] = out.as_mut_slice()
                && of_its_link(before)
            {
                (room.link, room.color) = (span.link.clone(), span.color);
            }
            after_code = span.font == Some(code);
            if after_code {
                let free = last.is_some_and(|c| !holds_next(c));
                let mut before = room(if free {
                    format!("{BREAK_BEFORE_CODE}{PROSE_CODE_ROOM_TEXT}")
                } else {
                    PROSE_CODE_ROOM_TEXT.to_string()
                });
                if out.last().is_some_and(of_its_link) {
                    (before.link, before.color) = (span.link.clone(), span.color);
                }
                out.push(before);
                out.push(
                    span.size(self.code)
                        .line_height(line)
                        .padding(iced::Padding {
                            top: -inset_top,
                            bottom: -inset_bottom,
                            left: room_size / 2.0,
                            right: room_size / 2.0,
                        }),
                );
                out.push(room(PROSE_CODE_ROOM_TEXT.to_string()));
                last = Some('\u{2060}');
            } else {
                last = span.text.chars().last().or(last);
                out.push(set_small(span, self.size).line_height(line));
            }
        }
        out
    }

    /// [`Self::spans`] with no chips, the code in its face alone: for lines
    /// that are centred, where iced draws a span's wash where the line would
    /// start were it not.
    pub(crate) fn bare_spans<L: Clone>(
        self,
        spans: impl IntoIterator<Item = iced::widget::text::Span<'static, L>>,
        code: iced::Font,
    ) -> Vec<iced::widget::text::Span<'static, L>> {
        let set = |span| {
            let mut span = held_together(span, code).line_height(self.line());
            span.highlight = None;
            match span.font == Some(code) {
                true => span.size(self.code),
                false => set_small(span, self.size),
            }
        };
        spans.into_iter().map(set).collect()
    }
}

/// `span`, at three quarters of the words round it (of `size`) where it is
/// set over their line or under it (`<sup>`, `<sub>`: asked for by its
/// font's stretch, `markdown::HIGH_STRETCH`), as a browser sets one: the
/// shaper raises it, and it makes its line no taller.
fn set_small<L>(
    span: iced::widget::text::Span<'static, L>,
    size: f32,
) -> iced::widget::text::Span<'static, L> {
    let stretch = span.font.map(|font| font.stretch);
    match stretch == Some(markdown::HIGH_STRETCH) || stretch == Some(markdown::LOW_STRETCH) {
        true => span.size(size * 0.75),
        false => span,
    }
}

fn render_segments<'a>(
    app: &'a App,
    segments: &'a [crate::PreparedSeg],
    prose: Prose,
) -> Vec<Element<'a, Message>> {
    render_segments_in(app, segments, prose, None)
}

/// [`render_segments`], its figures as wide as they were drawn up to
/// `room` where there is one, else at the side panel's size.
fn render_segments_in<'a>(
    app: &'a App,
    segments: &'a [crate::PreparedSeg],
    prose: Prose,
    room: Option<f32>,
) -> Vec<Element<'a, Message>> {
    use crate::PreparedSeg;
    let formulas = &app.formulas;
    let figure = |sv: &crate::ExplainSvg| match room {
        Some(room) => svg_widget_in(sv, room),
        None => svg_widget(sv),
    };
    let mut out: Vec<Element<'_, Message>> = Vec::new();
    for seg in segments {
        match seg {
            PreparedSeg::Markdown(items) => out.push(markdown::view_with(
                items,
                (prose.settings)(prose.size),
                &Said { prose, formulas },
            )),
            PreparedSeg::Mermaid(key, src) => out.push(match app.proj.explain.svgs.get(key) {
                Some(sv) => container(figure(sv)).padding([8, 0]).into(),
                None => source_block(
                    src,
                    tr!("Could not render this diagram. Its source:"),
                    app.proj.explain.svg_failed.contains_key(key),
                ),
            }),
            PreparedSeg::Code(lines) => out.push(code_block(lines)),
        }
    }
    out
}

/// A fenced code block: per-line spans in the editor's own syntax palette, on
/// the editor background, scrolling horizontally rather than wrapping.
pub(crate) fn code_block<'a>(lines: &'a [crate::highlight::HlLine]) -> Element<'a, Message> {
    code_block_at(lines, ts::BODY)
}

/// [`code_block`] at `size`: a notebook's code cell, at the editor's own
/// size, as the code it is.
pub(crate) fn code_block_at<'a>(
    lines: &'a [crate::highlight::HlLine],
    size: f32,
) -> Element<'a, Message> {
    use crate::highlight::style_color;
    let rows: Vec<Element<'_, Message>> = lines
        .iter()
        .map(|l| {
            if l.spans.is_empty() {
                // Keep blank lines from collapsing to zero height.
                return text(" ").font(crate::fonts::CODE).size(size).into();
            }
            let spans: Vec<iced::widget::text::Span<'_, Message>> = l
                .spans
                .iter()
                .map(|(t, style)| {
                    iced::widget::span(t.as_str())
                        .color(style.and_then(style_color).unwrap_or(theme::code_fg()))
                        .font(crate::fonts::CODE)
                        .size(size)
                })
                .collect();
            iced::widget::rich_text(spans)
                .wrapping(Wrapping::None)
                .into()
        })
        .collect();
    // Its room under the code inside what scrolls, so the bar runs along
    // the block's foot, clear of its last line: round what scrolls, the
    // bar lay across that line.
    container(
        scrollable(
            Column::with_children(rows)
                .spacing(1)
                .padding(iced::padding::bottom(8.0)),
        )
        .direction(sideways_scroll())
        .style(theme::overlay_scrollbar)
        .width(Fill),
    )
    .width(Fill)
    .padding(Padding {
        top: 8.0,
        right: 10.0,
        bottom: 0.0,
        left: 10.0,
    })
    .style(theme::editor)
    .into()
}

/// A fixed-size `svg` widget for a rendered mermaid block.
pub(crate) fn svg_widget<'a>(sv: &crate::ExplainSvg) -> Element<'a, Message> {
    iced::widget::svg(sv.handle.clone())
        .width(Length::Fixed(sv.width))
        .height(Length::Fixed(sv.height))
        .into()
}

/// [`svg_widget`] with `room`: as wide as it was drawn, up to the room,
/// and as tall as that makes it.
pub(crate) fn svg_widget_in<'a>(sv: &crate::ExplainSvg, room: f32) -> Element<'a, Message> {
    let width = sv.full_width.min(room.max(1.0));
    iced::widget::svg(sv.handle.clone())
        .width(Length::Fixed(width))
        .height(Length::Fixed(sv.height * width / sv.width))
        .into()
}

/// A mermaid block shown as its source: while its render is on the way,
/// and in place of one the renderer could not draw (`failed`), which also
/// says so (`failure`) above the source.
pub(crate) fn source_block<'a>(
    source: &'a str,
    failure: &str,
    failed: bool,
) -> Element<'a, Message> {
    let code = text(source)
        .font(crate::fonts::CODE)
        .size(ts::SMALL)
        .color(theme::dim());
    let body: Element<'a, Message> = if failed {
        column![
            text(format!("⚠ {failure}"))
                .size(ts::CAPTION)
                .color(theme::warning()),
            code,
        ]
        .spacing(4)
        .into()
    } else {
        code.into()
    };
    container(body)
        .padding(8)
        .width(Fill)
        .style(theme::editor)
        .into()
}

/// The "CALLED BY" / "CALLS" navigation strip for a focused function: its
/// one-hop callers and callees from the project call graph, each annotated with
/// its explanation summary. Clicking a link jumps there — the code view and this
/// panel both follow (via `OpenNode` → `open_file` → `follow_caret`), so you can
/// walk the call flow one hop at a time.
pub(crate) fn call_flow_rows<'a>(
    app: &'a App,
    node: &crate::explain::Node,
) -> Vec<Element<'a, Message>> {
    use crate::explain::Node;
    let mut out: Vec<Element<'a, Message>> = Vec::new();
    // The call graph keys a function by `(file, name, ordinal)` like the
    // explain node, so a file's second `new` shows its own call flow.
    let Node::Function {
        file,
        name,
        ordinal,
    } = node
    else {
        return out;
    };
    let g = &app.proj.project_calls.graph;
    let Some(id) = g.id_of_key(file, name, *ordinal) else {
        // No node for this function yet: the mark of work under way, only
        // while the graph builds.
        if app.proj.project_calls.building {
            // Once the wait has lasted, as every view's is said — the mark
            // alone: under a "Call Flow" heading it read as a section the
            // tab has, and it has none of that name.
            out.push(super::late::late(
                "call-flow",
                container(super::meter::working()).padding([1.0, SECTION_INSET]),
            ));
        }
        return out;
    };
    // Debug overlay: the actual live caller (the frame below the current one on
    // the paused stack), so the static "CALLED BY" list marks who *really* called
    // this function in the running program.
    let live_parent: Option<String> = app
        .debug
        .session
        .as_ref()
        .filter(|s| s.status == crate::DebugStatus::Stopped)
        .and_then(|s| s.frames.get(1))
        .map(|f| crate::short_frame_name(&f.name));
    // Nothing runs through a document: its passages are reached by reading.
    let document = crate::highlight::is_document(file);
    if !document {
        out.extend(reached_from_rows(app, file, name, id));
    }
    // Split callers into tests and the rest, so the tests that exercise this
    // function read as its executable spec. Callees stay their own group.
    let sorted = |ids: &[usize]| {
        let mut v: Vec<(usize, &crate::projectcalls::SymNode)> =
            ids.iter().map(|&i| (i, g.node(i))).collect();
        v.sort_by(|(_, a), (_, b)| a.name.cmp(&b.name).then(a.line.cmp(&b.line)));
        v
    };
    let (tests, callers): (Vec<_>, Vec<_>) = sorted(g.callers_of(id))
        .into_iter()
        .partition(|(_, n)| app.is_test_symbol(&n.file, &n.name));
    let callees = sorted(g.callees_of(id));
    let green = theme::success();
    // The calls to it at the top of its own file, in no function — a
    // script's own steps, Python's `if __name__ == "__main__": main()`.
    // The note counts them ("Called once"), and no row here showed them: a
    // function so called had a count on its card and an empty tab.
    let top_calls: Vec<usize> = if g.node(id).kind == "function" && !document {
        let sites = app.proj.calls_by_file.get(file).map_or(0, |calls| {
            calls
                .calls
                .iter()
                .filter(|s| s.callee == *name && s.caller.is_none() && !s.method)
                .count()
        });
        app.proj
            .panes
            .iter()
            .flatten()
            .find(|v| v.abs == *file)
            .map(|v| top_level_calls(v, name))
            .unwrap_or_default()
            .into_iter()
            .take(sites)
            .collect()
    } else {
        Vec::new()
    };

    // (header, arrow, nodes, jump-to-call-site, name colour). Tests and callees
    // open the symbol's definition; a plain caller jumps to the actual call line.
    // A passage refers to another, and calls nothing.
    let (called_by, calls) = if document {
        (tr!("Used By"), tr!("Uses"))
    } else {
        (tr!("Called By"), tr!("Calls"))
    };
    // Each row its mark, its name, where it is: a flask for a test, an
    // arrow in for a caller and out for what is called, drawn as the
    // app's icons are. They were the font's "←" and "→" before names in
    // the accent and in green, a column of links.
    let name_color = theme::fg();
    for (label, mark, items, to_call, mark_color) in [
        (tr!("Tests"), Glyph::Flask, tests, false, green),
        (called_by, Glyph::ArrowLeft, callers, true, theme::dim()),
        (calls, Glyph::ArrowRight, callees, false, theme::dim()),
    ] {
        let top_calls: &[usize] = if to_call { &top_calls } else { &[] };
        if items.is_empty() && top_calls.is_empty() {
            continue;
        }
        out.push(section_header(label));
        for (k, &(node_id, n)) in items.iter().enumerate() {
            // Each row is its own function: a file's second `total` opens
            // that one, not the first.
            let ordinal = g.ordinals().get(node_id).copied().unwrap_or(0);
            let target = Node::Function {
                file: n.file.clone(),
                name: n.name.clone(),
                ordinal,
            };
            // Two rows that would read the same (`Item.total`, `Cart.total`)
            // say where each is.
            let twin = |j: usize| {
                items
                    .get(j)
                    .is_some_and(|(_, m)| m.name == n.name && m.file == n.file)
            };
            // Its place only where that says something: in the function's
            // own file a row is by its name alone — "src/lib.rs" stood on
            // every row of a file's own calls, the one path seven times.
            let twins = (k > 0 && twin(k - 1)) || twin(k + 1);
            let place = match (n.file == *file, twins) {
                (true, true) => tr!("line {n}", n = n.line).to_string(),
                (true, false) => String::new(),
                (false, true) => format!("{}:{}", rel_of(app, &n.file), n.line),
                (false, false) => rel_of(app, &n.file),
            };
            let summary = app
                .proj
                .explain
                .cache
                .get(&target)
                .map(crate::app::shown_summary)
                .unwrap_or_default();
            // Only the callers (the rows that jump to their call) can be the
            // live one.
            let is_live = to_call && live_parent.as_deref() == Some(n.name.as_str());
            let live = theme::success();
            // The arrow and the name are one unit, the name cut to the
            // margin's room with an ellipsis (whole where the pointer
            // rests): a long test name wrapped under its arrow, left alone
            // on the line above, and ran past the margin's edge unmarked.
            // The place, wrapped, goes under them where the margin is
            // narrow: cut at its edge, the two read as one clipped word.
            // The arrow keeps a column of its own, centred on the name's
            // line: what wraps starts under the name, not under the arrow.
            let shown_name =
                super::steady::cut(&n.name, call_name_room(app), ts::BODY, crate::fonts::UI);
            let name_cut = shown_name != n.name;
            let name_line = iced::widget::text::LineHeight::default().to_absolute(ts::BODY.into());
            // On one centre line, the name and what is said after it:
            // set from their tops, the smaller words of the place rode
            // high beside the name.
            let mut said = row![
                text(shown_name)
                    .size(ts::BODY)
                    .color(name_color)
                    .wrapping(iced::widget::text::Wrapping::None),
            ]
            .spacing(6)
            .align_y(iced::Center);
            if !place.is_empty() {
                said = said.push(text(place).size(ts::CAPTION).color(theme::dim()));
            }
            if is_live {
                said = said.push(text(tr!("● live")).size(ts::CAPTION).color(live));
            }
            let arrow = glyph::icon(mark, if is_live { live } else { mark_color }, CALL_MARK);
            // What is said of it under its name, in the name's own column:
            // under the whole line, it began under the arrow, a step left
            // of the name it was about.
            // A place wrapped under its name stands as near it as the
            // sentence under them does: with the line's own gap between
            // its rows too, the place hung 6 under the name it was of.
            let mut words = column![said.wrap().vertical_spacing(1)]
                .spacing(1)
                .width(Fill);
            if !summary.is_empty() {
                words = words.push(one_line_desc(&summary, 64));
            }
            let col = row![
                container(arrow)
                    .height(Length::Fixed(name_line.0))
                    .align_y(iced::Center),
                words,
            ]
            .spacing(6);
            let msg = if to_call {
                Message::Nav(NavMsg::JumpToCall {
                    caller_file: n.file.clone(),
                    caller: n.name.clone(),
                    caller_line: n.line,
                    callee: name.clone(),
                })
            } else {
                Message::Semantic(SemanticMsg::OpenNode(target))
            };
            let row_button = button(col)
                .style(theme::list_row(false))
                .width(Fill)
                .padding([3.0, SECTION_INSET])
                .on_press(heard::said(&n.name, msg));
            out.push(if name_cut {
                super::toolbar::tip_at(row_button, n.name.clone(), None, tooltip::Position::Top)
            } else {
                row_button.into()
            });
        }
        // The calls from no function, each a jump to its line.
        for &line in top_calls {
            let name_line = iced::widget::text::LineHeight::default().to_absolute(ts::BODY.into());
            out.push(
                button(
                    row![
                        container(glyph::icon(Glyph::ArrowLeft, theme::dim(), CALL_MARK))
                            .height(Length::Fixed(name_line.0))
                            .align_y(iced::Center),
                        row![
                            text(tr!("Top Level"))
                                .size(ts::BODY)
                                .color(name_color)
                                .wrapping(iced::widget::text::Wrapping::None),
                            text(tr!("line {n}", n = line).to_string())
                                .size(ts::CAPTION)
                                .color(theme::dim()),
                        ]
                        .spacing(6)
                        .align_y(iced::Center),
                    ]
                    .spacing(6),
                )
                .style(theme::list_row(false))
                .width(Fill)
                .padding([3.0, SECTION_INSET])
                .on_press(heard::said(
                    tr!("Top Level"),
                    Message::Editor(EditorMsg::OutlineJump(line)),
                ))
                .into(),
            );
        }
    }
    out
}

/// The lines (1-based) of `v` that call `name` outside every function: a
/// bare `name(` that is no method call (`x.name(`) and no part of a longer
/// name.
pub(crate) fn top_level_calls(v: &Viewer, name: &str) -> Vec<usize> {
    let inside = |line1: usize| {
        v.symbols.iter().any(|s| {
            matches!(s.kind.as_str(), "function" | "method")
                && s.line <= line1
                && line1 <= s.end_line
        })
    };
    let word = |c: char| c.is_alphanumeric() || c == '_';
    (0..v.line_count())
        .filter(|&l| !inside(l + 1))
        .filter(|&l| {
            let Some(line) = v.source_line(l) else {
                return false;
            };
            line.match_indices(name).any(|(at, _)| {
                let before = line[..at].chars().next_back();
                let after = line[at + name.len()..].trim_start();
                after.starts_with('(') && before.is_none_or(|c| !word(c) && c != '.')
            })
        })
        .map(|l| l + 1)
        .collect()
}

/// The mark before a call-flow row's name: as wide as the arrow the font
/// drew there was, so the name has the room it had.
const CALL_MARK: f32 = 12.0;

/// The room a call-flow row's name has: the margin, less its padding, the
/// row's own, the arrow and the gap after it, and the scroller's lane.
fn call_name_room(app: &App) -> f32 {
    (super::margin_w(app) - CALL_ROW_CHROME).max(48.0)
}

/// What of the margin's width a call-flow row's name does not get: the
/// margin's padding, its insets on the section's line, the arrow, and the
/// scroller's lane.
const CALL_ROW_CHROME: f32 = 56.0 + 2.0 * (SECTION_INSET - 6.0);

/// How many "reached from" chains the panel shows, and how many calls deep
/// the walk looks for an entry point.
pub(crate) const REACHED_FROM_CHAINS: usize = 4;
pub(crate) const REACHED_FROM_DEPTH: usize = 16;

/// The REACHED FROM section: how execution gets to this function from the
/// project's entry points — one row per chain, entry first, each step a
/// button opening that function; or the fact that this function IS an entry
/// point; or that no entry point reaches it in the call graph (a library's
/// API, or a call the graph does not see: an interface, a callback). Nothing
/// at all for a test (an entry of its own kind, shown under TESTS where it
/// calls something), or in a project without entry points, where every
/// function would say the same.
fn reached_from_rows<'a>(
    app: &'a App,
    file: &std::path::Path,
    name: &str,
    id: usize,
) -> Vec<Element<'a, Message>> {
    use crate::explain::Node;
    let mut out: Vec<Element<'a, Message>> = Vec::new();
    let g = &app.proj.project_calls.graph;
    let caption = |t: String| -> Element<'a, Message> {
        container(text(t).size(ts::CAPTION).color(theme::dim()))
            .padding([1.0, SECTION_INSET])
            .into()
    };
    if let Some(kind) = app.entry_kind_of(file, name) {
        out.push(section_header(tr!("Reached From")));
        out.push(
            container(
                row![
                    text("●").size(ts::SMALL).color(theme::success()),
                    text(tr!(
                        "Entry point: {kind}",
                        kind = crate::i18n::lookup(kind.label())
                    ))
                    .size(ts::SMALL)
                    .color(theme::fg()),
                ]
                .spacing(6),
            )
            .padding([1.0, SECTION_INSET])
            .into(),
        );
        return out;
    }
    // A test is an entry of its own kind (the TESTS section is where tests
    // appear), and a project without entry points has no chains to show.
    if app.is_test_symbol(file, name) || !app.has_entry_points() {
        return out;
    }
    // The walk covers the function's whole caller cone: memoized per graph
    // and index generation, like the graph overlay's rankings, and per node
    // id — keyed by file and name alone, a file's two `new`s shared one
    // entry, and the second showed the first's chains.
    let paths = app.proj.view_memo.entry_paths.get_or(
        (
            app.proj.project_calls.graph_rev,
            app.proj.symbol_index_rev,
            id,
        ),
        || {
            g.paths_from_entries(
                id,
                |n| app.entry_class_of(&n.file, &n.name),
                REACHED_FROM_CHAINS,
                REACHED_FROM_DEPTH,
            )
        },
    );
    // A test that calls this itself is under Tests: not again here, as the
    // one step of a chain.
    let chains: Vec<&Vec<usize>> = paths
        .iter()
        .filter(|chain| {
            !(chain.len() == 2 && {
                let first = g.node(chain[0]);
                app.is_test_symbol(&first.file, &first.name)
            })
        })
        .collect();
    if chains.is_empty() && !paths.is_empty() {
        return out;
    }
    out.push(section_header(tr!("Reached From")));
    if chains.is_empty() {
        out.push(caption(tr!("No entry point reaches this").into()));
        return out;
    }
    // The room a chain has: the margin's, less its padding.
    let room = super::panes::margin_w(app) - 24.0;
    for chain in chains {
        let mut steps: Vec<Element<'a, Message>> = Vec::new();
        // How wide its entry is, with the arrow after it.
        let mut entry_w = 0.0;
        let last = chain.len().saturating_sub(1);
        for (i, &step) in chain.iter().enumerate() {
            let n = g.node(step);
            if i == last {
                // Named, as the steps before it are: "› this" said which
                // function only to one who remembered it.
                // As tall as a step before it, whose button has a point
                // over and under its words: set bare, its words stood a
                // point above theirs on the line.
                steps.push(
                    container(
                        text(crate::app::explain::called_said(&n.file, &n.name))
                            .size(ts::SMALL)
                            .font(crate::fonts::UI_MEDIUM)
                            .color(theme::fg()),
                    )
                    .padding([1, 0])
                    .into(),
                );
                break;
            }
            let entry = i == 0;
            let label: Element<'a, Message> = if entry {
                let kind = app
                    .entry_kind_of(&n.file, &n.name)
                    .map(|k| crate::i18n::lookup(k.label()))
                    .unwrap_or(tr!("test"));
                let w = |s: &str, size: f32| super::steady::width_of(s, size, crate::fonts::UI);
                let whole = crate::app::explain::called_said(&n.file, &n.name);
                // Its tag, its arrow, and the padding round them.
                let around = 4.0 + w(kind, ts::CAPTION) + 10.0 + 8.0 + 4.0 + w("›", ts::SMALL);
                // A name longer than the line is cut with an ellipsis, whole
                // where the pointer rests: "test_tax_is_on_the_discounted_
                // amount()" ran its tag past the margin's edge.
                let shown = super::steady::cut(&whole, room - around, ts::SMALL, crate::fonts::UI);
                entry_w = w(&shown, ts::SMALL) + around;
                // Its kind as a tag, set apart from its name: side by
                // side in one face, "main main" read as the name twice.
                let entry = row![
                    text(shown.clone())
                        .size(ts::SMALL)
                        .color(theme::success())
                        .wrapping(iced::widget::text::Wrapping::None),
                    // Its tag on one line: in Chinese, "测试" was set a
                    // character to a line, the row as tall as two.
                    container(
                        text(kind)
                            .size(ts::CAPTION)
                            .color(theme::dim())
                            .wrapping(iced::widget::text::Wrapping::None)
                    )
                    .padding([0, 5])
                    .style(theme::chip),
                ]
                .spacing(4)
                .align_y(iced::Center);
                if shown == whole {
                    entry.into()
                } else {
                    super::toolbar::tip_at(entry, whole, None, tooltip::Position::Top)
                }
            } else {
                // A function, said as one, as the last step is: in the
                // grey a breadcrumb's earlier steps are.
                text(crate::app::explain::called_said(&n.file, &n.name))
                    .size(ts::SMALL)
                    .color(theme::fg_muted())
                    .into()
            };
            // A step and the arrow after it, one piece: wrapped apart, a
            // line began with the arrow.
            steps.push(
                row![
                    button(label)
                        .style(theme::list_row(false))
                        .padding([1, 4])
                        .on_press(heard::said(
                            &n.name,
                            Message::Semantic(SemanticMsg::OpenNode(Node::Function {
                                file: n.file.clone(),
                                name: n.name.clone(),
                                ordinal: g.ordinals().get(step).copied().unwrap_or(0),
                            })),
                        )),
                    text("›").size(ts::SMALL).color(theme::dim()),
                ]
                .spacing(4)
                .align_y(iced::Center)
                .into(),
            );
        }
        // Its entry first, the rest wrapping beside it: a line the chain
        // ran on to began flush left, under the entry ("discounts()" alone
        // at the start of a line), and read as a chain of its own. An entry
        // that takes most of the line has the rest under it, set in: beside
        // it, a step wider than the room left was cut at the margin's edge
        // ("total(").
        let mut steps = steps.into_iter();
        let rest = |steps: Vec<Element<'a, Message>>| {
            iced::widget::Row::with_children(steps)
                .spacing(4)
                .width(Fill)
                .wrap()
                .vertical_spacing(2)
        };
        let line: Element<'a, Message> = match steps.next() {
            Some(entry) if entry_w > room * 0.45 => column![
                entry,
                container(rest(steps.collect())).padding(iced::padding::left(14)),
            ]
            .spacing(2)
            .into(),
            Some(entry) => row![entry, rest(steps.collect())].spacing(4).into(),
            None => space().height(0).into(),
        };
        out.push(container(line).padding([1, 6]).into());
    }
    out
}

/// What kind of function the project's index has the function `node` as: a
/// theorem is one that is proved.
fn kind_of(app: &App, node: &crate::explain::Node) -> String {
    let crate::explain::Node::Function { file, name, .. } = node else {
        return String::new();
    };
    app.proj
        .symbol_index_by_file
        .get(file)
        .and_then(|symbols| {
            symbols
                .iter()
                .find(|s| s.name == *name && crate::outline::is_callable(&s.kind))
        })
        .map_or_else(|| "function".to_string(), |s| s.kind.clone())
}

/// The Explain tab's content: the explanation of the node under the caret (or
/// the Cmd+clicked file/folder) — its summary or block detail, the action
/// buttons, and a drill-down into the summaries it contains.
pub(crate) fn explain_content(app: &App) -> Element<'_, Message> {
    use super::panes::{Explains, NOTE_ACTION_PAD_X, note_action, note_explain};
    use crate::explain::Node;
    let Some(node) = app.proj.explain.view.as_ref() else {
        let file = app.active_viewer().map(|v| v.abs.as_path());
        return compact_empty_state(Glyph::Explanations, super::panes::into_a_function(file));
    };
    // The note's head: what it is about, in the face it is written in (a
    // function's name as code), and what kind of thing that is.
    let (title, meta, code) = match node {
        Node::Folder(p) => (rel_of(app, p), tr!("folder").to_string(), false),
        Node::File(p) => (rel_of(app, p), tr!("file").to_string(), false),
        Node::Function { file, name, .. } => (
            name.clone(),
            match file.file_name() {
                Some(f) => tr!(
                    "{kind} in {file}",
                    kind = super::panes::kind_in_words(
                        crate::highlight::detect(file),
                        &kind_of(app, node)
                    ),
                    file = f.to_string_lossy()
                ),
                None => "fn".to_string(),
            },
            super::panes::named_in_code(file, &kind_of(app, node)),
        ),
        // A type is explained in the Type Graph's panel; shown here, by
        // its name and where it is.
        Node::Type { file, name, .. } => (name.clone(), rel_of(app, file), true),
    };

    // What is written of it, then what it holds — in a note's type, as the
    // raised card beside the code sets it. A function's calls are the
    // margin's Calls, one tab over: listed here too, over its note, the
    // note began halfway down its card.
    let mut rows: Vec<Element<'_, Message>> = vec![
        container(Column::with_children(note_said(app)).spacing(6).width(Fill))
            .padding([0.0, SECTION_INSET])
            .into(),
    ];

    // The children come from a scan of the WHOLE cache, sorted by label —
    // memoized per cache generation (`cache_seq`, bumped by every change to
    // the cache) and node, not redone on every repaint of this always-visible
    // panel.
    let children = app
        .proj
        .view_memo
        .explain_children
        .get_or((app.proj.explain.cache_seq, node.clone()), || {
            explain_children(&app.proj.explain.cache, node)
        });
    if !children.is_empty() {
        rows.push(section_header(tr!("Contains")));
        for (label, n) in children.iter() {
            let summary = app
                .proj
                .explain
                .cache
                .get(n)
                .map(crate::app::shown_summary)
                .unwrap_or_default();
            rows.push(
                button(
                    column![
                        text(label.clone()).size(ts::BODY).color(theme::accent()),
                        one_line_desc(&summary, 64),
                    ]
                    .spacing(1),
                )
                .style(theme::list_row(false))
                .width(Fill)
                .padding([3.0, SECTION_INSET])
                .on_press(heard::said(
                    label,
                    Message::Explain(ExplainMsg::Show(n.clone())),
                ))
                .into(),
            );
        }
    }

    // What to do with it, under what it says, as on the raised card:
    // Explain, and Ask. Explain under one name in every state — it was
    // "Explain All" for a function with no note, "Re-explain" for one with
    // a note, and gone with no AI set up; over the note, with "Summary" and
    // "Explain Blocks", which are the View menu's Explanation in Blocks.
    let explain = &app.proj.explain;
    let explained = explain.cache.contains_key(node);
    // Code is explained by itself, in one call. A folder's note is written
    // from the notes on what it holds: Explain All writes those first.
    let alone = explained || !matches!(node, Node::Folder(_));
    let one_call = Some(tr!("Explain This with AI (One AI Call)"));
    let state = if explain.running && explain.pass_target.as_ref() == Some(node) {
        Explains::Busy
    } else if explain.running {
        Explains::Not
    } else if explained {
        Explains::Now(
            Box::new(Message::Explain(ExplainMsg::ReexplainNode)),
            one_call,
        )
    } else if matches!(node, Node::File(abs) if crate::highlight::detect(abs).is_none()) {
        Explains::Not
    } else if alone {
        Explains::Now(
            Box::new(Message::Explain(ExplainMsg::Explain(node.clone()))),
            one_call,
        )
    } else {
        Explains::Now(Box::new(super::toolbar::explain_all_message(app)), None)
    };
    let explain = note_explain(
        if alone {
            tr!("Explain")
        } else {
            tr!("Explain All")
        },
        state,
        None,
    );
    let ask = note_action(
        Glyph::AskAi,
        tr!("Ask").into(),
        true,
        None,
        true,
        Message::Ask(AskMsg::Suggested(match node {
            Node::Function {
                file,
                name,
                ordinal,
            } => super::panes::ask_about(
                name,
                &rel_of(app, file),
                crate::explain::As::Function(*ordinal),
                &kind_of(app, node),
            ),
            Node::Type {
                file,
                name,
                ordinal,
            } => super::panes::ask_about(
                name,
                &rel_of(app, file),
                crate::explain::As::Type(*ordinal),
                "",
            ),
            Node::File(p) | Node::Folder(p) => tr!(
                "What does {file} do, and why is it written this way?",
                file = rel_of(app, p)
            ),
        })),
    );
    let foot = row![explain, ask]
        .spacing(2)
        .align_y(iced::Center)
        .wrap()
        .vertical_spacing(2);

    // What opens here has its × here: back to the note on what the caret
    // is in. (Only moving the caret brought it back.)
    let close = app.cursor_target().filter(|caret| caret != node).map(|_| {
        let said = tr!("Close");
        super::toolbar::tip_at(
            button(
                container(crate::glyph::icon(Glyph::Close, theme::fg_muted(), 14.0)).center(Fill),
            )
            .style(theme::icon_button(false))
            .width(CARD_CLOSE)
            .height(CARD_CLOSE)
            .padding(0)
            .on_press(heard::said(said, Message::Explain(ExplainMsg::Caret))),
            said,
            None,
            tooltip::Position::Bottom,
        )
    });
    // Its name as every note's head sets it: a card raised. One left edge
    // for its name, what it says, its headings and its rows' words: they
    // stood at 14, 12 and 22.
    let edge = CARD_EDGE;
    let head = row![
        super::panes::note_name(title, code, true),
        space().width(Fill),
        text(meta)
            .size(ts::SMALL)
            .line_height(ts::normal_line(ts::SMALL))
            .color(theme::dim())
            .wrapping(Wrapping::None),
    ]
    .push(close)
    .spacing(8)
    .height(CARD_CLOSE)
    .align_y(iced::Center);
    container(
        column![
            column![
                container(head).padding(Padding {
                    top: 0.0,
                    right: if close_shown(app, node) {
                        edge - (CARD_CLOSE - 14.0) / 2.0
                    } else {
                        edge
                    },
                    bottom: 0.0,
                    left: edge,
                }),
                // From its top for each node it follows: one widget for all
                // of them kept where the last was scrolled to, and the next
                // one's text, when it came, opened partway down.
                crate::ui::fresh::fresh_for(
                    node,
                    scrollable(
                        Column::with_children(rows)
                            .spacing(8)
                            .width(Fill)
                            .padding([0.0, edge - SECTION_INSET]),
                    )
                    .direction(thin_scroll())
                    .style(theme::overlay_scrollbar)
                    .height(Fill),
                ),
            ]
            .spacing(6)
            .height(Fill),
            // Their icons under the words' edge: the buttons reach out
            // into the card's padding by their own.
            container(foot).padding([0.0, edge - NOTE_ACTION_PAD_X]),
        ]
        .spacing(10),
    )
    .width(Fill)
    .height(Fill)
    .padding(Padding {
        top: 9.0,
        right: 1.0,
        bottom: 13.0,
        left: 1.0,
    })
    .style(theme::note_card)
    .into()
}

/// Whether the card of what is elsewhere has its ×: the caret is in
/// something else.
fn close_shown(app: &App, node: &crate::explain::Node) -> bool {
    app.cursor_target().is_some_and(|caret| &caret != node)
}

/// The side of the ×'s square on the card of what is elsewhere, and how far
/// in from the card's edge its words stand: the raised card's 14, and the
/// pixel of its edge.
const CARD_CLOSE: f32 = 24.0;
const CARD_EDGE: f32 = 15.0;

/// The explained nodes directly inside `node` (a folder's files and folders,
/// a file's functions) as `(label, node)`, sorted by label. The label is both
/// the sort key and what the row shows, so it is built once per child rather
/// than once per comparison.
pub(crate) fn explain_children(
    cache: &crate::explain::Cache,
    node: &crate::explain::Node,
) -> Vec<(String, crate::explain::Node)> {
    let mut children: Vec<(String, crate::explain::Node)> = cache
        .keys()
        .filter(|n| explain_is_child(node, n))
        .map(|n| (explain_child_label(n), n.clone()))
        .collect();
    children.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    children
}

/// A small uppercase section label (OUTLINE / CONTAINS / CALLED BY …) — a
/// single consistent style for every panel sub-heading.
/// A section's heading. The label is copied (uppercased), so the element
/// borrows nothing from it: a `format!`ed label may be a temporary.
pub(crate) fn section_header<'a>(label: &str) -> Element<'a, Message> {
    section_header_marked(label, None)
}

/// [`section_header`], with `mark` after its words: what the rows under
/// it are marked with elsewhere (an import cycle's ring on the map).
pub(crate) fn section_header_marked<'a>(
    label: &str,
    mark: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    container(
        row![section_label(label)]
            .push(mark)
            .spacing(6)
            .align_y(iced::Center),
    )
    .padding(Padding {
        top: 12.0,
        right: SECTION_INSET,
        bottom: 4.0,
        left: SECTION_INSET,
    })
    .into()
}

/// [`section_header`]'s words alone, in no padding of their own: the
/// heading of a column that sets its own edge — the debugger's columns,
/// the welcome page's recent folders — in the one style every panel's
/// headings are set in.
pub(crate) fn section_label<'a>(label: &str) -> Element<'a, Message> {
    text(crate::i18n::caps(label))
        .size(ts::CAPTION)
        .color(theme::fg_muted())
        .into()
}

/// How far a panel list's section heading, and every line under it, stands
/// in from the list's edge: its rows' text starts there.
pub(crate) const SECTION_INSET: f32 = 10.0;

pub(crate) fn human_size(bytes: u64) -> String {
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b >= GB {
        tr!("{size} GB", size = crate::i18n::decimal(b / GB, 1))
    } else if b >= MB {
        tr!("{size} MB", size = crate::i18n::decimal(b / MB, 1))
    } else if b >= KB {
        tr!("{size} KB", size = crate::i18n::decimal(b / KB, 0))
    } else {
        tr!("{size} B", size = bytes)
    }
}

// ---------------------------------------------------------------- LSP consent

pub(crate) fn lsp_consent_modal(
    consent: &crate::LspConsent,
    number: u64,
    waiting: usize,
    asked: impl Into<crate::ui::placed::Asked>,
) -> Element<'_, Message> {
    let asked = asked.into();
    let ready = asked.ready;
    let use_path = consent.on_path.is_some();
    use crate::LspProvision;
    let server_blurb = tr!("Clew installs it in its own folder, not system-wide:");
    let (title, blurb, action) = match &consent.provision {
        // A script's own packages (PEP 723), into the environment uv keeps
        // for it.
        LspProvision::DebugAdapter { install, .. } if install.is_script_packages() => (
            tr!("Install the packages this script needs?"),
            tr!("This will run:"),
            tr!("Install"),
        ),
        // A JavaScript project's own dependencies, by its package manager.
        LspProvision::DebugAdapter { install, .. } if install.is_dependencies() => (
            tr!("Install this project's dependencies?"),
            tr!("This will run, with the install scripts of the project and its packages:"),
            tr!("Install"),
        ),
        // pytest runs a project's tests: no debug adapter.
        LspProvision::DebugAdapter { install, .. } if install.is_test_runner() => (
            tr!("Install pytest to run tests?"),
            tr!("This will run:"),
            tr!("Install"),
        ),
        // debugpy and js-debug: a pinned download into Clew's own folder.
        LspProvision::DebugAdapter { install, .. } if install.is_download() => (
            tr!("Install a debug adapter?"),
            server_blurb,
            tr!("Install"),
        ),
        LspProvision::DebugAdapter { .. } => (
            tr!("Install a debug adapter?"),
            tr!("This will run:"),
            tr!("Install"),
        ),
        LspProvision::Install(_) => (
            tr!("Install a language server?"),
            server_blurb,
            tr!("Install"),
        ),
        LspProvision::Build { .. } => (
            tr!("Let the language server build this project?"),
            tr!("Building runs the project's own code. Allow only if you trust it."),
            tr!("Allow"),
        ),
        _ => (
            tr!("Download a language server?"),
            server_blurb,
            tr!("Download"),
        ),
    };
    // Leave to build is given to one project, and the button says which.
    let action = match &consent.provision {
        LspProvision::Build { root, .. } => match root.file_name() {
            Some(name) => tr!("Allow in {folder}", folder = name.to_string_lossy()),
            None => action.to_string(),
        },
        _ => action.to_string(),
    };

    let panel = container(
        column![
            text(title).size(ts::TITLE).color(theme::fg()),
            text(blurb).size(ts::BASE).color(theme::fg()),
            container(
                // Leave to build is not about a version: any version builds.
                text(match consent.provision {
                    LspProvision::Build { .. } => {
                        crate::app::model::shown(&consent.server_name).into_owned()
                    }
                    _ => format!(
                        "{} {}",
                        crate::app::model::shown(&consent.server_name),
                        crate::app::model::shown(&consent.version)
                    ),
                })
                .size(ts::BODY)
                .color(theme::accent())
                .font(crate::fonts::CODE)
                .wrapping(Wrapping::None),
            )
            .padding(8)
            .width(Fill)
            .style(theme::editor),
        ]
        // Wrapped: what it runs is the point of the question, and a line
        // cut at the dialog's edge hid the most of it.
        .push({
            let said = consent.describe();
            (!said.is_empty()).then(|| {
                text(said)
                    .size(ts::BODY)
                    .color(theme::dim())
                    .wrapping(Wrapping::WordOrGlyph)
            })
        })
        // The server's own program already on this computer: said, and
        // offered in place of the download.
        .push(consent.on_path.as_ref().map(|program| {
            text(tr!(
                "{server} is already on this computer, at {path}.",
                server = crate::app::model::shown(&consent.server_name),
                path = program.display()
            ))
            .size(ts::BODY)
            .color(theme::fg_muted())
            .wrapping(Wrapping::WordOrGlyph)
        }))
        // Asked one at a time: say that more follow, so answering this one
        // and seeing another does not read as the same question again.
        .push(
            row![
                more_questions(waiting),
                space().width(Fill),
                button(text(tr!("Not Now")).size(ts::BASE))
                    .style(theme::toolbar_button)
                    .padding([6, 16])
                    .on_press(heard::answer(
                        tr!("Not Now"),
                        heard::Answer::No,
                        Message::Lsp(LspMsg::ConsentDismissed(number))
                    )),
                // Each Allow offered to the voice only once it can be
                // pressed: read first, said yes to after. The server's own
                // program already here is the better answer — no download,
                // the version the user keeps up to date — so it is the
                // primary one when there is one, and the one a "yes" picks.
                crate::ui::fresh::allow(
                    ready,
                    button(text(action.clone()).size(ts::BASE))
                        .style(if use_path {
                            theme::toolbar_button
                        } else {
                            theme::primary_button
                        })
                        .padding([6, 16])
                        .on_press_held(asked.lit, {
                            let allowed = Message::Lsp(LspMsg::ConsentAllowed(number));
                            if use_path {
                                heard::said_when(ready, &action, allowed)
                            } else {
                                heard::answer_when(ready, &action, heard::Answer::Yes, allowed)
                            }
                        })
                ),
                use_path.then(|| crate::ui::fresh::allow(
                    ready,
                    button(text(tr!("Use That One")).size(ts::BASE))
                        .style(theme::primary_button)
                        .padding([6, 16])
                        .on_press_held(
                            asked.lit,
                            heard::answer_when(
                                ready,
                                tr!("Use That One"),
                                heard::Answer::Yes,
                                Message::Lsp(LspMsg::ConsentUsePath(number))
                            )
                        )
                )),
            ]
            .spacing(10)
            .align_y(iced::Center),
        )
        .spacing(14),
    )
    .width(DIALOG_W)
    .padding(CONFIRM_PAD)
    .style(theme::modal_panel);

    // The choice is required: the backdrop ignores clicks (Escape declines).
    // Fresh for each question: one replaced in place is drawn with buttons
    // of its own — a press held on the last one's Allow is not this one's.
    let panel = crate::ui::placed::placed(&asked, crate::ui::fresh::fresh(number, panel));
    modal(panel, Placement::Center, Backdrop::Dim(None))
}

/// "N more after this", beside a question's buttons, at their left, while
/// `waiting` more follow; nothing under the last. Said in the buttons' row,
/// it takes no line of its own: as a line of its own, coming as more
/// questions queued, it moved the buttons of a centred dialog under the
/// hand on its way to them, and held empty it left a gap under each card.
pub(crate) fn more_questions<'a>(waiting: usize) -> Element<'a, Message> {
    let said = match waiting {
        0 => String::new(),
        n => trn!("1 more after this", "{n} more after this", n),
    };
    text(said)
        .size(ts::SMALL)
        .line_height(ts::normal_line(ts::SMALL))
        .color(theme::dim())
        .into()
}

/// Confirm what the project's own `lsp.toml` asks clew to do for a language:
/// run a command, hand the server `init_options`, or both. That file ships
/// with the repository, so each part is shown in full and must be approved
/// before it takes effect — options included, because a server will run a
/// program named in them (rust-analyzer's `overrideCommand`, pyright's
/// `pythonPath`) just as readily as clew would run a `command`.
///
/// `waiting` more questions follow it, which it says, as the install consent
/// does: answering this one and seeing another must not read as the same
/// question again.
pub(crate) fn lsp_command_modal(
    pending: &crate::PendingLspCommand,
    number: u64,
    waiting: usize,
    asked: impl Into<crate::ui::placed::Asked>,
) -> Element<'_, Message> {
    let asked = asked.into();
    let ready = asked.ready;
    // One block per thing being approved, each only when it exists: a modal
    // that showed an empty command box for an options-only config would be
    // asking about something the repository did not ask for.
    let mut blocks: Vec<Element<'_, Message>> = Vec::new();
    if let Some(line) = pending.command_line() {
        blocks.push(
            container(
                text(line)
                    .size(ts::BODY)
                    .color(theme::warn())
                    .font(crate::fonts::CODE),
            )
            .padding(8)
            .width(Fill)
            .style(theme::editor)
            .into(),
        );
    }
    if let Some(options) = &pending.init_options {
        blocks.push(
            text(tr!("Initialization options from .clew/lsp.toml:"))
                .size(ts::BODY)
                .color(theme::dim())
                .into(),
        );
        blocks.push(
            container(
                // The app's own bar, shown at rest where there is more to
                // read, its room kept clear of the options.
                scrollable(
                    container(
                        text(options)
                            .size(ts::BODY)
                            .color(theme::warn())
                            .font(crate::fonts::CODE),
                    )
                    .padding(iced::padding::right(super::chrome::BAR_GUTTER)),
                )
                .direction(thin_scroll())
                .style(theme::cue_scrollbar)
                .height(Length::Fixed(160.0)),
            )
            .padding(8)
            .width(Fill)
            .style(theme::editor)
            .into(),
        );
    }
    // Name the actual decision: "Run It" is a lie for a config that only sends
    // options, and a button whose label does not match what happens is how a
    // consent prompt stops being consent.
    let (decline, accept) = match pending.command.is_some() {
        true => (tr!("Don't Run"), tr!("Run It")),
        false => (tr!("Don't Allow"), tr!("Allow")),
    };
    let panel = container(
        column![
            text(tr!("Let this project configure its language server?"))
                .size(ts::TITLE)
                .color(theme::fg()),
            text(tr!(
                "Its .clew/lsp.toml chooses what runs. Allow only if you trust this project."
            ))
            .size(ts::BASE)
            .color(theme::fg()),
            column(blocks).spacing(8),
            text(tr!(
                "{language} language server ({server} {version})",
                language = crate::app::languages::language_name(&pending.language),
                server = pending.server_name,
                version = pending.version
            ))
            .size(ts::BODY)
            .color(theme::dim())
            .wrapping(Wrapping::None),
        ]
        .push(
            row![
                more_questions(waiting),
                space().width(Fill),
                button(text(decline).size(ts::BASE))
                    .style(theme::primary_button)
                    .padding([6, 16])
                    .on_press(heard::answer(
                        decline,
                        heard::Answer::No,
                        Message::Lsp(LspMsg::CommandDismissed(number))
                    )),
                crate::ui::fresh::allow(
                    ready,
                    button(text(accept).size(ts::BASE))
                        .style(theme::toolbar_button)
                        .padding([6, 16])
                        .on_press_held(
                            asked.lit,
                            heard::answer_when(
                                ready,
                                accept,
                                heard::Answer::Yes,
                                Message::Lsp(LspMsg::CommandAllowed(number))
                            )
                        )
                ),
            ]
            .spacing(10)
            .align_y(iced::Center),
        )
        .spacing(14),
    )
    .width(DIALOG_W)
    .padding(CONFIRM_PAD)
    .style(theme::modal_panel);

    // The choice is required: the backdrop ignores clicks (Escape declines).
    // Fresh for each question: one replaced in place is drawn with buttons
    // of its own — a press held on the last one's Allow is not this one's.
    let panel = crate::ui::placed::placed(&asked, crate::ui::fresh::fresh(number, panel));
    modal(panel, Placement::Center, Backdrop::Dim(None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::Size;
    use iced::advanced::text::{self as core_text, Paragraph as _};

    /// `markdown`'s first paragraph, its spans set as an answer's are.
    fn set(markdown: &str) -> Vec<iced::widget::text::Span<'static, String>> {
        let settings = theme::markdown_settings_at(ANSWER.size);
        let items: Vec<iced::widget::markdown::Item> =
            iced::widget::markdown::parse(markdown).collect();
        let Some(iced::widget::markdown::Item::Paragraph(text)) = items.first() else {
            panic!("no paragraph in {markdown:?}");
        };
        ANSWER.spans(
            text.spans(settings.style).iter().cloned(),
            settings.style.inline_code_font,
        )
    }

    /// `spans` laid out `width` wide: its widest line's width, and its
    /// height.
    fn laid_out(spans: &[iced::widget::text::Span<'static, String>], width: f32) -> Size {
        <iced::Renderer as core_text::Renderer>::Paragraph::with_spans(core_text::Text {
            content: spans,
            bounds: Size::new(width, f32::INFINITY),
            size: ANSWER.size.into(),
            line_height: ANSWER.line(),
            font: crate::fonts::UI,
            align_x: core_text::Alignment::Left,
            align_y: iced::alignment::Vertical::Top,
            shaping: core_text::Shaping::Advanced,
            wrapping: core_text::Wrapping::WordOrGlyph,
        })
        .min_bounds()
    }

    /// Code joined by "、" alone breaks between its chips: the line before
    /// it is filled, not ended where the run of them starts — the run went
    /// to the next line whole.
    #[test]
    fn a_run_of_code_breaks_between_its_chips() {
        crate::fonts::load();
        let words = "Salvo 是一个 Rust 后端 Web 框架，工作区由核心库、门面、过程宏和一组中间件组成，核心库提供";
        let run = "`Request`、`Response`、`Router`、`Depot`、`Handler`、`Service`";
        let alone = |md: &str| laid_out(&set(md), f32::INFINITY).width;
        let (words_w, run_w) = (alone(words), alone(run));
        assert!(run_w * 0.75 < words_w, "words {words_w}, run {run_w}");
        // Room for the words and over half the run after them.
        let width = words_w + run_w * 0.6;
        let line = ANSWER.size * ANSWER.line_height;
        let both = laid_out(&set(&format!("{words}{run}。")), width);
        assert!(
            both.width > words_w + run_w * 0.25,
            "the first line ended at the run: {both:?} in {width}, words {words_w}"
        );
        assert!(both.height < 2.5 * line, "two lines: {both:?}");
    }

    /// An opening bracket or quote is never left at a line's end, away from
    /// the code it opens; after other words a line may break before code.
    #[test]
    fn code_is_kept_with_the_bracket_opening_it() {
        let breaks = |md: &str| {
            set(md)
                .iter()
                .filter(|s| s.text.contains(BREAK_BEFORE_CODE))
                .count()
        };
        assert_eq!(breaks("中间件（`Handler`）"), 0);
        assert_eq!(breaks("called “`Handler`”"), 0);
        assert_eq!(
            breaks("`Handler` first"),
            0,
            "nothing before it to break from"
        );
        assert_eq!(breaks("提供`Request`、`Response`"), 2);
    }
}
