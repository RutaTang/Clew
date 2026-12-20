//! What a plugin's panel says with numbers alone: one of them large with how
//! it went (`clew_plugin::runtime::Figure`), names and their values in as
//! many columns as there is room for (`Fact`), and where a number stands
//! between two others (`Range`).

use iced::advanced::layout::{self, Layout};
use iced::advanced::mouse::Cursor;
use iced::advanced::widget::Tree;
use iced::advanced::{Widget, renderer};
use iced::widget::canvas::{self, Frame, Geometry, LineJoin, Path, Stroke, Text};
use iced::widget::{column, row};
use iced::{Color, Element, Fill, Point, Rectangle, Size};

use clew_plugin::runtime::{Fact, Figure, Ink, Range};

use super::layered::{Fitted, Layered};
use super::plot::{dashes, fading, part_of, words_in};
use super::plugins::{ink_mark, ink_words};
use super::steady::{cut, width_of};
use super::*;

/// How tall a line of facts is.
const FACT: f32 = 21.0;
/// What is between two columns of facts, and between a name and its value.
const FACTS_APART: f32 = 28.0;
const NAME_APART: f32 = 14.0;
/// The most a fact's column is wide: a name at one side of a page and its
/// value at the other are not read as one.
const FACT_WIDEST: f32 = 420.0;
/// The most a value asks for beside its name, where the columns are counted:
/// a longer one is written over lines, and leaves the others their columns.
const VALUE_WIDEST: f32 = 200.0;
/// What each further line of a value adds to its fact.
const VALUE_LINE: f32 = 17.0;

/// A figure: the number, how it moved, and how it went or what goes with it.
/// `fills`: its line has the height there is.
pub(super) fn figure(figure: &Figure, fills: bool) -> Element<'_, Message> {
    // No number to lead them: the others by themselves.
    let is_led = !(figure.value.is_empty() && figure.change.is_empty() && figure.note.is_empty());
    if !is_led && figure.trend.is_empty() {
        let facts = &figure.facts;
        return Layered::fitted(Cells { facts }).into();
    }
    // With others beside it, it is what its page is about.
    let led = figure.trend.is_empty() && !figure.facts.is_empty();
    let value = text(figure.value.clone())
        .size(if led { LEADS } else { ts::DISPLAY })
        .color(theme::fg_bright())
        .wrapping(Wrapping::None);
    let ink = figure.ink.map_or_else(theme::fg_muted, ink_words);
    let mut under = row![].spacing(8).align_y(iced::Center);
    if !figure.change.is_empty() {
        let change = text(figure.change.clone())
            .size(ts::BODY)
            .color(ink)
            .wrapping(Wrapping::None);
        under = under.push(change);
    }
    if !figure.note.is_empty() {
        let note = text(figure.note.clone())
            .size(ts::SMALL)
            .color(theme::dim())
            .wrapping(Wrapping::None);
        under = under.push(note);
    }
    let said = column![value, under].spacing(1);
    let with = if !figure.trend.is_empty() {
        With::Line
    } else if !figure.facts.is_empty() {
        With::Facts(&figure.facts)
    } else {
        return said.width(Fill).into();
    };
    let other = match with {
        With::Line => Layered::new(Went { figure }).into(),
        With::Facts(facts) => Layered::fitted(Cells { facts }).into(),
    };
    Element::new(Beside {
        parts: [said.into(), other],
        with,
        fills,
    })
}

/// A number and what goes with it: beside it in a card that is wide enough
/// for both, else under it.
struct Beside<'a> {
    parts: [Element<'a, Message>; 2],
    with: With<'a>,
    fills: bool,
}

/// What goes with a number: how it went, or others.
#[derive(Clone, Copy)]
enum With<'a> {
    Line,
    Facts(&'a [Fact]),
}

/// How large a number is that others go with.
const LEADS: f32 = 28.0;
/// What is between a number and the others, beside it and under it.
const OTHERS_AFTER: f32 = 40.0;
const OTHERS_UNDER: f32 = 16.0;

/// How tall the line is under the number, what is between the two, and the
/// least it is wide beside it.
const WENT: f32 = 46.0;
const WENT_UNDER: f32 = 8.0;
const WENT_AFTER: f32 = 18.0;
const WENT_LEAST: f32 = 84.0;
/// The part of the card's width it has beside it: the same in each of a row
/// of cards, however long their numbers are.
const WENT_PART: f32 = 0.45;

