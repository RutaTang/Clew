//! A paragraph with formulas in it, wherever one is read: in a markdown file,
//! an answer, a note, a notebook, a doc comment.
//!
//! The paragraph stays one paragraph of text, broken and spaced as every
//! other is: where a formula stands, the words hold letters that are not
//! painted, as wide as the formula ([`Setting::room`]), and the formula is
//! drawn over them on the line's baseline. Set as words and pictures side by
//! side in a row, a paragraph was a widget a word, and what did not fit in
//! the row was squeezed to a letter's width.
//!
//! The words are iced's own rich text, drawn and pressed as it is. Where
//! each formula's letters came to stand is asked of a second paragraph,
//! laid out here from the same spans in the same room: iced keeps its own
//! to itself.

use std::rc::Rc;

use iced::advanced::layout::{self, Layout};
use iced::advanced::svg::{Renderer as _, Svg};
use iced::advanced::text::{self, Paragraph as _, Renderer as _, Span};
use iced::advanced::widget::{Tree, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, Widget, mouse, renderer};
use iced::widget::text::Rich;
use iced::widget::{Column, container, markdown, responsive, rich_text, row, scrollable};
use iced::{Color, Element, Event, Fill, Length, Point, Radians, Rectangle, Size};

use super::ts;
use crate::app::formulas::{Formulas, Known};
use crate::formula::{self, Formula, Picture, Typeset};
use crate::theme;

/// The paragraph the renderer lays text out in.
type Paragraph = <iced::Renderer as text::Renderer>::Paragraph;

/// Words as iced draws them.
type Words<'a, Message> = Rich<'a, String, Message, iced::Theme, iced::Renderer>;

/// One em of a formula, in ems of the words round it: TeX's letters are
/// smaller in their em than the interface's, and set at the words' own
/// size a formula read as a size too small.
const MATH_EM: f32 = 1.15;

/// Between the words of a paragraph and a formula on its own line in it, in
/// ems of the words.
const ROUND_FORMULA: f32 = 0.625;

/// How far over its baseline the interface's face reaches with its capitals
/// and tall letters, and how far under it with its descenders, in ems (`p`
/// and `q` 0.205, `g` 0.216): much less than the ascent a line of it is
/// set by, and about its descent.
const CAPITALS: f32 = 0.728;
const DESCENDERS: f32 = 0.21;

/// How much smaller than its size a formula is drawn at the least, to fit
/// where it is read. One in a line runs out of its paragraph past that, and
/// one on its own is scrolled sideways: smaller, neither could be read.
const LEAST: f32 = 0.5;
const LEAST_OWN: f32 = 0.75;

/// Between a formula on its own and its number, at the least, in ems of it.
const BEFORE_NUMBER: f32 = 1.0;

/// About how many letters of a list's item are on its first line.
const FIRST_LINE: usize = 80;

/// How far under the middle of a line iced draws the line under a link, in
/// ems of its words.
const UNDERLINE: f32 = 0.42;

/// The letter a formula's room is made of. Letters, so no line breaks in
/// it, and what is written against it without a space — a comma, a
/// bracket — stays on its line with it.
const FILL: &str = "l";

/// How wide one [`FILL`] is, in ems of `font`.
fn fill_advance(font: iced::Font) -> f32 {
    const COUNT: usize = 200;
    const AT: f32 = 100.0;
    super::steady::width_of(&FILL.repeat(COUNT), AT, font) / (COUNT as f32 * AT)
}

/// How a paragraph's words are set.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Setting {
    pub(crate) size: f32,
    /// A line of them.
    pub(crate) line: text::LineHeight,
    /// The size of what is in the code face among them: a formula that is
    /// not TeX, as it is written.
    pub(crate) code: f32,
    /// Their colour, where it is not that of what they are in.
    pub(crate) color: Option<Color>,
    pub(crate) wrapping: text::Wrapping,
    /// Each line in the middle, as a README's title is.
    pub(crate) centered: bool,
    /// How far the paragraph is set from what is over it and under it,
    /// where that is known: a formula on its own line that begins the
    /// paragraph or ends it has then as much room on that side as on its
    /// other ([`paragraph`]).
    pub(crate) apart: Option<f32>,
}

impl Setting {
    /// One em of the formulas among them, in pixels.
    fn em(&self) -> f32 {
        self.size * MATH_EM
    }

    /// A line of them, in pixels.
    fn line_px(&self) -> f32 {
        self.line.to_absolute(self.size.into()).0
    }

    fn align_x(&self) -> text::Alignment {
        match self.centered {
            true => text::Alignment::Center,
            false => text::Alignment::Default,
        }
    }

    /// How much taller, above its baseline and below it alike, a line is
    /// made by a formula on it reaching `above` the baseline and `below`
    /// it: nothing for one that fits a line of the words. The text engine
    /// sets a line's words in its middle, so the line grows by twice this,
    /// and its baseline lies this much lower.
    ///
    /// A formula is kept inside its line: a fraction reaching into the line
    /// under it met the fraction there.
    fn over(&self, above: f32, below: f32) -> f32 {
        let (line, baseline) = (self.line_px(), self.baseline());
        (above - baseline)
            .max(below - (line - baseline))
            .max(0.0)
            .ceil()
    }

    /// How far under the top of a line of them their baseline lies.
    fn baseline(&self) -> f32 {
        let (ascent, descent) = ts::INTER.rounded(self.size);
        ((self.line_px() - (ascent + descent)) / 2.0).floor() + ascent
    }

