//! A paragraph of a document with formulas in its lines.
//!
//! The paragraph stays one paragraph of text, broken and spaced as every
//! other is: where a formula stands, the words hold letters that are not
//! painted, as wide as the formula ([`room`]), and the formula is drawn
//! over them on the line's baseline. Set as words and pictures side by
//! side in a row that wraps, a paragraph was a widget a word, and a line
//! broke where the row did, not where the text would.
//!
//! The words are iced's own rich text, drawn and pressed as it is. Where
//! each formula's letters came to stand is asked of a second paragraph,
//! laid out here from the same spans in the same room: iced keeps its own
//! to itself.

use iced::advanced::layout::{self, Layout};
use iced::advanced::svg::{Renderer as _, Svg};
use iced::advanced::text::{self, Paragraph as _, Renderer as _, Span};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget, mouse, overlay, renderer};
use iced::widget::svg;
use iced::{Color, Element, Event, Length, Radians, Rectangle, Size, Vector};

use crate::ai::render::PIECE_PAD_EM;

/// The paragraph the renderer lays text out in.
type Paragraph = <iced::Renderer as text::Renderer>::Paragraph;

/// How far the words' face reaches above its baseline and below it, in
/// ems (Inter's): where a line's baseline lies in its box is worked out
/// from them, as the text engine works it out.
const ASCENT: f32 = 0.968_75;
const DESCENT: f32 = 0.241_21;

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

/// Where the baseline of a line `line` tall lies under its top, for text
/// of `size`: the face's ascent and descent each a whole pixel, half of
/// what is left of the line above them (`cosmic-text`'s line box, as
/// Clew's copy of it sets it).
fn baseline_in(line: f32, size: f32) -> f32 {
    let ascent = (ASCENT * size).round();
    let descent = (DESCENT * size).round();
    ((line - (ascent + descent)) / 2.0).floor() + ascent
}

/// How much taller, above its baseline and below it alike, a line `line`
/// tall of text of `size` is made by a formula on it reaching `above` the
/// baseline and `below` it: nothing for one that fits a line of text. The
/// text engine sets a line's words in its middle, so the line grows by
/// twice this, and its baseline lies this much lower.
///
/// A formula is kept inside its line: a fraction reaching into the line
/// under it met the fraction there.
pub(crate) fn over(above: f32, below: f32, size: f32, line: f32) -> f32 {
    let baseline = baseline_in(line, size);
    (above - baseline)
        .max(below - (line - baseline))
        .max(0.0)
        .ceil()
}

/// The span that keeps a formula's room in a paragraph of text `size`
/// with lines `line` tall: letters `width` wide in all, not painted, and
/// the line as tall as the formula needs (`above` and `below` its
/// baseline) where that is more than a line of text is.
pub(crate) fn room(
    width: f32,
    above: f32,
    below: f32,
    size: f32,
    line: f32,
    font: iced::Font,
) -> Span<'static, String> {
    let advance = fill_advance(font).max(0.01);
    // Whole letters, set a little smaller than the words so that together
    // they are the formula's width to the pixel: never larger, which
    // would lift the line's own ascent.
    let count = (width / (advance * size)).ceil().max(1.0);
    let letter = (width / (count * advance)).clamp(1.0, size);
    let over = over(above, below, size, line);
    Span::new(FILL.repeat(count as usize))
        .font(font)
        .size(letter)
        .line_height(text::LineHeight::Absolute((line + 2.0 * over).into()))
        .color(Color::TRANSPARENT)
}

/// A formula of the paragraph: which of its spans keeps its room, its
/// picture, and its box in ems.
pub(crate) struct Formula {
    pub(crate) span: usize,
    pub(crate) handle: svg::Handle,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) depth: f32,
}

/// See the module.
pub(crate) struct MathText<'a, Message> {
    /// The words, as iced draws them.
    words: Element<'a, Message>,
    /// What the words were made of, laid out again here.
    spans: Vec<Span<'static, String>>,
    size: f32,
    /// A line of text, in pixels.
    line: f32,
    align_x: text::Alignment,
    formulas: Vec<Formula>,
    /// One em of the formulas, in pixels.
    em: f32,
    color: Color,
}

