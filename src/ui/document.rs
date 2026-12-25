//! A markdown file drawn as GitHub draws a README (`editor::mddoc`): text
//! at a document's 16 with room between its lines, headings from twice
//! that down with the first two ruled under, code in a washed block in the
//! code view's colours with a copy button in its corner, pictures in the
//! project drawn where they stand, a picture on the web named by its words
//! in a chip (a file is read here, nothing is fetched for it), and what
//! the file centres centred, in a column a page wide. Its formulas are
//! typeset (`app::formulas`): one in a line of text on that line's
//! baseline, one on its own centred on a line of its own (`ui::mathtext`).

use std::path::Path;

use iced::alignment::Horizontal;
use iced::widget::markdown::{self, Bullet, HeadingLevel, Item, Settings};
use iced::widget::text::Span;
use iced::widget::{checkbox, rich_text};

use super::explain_view::Prose;
use super::mathtext::{self, Setting};
use super::spots::{InPane, spot};
use super::*;
use crate::app::formulas::Formulas;
use crate::editor::mddoc::{self, Doc, Drawing};
use crate::formula;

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

/// How far down a list's `items` begin, set as `setting` says: the first
/// words of the first, where a formula on their line sets it lower.
pub(crate) fn items_drop(
    formulas: &Formulas,
    items: &[Item],
    style: markdown::Style,
    setting: Setting,
) -> f32 {
    match items.first() {
        Some(Item::Paragraph(words)) => {
            mathtext::first_line_drop(formulas, &words.spans(style), setting)
        }
        _ => 0.0,
    }
}

/// A list's `marker`, `drop` further down: beside the words it marks.
pub(crate) fn dropped<'a>(marker: Element<'a, Message>, drop: f32) -> Element<'a, Message> {
    container(marker)
        .padding(Padding {
            top: drop,
            ..Padding::ZERO
        })
        .into()
}

/// `doc`, as a page.
#[cfg(test)]
pub(crate) fn document<'a>(app: &'a App, doc: &'a Doc) -> Element<'a, Message> {
    document_in(app, doc, None)
}

/// `doc`, as the page read in `pane`.
pub(crate) fn document_in<'a>(
    app: &'a App,
    doc: &'a Doc,
    pane: Option<InPane<'a>>,
) -> Element<'a, Message> {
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
        formulas: &app.formulas,
        settings: settings(),
        centered: false,
        muted: false,
        depth: 0,
        apart: GAP,
        root,
        pane,
    };
    let mut page = Column::new().spacing(GAP).width(Fill);
    let mut lead = 0;
    for block in &doc.blocks {
        let reader = Reader {
            centered: block.centered,
            ..reader
        };
        page = page.push(reader.items_in(&block.items, GAP, lead, pane));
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

/// What a link pressed in the file at `dir` opens, read in `pane`.
fn open_link(dir: &str, pane: Option<usize>, url: String) -> Message {
    let url = mddoc::resolve_link(dir, &url);
    match pane {
        Some(pane) => Message::Editor(EditorMsg::PageLink { pane, url }),
        None => Message::Content(ContentMsg::OpenLink(url)),
    }
}

/// How a part of the document is drawn: centred or not, muted (in a
/// quote) or not, how deep in lists.
#[derive(Clone, Copy)]
struct Reader<'a> {
    doc: &'a Doc,
    /// The pictures on the web downloaded so far (`app::webpics`).
    web: &'a std::collections::HashMap<String, crate::app::webpics::WebPicture>,
    formulas: &'a Formulas,
    settings: Settings,
    centered: bool,
    muted: bool,
    depth: usize,
    /// How far apart its items are set: a formula on its own line that
    /// begins or ends a paragraph has as much room on its other side.
    apart: f32,
    /// The project's folder on this computer, for its pictures.
    root: Option<&'a Path>,
    /// The pane it is read in.
    pane: Option<InPane<'a>>,
}

impl<'a> Reader<'a> {
    /// What a link pressed in it opens.
    fn open(&self, url: String) -> Message {
        open_link(&self.doc.dir, self.pane.map(|p| p.pane), url)
    }