impl Beside<'_> {
    /// Where what goes with the number is, and its size, in a card of `room`
    /// where the number is of `said`; whether it is beside it. `tall`: the
    /// height there is to fill, 0 for none.
    fn placed(&self, room: f32, said: Size, tall: f32) -> (Point, Size, bool) {
        let facts = match self.with {
            With::Line => {
                let under = said.height + WENT_UNDER;
                let wide = (room * WENT_PART).min(room - said.width - WENT_AFTER);
                let beside = wide >= WENT_LEAST && tall <= under + WENT;
                return match beside {
                    true => {
                        let size = Size::new(wide, said.height.max(tall));
                        (Point::new(room - wide, 0.0), size, true)
                    }
                    false => {
                        let size = Size::new(room, (tall - under).max(WENT));
                        (Point::new(0.0, under), size, false)
                    }
                };
            }
            With::Facts(facts) => Cells { facts },
        };
        // Whichever makes the lower card: ten numbers in one column beside
        // one are a tower.
        let after = room - said.width - OTHERS_AFTER;
        let under = said.height + OTHERS_UNDER;
        let (beside, below) = (facts.height_for(after), facts.height_for(room));
        match after >= facts.least() && beside.max(said.height) <= under + below {
            true => {
                let at = Point::new(room - after, (said.height - beside).max(0.0) / 2.0);
                (at, Size::new(after, beside), true)
            }
            false => (Point::new(0.0, under), Size::new(room, below), false),
        }
    }
}

impl Widget<Message, iced::Theme, iced::Renderer> for Beside<'_> {
    fn size(&self) -> Size<Length> {
        Size::new(Fill, if self.fills { Fill } else { Length::Shrink })
    }

    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.parts);
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let room = limits.max();
        let loose = layout::Limits::new(Size::ZERO, room);
        let number = self.parts[0]
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, &loose);
        let said = number.size();
        // The height it is given, where it is given one.
        let given = self.fills && !limits.compression().height && room.height.is_finite();
        let tall = if given { room.height } else { 0.0 };
        let (at, size, beside) = self.placed(room.width, said, tall);
        let other = self.parts[1]
            .as_widget_mut()
            .layout(
                &mut tree.children[1],
                renderer,
                &layout::Limits::new(size, size),
            )
            .move_to(at);
        let whole = Size::new(room.width, said.height.max(at.y + size.height));
        // The middle of the one beside the middle of the other.
        let down = match (beside, self.with) {
            (true, With::Facts(_)) => (whole.height - said.height) / 2.0,
            _ => 0.0,
        };
        let number = number.move_to(Point::new(0.0, down));
        layout::Node::with_children(whole, vec![number, other])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        let parts = self.parts.iter_mut().zip(&mut tree.children);
        for ((part, tree), layout) in parts.zip(layout.children()) {
            part.as_widget_mut()
                .operate(tree, layout, renderer, operation);
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: Cursor,
        viewport: &Rectangle,
    ) {
        let parts = self.parts.iter().zip(&tree.children);
        for ((part, tree), layout) in parts.zip(layout.children()) {
            part.as_widget()
                .draw(tree, renderer, theme, style, layout, cursor, viewport);
        }
    }
}

/// The line of a figure's number.
struct Went<'a> {
    figure: &'a Figure,
}

impl Went<'_> {
    fn draw_bars(&self, frame: &mut Frame, size: Size) {
        let bars = &self.figure.bars;
        let most = bars.iter().copied().filter(|b| b.is_finite());
        let most = most.fold(0.0f32, f32::max);
        if bars.is_empty() || most <= 0.0 {
            return;
        }
        let step = size.width / bars.len() as f32;
        let wide = (step * 0.7).clamp(0.6, 6.0);
        let room = size.height * 0.3;
        let path = Path::new(|p| {
            let drawn = |(_, bar): &(usize, &f32)| **bar > 0.0 && bar.is_finite();
            for (n, bar) in bars.iter().enumerate().filter(drawn) {
                let tall = (bar / most * room).max(1.0);
                p.rectangle(
                    Point::new((n as f32 + 0.5) * step - wide / 2.0, size.height - tall),
                    Size::new(wide, tall),
                );
            }
        });
        frame.fill(&path, theme::with_alpha(theme::fg(), 0.10));
    }
}

