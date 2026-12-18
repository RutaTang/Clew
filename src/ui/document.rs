//! A markdown file drawn as GitHub draws a README (`editor::mddoc`): text
//! at a document's 16 with room between its lines, headings from twice
//! that down with the first two ruled under, code in a washed block in the
//! code view's colours with a copy button in its corner, pictures in the
//! project drawn where they stand, a picture on the web named by its words
//! in a chip (a file is read here, nothing is fetched for it), and what
//! the file centres centred, in a column a page wide. Its formulas are
//! typeset (`app::docmath`): one in a line of text on that line's
//! baseline (`ui::mathtext`), one on its own centred on a line of its own.

use std::path::Path;

use iced::alignment::Horizontal;
use iced::widget::markdown::{self, Bullet, HeadingLevel, Item, Settings};
use iced::widget::text::Span;
use iced::widget::{checkbox, rich_text};

use super::mathtext::{self, MathText};
use super::*;
use crate::app::docmath::{DocMath, Known};
use crate::editor::mddoc::{self, Doc, Drawing};

/// The document's text size, and its lines' height.
const TEXT: f32 = theme::DOCUMENT_SIZE;
const LINE: f32 = 1.5;
/// Headings, level by level: GitHub's 2, 1.5, 1.25, 1, 0.875 and 0.85 em.
const HEADINGS: [f32; 6] = [32.0, 24.0, 20.0, 16.0, 14.0, 13.6];
/// Code, in a block or in a line: 85% of the text.
const CODE: f32 = 13.6;
const CODE_LINE: f32 = 1.45;
/// Between two blocks; a heading has more over it, 24 in all.
const GAP: f32 = 16.0;
const OVER_HEADING: f32 = 8.0;
/// How wide the page is, its margins in it: a line of text a reader's
/// width however wide the pane.
const PAGE_W: f32 = 896.0;
const MARGIN: f32 = 32.0;
/// The widest a line of text is read at, a page's width less its margins:
/// GitHub's, and a README's here.
pub(crate) const MEASURE: f32 = PAGE_W - 2.0 * MARGIN;
/// A list's marker column, and the room after it: its items 32 in.
const MARKER_W: f32 = 22.0;
const MARKER_GAP: f32 = 10.0;
/// Between a list's items.
pub(crate) const LIST_SPACING: f32 = 4.0;
/// One em of a formula, in ems of the words round it: TeX's letters are
/// smaller in their em than the interface's, and set at the words' own
/// size a formula read as a size too small.
const MATH_EM: f32 = 1.15;
/// Between the words of a paragraph and a formula on its own line in it.
const ROUND_FORMULA: f32 = 10.0;
/// About how many letters of a list's item are on its first line.
const FIRST_LINE: usize = 80;

/// A list's marker: its number, else a dot, a ring and a square down
/// nested lists (`depth`).
pub(crate) fn list_mark(start: Option<u64>, i: usize, depth: usize) -> String {
    match start {
        Some(n) => format!("{}.", n + i as u64),
        None => ["•", "◦", "▪"][depth.min(2)].to_string(),
    }
}

/// How wide a list's marker column is beside text of `size`: a dot's room,
/// or its longest number's (a list numbered up to `last`) — a README's in
/// proportion, wherever a list is read.
pub(crate) fn marker_width(size: f32, last: Option<u64>) -> f32 {
    let scale = size / TEXT;
    let numbers = last.map_or(0.0, |n| n.to_string().len() as f32 * 9.0 + 6.0);
    MARKER_W.max(numbers) * scale
}

/// The room between a list's marker column and its items, beside text of
/// `size`.
pub(crate) fn marker_gap(size: f32) -> f32 {
    MARKER_GAP * size / TEXT
}

/// A task's box in a list beside text of `size`.
pub(crate) fn task_box_size(size: f32) -> f32 {
    14.0 * size / TEXT
}