impl<'a, Message> MathText<'a, Message> {
    /// `words`, iced's rich text of `spans` at `size` with lines `line`
    /// pixels tall, aligned as `align_x`; `formulas` drawn over the spans
    /// that keep their room, one em of theirs `em` pixels, in `color`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        words: impl Into<Element<'a, Message>>,
        spans: Vec<Span<'static, String>>,
        size: f32,
        line: f32,
        align_x: text::Alignment,
        formulas: Vec<Formula>,
        em: f32,
        color: Color,
    ) -> Self {
        Self {
            words: words.into(),
            spans,
            size,
            line,
            align_x,
            formulas,
            em,
            color,
        }
    }

    fn text<C>(&self, content: C, bounds: Size, font: iced::Font) -> text::Text<C> {
        text::Text {
            content,
            bounds,
            size: self.size.into(),
            line_height: text::LineHeight::Absolute(self.line.into()),
            font,
            align_x: self.align_x,
            align_y: iced::alignment::Vertical::Top,
            shaping: text::Shaping::Advanced,
            wrapping: text::Wrapping::default(),
        }
    }

    /// Where each formula is drawn, from the corner of the paragraph —
    /// `room` wide — its picture's box, the margin round it in. A formula
    /// wider than the paragraph has a line to itself, as a word too long
    /// for a line has, and is drawn smaller, to fit it: at its size it ran
    /// out of the page and was cut there.
    fn places(&self, twin: &Twin, room: f32) -> Vec<(&Formula, Rectangle)> {
        // Where each formula's letters stand: the first line of them, were
        // a formula wider than a line and broken.
        let stands: Vec<(&Formula, Rectangle)> = self
            .formulas
            .iter()
            .filter_map(|formula| {
                let first = *twin.paragraph.span_bounds(formula.span).first()?;
                Some((formula, first))
            })
            .collect();
        stands
            .iter()
            .map(|(formula, stand)| {
                // The line is as tall as its tallest formula made it.
                let line = stands
                    .iter()
                    .filter(|(_, other)| other.y == stand.y)
                    .fold(self.line, |line, (_, other)| line.max(other.height));
                let baseline = stand.y + baseline_in(line, self.size);
                let wide = formula.width * self.em;
                let fits = wide <= room || room <= 0.0;
                let em = if fits { self.em } else { self.em * room / wide };
                let pad = PIECE_PAD_EM * em;
                let place = Rectangle {
                    x: if fits { stand.x } else { 0.0 } - pad,
                    y: baseline - formula.height * em - pad,
                    width: formula.width * em + 2.0 * pad,
                    height: (formula.height + formula.depth) * em + 2.0 * pad,
                };
                (*formula, place)
            })
            .collect()
    }
}