impl canvas::Program<Message> for Went<'_> {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: Cursor,
    ) -> Vec<Geometry> {
        let size = bounds.size();
        let mut frame = Frame::new(renderer, size);
        self.draw_bars(&mut frame, size);
        let values = &self.figure.trend;
        let base = self.figure.base.filter(|b| b.is_finite());
        let finite = values.iter().copied().chain(base);
        let finite: Vec<f32> = finite.filter(|v| v.is_finite()).collect();
        let low = finite.iter().copied().fold(f32::MAX, f32::min);
        let high = finite.iter().copied().fold(f32::MIN, f32::max);
        if values.len() < 2 || low > high {
            return vec![frame.into_geometry()];
        }
        let (top, foot) = (3.0, size.height - 3.0);
        let y = |v: f32| foot - part_of(v.into(), low.into(), high.into()) * (foot - top);
        let wide = size.width - 3.0;
        let last = values.len() - 1;
        let points: Vec<Point> = values
            .iter()
            .enumerate()
            .filter(|(_, v)| v.is_finite())
            .map(|(n, v)| Point::new(wide * n as f32 / last as f32, y(*v)))
            .collect();
        let Some((first, end)) = points.first().zip(points.last()) else {
            return vec![frame.into_geometry()];
        };
        let ink = match base {
            Some(base) if y(base) < end.y => self.figure.below,
            Some(_) => self.figure.above,
            None => self.figure.ink.unwrap_or(self.figure.above),
        };
        let color = ink_mark(ink);
        let floor = base.map_or(size.height, y);
        let under = Path::new(|p| {
            p.move_to(Point::new(first.x, floor));
            points.iter().for_each(|at| p.line_to(*at));
            p.line_to(Point::new(end.x, floor));
            p.close();
        });
        match base {
            // Between the line and the level it is measured from, over it
            // and under it alike.
            Some(_) => frame.fill(&under, theme::with_alpha(color, 0.10)),
            None => {
                let top = points.iter().map(|p| p.y).fold(f32::MAX, f32::min);
                frame.fill(&under, fading(color, top, size.height));
            }
        }
        if let Some(base) = base {
            let at = y(base).round() + 0.5;
            let quiet = theme::with_alpha(theme::dim(), 0.6);
            dashes(
                &mut frame,
                Point::new(0.0, at),
                Point::new(size.width, at),
                quiet,
            );
        }
        let path = Path::new(|p| {
            p.move_to(*first);
            points[1..].iter().for_each(|at| p.line_to(*at));
        });
        let pen = Stroke {
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        frame.stroke(&path, pen.with_width(1.5).with_color(color));
        frame.fill(&Path::circle(*end, 2.3), color);
        vec![frame.into_geometry()]
    }
}

/// What goes with a number that leads its page: each name small over its
/// value, in as few lines as there is room for and as few columns as fill
/// them.
struct Cells<'a> {
    facts: &'a [Fact],
}

/// How tall a name and its value under it are, and what is between two of
/// them down and across.
const CELL: f32 = 33.0;
const CELLS_OVER: f32 = 12.0;
const CELLS_APART: f32 = 24.0;

impl Cells<'_> {
    /// What a column takes at the least.
    fn least(&self) -> f32 {
        let wide = |f: &Fact| {
            let name = width_of(&f.name, ts::CAPTION, crate::fonts::UI);
            name.max(width_of(&f.value, ts::BODY, crate::fonts::UI))
        };
        self.facts.iter().map(wide).fold(0.0, f32::max)
    }

    /// How many columns there are in `width`, and how wide each is.
    fn across(&self, width: f32) -> (usize, f32) {
        let all = self.facts.len().max(1);
        let fits = ((width + CELLS_APART) / (self.least() + CELLS_APART)).floor() as usize;
        let fits = fits.clamp(1, all);
        let lines = all.div_ceil(fits);
        let columns = (1..=fits).find(|n| all.div_ceil(*n) == lines);
        let columns = columns.unwrap_or(1);
        let between = CELLS_APART * (columns - 1) as f32;
        (columns, (width - between) / columns as f32)
    }
}