/// One of a list's items beside its marker, the marker set right in its
/// column (`marker_w`), a step (`gap`) before the item.
pub(crate) fn list_item<'a>(
    marker: Element<'a, Message>,
    items: Element<'a, Message>,
    marker_w: f32,
    gap: f32,
) -> Element<'a, Message> {
    row![
        container(marker).width(marker_w).align_x(Horizontal::Right),
        items
    ]
    .spacing(gap)
    .into()
}

/// `doc`, as a page.
pub(crate) fn document<'a>(app: &'a App, doc: &'a Doc) -> Element<'a, Message> {
    // Pictures are read from this computer's disk only for a project on it.
    let root = app
        .proj
        .project
        .as_ref()
        .filter(|_| app.local_project_state())
        .map(|p| p.root.as_path());
    let reader = Reader {
        doc,
        web: &app.web_pictures,
        math: &app.doc_math,
        settings: settings(),
        centered: false,
        muted: false,
        depth: 0,
        root,
    };
    let mut page = Column::new().spacing(GAP).width(Fill);
    let mut lead = 0;
    for block in &doc.blocks {
        let reader = Reader {
            centered: block.centered,
            ..reader
        };
        page = page.push(reader.items(&block.items, GAP, lead));
        lead += block.items.len();
    }
    container(container(page).max_width(PAGE_W).padding(MARGIN))
        .center_x(Fill)
        .into()
}

fn settings() -> Settings {
    let mut settings = theme::document_markdown_settings_at(TEXT);
    let [h1, h2, h3, h4, h5, h6] = HEADINGS.map(Into::into);
    settings.h1_size = h1;
    settings.h2_size = h2;
    settings.h3_size = h3;
    settings.h4_size = h4;
    settings.h5_size = h5;
    settings.h6_size = h6;
    settings.code_size = CODE.into();
    settings.spacing = GAP.into();
    settings
}

/// What a link pressed in the file at `dir` opens.
fn open_link(dir: &str, url: String) -> Message {
    Message::Content(ContentMsg::OpenLink(mddoc::resolve_link(dir, &url)))
}

/// How a part of the document is drawn: centred or not, muted (in a
/// quote) or not, how deep in lists.
#[derive(Clone, Copy)]
struct Reader<'a> {
    doc: &'a Doc,
    /// The pictures on the web downloaded so far (`app::webpics`).
    web: &'a std::collections::HashMap<String, crate::app::webpics::WebPicture>,
    /// The formulas typeset so far (`app::docmath`).
    math: &'a DocMath,
    settings: Settings,
    centered: bool,
    muted: bool,
    depth: usize,
    /// The project's folder on this computer, for its pictures.
    root: Option<&'a Path>,
}