    /// How much lower than midway between the lines over it and under it a
    /// formula on a line of its own is set, in whole pixels. A line of words
    /// keeps more room over its capitals than under its descenders — the
    /// face's ascent is far taller than any letter of it — so a formula
    /// midway between the two lines stood nearer the letters over it than
    /// the letters under it, by this much.
    fn lower(&self) -> f32 {
        let (line, baseline) = (self.line_px(), self.baseline());
        let over = baseline - CAPITALS * self.size;
        let under = line - baseline - DESCENDERS * self.size;
        (over - under).max(0.0).round()
    }

    /// The span that keeps a formula's room among the words: letters `width`
    /// wide in all, not painted, and the line as tall as the formula needs
    /// (`above` and `below` its baseline) where that is more than a line of
    /// the words is.
    fn room(&self, width: f32, above: f32, below: f32) -> Span<'static, String> {
        let font = crate::fonts::UI;
        let advance = fill_advance(font).max(0.01);
        // Whole letters, set a little smaller than the words so that
        // together they are the formula's width to the pixel: never larger,
        // which would lift the line's own ascent.
        let count = (width / (advance * self.size)).ceil().max(1.0);
        let letter = (width / (count * advance)).clamp(1.0, self.size);
        let line = self.line_px() + 2.0 * self.over(above, below);
        Span::new(FILL.repeat(count as usize))
            .font(font)
            .size(letter)
            .line_height(text::LineHeight::Absolute(line.into()))
            .color(Color::TRANSPARENT)
    }

    /// What is written of `formula`, in the code face: smaller than the
    /// words, its line as tall as theirs.
    fn written(&self, formula: &Formula, color: Color) -> Span<'static, String> {
        Span::new(formula.written())
            .font(crate::fonts::CODE)
            .size(self.code)
            .line_height(text::LineHeight::Absolute(self.line_px().into()))
            .color(color)
    }
}

/// Whether there is a formula in any of `spans`.
pub(crate) fn has_formulas(spans: &[Span<'static, String>]) -> bool {
    spans.iter().any(|span| formula::is_in(&span.text))
}

/// `spans` with each formula in them in a span of its own, in the look of the
/// words it is among and in their link.
pub(crate) fn parted(spans: Vec<Span<'static, String>>) -> Vec<Span<'static, String>> {
    let mut out = Vec::with_capacity(spans.len() + 2);
    for span in spans {
        if !formula::is_in(&span.text) {
            out.push(span);
            continue;
        }
        let pieces = formula::parted(&span.text).into_iter();
        out.extend(pieces.map(|piece| Span {
            text: piece.to_string().into(),
            ..span.clone()
        }));
    }
    out
}

/// The formula `span` is the word of, and whether it has a line of its own:
/// not in a link's words, which go on round it and are pressed as one.
fn formula_in(span: &Span<'static, String>) -> Option<(Formula, bool)> {
    let formula = Formula::of_word(&span.text)?;
    let own = !formula.inline && span.link.is_none();
    Some((formula, own))
}

/// A paragraph of `spans`: its words, the formulas in their lines, and each
/// formula on its own (`$$…$$`) on a line of its own between them. A link
/// pressed sends what `on_link` makes of it.
///
/// A formula on its own has as much room under it as over it. Between the
/// paragraph's own words that is [`ROUND_FORMULA`] on both sides; one that
/// begins the paragraph or ends it has on that side what the paragraph is
/// set apart by ([`Setting::apart`]), and is given what that leaves it short
/// of on its narrower side: a formula that ended a list's item stood 10 under
/// its words and 4 over the next item's, one that ended a paragraph 10 and
/// 16.
pub(crate) fn paragraph<'a, Message: 'a>(
    formulas: &Formulas,
    spans: Vec<Span<'static, String>>,
    setting: Setting,
    on_link: impl Fn(String) -> Message + Copy + 'a,
) -> Element<'a, Message> {
    let spans = outside_marked(spans);
    if !has_formulas(&spans) {
        return set(spans, Vec::new(), setting, on_link);
    }
    // Its parts in their order: words, or a formula on its own.
    enum Part<'a, Message> {
        Words(Element<'a, Message>),
        Own(Formula),
    }
    let mut parts: Vec<Part<'a, Message>> = Vec::new();
    let mut run: Vec<Span<'static, String>> = Vec::new();
    let end_run = |run: &mut Vec<Span<'static, String>>| {
        let (spans, in_line) = with_rooms(formulas, std::mem::take(run), setting);
        let blank = spans.iter().all(|span| span.text.trim().is_empty());
        (!blank).then(|| Part::Words(set(spans, in_line, setting, on_link)))
    };
    for span in parted(spans) {
        match formula_in(&span) {
            Some((formula, true)) => {
                parts.extend(end_run(&mut run));
                parts.push(Part::Own(formula));
            }
            _ => run.push(span),
        }
    }
    parts.extend(end_run(&mut run));
    let round = setting.size * ROUND_FORMULA;
    let last = parts.len().saturating_sub(1);
    let mut parts: Vec<Element<'a, Message>> = parts
        .into_iter()
        .enumerate()
        .map(|(at, part)| match part {
            Part::Words(words) => words,
            Part::Own(formula) => {
                // What it has over it and under it as it is, and what
                // either side is short of the other by.
                let over = if at == 0 { setting.apart } else { Some(round) };
                let under = if at == last {
                    setting.apart
                } else {
                    Some(round)
                };
                let short = match over.zip(under) {
                    Some((over, under)) => ((under - over).max(0.0), (over - under).max(0.0)),
                    None => (0.0, 0.0),
                };
                on_its_own(formulas, &formula, setting, short)
            }
        })
        .collect();
    if parts.len() == 1 {
        return parts.remove(0);
    }
    Column::with_children(parts)
        .spacing(round)
        .width(Fill)
        .into()
}

/// What stands after a link that leaves Clew: an arrow out, with the room
/// before it one no line is broken at.
const OUT_MARK: &str = "\u{a0}\u{2197}";