/// The second paragraph, and what it was laid out from.
struct Twin {
    spans: Vec<Span<'static, String>>,
    paragraph: Paragraph,
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for MathText<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Twin>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Twin {
            spans: Vec::new(),
            paragraph: Paragraph::default(),
        })
    }

    fn size(&self) -> Size<Length> {
        self.words.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.words.as_widget().size_hint()
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.words)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.words));
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let words = self
            .words
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        // The same paragraph as the words', in the same room: as iced's
        // rich text lays its own out.
        let bounds = limits.max();
        let font = renderer.default_font();
        let twin = tree.state.downcast_mut::<Twin>();
        if twin.spans != self.spans {
            twin.paragraph = Paragraph::with_spans(self.text(self.spans.as_slice(), bounds, font));
            twin.spans = self.spans.clone();
        } else {
            match twin.paragraph.compare(self.text((), bounds, font)) {
                text::Difference::None => {}
                text::Difference::Bounds => twin.paragraph.resize(bounds),
                text::Difference::Shape => {
                    twin.paragraph =
                        Paragraph::with_spans(self.text(self.spans.as_slice(), bounds, font));
                }
            }
        }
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
        self.words.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            words,
            cursor,
            viewport,
        );
        let corner = words.position();
        let twin = tree.state.downcast_ref::<Twin>();
        // Whole device pixels on a doubled screen: a picture set between
        // two is drawn soft.
        let snap = |v: f32| (v * 2.0).round() / 2.0;
        for (formula, place) in self.places(twin, words.bounds().width) {
            let at = Rectangle {
                x: snap(corner.x + place.x),
                y: snap(corner.y + place.y),
                ..place
            };
            let Some(clip) = at.intersection(viewport) else {
                continue;
            };
            renderer.draw_svg(
                Svg {
                    handle: formula.handle.clone(),
                    color: Some(self.color),
                    rotation: Radians(0.0),
                    opacity: 1.0,
                },
                at,
                clip,
            );
        }
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        if let Some(words) = layout.children().next() {
            self.words
                .as_widget_mut()
                .operate(&mut tree.children[0], words, renderer, operation);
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
            self.words.as_widget_mut().update(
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
            Some(words) => self.words.as_widget().mouse_interaction(
                &tree.children[0],
                words,
                cursor,
                viewport,
                renderer,
            ),
            None => mouse::Interaction::default(),
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        let words = layout.children().next()?;
        self.words.as_widget_mut().overlay(
            &mut tree.children[0],
            words,
            renderer,
            viewport,
            translation,
        )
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

    /// A line of text 24 tall at 16 has its baseline 18 under its top, as
    /// the text engine sets it; a taller one, half of what was added
    /// lower.
    #[test]
    fn the_baseline_is_where_the_text_engine_sets_it() {
        assert_eq!(baseline_in(24.0, 16.0), 18.0);
        assert_eq!(baseline_in(34.0, 16.0), 23.0);
        assert_eq!(baseline_in(40.0, 32.0), 31.0);
    }

    /// A formula is drawn where its room came to stand among the words:
    /// after the words before it, on their baseline, the margin round its
    /// picture out to every side. In a paragraph narrower than it is, it
    /// is drawn smaller, from the paragraph's edge, as wide as the
    /// paragraph.
    #[test]
    fn a_formula_is_drawn_where_its_room_stands() {
        crate::app::tests::isolated_data_dir();
        crate::fonts::load();
        let font = crate::fonts::UI;
        let em = 18.4;
        let (width, height, depth) = (40.0 / em, 12.0 / em, 3.0 / em);
        let spans = vec![
            Span::new("Let "),
            room(40.0, 12.0, 3.0, 16.0, 24.0, font),
            Span::new(" be."),
        ];
        let text = MathText::<()>::new(
            iced::widget::space(),
            spans.clone(),
            16.0,
            24.0,
            text::Alignment::Default,
            vec![Formula {
                span: 1,
                handle: svg::Handle::from_memory(Vec::new()),
                width,
                height,
                depth,
            }],
            em,
            Color::BLACK,
        );
        let twin = Twin {
            paragraph: Paragraph::with_spans(text.text(
                spans.as_slice(),
                Size::new(400.0, f32::INFINITY),
                font,
            )),
            spans,
        };
        let pad = PIECE_PAD_EM * em;
        let places = text.places(&twin, 400.0);
        let [(_, place)] = places.as_slice() else {
            panic!("one formula, {} places", places.len());
        };
        let before = crate::ui::steady::width_of("Let", 16.0, font);
        let x = place.x + pad;
        assert!(x > before - 1.0 && x < before + 8.0, "{x} after {before}");
        assert!((place.width - (40.0 + 2.0 * pad)).abs() < 0.01, "{place:?}");
        assert!(
            (place.height - (15.0 + 2.0 * pad)).abs() < 0.01,
            "{place:?}"
        );
        // Its baseline is the line's: 18 under the top of a line of 24.
        assert!((place.y + pad + 12.0 - 18.0).abs() < 0.01, "{place:?}");
        // In a paragraph 20 wide: half its size, from the edge.
        let places = text.places(&twin, 20.0);
        let (_, place) = places[0];
        assert!((place.width - (20.0 + pad)).abs() < 0.01, "{place:?}");
        assert!((place.x + pad / 2.0).abs() < 0.01, "{place:?}");
    }

    /// A formula's room is as wide as the formula, in letters no larger
    /// than the words; one that fits a line of text leaves the line as
    /// tall as it is, a taller one makes it taller above and below alike.
    #[test]
    fn a_formulas_room_is_its_width_and_as_tall_as_it_needs() {
        crate::fonts::load();
        let font = crate::fonts::UI;
        let advance = fill_advance(font);
        assert!((0.15..0.35).contains(&advance), "{advance}");
        for width in [3.0, 9.5, 40.0, 333.3] {
            let span = room(width, 12.0, 3.0, 16.0, 24.0, font);
            let size = span.size.expect("its letters' size").0;
            assert!(size <= 16.0, "{size}");
            let wide = span.text.chars().count() as f32 * advance * size;
            assert!((wide - width).abs() < 0.01, "{wide} for {width}");
            assert_eq!(
                span.line_height,
                Some(text::LineHeight::Absolute(24.0.into()))
            );
        }
        // 30 above a baseline 18 down: 12 more, above and below.
        let tall = room(20.0, 30.0, 3.0, 16.0, 24.0, font);
        assert_eq!(
            tall.line_height,
            Some(text::LineHeight::Absolute(48.0.into()))
        );
        // 14 below a baseline 6 over the line's foot: 8 more.
        let deep = room(20.0, 10.0, 14.0, 16.0, 24.0, font);
        assert_eq!(
            deep.line_height,
            Some(text::LineHeight::Absolute(40.0.into()))
        );
    }
}