impl<'a> Reader<'a> {
    /// `items` one under another, `spacing` apart; pictures in one line are
    /// one row of them, wrapped. `lead`: how many items came before.
    fn items(&self, items: &'a [Item], spacing: f32, lead: usize) -> Element<'a, Message> {
        let mut column = Column::new().spacing(spacing).width(Fill);
        let mut i = 0;
        while i < items.len() {
            let mut run = usize::from(matches!(items[i], Item::Image { .. }));
            while run > 0
                && let Some(Item::Image {
                    begins_line: false, ..
                }) = items.get(i + run)
            {
                run += 1;
            }
            if run > 0 {
                column = column.push(self.pictures(&items[i..i + run]));
                i += run;
            } else {
                column = column.push(markdown::item(self, self.settings, &items[i], lead + i));
                i += 1;
            }
        }
        column.into()
    }

    /// Words, at `size`: code in them a notch smaller, in the code face,
    /// as GitHub sets it; muted in a quote; centred where the file centres.
    fn words(
        &self,
        spans: &[Span<'static, String>],
        size: f32,
        line: f32,
        color: iced::Color,
    ) -> Element<'a, Message> {
        let spans: Vec<Span<'static, String>> = spans
            .iter()
            // What parted the words from a picture before them, which has a
            // line of its own here.
            .skip_while(|span| span.text.trim().is_empty())
            .cloned()
            .enumerate()
            .map(|(i, mut span)| {
                if i == 0 && span.text.starts_with([' ', '\n']) {
                    span.text = span.text.trim_start_matches([' ', '\n']).to_string().into();
                }
                if span.font == Some(crate::fonts::CODE) {
                    span.size = Some((size * CODE / TEXT).into());
                }
                // Bold in the interface's face is its semibold, the
                // heaviest Clew carries: asked for bold, the shaper fell
                // back to another face.
                if let Some(font) = span.font.as_mut()
                    && font.family == crate::fonts::UI.family
                    && font.weight == iced::font::Weight::Bold
                {
                    font.weight = iced::font::Weight::Semibold;
                }
                // iced draws a span's wash where the line would start were
                // it not centred: centred, code is its face alone.
                if self.centered {
                    span.highlight = None;
                }
                span
            })
            .collect();
        let color = if self.muted { theme::fg_muted() } else { color };
        if !spans.iter().any(|span| formula_in(span).is_some()) {
            return self.set(spans, Vec::new(), size, line, color);
        }
        // A formula on its own (`$$…$$`) in the middle of a paragraph
        // parts its words: the formula has a line of its own between them.
        let mut parts: Vec<Element<'a, Message>> = Vec::new();
        let mut run: Vec<Span<'static, String>> = Vec::new();
        for span in spans {
            match formula_in(&span) {
                Some(formula) if !formula.inline => {
                    parts.extend(self.line(std::mem::take(&mut run), size, line, color));
                    parts.push(self.formula(&formula, color));
                }
                _ => run.push(span),
            }
        }
        parts.extend(self.line(run, size, line, color));
        if parts.len() == 1 {
            return parts.remove(0);
        }
        Column::with_children(parts)
            .spacing(ROUND_FORMULA)
            .width(Fill)
            .into()
    }

    /// A run of a paragraph's words with the formulas in its lines: each
    /// formula typeset has its room kept among the words and is drawn
    /// there; one still on its way keeps the room of what is written,
    /// unpainted — nothing is drawn to be replaced a moment later — and
    /// one that is not TeX is shown as it is written. `None` for a run
    /// with nothing in it.
    fn line(
        &self,
        spans: Vec<Span<'static, String>>,
        size: f32,
        line: f32,
        color: iced::Color,
    ) -> Option<Element<'a, Message>> {
        let (set, formulas) = with_rooms(self.math, spans, size, line);
        if set.iter().all(|span| span.text.trim().is_empty()) {
            return None;
        }
        Some(self.set(set, formulas, size, line, color))
    }