/// `spans`, with an arrow after each link that leaves Clew
/// ([`crate::editor::mddoc::leaves_clew`]): a link to a file of the project opens
/// it here, one to the web opens a browser, and till pressed the two read
/// alike. The arrow is the link's own — in its colour, and pressed with
/// it — after the last of its words.
pub(crate) fn outside_marked(spans: Vec<Span<'static, String>>) -> Vec<Span<'static, String>> {
    let leaves = |span: &Span<'static, String>| {
        span.link
            .as_deref()
            .is_some_and(crate::editor::mddoc::leaves_clew)
    };
    if !spans.iter().any(leaves) {
        return spans;
    }
    let mut marked = Vec::with_capacity(spans.len() + 2);
    let mut spans = spans.into_iter().peekable();
    while let Some(span) = spans.next() {
        let ends = leaves(&span) && spans.peek().is_none_or(|next| next.link != span.link);
        let mark = ends.then(|| {
            let mut mark = Span::new(OUT_MARK)
                .color_maybe(span.color)
                .link(span.link.clone().unwrap_or_default());
            // After words set small, over their line or under it (`<sup>`,
            // `<sub>`), it is set as they are.
            let stretch = span.font.map(|font| font.stretch);
            if stretch == Some(markdown::HIGH_STRETCH) || stretch == Some(markdown::LOW_STRETCH) {
                (mark.size, mark.font) = (span.size, span.font);
            }
            mark
        });
        marked.push(span);
        marked.extend(mark);
    }
    marked
}

/// `spans` as a paragraph, `formulas` drawn in the room kept for them.
fn set<'a, Message: 'a>(
    mut spans: Vec<Span<'static, String>>,
    mut formulas: Vec<InLine>,
    setting: Setting,
    on_link: impl Fn(String) -> Message + Copy + 'a,
) -> Element<'a, Message> {
    level(&mut spans, &mut formulas, setting);
    let words = match formulas.is_empty() {
        true => rich(spans, setting, on_link).into(),
        false => MathText::new(spans, formulas, setting, on_link).into(),
    };
    match setting.centered {
        true => container(words).center_x(Fill).into(),
        false => words,
    }
}

/// Have the baseline of the first line of `spans` where a line of words has
/// it. A line takes it from the letters on it, and those of code and of a
/// formula's room are smaller: with nothing else on its line, either stood a
/// pixel or two above the words in a table's next cell, or beside its list's
/// marker. So before one there is a letter of the words' own size, unseen and
/// of no width, after which no line is broken.
fn level(spans: &mut Vec<Span<'static, String>>, formulas: &mut [InLine], setting: Setting) {
    if spans.first().is_some_and(|first| first.size.is_some()) {
        spans.insert(0, Span::new("\u{2060}").line_height(setting.line));
        for formula in formulas {
            formula.span += 1;
        }
    }
}

/// `spans` as iced sets them.
fn rich<'a, Message: 'a>(
    spans: Vec<Span<'static, String>>,
    setting: Setting,
    on_link: impl Fn(String) -> Message + 'a,
) -> Words<'a, Message> {
    rich_text(spans)
        .size(setting.size)
        .line_height(setting.line)
        .align_x(setting.align_x())
        .wrapping(setting.wrapping)
        .color_maybe(setting.color)
        .on_link_click(on_link)
}

/// `spans`, each formula in one of its own ([`parted`]), as they are set:
/// the formula's is the room kept for it once it is typeset, and what is
/// written of it till then — unpainted while it is on its way, so that
/// nothing is drawn to be replaced a moment later, and muted where it is not
/// TeX. With them, the formulas to draw.
pub(crate) fn with_rooms(
    formulas: &Formulas,
    spans: Vec<Span<'static, String>>,
    setting: Setting,
) -> (Vec<Span<'static, String>>, Vec<InLine>) {
    let em = setting.em();
    let mut set: Vec<Span<'static, String>> = Vec::with_capacity(spans.len());
    let mut in_line = Vec::new();
    for mut span in spans {
        let Some((formula, _)) = formula_in(&span) else {
            // What parted these words from the formula before them.
            if set.is_empty() {
                span.text = span.text.trim_start_matches([' ', '\n']).to_string().into();
            }
            if !span.text.is_empty() {
                // Its own lines' height, where the formula makes one taller:
                // a chip is as tall as its words.
                span.line_height.get_or_insert(setting.line);
                set.push(span);
            }
            continue;
        };
        // In a link's words it is in the link's colour, and in the link; in
        // words struck out it is too.
        let color = span.color.filter(|_| span.link.is_some());
        let room = match formulas.known(&formula) {
            Known::Typeset(typeset) => {
                in_line.push(InLine {
                    span: set.len(),
                    typeset: typeset.clone(),
                    scale: 1.0,
                    color,
                });
                setting.room(typeset.width * em, typeset.height * em, typeset.depth * em)
            }
            Known::Coming => setting.written(&formula, Color::TRANSPARENT),
            Known::Unread => setting.written(&formula, color.unwrap_or(theme::fg_muted())),
        };
        let room = room.strikethrough(span.strikethrough);
        set.push(room.link_maybe(span.link));
    }
    (set, in_line)
}