impl Fitted for Cells<'_> {
    fn height_for(&self, width: f32) -> f32 {
        let (columns, _) = self.across(width);
        let lines = self.facts.len().div_ceil(columns) as f32;
        (lines * (CELL + CELLS_OVER) - CELLS_OVER).max(0.0)
    }
}

impl canvas::Program<Message> for Cells<'_> {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let (columns, wide) = self.across(bounds.width);
        for (n, fact) in self.facts.iter().enumerate() {
            let left = (n % columns) as f32 * (wide + CELLS_APART);
            let top = (n / columns) as f32 * (CELL + CELLS_OVER);
            let line = |content: &str, y: f32, ink: Color, size: f32| Text {
                content: cut(content, wide, size, crate::fonts::UI),
                position: Point::new(left, top + y),
                align_y: iced::alignment::Vertical::Center,
                ..words_in(ink, size)
            };
            let ink = fact.ink.map_or_else(theme::fg, ink_words);
            frame.fill_text(line(&fact.name, 7.0, theme::dim(), ts::CAPTION));
            frame.fill_text(line(&fact.value, 24.0, ink, ts::BODY));
        }
        vec![frame.into_geometry()]
    }
}

/// `facts`, in as many columns as there is room for: each name at its
/// column's left, its value at the column's right.
pub(super) fn facts(facts: &[Fact]) -> Element<'_, Message> {
    Layered::fitted(Facts { facts }).into()
}

struct Facts<'a> {
    facts: &'a [Fact],
}

impl Facts<'_> {
    /// What a column takes at the least: the widest name beside the widest
    /// value.
    fn least(&self) -> f32 {
        let widest = |of: &dyn Fn(&Fact) -> f32| self.facts.iter().map(of).fold(0.0, f32::max);
        let name = widest(&|f| width_of(&f.name, ts::SMALL, crate::fonts::UI));
        let value = widest(&|f| width_of(&f.value, ts::BODY, crate::fonts::UI));
        (name + NAME_APART + value.min(VALUE_WIDEST)).max(96.0)
    }

    /// How many columns there are in `width`, and how wide each is.
    fn across(&self, width: f32) -> (usize, f32) {
        let least = self.least();
        let fits = ((width + FACTS_APART) / (least + FACTS_APART)).floor() as usize;
        // No more than fill their lines: five of six columns and one more
        // under them read as one left over.
        let most = self.facts.len().max(1);
        let mut columns = fits.clamp(1, most);
        while columns > 1 && most % columns == 1 && columns > 2 {
            columns -= 1;
        }
        let between = FACTS_APART * (columns - 1) as f32;
        let wide = ((width - between) / columns as f32).min(FACT_WIDEST.max(least));
        (columns, wide)
    }

    /// The value of `fact` in a column `wide`: in one line beside its name,
    /// or over as many as it takes in what the name leaves.
    fn said(fact: &Fact, wide: f32) -> Vec<String> {
        let name = width_of(&fact.name, ts::SMALL, crate::fonts::UI);
        let value = width_of(&fact.value, ts::BODY, crate::fonts::UI);
        if name + 8.0 + value <= wide {
            return vec![fact.value.clone()];
        }
        let room = (wide - name - NAME_APART).max(wide / 2.0);
        super::glossary::wrapped(&fact.value, room, ts::BODY)
    }

    /// Where each fact is, with the lines of its value, and how tall all of
    /// them are together. They go down each column, then on to the next:
    /// what goes together is written one under another.
    fn laid(&self, width: f32) -> (Vec<(Point, Vec<String>)>, f32) {
        let (columns, wide) = self.across(width);
        let each = self.facts.len().div_ceil(columns).max(1);
        let mut laid = Vec::with_capacity(self.facts.len());
        let (mut top, mut tall) = (0.0_f32, 0.0_f32);
        for (n, fact) in self.facts.iter().enumerate() {
            if n % each == 0 {
                top = 0.0;
            }
            let lines = Self::said(fact, wide);
            let left = (n / each) as f32 * (wide + FACTS_APART);
            let at = Point::new(left, top);
            top += FACT + lines.len().saturating_sub(1) as f32 * VALUE_LINE;
            tall = tall.max(top);
            laid.push((at, lines));
        }
        (laid, tall)
    }
}