    /// `spans` as a paragraph of text of `size`, its lines `line` apart,
    /// `formulas` drawn in the room kept for them; centred where the file
    /// centres.
    fn set(
        &self,
        spans: Vec<Span<'static, String>>,
        formulas: Vec<mathtext::Formula>,
        size: f32,
        line: f32,
        color: iced::Color,
    ) -> Element<'a, Message> {
        let dir = self.doc.dir.as_str();
        let align = if self.centered {
            iced::widget::text::Alignment::Center
        } else {
            iced::widget::text::Alignment::Default
        };
        let twin = if formulas.is_empty() {
            Vec::new()
        } else {
            spans.clone()
        };
        let words = rich_text(spans)
            .size(size)
            .line_height(line)
            .color(color)
            .align_x(align)
            .on_link_click(move |url| open_link(dir, url));
        let words: Element<'a, Message> = if formulas.is_empty() {
            words.into()
        } else {
            MathText::new(
                words,
                twin,
                size,
                size * line,
                align,
                formulas,
                size * MATH_EM,
                color,
            )
            .into()
        };
        if self.centered {
            container(words).center_x(Fill).into()
        } else {
            words
        }
    }

    /// How far under its top the first line of a list's item is set by a
    /// formula on it taller than a line of text ([`mathtext::over`]): its
    /// marker is set as far down, to stay beside its words. Which formulas
    /// are on the first line is known only once the words are laid out;
    /// here, those within a line's letters of the item's start.
    fn first_line_drop(&self, items: &[Item]) -> f32 {
        let Some(Item::Paragraph(words)) = items.first() else {
            return 0.0;
        };
        let em = TEXT * MATH_EM;
        let mut letters = 0;
        let mut drop: f32 = 0.0;
        for span in words.spans(self.settings.style).iter() {
            if letters > FIRST_LINE {
                break;
            }
            match formula_in(span) {
                None => letters += span.text.chars().count(),
                Some(formula) if formula.inline => {
                    if let Known::Typeset(typeset) = self.math.known(formula.key) {
                        drop = drop.max(mathtext::over(
                            typeset.height * em,
                            typeset.depth * em,
                            TEXT,
                            TEXT * LINE,
                        ));
                        // About as many letters as it is wide.
                        letters += (typeset.width * 2.0) as usize;
                    }
                }
                // A formula on its own ends the line.
                Some(_) => break,
            }
        }
        drop
    }

    /// A formula on a line of its own, centred: as large as it is set, and
    /// no wider than the page — a long one is drawn smaller to fit.
    fn formula(&self, formula: &mddoc::Formula, color: iced::Color) -> Element<'a, Message> {
        let written = |color: iced::Color| -> Element<'a, Message> {
            container(
                text(formula.written())
                    .font(crate::fonts::CODE)
                    .size(CODE)
                    .line_height(CODE_LINE)
                    .color(color),
            )
            .center_x(Fill)
            .into()
        };
        match self.math.known(formula.key) {
            Known::Typeset(typeset) => {
                let em = TEXT * MATH_EM;
                let width = (typeset.width + 2.0 * crate::ai::render::PIECE_PAD_EM) * em;
                let picture = iced::widget::svg(typeset.handle.clone())
                    .width(Fill)
                    .height(Length::Shrink)
                    .style(move |_: &iced::Theme, _| iced::widget::svg::Style {
                        color: Some(color),
                    });
                container(container(picture).max_width(width))
                    .center_x(Fill)
                    .into()
            }
            Known::Coming => written(iced::Color::TRANSPARENT),
            Known::Unread => written(theme::fg_muted()),
        }
    }

    /// Pictures side by side — a README's badges — in a row that wraps.
    fn pictures(&self, run: &'a [Item]) -> Element<'a, Message> {
        let mut pictures = Row::new().spacing(6).align_y(iced::Center);
        for item in run {
            if let Item::Image { url, alt, .. } = item {
                pictures = pictures.push(self.picture(url, alt));
            }
        }
        // Each line of them centred under the longest, and that in the
        // page: a wrapping row centres in its own width, not its room.
        let pictures = pictures.wrap().vertical_spacing(6);
        if self.centered {
            container(pictures.align_x(Horizontal::Center))
                .center_x(Fill)
                .into()
        } else {
            pictures.into()
        }
    }

    /// One picture: drawn, where it is in the project or once downloaded
    /// from the web; else its words in a chip. Pressed, it opens what it
    /// links to — or, linking nowhere, the picture itself.
    fn picture(&self, url: &'a str, alt: &markdown::Text) -> Element<'a, Message> {
        let spans = alt.spans(self.settings.style);
        let words: String = spans.iter().map(|s| s.text.as_ref()).collect();
        let words = words.trim();
        let link = spans.iter().find_map(|s| s.link.clone());
        let dir = self.doc.dir.as_str();
        let asked = self.doc.widths.get(url).copied();
        // The page's own light or dark, where the file has one for each.
        let url = self.doc.shown(url, theme::is_light());
        let file = self
            .root
            .zip(mddoc::picture_in_project(dir, url))
            .map(|(root, rel)| root.join(rel));
        let downloaded = || -> Option<Element<'a, Message>> {
            use crate::app::webpics::WebPicture;
            match self.web.get(url)? {
                WebPicture::Svg(handle) => Some(
                    iced::widget::svg(handle.clone())
                        .width(asked.map_or(Length::Shrink, Length::Fixed))
                        .height(Length::Shrink)
                        .into(),
                ),
                WebPicture::Raster {
                    handle,
                    film,
                    width,
                    height,
                } => Some(raster(handle.clone(), film.clone(), *width, *height, asked)),
                WebPicture::Loading | WebPicture::Failed => None,
            }
        };
        let drawn = file
            .and_then(|path| self.doc.drawing(&path))
            .map(|drawing| match drawing {
                Drawing::Svg(handle) => iced::widget::svg(handle)
                    .width(asked.map_or(Length::Shrink, Length::Fixed))
                    .height(Length::Shrink)
                    .into(),
                // Sized from its file, up front: the renderer reads a picture
                // in the background, and one laid out before it was read
                // stayed at no size until something else redrew the page.
                Drawing::Raster {
                    handle,
                    film,
                    width,
                    height,
                } => raster(handle, film, width, height, asked),
            });
        let drawn = drawn.or_else(downloaded);
        let face: Element<'a, Message> = match drawn {
            Some(drawn) => drawn,
            None => {
                let name = if words.is_empty() {
                    // No words for it: its file's name.
                    url.split(['?', '#'])
                        .next()
                        .and_then(|u| u.rsplit('/').next())
                        .unwrap_or(url)
                        .to_string()
                } else {
                    words.to_string()
                };
                // On as many lines as it needs: a screenshot's words are a
                // sentence or two, and on one line ran on past the chip.
                container(
                    text(name)
                        .size(ts::SMALL)
                        .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
                )
                .padding([2, 8])
                .style(theme::chip)
                .into()
            }
        };
        let target = link.unwrap_or_else(|| url.to_string());
        let said = if words.is_empty() { url } else { words };
        button(face)
            .padding(0)
            .style(|_, _| iced::widget::button::Style::default())
            .on_press(super::heard::said(said, open_link(dir, target)))
            .into()
    }

    /// A list, its markers in a column of their own: a dot, a ring and a
    /// square down nested lists, a number, or a task's box.
    fn list(&self, bullets: &'a [Bullet], start: Option<u64>) -> Element<'a, Message> {
        let inner = Reader {
            centered: false,
            depth: self.depth + 1,
            ..*self
        };
        let marker_w = marker_width(TEXT, start.map(|s| s + bullets.len() as u64));
        let color = if self.muted {
            theme::fg_muted()
        } else {
            theme::fg()
        };
        Column::with_children(bullets.iter().enumerate().map(|(i, bullet)| {
            let (items, marker): (&'a [Item], Element<'a, Message>) = match bullet {
                Bullet::Point { items } => (
                    items,
                    text(list_mark(start, i, self.depth))
                        .size(TEXT)
                        .line_height(LINE)
                        .color(color)
                        .into(),
                ),
                Bullet::Task { items, done } => (
                    items,
                    container(
                        checkbox(*done)
                            .size(task_box_size(TEXT))
                            .style(theme::check),
                    )
                    .height(TEXT * LINE)
                    .center_y(TEXT * LINE)
                    .into(),
                ),
            };
            // Beside the words it marks, where a formula set them lower.
            let marker = container(marker).padding(Padding {
                top: self.first_line_drop(items),
                ..Padding::ZERO
            });
            list_item(
                marker.into(),
                inner.items(items, LIST_SPACING, 1),
                marker_w,
                marker_gap(TEXT),
            )
        }))
        .spacing(LIST_SPACING)
        .width(Fill)
        .into()
    }
}