/// How far under its top the first line of a list's item is set by a formula
/// on it taller than a line of its words ([`Setting::over`]), the item
/// beginning with `words`: its marker is set as far down, to stay beside
/// them. Which formulas are on the first line is known only once the words
/// are laid out; here, those within a line's letters of the item's start.
pub(crate) fn first_line_drop(
    formulas: &Formulas,
    words: &[Span<'static, String>],
    setting: Setting,
) -> f32 {
    if !has_formulas(words) {
        return 0.0;
    }
    let em = setting.em();
    let mut letters = 0;
    let mut drop: f32 = 0.0;
    for span in parted(words.to_vec()) {
        if letters > FIRST_LINE {
            break;
        }
        match formula_in(&span) {
            None => letters += span.text.chars().count(),
            // It ends the line.
            Some((_, true)) => break,
            Some((formula, false)) => {
                if let Known::Typeset(typeset) = formulas.known(&formula) {
                    drop = drop.max(setting.over(typeset.height * em, typeset.depth * em));
                    // About as many letters as it is wide.
                    letters += (typeset.width * 2.0) as usize;
                }
            }
        }
    }
    drop
}

/// How wide `spans` are where they are one formula alone, on a line of its
/// own, with its number: for a card over nothing else. None for anything
/// else, and for a formula that is not typeset.
pub(crate) fn width_alone(
    formulas: &Formulas,
    spans: &[Span<'static, String>],
    setting: Setting,
) -> Option<f32> {
    let parts = parted(spans.to_vec()).into_iter();
    let mut parts = parts.filter(|span| !span.text.trim().is_empty());
    let (formula, true) = formula_in(&parts.next()?)? else {
        return None;
    };
    let Known::Typeset(typeset) = formulas.known(&formula) else {
        return None;
    };
    let own = Own {
        typeset: typeset.clone(),
        em: setting.em(),
        scale: 1.0,
        room: 0.0,
        shows: Shows::Both,
        color: None,
    };
    parts.next().is_none().then(|| own.width().ceil())
}

/// A formula on a line of its own, in the middle of it, and its number at
/// the line's end: no wider than there is room for — a long one is drawn
/// smaller to fit, down to [`LEAST_OWN`], and past that scrolled sideways, as
/// a block of code is, beside its number. `more`: the room it is given over
/// it and under it, besides what it is set lower by ([`Setting::lower`]).
fn on_its_own<'a, Message: 'a>(
    formulas: &Formulas,
    formula: &Formula,
    setting: Setting,
    more: (f32, f32),
) -> Element<'a, Message> {
    let written = |color: Color| -> Element<'a, Message> {
        container(
            iced::widget::text(formula.written())
                .font(crate::fonts::CODE)
                .size(setting.code)
                .line_height(1.45)
                .color(color)
                .wrapping(text::Wrapping::WordOrGlyph),
        )
        .center_x(Fill)
        .into()
    };
    let typeset = match formulas.known(formula) {
        Known::Typeset(typeset) => typeset.clone(),
        Known::Coming => return written(Color::TRANSPARENT),
        Known::Unread => return written(theme::fg_muted()),
    };
    let em = setting.em();
    let own = responsive(move |room| {
        let own = |shows: Shows, scale: f32| Own {
            typeset: typeset.clone(),
            em,
            scale,
            room: room.width,
            shows,
            color: setting.color,
        };
        let fits = room.width / own(Shows::Both, 1.0).width();
        if fits >= LEAST_OWN {
            let both = Element::new(own(Shows::Both, fits.min(1.0)));
            return container(both).center_x(Fill).into();
        }
        // Its bar along the foot, clear of the formula.
        let formula = Element::new(own(Shows::Formula, LEAST_OWN));
        let formula = container(formula).padding(iced::padding::bottom(8.0));
        let formula = scrollable(formula)
            .direction(super::sideways_scroll())
            .style(theme::overlay_scrollbar)
            .width(Fill);
        match typeset.number {
            Some(_) => row![formula, Element::new(own(Shows::Number, LEAST_OWN))].into(),
            None => formula.into(),
        }
    })
    .width(Fill)
    .height(Length::Shrink);
    container(own)
        .padding(iced::Padding {
            top: setting.lower() + more.0,
            bottom: more.1,
            ..iced::Padding::ZERO
        })
        .into()
}

/// Draw `picture`, the formula in it beginning at `at`, on its baseline,
/// `scale` times the size it was made for; of it, what `clip` leaves.
pub(crate) fn draw(
    renderer: &mut iced::Renderer,
    picture: &Picture,
    scale: f32,
    at: Point,
    clip: &Rectangle,
) {
    let mut bounds = Rectangle {
        x: at.x - picture.origin.x * scale,
        y: at.y - picture.origin.y * scale,
        width: picture.size.width * scale,
        height: picture.size.height * scale,
    };
    // Drawn on the GPU it is rounded to the screen's pixels as the words
    // beside it are. In software a picture is drawn from the pixel its
    // corner is in, where words are from the nearest.
    if matches!(renderer, iced::Renderer::Secondary(_)) {
        (bounds.x, bounds.y) = (bounds.x.round(), bounds.y.round());
    }
    let Some(clip) = bounds.intersection(clip) else {
        return;
    };
    renderer.draw_svg(
        Svg {
            handle: picture.handle.clone(),
            color: picture.color,
            rotation: Radians(0.0),
            opacity: 1.0,
        },
        bounds,
        clip,
    );
}

/// What there is in an [`Own`] of a formula and its number. Whatever there
/// is, it is as tall as the two together: side by side they are on one line.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Shows {
    Both,
    Formula,
    Number,
}

/// A formula on its own, at a size, and its number.
struct Own {
    typeset: Typeset,
    /// One em of it, in pixels, before it is made smaller to fit.
    em: f32,
    scale: f32,
    /// How wide the line is at whose end its number stands.
    room: f32,
    shows: Shows,
    color: Option<Color>,
}

impl Own {
    fn wide(&self, typeset: &Typeset) -> f32 {
        typeset.frame(self.em).0.width * self.scale
    }