impl Fitted for Facts<'_> {
    fn height_for(&self, width: f32) -> f32 {
        self.laid(width).1
    }
}

impl canvas::Program<Message> for Facts<'_> {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let (_, wide) = self.across(bounds.width);
        let (laid, _) = self.laid(bounds.width);
        for (fact, (at, lines)) in self.facts.iter().zip(laid) {
            let middle = at.y + FACT / 2.0;
            let widest =
                |width: f32, line: &String| width.max(width_of(line, ts::BODY, crate::fonts::UI));
            let room = (wide - lines.iter().fold(0.0, widest) - 8.0).max(0.0);
            frame.fill_text(Text {
                content: cut(&fact.name, room, ts::SMALL, crate::fonts::UI),
                position: Point::new(at.x, middle),
                align_y: iced::alignment::Vertical::Center,
                ..words_in(theme::dim(), ts::SMALL)
            });
            let ink = fact.ink.map_or_else(theme::fg, ink_words);
            for (n, line) in lines.into_iter().enumerate() {
                frame.fill_text(Text {
                    content: line,
                    position: Point::new(at.x + wide, middle + n as f32 * VALUE_LINE),
                    align_x: iced::alignment::Horizontal::Right.into(),
                    align_y: iced::alignment::Vertical::Center,
                    ..words_in(ink, ts::BODY)
                });
            }
        }
        vec![frame.into_geometry()]
    }
}

/// How tall a range is, and what is between two across and down.
const RANGE: f32 = 50.0;
const RANGES_APART: f32 = 28.0;
const RANGES_OVER: f32 = 8.0;
const RANGE_LEAST: f32 = 190.0;

/// `ranges`, in as many columns as there is room for.
pub(super) fn ranges(ranges: &[Range]) -> Element<'_, Message> {
    Layered::fitted(Ranges { ranges }).into()
}

struct Ranges<'a> {
    ranges: &'a [Range],
}

impl Ranges<'_> {
    fn across(&self, width: f32) -> (usize, f32) {
        let fits = ((width + RANGES_APART) / (RANGE_LEAST + RANGES_APART)).floor() as usize;
        let columns = fits.clamp(1, self.ranges.len().max(1));
        let between = RANGES_APART * (columns - 1) as f32;
        (columns, (width - between) / columns as f32)
    }
}

impl Fitted for Ranges<'_> {
    fn height_for(&self, width: f32) -> f32 {
        let (columns, _) = self.across(width);
        let lines = self.ranges.len().div_ceil(columns) as f32;
        (lines * (RANGE + RANGES_OVER) - RANGES_OVER).max(0.0)
    }
}

impl canvas::Program<Message> for Ranges<'_> {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let (columns, wide) = self.across(bounds.width);
        for (n, range) in self.ranges.iter().enumerate() {
            let left = (n % columns) as f32 * (wide + RANGES_APART);
            let top = (n / columns) as f32 * (RANGE + RANGES_OVER);
            draw_range(&mut frame, range, Point::new(left, top), wide);
        }
        vec![frame.into_geometry()]
    }
}