/// The spans of a run of words of `size`, its lines `line` of it apart,
/// as they are set: each formula's span is the room kept for it
/// ([`mathtext::room`]) once it is typeset, and what is written of it till
/// then — unpainted while it is on its way, muted where it is not TeX.
/// With them, the formulas to draw, each with the span that keeps its
/// room.
pub(super) fn with_rooms(
    math: &DocMath,
    spans: Vec<Span<'static, String>>,
    size: f32,
    line: f32,
) -> (Vec<Span<'static, String>>, Vec<mathtext::Formula>) {
    let em = size * MATH_EM;
    let mut set: Vec<Span<'static, String>> = Vec::with_capacity(spans.len());
    let mut formulas = Vec::new();
    for mut span in spans {
        let Some(formula) = formula_in(&span) else {
            // What parted these words from the formula before them.
            if set.is_empty() {
                span.text = span.text.trim_start_matches([' ', '\n']).to_string().into();
            }
            if !span.text.is_empty() {
                set.push(span);
            }
            continue;
        };
        let written = |color: iced::Color| {
            Span::new(formula.written())
                .font(crate::fonts::CODE)
                .size(size * CODE / TEXT)
                .color(color)
        };
        set.push(match math.known(formula.key) {
            Known::Typeset(typeset) => {
                formulas.push(mathtext::Formula {
                    span: set.len(),
                    handle: typeset.handle.clone(),
                    width: typeset.width,
                    height: typeset.height,
                    depth: typeset.depth,
                });
                mathtext::room(
                    typeset.width * em,
                    typeset.height * em,
                    typeset.depth * em,
                    size,
                    size * line,
                    crate::fonts::UI,
                )
            }
            Known::Coming => written(iced::Color::TRANSPARENT),
            Known::Unread => written(theme::fg_muted()),
        });
    }
    (set, formulas)
}