    /// How wide what it shows is, side by side: a number with what is left
    /// free before it.
    fn width(&self) -> f32 {
        let number = self.typeset.number.as_deref();
        let number = number.map_or(0.0, |number| {
            BEFORE_NUMBER * self.em * self.scale + self.wide(number)
        });
        match self.shows {
            Shows::Both => self.wide(&self.typeset) + number,
            Shows::Formula => self.wide(&self.typeset),
            Shows::Number => number,
        }
    }

    /// Where the formula begins and where its number does, on a line `line`
    /// wide: the formula in the middle of it, or as near that as its number
    /// lets it be.
    fn stand(&self, line: f32) -> (f32, f32) {
        let number = self.typeset.number.as_deref();
        let left = (line - self.wide(&self.typeset)) / 2.0;
        (
            left.min(line - self.width()).max(0.0),
            line - number.map_or(0.0, |number| self.wide(number)),
        )
    }

    /// How far it reaches above its baseline, and below it.
    fn reach(&self) -> (f32, f32) {
        let parts = [Some(&self.typeset), self.typeset.number.as_deref()];
        let reach = parts.into_iter().flatten().map(|typeset| {
            let (size, origin) = typeset.frame(self.em);
            (origin.y * self.scale, (size.height - origin.y) * self.scale)
        });
        reach.fold((0.0, 0.0), |most: (f32, f32), reach| {
            (most.0.max(reach.0), most.1.max(reach.1))
        })
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Own {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &iced::Renderer,
        _limits: &layout::Limits,
    ) -> layout::Node {
        let width = match (self.shows, &self.typeset.number) {
            (Shows::Both, Some(_)) => self.width().max(self.room),
            _ => self.width(),
        };
        let (above, below) = self.reach();
        layout::Node::new(Size::new(width, above + below))
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let color = self.color.unwrap_or(style.text_color);
        let line = layout.bounds();
        let baseline = line.y + self.reach().0;
        let mut set = |typeset: &Typeset, left: f32| {
            let picture = typeset.picture(self.em, color);
            let at = Point::new(left + picture.origin.x * self.scale, baseline);
            draw(renderer, &picture, self.scale, at, viewport);
        };
        let (formula, number) = self.stand(line.width);
        if self.shows != Shows::Number {
            set(&self.typeset, line.x + formula);
        }
        if let Some(typeset) = self.typeset.number.as_deref()
            && self.shows != Shows::Formula
        {
            set(typeset, line.x + number);
        }
    }
}

/// A formula in a line of a paragraph: which of its spans keeps its room,
/// and how much smaller than its size it is drawn to fit the paragraph.
#[derive(Debug, Clone)]
pub(crate) struct InLine {
    pub(crate) span: usize,
    pub(crate) typeset: Typeset,
    pub(crate) scale: f32,
    /// Its colour, where that is not the paragraph's: a link's.
    pub(crate) color: Option<Color>,
}

/// See the module.
struct MathText<'a, Message> {
    words: Words<'a, Message>,
    /// What the words are made of, laid out again here.
    spans: Vec<Span<'static, String>>,
    /// In the order of their spans.
    formulas: Vec<InLine>,
    setting: Setting,
    on_link: Rc<dyn Fn(String) -> Message + 'a>,
}

impl<'a, Message: 'a> MathText<'a, Message> {
    fn new(
        spans: Vec<Span<'static, String>>,
        formulas: Vec<InLine>,
        setting: Setting,
        on_link: impl Fn(String) -> Message + 'a,
    ) -> Self {
        let on_link: Rc<dyn Fn(String) -> Message + 'a> = Rc::new(on_link);
        let pressed = on_link.clone();
        Self {
            words: rich(spans.clone(), setting, move |url| pressed(url)),
            spans,
            formulas,
            setting,
            on_link,
        }
    }

    /// Have each formula fit a paragraph `width` wide: one wider than that,
    /// with what is written against it, has a line to itself, as a word too
    /// long for a line has, and is drawn smaller to fit it. At its size it
    /// ran out of the page and was cut there, or its room was broken over
    /// lines.
    fn fit(&mut self, width: f32) {
        let em = self.setting.em();
        let mut changed = false;
        for i in 0..self.formulas.len() {
            let InLine { span, typeset, .. } = &self.formulas[i];
            let (span, wide) = (*span, typeset.width * em);
            let scale = match wide <= 0.5 * width {
                true => 1.0,
                false => (width - self.beside(span) - 1.0) / wide,
            };
            let scale = scale.clamp(LEAST, 1.0);
            let formula = &mut self.formulas[i];
            if formula.scale == scale {
                continue;
            }
            formula.scale = scale;
            changed = true;
            let room = self.setting.room(
                (wide * scale).min((width - 1.0).max(1.0)),
                formula.typeset.height * em * scale,
                formula.typeset.depth * em * scale,
            );
            let was = &mut self.spans[span];
            *was = Span {
                link: was.link.take(),
                strikethrough: was.strikethrough,
                ..room
            };
        }
        if changed {
            let pressed = self.on_link.clone();
            self.words = rich(self.spans.clone(), self.setting, move |url| pressed(url));
        }
    }

    /// How wide what is written against the span `at` is, with nothing
    /// between that a line may be broken at: a bracket, a comma, which go
    /// where it goes.
    fn beside(&self, at: usize) -> f32 {
        // A line may be broken before and after a Chinese or a Japanese
        // letter, but not between it and its comma; and after a hyphen.
        let held = |c: &char| !c.is_whitespace() && !matches!(c, '\u{3040}'..='\u{9fff}');
        let parts = |c: char| matches!(c, '-' | '–' | '—' | '/' | '|');
        let width = |words: String, span: &Span<'static, String>| {
            let size = span.size.map_or(self.setting.size, |size| size.0);
            super::steady::width_of(&words, size, span.font.unwrap_or(crate::fonts::UI))
        };
        let before = at.checked_sub(1).and_then(|i| self.spans.get(i));
        let before = before.map_or(0.0, |span| {
            let words = span.text.chars().rev();
            let words: Vec<char> = words.take_while(|c| held(c) && !parts(*c)).collect();
            width(words.into_iter().rev().collect(), span)
        });
        let after = self.spans.get(at + 1).map_or(0.0, |span| {
            let words: String = span.text.chars().take_while(held).collect();
            let words = words.split_inclusive(parts).next().unwrap_or("");
            width(words.to_string(), span)
        });
        before + after
    }

    fn words(&self) -> &(dyn Widget<Message, iced::Theme, iced::Renderer> + 'a) {
        &self.words
    }

    fn text<C>(&self, content: C, bounds: Size, font: iced::Font) -> text::Text<C> {
        text::Text {
            content,
            bounds,
            size: self.setting.size.into(),
            line_height: self.setting.line,
            font,
            align_x: self.setting.align_x(),
            align_y: iced::alignment::Vertical::Top,
            shaping: text::Shaping::Advanced,
            wrapping: self.setting.wrapping,
        }
    }
}