fn draw_range(frame: &mut Frame, range: &Range, at: Point, wide: f32) {
    let line = |content: &str, x: f32, y: f32, ink: Color, size: f32, right: bool| Text {
        content: content.to_string(),
        position: Point::new(x, y),
        align_x: match right {
            true => iced::alignment::Horizontal::Right.into(),
            false => iced::alignment::Horizontal::Left.into(),
        },
        align_y: iced::alignment::Vertical::Center,
        ..words_in(ink, size)
    };
    let (title, value) = (at.y + 8.0, at.x + wide);
    let said = width_of(&range.value, ts::BODY, crate::fonts::UI);
    let name = cut(&range.title, wide - said - 8.0, ts::SMALL, crate::fonts::UI);
    frame.fill_text(line(&name, at.x, title, theme::dim(), ts::SMALL, false));
    frame.fill_text(line(
        &range.value,
        value,
        title,
        theme::fg(),
        ts::BODY,
        true,
    ));
    // The track, a tint up to where the number stands, and the number.
    let y = at.y + 23.0;
    let track = |x: f32, long: f32| {
        Path::rounded_rectangle(Point::new(x, y), Size::new(long.max(0.1), 3.0), 1.5.into())
    };
    frame.fill(&track(at.x, wide), theme::with_alpha(theme::fg(), 0.10));
    if range.at.is_finite() {
        let ink = match range.ink {
            Ink::Plain => theme::accent(),
            ink => ink_mark(ink),
        };
        let dot = at.x + 4.0 + range.at.clamp(0.0, 1.0) * (wide - 8.0);
        frame.fill(&track(at.x, dot - at.x), theme::with_alpha(ink, 0.45));
        let middle = Point::new(dot, y + 1.5);
        frame.fill(&Path::circle(middle, 5.5), theme::bg());
        frame.fill(&Path::circle(middle, 4.0), ink);
    }
    let ends = at.y + 38.0;
    frame.fill_text(line(
        &range.low,
        at.x,
        ends,
        theme::dim(),
        ts::CAPTION,
        false,
    ));
    frame.fill_text(line(
        &range.high,
        value,
        ends,
        theme::dim(),
        ts::CAPTION,
        true,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(n: usize) -> Vec<Fact> {
        let names = [
            "Open",
            "High",
            "Low",
            "Previous Close",
            "Volume",
            "Turnover",
        ];
        (0..n)
            .map(|i| Fact {
                name: names[i % names.len()].into(),
                value: format!("{}.50", 1400 + i),
                ..Fact::default()
            })
            .collect()
    }

    /// What goes with a number is in few low rows: beside it in a wide card,
    /// under it in a narrow one, and never one tall column.
    #[test]
    fn what_goes_with_a_number_is_never_a_tower() {
        let facts = facts(12);
        let beside = Beside {
            parts: [text("").into(), text("").into()],
            with: With::Facts(&facts),
            fills: false,
        };
        let said = Size::new(150.0, 60.0);
        for room in [300.0, 520.0, 700.0, 900.0, 1300.0] {
            let (at, size, side) = beside.placed(room, said, 0.0);
            assert!(at.x + size.width <= room + 0.1, "{room}");
            let tall = match side {
                true => size.height.max(said.height),
                false => at.y + size.height,
            };
            let (across, _) = Cells { facts: &facts }.across(size.width);
            assert!(across >= 3, "{room}: {across} across");
            assert!(tall < 270.0, "{room}: {tall}");
            assert_eq!(side, at.x > 0.0, "{room}");
        }
        assert!(beside.placed(1300.0, said, 0.0).2);
        assert!(!beside.placed(300.0, said, 0.0).2);
    }

    /// Names and values in as many columns as there is room for, no column
    /// too wide to be read across.
    #[test]
    fn facts_are_in_as_many_columns_as_fit() {
        let facts = facts(6);
        let lines = Facts { facts: &facts };
        let (few, _) = lines.across(200.0);
        let (more, wide) = lines.across(1000.0);
        assert_eq!(few, 1);
        assert!(more > 1 && wide <= FACT_WIDEST, "{more} of {wide}");
        assert!(lines.height_for(1000.0) < lines.height_for(200.0));
        let none = Facts { facts: &[] };
        assert!(none.height_for(300.0).is_finite());
    }

    /// A value longer than its line goes on under itself: it neither pushes
    /// its own name out nor takes the others their columns.
    #[test]
    fn a_long_value_is_written_over_lines() {
        let mut long = facts(6);
        let columns = Facts { facts: &long }.across(700.0).0;
        let tall = Facts { facts: &long }.height_for(300.0);
        long[5].value = "沪深300指数收益率*70%+中债综合指数收益率*30%，按季调整".into();
        let all = Facts { facts: &long };
        let (laid, _) = all.laid(300.0);
        assert!(laid[5].1.len() > 1, "{:?}", laid[5].1);
        assert_eq!(laid[5].1.concat(), long[5].value);
        assert!(laid[..5].iter().all(|(_, lines)| lines.len() == 1));
        assert!(all.height_for(300.0) > tall);
        let name = width_of(&long[5].name, ts::SMALL, crate::fonts::UI);
        for line in &laid[5].1 {
            let width = width_of(line, ts::BODY, crate::fonts::UI);
            assert!(name + width <= 300.0, "{line}: {width}");
        }
        assert!(columns > 1 && all.across(700.0).0 > 1);
    }
}