/// The formula `span` stands for, where it is the link one is handed to
/// iced's reader as (`mddoc::formula_of`).
fn formula_in(span: &Span<'static, String>) -> Option<mddoc::Formula> {
    mddoc::formula_of(span.link.as_deref()?)
}

/// A picture of pixels `natural_w` by `natural_h`: as wide as the file
/// asks (`asked`), or its own width, and no wider than the page's text; as
/// tall as that width makes it. A pane narrower than that narrows it, and
/// it is as tall as the narrower width makes it. A GIF plays.
fn raster<'a>(
    handle: iced::widget::image::Handle,
    film: Option<crate::editor::media::Film>,
    natural_w: f32,
    natural_h: f32,
    asked: Option<f32>,
) -> Element<'a, Message> {
    let w = asked.unwrap_or(natural_w).min(MEASURE);
    let size = iced::Size::new(w, natural_h * w / natural_w);
    super::film::picture(handle, film, size, iced::ContentFit::Contain)
}

/// A line of highlighted code, in the code view's colours.
fn code_line(line: &crate::highlight::HlLine) -> Element<'_, Message> {
    use crate::highlight::{style_color, style_font};
    if line.spans.is_empty() {
        // A blank line keeps its height.
        return text(" ")
            .font(crate::fonts::CODE)
            .size(CODE)
            .line_height(CODE_LINE)
            .into();
    }
    let spans: Vec<Span<'_, Message>> = line
        .spans
        .iter()
        .map(|(words, style)| {
            iced::widget::span(words.as_str())
                .color(style.and_then(style_color).unwrap_or(theme::code_fg()))
                .font(style.and_then(style_font).unwrap_or(crate::fonts::CODE))
                .size(CODE)
        })
        .collect();
    rich_text(spans)
        .line_height(CODE_LINE)
        .wrapping(iced::widget::text::Wrapping::None)
        .into()
}