/// The second paragraph, what it was laid out from, and where in it each
/// formula begins.
struct Twin {
    spans: Vec<Span<'static, String>>,
    paragraph: Paragraph,
    stands: Vec<Option<Point>>,
}

impl Twin {
    /// Find where each of `formulas` begins, on its line's baseline, from
    /// the paragraph's corner: as the text engine set the line, whatever
    /// faces are on it and whatever part of a pixel it falls at.
    fn find(&mut self, formulas: &[InLine]) {
        self.stands = vec![None; formulas.len()];
        for line in self.paragraph.buffer().layout_runs() {
            for letter in line.glyphs {
                let Ok(i) = formulas.binary_search_by_key(&letter.metadata, |f| f.span) else {
                    continue;
                };
                let first = self.stands[i].get_or_insert(Point::new(letter.x, line.line_y));
                if first.y == line.line_y {
                    first.x = first.x.min(letter.x);
                }
            }
        }
    }
}

impl<'a, Message: 'a> Widget<Message, iced::Theme, iced::Renderer> for MathText<'a, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Twin>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Twin {
            spans: Vec::new(),
            paragraph: Paragraph::default(),
            stands: Vec::new(),
        })
    }

    fn size(&self) -> Size<Length> {
        Widget::<Message, _, _>::size(&self.words)
    }

    fn size_hint(&self) -> Size<Length> {
        Widget::<Message, _, _>::size_hint(&self.words)
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(self.words())]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[self.words()]);
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let bounds = limits.max();
        self.fit(bounds.width);
        let words = self.words.layout(&mut tree.children[0], renderer, limits);
        // The same paragraph as the words', in the same room: as iced's
        // rich text lays its own out.
        let font = renderer.default_font();
        let twin = tree.state.downcast_mut::<Twin>();
        let whole = || Paragraph::with_spans(self.text(self.spans.as_slice(), bounds, font));
        if twin.spans != self.spans {
            twin.paragraph = whole();
            twin.spans = self.spans.clone();
        } else {
            match twin.paragraph.compare(self.text((), bounds, font)) {
                text::Difference::None => {}
                text::Difference::Bounds => twin.paragraph.resize(bounds),
                text::Difference::Shape => twin.paragraph = whole(),
            }
        }
        twin.find(&self.formulas);
        layout::Node::with_children(words.size(), vec![words])
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let Some(words) = layout.children().next() else {
            return;
        };
        self.words.draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            words,
            cursor,
            viewport,
        );
        let twin = tree.state.downcast_ref::<Twin>();
        let color = self.setting.color.unwrap_or(style.text_color);
        let corner = words.position() - Point::ORIGIN;
        let hovered = self.words.hovered_link();
        for (formula, stand) in self.formulas.iter().zip(&twin.stands) {
            let Some(stand) = stand else {
                continue;
            };
            let color = formula.color.unwrap_or(color);
            let picture = formula.typeset.picture(self.setting.em(), color);
            draw(renderer, &picture, formula.scale, *stand + corner, viewport);
            // The line iced draws through words struck out, and under a
            // hovered link's, is in their colour: under a formula's letters
            // it is not painted either, and is drawn here. Not under one
            // taller than a line, which it would cross: a second bar of a
            // fraction.
            for room in twin.paragraph.span_bounds(formula.span) {
                let mut line = |down: f32| {
                    let from = Point::new(room.x, room.center_y() + down) + corner;
                    let line = renderer::Quad {
                        bounds: Rectangle::new(from, Size::new(room.width, 1.0)),
                        ..Default::default()
                    };
                    renderer.fill_quad(line, color);
                };
                if self.spans[formula.span].strikethrough {
                    line(0.0);
                }
                if hovered.contains(&formula.span) && room.height <= self.setting.line_px() {
                    line(UNDERLINE * self.setting.size);
                }
            }
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if let Some(words) = layout.children().next() {
            self.words.update(
                &mut tree.children[0],
                event,
                words,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        match layout.children().next() {
            Some(words) => {
                self.words
                    .mouse_interaction(&tree.children[0], words, cursor, viewport, renderer)
            }
            None => mouse::Interaction::default(),
        }
    }
}

impl<'a, Message: 'a> From<MathText<'a, Message>> for Element<'a, Message> {
    fn from(text: MathText<'a, Message>) -> Self {
        Element::new(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::MathPiece;

    /// A link to the web ends in an arrow out, in the link's colour and
    /// pressed with it — once, after the last of its words — and a link to
    /// a file, to a place in the page or to a line Clew cites has none.
    #[test]
    fn a_link_that_leaves_clew_is_marked() {
        let accent = Color::from_rgb(0.2, 0.4, 0.9);
        let link =
            |text: &'static str, to: &str| Span::new(text).color(accent).link(to.to_string());
        let spans: Vec<Span<'static, String>> = vec![
            Span::new("See the "),
            link("market rule", "rules/market.md#clearing"),
            Span::new(", "),
            link("the ", "https://example.com/spec"),
            link("spec", "https://example.com/spec"),
            Span::new(", "),
            link("here", "#usage"),
            Span::new(", "),
            link("src/a.rs:3", "clew:src/a.rs:3"),
            Span::new(" and "),
            link("mail", "mailto:a@example.com"),
        ];
        let marked = outside_marked(spans.clone());
        let texts: Vec<&str> = marked.iter().map(|span| &*span.text).collect();
        assert_eq!(
            texts,
            [
                "See the ",
                "market rule",
                ", ",
                "the ",
                "spec",
                OUT_MARK,
                ", ",
                "here",
                ", ",
                "src/a.rs:3",
                " and ",
                "mail",
                OUT_MARK,
            ]
        );
        let mark = &marked[5];
        assert_eq!(mark.link.as_deref(), Some("https://example.com/spec"));
        assert_eq!(mark.color, Some(accent));
        // A paragraph with no such link is left as it is.
        let inside: Vec<Span<'static, String>> = spans.into_iter().take(3).collect();
        assert_eq!(outside_marked(inside.clone()).len(), inside.len());
        assert!(crate::editor::mddoc::leaves_clew("HTTPS://x.dev"));
        assert!(!crate::editor::mddoc::leaves_clew("docs/a.md"));
        assert!(!crate::editor::mddoc::leaves_clew("clew:src/a.rs:3"));
    }

    /// Words of 16 on lines of 24.
    fn setting() -> Setting {
        crate::app::tests::isolated_data_dir();
        crate::fonts::load();
        Setting {
            size: 16.0,
            line: text::LineHeight::Absolute(24.0.into()),
            code: 13.0,
            color: None,
            wrapping: text::Wrapping::WordOrGlyph,
            centered: false,
            apart: None,
        }
    }

    fn width_of(words: &str) -> f32 {
        super::super::steady::width_of(words, 16.0, crate::fonts::UI)
    }

    /// A formula's room is as wide as the formula, in letters no larger
    /// than the words'; its line is as tall as the words' where the formula
    /// fits it, and taller by what it needs, above and below alike, where
    /// it does not.
    #[test]
    fn a_formulas_room_is_its_width_and_as_tall_as_it_needs() {
        let setting = setting();
        for width in [3.0, 17.5, 80.0, 260.0] {
            let span = setting.room(width, 10.0, 3.0);
            let size = span.size.expect("a size").0;
            assert!(size <= 16.0, "{width}: letters of {size}");
            let letters = super::super::steady::width_of(&span.text, size, crate::fonts::UI);
            assert!((letters - width).abs() <= 1.0, "{width}: {letters} wide");
            assert_eq!(
                span.line_height,
                Some(text::LineHeight::Absolute(24.0.into()))
            );
            assert_eq!(span.color, Some(Color::TRANSPARENT));
        }
        // 30 above a baseline 18 down: 12 more, above and below.
        let tall = setting.room(20.0, 30.0, 3.0);
        assert_eq!(
            tall.line_height,
            Some(text::LineHeight::Absolute(48.0.into()))
        );
        // 14 below a baseline 6 over the line's foot: 8 more.
        let deep = setting.room(20.0, 10.0, 14.0);
        assert_eq!(
            deep.line_height,
            Some(text::LineHeight::Absolute(40.0.into()))
        );
    }

    /// `words`, a formula `wide` pixels wide for each `∎` in them.
    fn among(words: &str, wide: f32) -> MathText<'static, ()> {
        let setting = setting();
        let typeset = Typeset::from(MathPiece {
            ink: String::new(),
            width: wide / setting.em(),
            height: 0.7,
            depth: 0.2,
            number: None,
        });
        let mut spans = Vec::new();
        let mut formulas = Vec::new();
        for (i, part) in words.split('∎').enumerate() {
            if i > 0 {
                formulas.push(InLine {
                    span: spans.len(),
                    typeset: typeset.clone(),
                    scale: 1.0,
                    color: None,
                });
                spans.push(setting.room(wide, 11.0, 3.0));
            }
            if !part.is_empty() {
                spans.push(Span::new(part.to_string()));
            }
        }
        MathText::new(spans, formulas, setting, |_| ())
    }

    /// `text` laid out `width` wide: where each formula begins, how much
    /// smaller it is drawn, and the baseline of each line.
    fn laid_out(text: &mut MathText<'_, ()>, width: f32) -> (Vec<Point>, Vec<f32>, Vec<f32>) {
        text.fit(width);
        let spans = text.text(
            text.spans.as_slice(),
            Size::new(width, f32::INFINITY),
            crate::fonts::UI,
        );
        let mut twin = Twin {
            paragraph: Paragraph::with_spans(spans),
            spans: Vec::new(),
            stands: Vec::new(),
        };
        twin.find(&text.formulas);
        (
            twin.stands.iter().map(|at| at.expect("a place")).collect(),
            text.formulas.iter().map(|f| f.scale).collect(),
            twin.paragraph
                .buffer()
                .layout_runs()
                .map(|line| line.line_y)
                .collect(),
        )
    }

    /// A formula begins where its room came to stand: after the words before
    /// it, on the baseline the text engine gave their line — 18 under the top
    /// of a line of 24 — and in the lines after it as well.
    #[test]
    fn a_formula_begins_where_its_room_stands() {
        let mut text = among("Let ∎ be, and ∎ too.", 40.0);
        let (stands, scales, lines) = laid_out(&mut text, 400.0);
        assert_eq!((scales, lines), (vec![1.0, 1.0], vec![18.0]));
        let before = width_of("Let");
        assert!(
            stands[0].x > before - 1.0 && stands[0].x < before + 8.0,
            "{stands:?} after {before}"
        );
        assert!(stands[1].x > stands[0].x + 40.0, "{stands:?}");
        assert!(stands.iter().all(|at| at.y == 18.0), "{stands:?}");
        // Narrower, the second is further down.
        let (stands, _, lines) = laid_out(&mut text, 100.0);
        assert_eq!(stands[0].y, lines[0]);
        assert!(lines[1..].contains(&stands[1].y), "{stands:?} on {lines:?}");
        // On a line with letters of another face its baseline is that
        // line's, however far that face reaches above it.
        let (stands, _, lines) = laid_out(&mut among("公式 ∎ 也在", 40.0), 400.0);
        assert_eq!(stands[0].y, lines[0]);
    }

    /// With nothing on it but a formula or code, a paragraph's first line has
    /// its baseline where a line of words has it, 18 under its top, and is no
    /// wider for it: each had one of its own, its letters being smaller.
    #[test]
    fn a_line_without_words_is_level_with_one_of_words() {
        let alone = |span: Span<'static, String>| {
            let mut text = among("∎", 9.0);
            text.spans = vec![span];
            let wide = |text: &MathText<'_, ()>| {
                let size = text
                    .spans
                    .iter()
                    .find_map(|span| span.size)
                    .map_or(16.0, |s| s.0);
                let words: String = text.spans.iter().map(|span| span.text.as_ref()).collect();
                super::super::steady::width_of(&words, size, crate::fonts::UI)
            };
            let before = wide(&text);
            level(&mut text.spans, &mut text.formulas, text.setting);
            assert!((wide(&text) - before).abs() < 0.5, "wider by the letter");
            laid_out(&mut text, 400.0).2
        };
        let setting = setting();
        let code = Span::new("code").font(crate::fonts::CODE).size(13.0);
        for span in [
            Span::new("words"),
            code.line_height(setting.line),
            setting.room(9.0, 11.0, 3.0),
        ] {
            assert_eq!(alone(span.clone()), [18.0], "{:?}", span.text);
        }
        // The formula is drawn where its room is still.
        let mut text = among("∎ it is", 40.0);
        level(&mut text.spans, &mut text.formulas, text.setting);
        let (stands, _, lines) = laid_out(&mut text, 400.0);
        assert_eq!((stands[0].y, lines), (18.0, vec![18.0]));
        assert!(stands[0].x.abs() < 1.0, "{stands:?}");
    }

    /// A formula's number stands at the end of its line, and the formula in
    /// the middle of the line until there it would meet its number, which it
    /// keeps clear of. Set side by side, one scrolled and one not, they are
    /// on one baseline.
    #[test]
    fn a_formulas_number_stands_at_the_end_of_its_line() {
        let piece = |width: f32, height: f32, depth: f32| MathPiece {
            ink: String::new(),
            width,
            height,
            depth,
            number: None,
        };
        let own = |shows: Shows| Own {
            typeset: Typeset::from(MathPiece {
                number: Some(Box::new(piece(2.0, 0.75, 0.25))),
                ..piece(10.0, 0.5, 1.5)
            }),
            em: 20.0,
            scale: 1.0,
            room: 600.0,
            shows,
            color: None,
        };
        let both = own(Shows::Both);
        let wide = both.wide(&both.typeset);
        let number = both.typeset.number.as_deref().expect("a number");
        let number = both.wide(number);
        assert_eq!(both.width(), wide + 20.0 + number);
        assert_eq!(both.stand(600.0), ((600.0 - wide) / 2.0, 600.0 - number));
        for line in [both.width() + 10.0, both.width()] {
            let (formula, end) = both.stand(line);
            assert_eq!(end, line - number);
            assert_eq!(formula + wide + 20.0, end, "as near the middle as it may");
        }
        let (formula, alone) = (own(Shows::Formula), own(Shows::Number));
        assert_eq!(formula.width() + alone.width(), both.width());
        assert_eq!(alone.stand(alone.width()).1, 20.0);
        assert_eq!(formula.reach(), both.reach());
        assert_eq!(alone.reach(), both.reach());
    }

    /// A formula wider than its paragraph is drawn smaller, to fit a line
    /// with what is written against it — its room never broken over two —
    /// and at its size again once there is room. One far too wide is drawn no
    /// smaller than can be read.
    #[test]
    fn a_formula_fits_its_paragraph() {
        let mut text = among("So, with ∎-measurable sets (∎), it is.", 300.0);
        let (_, scales, _) = laid_out(&mut text, 900.0);
        assert_eq!(scales, [1.0, 1.0]);
        let (stands, scales, lines) = laid_out(&mut text, 312.0);
        // A line may be broken after a hyphen, not after a bracket.
        assert_eq!(scales[0], 1.0);
        let wide = 300.0 * scales[1] + width_of("(),");
        assert!((309.0..=312.0).contains(&wide), "{wide} wide: {scales:?}");
        // Each on a line with nothing but what is written against it.
        assert_eq!(lines.len(), 5, "{stands:?} on {lines:?}");
        let (_, scales, _) = laid_out(&mut text, 900.0);
        assert_eq!(scales, [1.0, 1.0], "back at their size");
        let (_, scales, lines) = laid_out(&mut among("∎", 2000.0), 200.0);
        assert_eq!((scales, lines.len()), (vec![LEAST], 1));
    }
}