    /// `items` one under another, `spacing` apart; pictures in one line are
    /// one row of them, wrapped. `lead`: how many items came before.
    fn items(&self, items: &'a [Item], spacing: f32, lead: usize) -> Element<'a, Message> {
        self.items_in(items, spacing, lead, None)
    }

    /// [`Reader::items`], each known by its number in the page read in
    /// `pane`.
    fn items_in(
        &self,
        items: &'a [Item],
        spacing: f32,
        lead: usize,
        pane: Option<InPane<'a>>,
    ) -> Element<'a, Message> {
        let placed = |i: usize, many: usize, drawn: Element<'a, Message>| match pane {
            Some(pane) => {
                let (item, at) = (lead + i, pane.pane);
                let last = item + many == self.doc.items();
                let pressed = Message::Editor(EditorMsg::PagePressed { pane: at, item });
                spot(item, last, pane, Some(pressed), drawn)
            }
            None => drawn,
        };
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
                column = column.push(placed(i, run, self.pictures(&items[i..i + run])));
                i += run;
            } else {
                let item = markdown::item(self, self.settings, &items[i], lead + i);
                column = column.push(placed(i, 1, item));
                i += 1;
            }
        }
        column.into()
    }

    /// Words, at `size`, their lines `line` of it apart: code in them a notch
    /// smaller, on its chip, as GitHub sets it; muted in a quote; centred
    /// where the file centres.
    fn words(
        &self,
        spans: &[Span<'static, String>],
        size: f32,
        line: f32,
        color: iced::Color,
    ) -> Element<'a, Message> {
        // What parted the words from a picture before them, which has a line
        // of its own here.
        let blank = |span: &&Span<'static, String>| span.text.trim().is_empty();
        let mut spans: Vec<_> = spans.iter().skip_while(blank).cloned().collect();
        if let Some(first) = spans.first_mut()
            && first.text.starts_with([' ', '\n'])
        {
            let text = first.text.trim_start_matches([' ', '\n']).to_string();
            first.text = text.into();
        }
        let prose = Prose::document(size, line);
        let spans = match self.centered {
            true => prose.bare_spans(spans, crate::fonts::CODE),
            false => prose.spans(spans, crate::fonts::CODE),
        };
        let (dir, pane) = (self.doc.dir.as_str(), self.pane.map(|p| p.pane));
        mathtext::paragraph(
            self.formulas,
            spans,
            Setting {
                color: Some(if self.muted { theme::fg_muted() } else { color }),
                centered: self.centered,
                apart: Some(self.apart),
                ..prose.setting()
            },
            move |url| open_link(dir, pane, url),
        )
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
        let words = formula::as_written(words.trim());
        let words = words.as_ref();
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
        let links = link.is_some();
        let target = link.unwrap_or_else(|| url.to_string());
        let said = if words.is_empty() { url } else { words };
        let picture = button(face)
            .padding(0)
            .style(|_, _| iced::widget::button::Style::default())
            .on_press(super::heard::said(said, self.open(target)));
        match links {
            true => picture.into(),
            false => super::magnified::Magnified::new(picture).into(),
        }
    }

    /// A list, its markers in a column of their own: a dot, a ring and a
    /// square down nested lists, a number, or a task's box.
    fn list(&self, bullets: &'a [Bullet], start: Option<u64>) -> Element<'a, Message> {
        let inner = Reader {
            centered: false,
            depth: self.depth + 1,
            apart: LIST_SPACING,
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
            let drop = items_drop(
                self.formulas,
                items,
                self.settings.style,
                Prose::document(TEXT, LINE).setting(),
            );
            list_item(
                dropped(marker, drop),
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
        // (In a pane's page it is a press on the page too, which lets go
        // of the wash on what a jump landed on.)
        let copied = code.trim_end_matches('\n').to_string();
        let copy = super::toolbar::icon_action(
            Glyph::Copy,
            tr!("Copy"),
            Some(match self.pane {
                Some(read_in) => Message::Editor(EditorMsg::PageCopy {
                    pane: read_in.pane,
                    code: copied,
                }),
                None => Message::Content(ContentMsg::Copy(copied)),
            }),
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

    fn table(
        &self,
        settings: Settings,
        columns: &'a [markdown::Column],
        rows: &'a [markdown::Row],
    ) -> Element<'a, Message> {
        super::explain_view::table(self, settings, columns, rows)
    }

    /// Muted words beside a bar, as GitHub quotes.
    fn quote(&self, _settings: Settings, contents: &'a [Item]) -> Element<'a, Message> {
        let inner = Reader {
            muted: true,
            centered: false,
            apart: GAP,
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