impl<'a> markdown::Viewer<'a, Message> for Reader<'a> {
    fn on_link_click(url: String) -> Message {
        Message::Content(ContentMsg::OpenLink(url))
    }

    fn image(
        &self,
        _settings: Settings,
        url: &'a String,
        _title: &'a str,
        alt: &markdown::Text,
    ) -> Element<'a, Message> {
        self.picture(url, alt)
    }

    /// Semibold, a level's size, the first two ruled under; more room over
    /// it than under, so it is read with what it heads.
    fn heading(
        &self,
        settings: Settings,
        level: &'a HeadingLevel,
        text: &'a markdown::Text,
        index: usize,
    ) -> Element<'a, Message> {
        let level = *level as usize;
        let size = HEADINGS[level.clamp(1, 6) - 1];
        let mut style = settings.style;
        style.font = crate::fonts::UI_SEMIBOLD;
        let color = if level == 6 {
            theme::fg_muted()
        } else {
            theme::fg()
        };
        let mut heading = Column::new()
            .push(self.words(&text.spans(style), size, 1.25, color))
            .width(Fill);
        if level <= 2 {
            heading = heading
                .push(space().height(size * 0.3))
                .push(super::panes::hairline());
        }
        container(heading)
            .padding(Padding {
                top: if index > 0 { OVER_HEADING } else { 0.0 },
                ..Padding::ZERO
            })
            .into()
    }

    fn paragraph(&self, settings: Settings, text: &markdown::Text) -> Element<'a, Message> {
        self.words(&text.spans(settings.style), TEXT, LINE, theme::fg())
    }

    /// Washed, rounded, its lines highlighted as the code view highlights
    /// them and scrolled sideways rather than wrapped; its copy button in
    /// its own corner, beside the code, not over it.
    fn code_block(
        &self,
        _settings: Settings,
        _language: Option<&'a str>,
        code: &'a str,
        _lines: &'a [markdown::Text],
    ) -> Element<'a, Message> {
        let lines: Vec<Element<'a, Message>> = match self.doc.code.get(code) {
            Some(lines) => lines.iter().map(code_line).collect(),
            None => code
                .lines()
                .map(|line| {
                    text(line)
                        .font(crate::fonts::CODE)
                        .size(CODE)
                        .line_height(CODE_LINE)
                        .wrapping(iced::widget::text::Wrapping::None)
                        .into()
                })
                .collect(),
        };
        let body = scrollable(container(Column::with_children(lines)).padding(Padding {
            top: 16.0,
            right: 0.0,
            bottom: 16.0,
            left: 16.0,
        }))
        .direction(sideways_scroll())
        .style(theme::overlay_scrollbar)
        .width(Fill);
        let copy = super::toolbar::icon_action(
            Glyph::Copy,
            tr!("Copy"),
            Some(Message::Content(ContentMsg::Copy(
                code.trim_end_matches('\n').to_string(),
            ))),
        );
        container(row![body, container(copy).padding(8)])
            .width(Fill)
            .style(|_: &iced::Theme| iced::widget::container::Style {
                background: Some(theme::with_alpha(theme::fg(), 0.045).into()),
                border: iced::border::rounded(6),
                ..Default::default()
            })
            .into()
    }

    fn unordered_list(&self, _settings: Settings, bullets: &'a [Bullet]) -> Element<'a, Message> {
        self.list(bullets, None)
    }

    fn ordered_list(
        &self,
        _settings: Settings,
        start: u64,
        bullets: &'a [Bullet],
    ) -> Element<'a, Message> {
        self.list(bullets, Some(start))
    }

    /// Muted words beside a bar, as GitHub quotes.
    fn quote(&self, _settings: Settings, contents: &'a [Item]) -> Element<'a, Message> {
        let inner = Reader {
            muted: true,
            centered: false,
            ..*self
        };
        row![
            container(space())
                .width(4)
                .height(Fill)
                .style(|_: &iced::Theme| iced::widget::container::Style {
                    background: Some(theme::border().into()),
                    border: iced::border::rounded(2),
                    ..Default::default()
                }),
            inner.items(contents, GAP, 1),
        ]
        .spacing(16)
        .height(Length::Shrink)
        .into()
    }

    /// A band across the page, more room round it than between blocks.
    fn rule(&self, _settings: Settings) -> Element<'a, Message> {
        container(
            container(space())
                .width(Fill)
                .height(2)
                .style(|_: &iced::Theme| iced::widget::container::Style {
                    background: Some(theme::border().into()),
                    border: iced::border::rounded(1),
                    ..Default::default()
                }),
        )
        .padding([8, 0])
        .into()
    }
}
