//! A plugin's diagram (`clew_plugin::runtime::Diagram`): what uses what, as
//! cards in columns and the curves between them, arranged by
//! [`crate::columnlayout`].
//!
//! The cards stand on a ground of their own, in the middle of it however
//! wide the page is. A click picks a card: what it uses and what uses it
//! stay, the lines between them in the accent, the rest steps back, and each
//! line of its own says what is done. A click on the card picked goes where
//! the plugin says. Under the pointer nothing is lit, as on the
//! architecture's diagram; a name cut short is said whole.

use std::collections::BTreeSet;

use iced::advanced::mouse::{self, Cursor};
use iced::widget::canvas::{self, Action, Frame, Geometry, Path, Stroke, Text};
use iced::{Color, Element, Pixels, Point, Rectangle, Size};

use clew_plugin::runtime::{Diagram, DiagramCard};

use super::archview::fit;
use super::layered::Layered;
use super::*;
use crate::columnlayout::{Arranged, CARD, HEAD, Way};

/// How wide a card is at the least and at the most; how much of one the
/// room between two columns is, and how wide that may be.
const NARROWEST: f32 = 84.0;
const WIDEST: f32 = 212.0;
const APART: f32 = 0.38;
const FARTHEST: f32 = 150.0;
/// What a line between two cards of one column takes beside it.
const BESIDE: f32 = 34.0;

const RADIUS: f32 = 10.0;
const PAD: f32 = 11.0;
const ICON: f32 = 15.0;
/// The side of the tinted square a card's icon is set in, and its room from
/// the card's edges.
const TILE: f32 = 25.0;
const TILE_PAD: f32 = (CARD - TILE) / 2.0;
/// The ground's room round the cards.
const MARGIN: f32 = 24.0;
const GROUND_RADIUS: f32 = 12.0;

/// The ground the cards stand on: between the page and what is set into it.
fn ground() -> Color {
    theme::mix(theme::bg(), theme::bg_panel(), 0.6)
}

/// `diagram`, arranged as `arranged`; `open` is what a click on the picked
/// card `n` sends, where there is somewhere to go.
pub(super) fn diagram<'a>(
    diagram: &'a Diagram,
    arranged: &'a Arranged,
    open: impl Fn(usize) -> Message + 'a,
) -> Element<'a, Message> {
    let tall = arranged.height + 2.0 * MARGIN;
    // The cards that go somewhere: pressed by name, said aloud, and by a
    // code of jump mode's, as a page's tiles are. They had neither: drawn
    // on a canvas, they were no button of the window's.
    let presses = diagram.cards.iter().filter(|c| goes(c)).count();
    if super::heard::gathering() {
        for (n, card) in diagram.cards.iter().enumerate() {
            if goes(card) {
                super::heard::row(|| card.title.clone(), open(n));
            }
        }
    }
    let cards = Layered::new(Cards {
        diagram,
        arranged,
        open: Box::new(open),
    })
    .height(Length::Fixed(tall));
    super::jump::spots(cards, presses)
}

/// Whether a press of `card`, once picked, goes anywhere: to a place in the
/// code, or by a command of its plugin's.
fn goes(card: &DiagramCard) -> bool {
    card.action.is_some() || card.at.is_some()
}

/// The diagram as it is arranged, whatever it is drawn with.
pub(crate) fn arranged(diagram: &Diagram) -> Arranged {
    let groups = diagram
        .groups
        .iter()
        .map(|g| crate::columnlayout::Group { column: g.column });
    let cards: Vec<usize> = diagram.cards.iter().map(|c| c.group as usize).collect();
    let lines = diagram
        .lines
        .iter()
        .map(|l| (l.from as usize, l.to as usize));
    crate::columnlayout::arrange(
        &groups.collect::<Vec<_>>(),
        &cards,
        &lines.collect::<Vec<_>>(),
    )
}

struct Cards<'a> {
    diagram: &'a Diagram,
    arranged: &'a Arranged,
    open: Box<dyn Fn(usize) -> Message + 'a>,
}

/// Where the columns stand across the ground.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Across {
    /// The first column's left edge, how wide a card is, and from one
    /// column's left edge to the next's.
    first: f32,
    card: f32,
    step: f32,
}

impl Across {
    fn of(columns: usize, beside: bool, width: f32) -> Across {
        let room = width - 2.0 * MARGIN - if beside { BESIDE } else { 0.0 };
        let columns = columns.max(1) as f32;
        let gaps = columns - 1.0;
        let card = (room / (columns + APART * gaps)).clamp(NARROWEST, WIDEST);
        let gap = match gaps > 0.0 {
            true => ((room - card * columns) / gaps).clamp(16.0, FARTHEST),
            false => 0.0,
        };
        let taken = card * columns + gap * gaps;
        Across {
            first: MARGIN + ((room - taken) / 2.0).max(0.0),
            card,
            step: card + gap,
        }
    }

    fn left(self, column: usize) -> f32 {
        self.first + column as f32 * self.step
    }

    fn gap(self) -> f32 {
        self.step - self.card
    }
}

/// A curve of a line: its ends, and between them what it is bent toward.
type Curve = [Point; 4];

/// What was picked, and what was said under the pointer as it was last drawn.
#[derive(Default)]
pub(super) struct State {
    /// The card picked, or that none is; before any click, the one the
    /// diagram is about.
    picked: Option<Option<usize>>,
    said: Option<(usize, String)>,
}

impl Cards<'_> {
    /// The colour of the group `group`: its icon's, so that one thing is
    /// one colour on every page; with none, the accent.
    fn color(&self, group: u32) -> Color {
        let group = self.diagram.groups.get(group as usize);
        let icon = group.and_then(|g| g.icon.as_deref());
        icon.map_or(theme::accent(), super::plugins::icon_ink)
    }

    fn across(&self, width: f32) -> Across {
        let last = self.arranged.columns.saturating_sub(1);
        let beside = |way: &Way| matches!(way, Way::Beside { column, .. } if *column == last);
        Across::of(
            self.arranged.columns,
            self.arranged.ways.iter().any(beside),
            width,
        )
    }

    fn rect(&self, across: Across, card: usize) -> Rectangle {
        let (column, middle) = self.arranged.cards[card];
        Rectangle::new(
            Point::new(across.left(column), MARGIN + middle - CARD / 2.0),
            Size::new(across.card, CARD),
        )
    }

    fn under(&self, bounds: Rectangle, cursor: Cursor) -> Option<usize> {
        let at = cursor.position_in(bounds)?;
        let across = self.across(bounds.width);
        (0..self.diagram.cards.len()).find(|card| self.rect(across, *card).contains(at))
    }

    /// The card picked, where there is still one of that place.
    fn picked(&self, state: &State) -> Option<usize> {
        let about = self.diagram.about.map(|card| card as usize);
        let picked = state.picked.unwrap_or(about);
        picked.filter(|card| *card < self.diagram.cards.len())
    }

    /// What is joined to `card` by way of the lines' ends `near` and `far`:
    /// all it uses in turn, or all that uses it.
    fn reached(&self, card: usize, forth: bool) -> BTreeSet<usize> {
        let mut found = BTreeSet::from([card]);
        let mut left = vec![card];
        while let Some(at) = left.pop() {
            for line in &self.diagram.lines {
                let (near, far) = match forth {
                    true => (line.from as usize, line.to as usize),
                    false => (line.to as usize, line.from as usize),
                };
                if near == at && found.insert(far) {
                    left.push(far);
                }
            }
        }
        found
    }

    /// The curves of line `n`, from its left end on.
    fn curves(&self, across: Across, n: usize) -> Vec<Curve> {
        match &self.arranged.ways[n] {
            Way::Across { first, at, .. } => {
                let mut out = Vec::new();
                for (part, pair) in at.windows(2).enumerate() {
                    let start =
                        Point::new(across.left(first + part) + across.card, MARGIN + pair[0]);
                    let end = Point::new(across.left(first + part + 1), MARGIN + pair[1]);
                    let bend = across.gap() * 0.5;
                    out.push([
                        start,
                        Point::new(start.x + bend, start.y),
                        Point::new(end.x - bend, end.y),
                        end,
                    ]);
                    // Past the cards of the column it goes by.
                    if part + 2 < at.len() {
                        let by = Point::new(end.x + across.card, end.y);
                        out.push([end, end, by, by]);
                    }
                }
                out
            }
            Way::Beside { column, from, to } => {
                let x = across.left(*column) + across.card;
                let out = x + 1.3 * BESIDE.min(12.0 + (from - to).abs() * 0.12);
                let (from, to) = (MARGIN + from, MARGIN + to);
                vec![[
                    Point::new(x, from),
                    Point::new(out, from),
                    Point::new(out, to),
                    Point::new(x, to),
                ]]
            }
        }
    }

    /// The lines that lead from `card` and to it, by way of others too.
    fn lit(&self, card: usize) -> Vec<usize> {
        let sides = [self.reached(card, true), self.reached(card, false)];
        let lines = self.diagram.lines.iter().enumerate();
        lines
            .filter(|(_, line)| {
                let ends = [line.from as usize, line.to as usize];
                sides
                    .iter()
                    .any(|side| ends.iter().all(|card| side.contains(card)))
            })
            .map(|(n, _)| n)
            .collect()
    }

    fn draw_lines(&self, frame: &mut Frame, across: Across, picked: Option<usize>) {
        // In the colour of what uses the other, so that a line is followed
        // to it.
        let own = |n: usize| {
            let from = self.diagram.lines[n].from as usize;
            self.color(self.diagram.cards[from].group)
        };
        let faint = |strength: f32| move |n: usize| theme::with_alpha(own(n), strength);
        let lines = 0..self.diagram.lines.len();
        match picked {
            None => self.stroke(frame, across, lines, &faint(0.55), 1.3),
            Some(card) => {
                let near = self.lit(card);
                let away: Vec<usize> = lines.filter(|n| !near.contains(n)).collect();
                self.stroke(frame, across, away, &faint(0.16), 1.3);
                self.stroke(
                    frame,
                    across,
                    near.iter().copied(),
                    &|_| theme::accent(),
                    1.8,
                );
            }
        }
    }

    /// Where line `n` meets its two cards.
    fn ends(&self, across: Across, n: usize) -> Vec<Point> {
        let curves = self.curves(across, n);
        let first = curves.first().map(|curve| curve[0]);
        first
            .into_iter()
            .chain(curves.last().map(|curve| curve[3]))
            .collect()
    }

    /// Draw `lines`, what two of them share once: drawn twice, it was twice
    /// as strong.
    fn stroke(
        &self,
        frame: &mut Frame,
        across: Across,
        lines: impl IntoIterator<Item = usize>,
        ink: &dyn Fn(usize) -> Color,
        width: f32,
    ) {
        let mut drawn = BTreeSet::new();
        for n in lines {
            for [start, a, b, end] in self.curves(across, n) {
                if !drawn.insert([start.x, start.y, end.x, end.y].map(f32::to_bits)) {
                    continue;
                }
                let path = Path::new(|p| {
                    p.move_to(start);
                    p.bezier_curve_to(a, b, end);
                });
                let pen = Stroke::default().with_width(width);
                frame.stroke(&path, pen.with_color(ink(n)));
            }
        }
    }

    fn draw_card(&self, frame: &mut Frame, r: Rectangle, card: &DiagramCard, look: Look) {
        let faded = |c: Color| match look {
            Look::Away => theme::with_alpha(c, c.a * 0.38),
            _ => c,
        };
        let shape = |r: Rectangle, radius: f32| {
            Path::rounded_rectangle(r.position(), r.size(), radius.into())
        };
        let body = shape(r, RADIUS);
        // Lifted off the ground a little; the one picked, ringed.
        match look {
            Look::Picked => {
                let ring = shape(r.expand(4.0), RADIUS + 4.0);
                frame.fill(&ring, theme::with_alpha(theme::accent(), 0.18));
            }
            _ => {
                let below = Rectangle::new(Point::new(r.x, r.y + 1.5), r.size());
                let shade = if theme::is_light() { 0.05 } else { 0.25 };
                frame.fill(&shape(below, RADIUS), faded(theme::scrim(shade)));
            }
        }
        // What passes under it stays under it, faded or not.
        frame.fill(&body, ground());
        frame.fill(&body, faded(theme::raised()));
        let (border, width) = match look {
            Look::Picked => (theme::accent(), 1.6),
            _ => (theme::border(), 1.0),
        };
        let pen = Stroke::default().with_width(width);
        frame.stroke(&body, pen.with_color(faded(border)));

        let mut left = r.x + PAD;
        let group = self.diagram.groups.get(card.group as usize);
        if let Some(icon) = group.and_then(|g| g.icon.as_deref()) {
            let own = self.color(card.group);
            let at = Point::new(r.x + TILE_PAD, r.y + TILE_PAD);
            let tile = shape(Rectangle::new(at, Size::new(TILE, TILE)), 7.0);
            frame.fill(&tile, faded(theme::tint(own)));
            let inset = (TILE - ICON) / 2.0;
            draw_icon(frame, icon, faded(own), at.x + inset, r.center_y());
            left = at.x + TILE + 9.0;
        }
        let mut right = r.x + r.width - PAD;
        if let (Some(icon), true) = (&card.tag_icon, self.room_for_tag(r)) {
            right -= ICON;
            let ink = card.level.map_or(theme::dim(), super::plugins::level_ink);
            draw_icon(frame, icon, faded(ink), right, r.center_y());
            right -= 6.0;
        }
        let font = crate::fonts::UI_MEDIUM;
        frame.fill_text(Text {
            content: fit(&card.title, ts::BASE, font, right - left),
            position: Point::new(left, r.center_y()),
            color: faded(theme::fg()),
            size: Pixels(ts::BASE),
            font,
            align_y: iced::alignment::Vertical::Center,
            ..Text::default()
        });
    }

    /// Whether a card has room for the icon at its end beside its name.
    fn room_for_tag(&self, r: Rectangle) -> bool {
        r.width >= 130.0
    }

    /// What each line of the picked card's own says is done, and where:
    /// beside the card it goes to or comes from, level with where the line
    /// leaves it. There the lines are as far apart as the cards, where at
    /// the picked one they all meet; and a long label set along its line
    /// would be carried to where the lines close in on each other. One
    /// that would still lie over another is left out.
    fn labels(&self, across: Across, picked: usize) -> Vec<(Rectangle, String)> {
        const FROM_CARD: f32 = 8.0;
        let most = across.gap() - 14.0;
        let mut out: Vec<(Rectangle, String)> = Vec::new();
        for (n, line) in self.diagram.lines.iter().enumerate() {
            let other = match [line.from as usize, line.to as usize] {
                [from, to] if from == picked => to,
                [from, to] if to == picked => from,
                _ => continue,
            };
            let own = self.rect(across, picked);
            if line.label.is_empty() || own.x == self.rect(across, other).x {
                continue;
            }
            let size = ts::CAPTION;
            let font = crate::fonts::UI_MEDIUM;
            let words = fit(&line.label, size, font, most);
            if most < 20.0 || words.chars().count() < 3 {
                continue;
            }
            let wide = super::steady::width_of(&words, size, font) + 8.0;
            let curves = self.curves(across, n);
            // Where the line leaves that card, and toward which side.
            let before = self.rect(across, other).x < own.x;
            let Some(end) = (match before {
                true => curves.first().map(|curve| curve[0]),
                false => curves.last().map(|curve| curve[3]),
            }) else {
                continue;
            };
            let left = match before {
                true => end.x + FROM_CARD,
                false => end.x - FROM_CARD - wide,
            };
            let r = Rectangle::new(Point::new(left, end.y - 8.0), Size::new(wide, 16.0));
            if out.iter().all(|(placed, _)| !placed.intersects(&r)) {
                out.push((r, words));
            }
        }
        out
    }

    fn draw_labels(&self, frame: &mut Frame, across: Across, picked: usize) {
        for (r, words) in self.labels(across, picked) {
            let behind = Path::rounded_rectangle(r.position(), r.size(), 5.0.into());
            frame.fill(&behind, ground());
            frame.fill_text(Text {
                content: words,
                position: r.center(),
                color: theme::fg_muted(),
                size: Pixels(ts::CAPTION),
                font: crate::fonts::UI_MEDIUM,
                align_x: iced::alignment::Horizontal::Center.into(),
                align_y: iced::alignment::Vertical::Center,
                ..Text::default()
            });
        }
    }

    /// What the card under the pointer `at` has no room to say: what the
    /// icon at its end is for, on that, and else its name where it is cut.
    fn tip(&self, across: Across, card: usize, at: Point) -> Option<(Rectangle, String)> {
        let r = self.rect(across, card);
        let card = &self.diagram.cards[card];
        let tagged = card.tag_icon.is_some() && self.room_for_tag(r);
        let group = self.diagram.groups.get(card.group as usize);
        let icon = group.is_some_and(|g| g.icon.is_some());
        let left = if icon { TILE_PAD + TILE + 9.0 } else { PAD };
        let room = r.width - left - PAD - if tagged { ICON + 6.0 } else { 0.0 };
        let font = crate::fonts::UI_MEDIUM;
        let cut = super::steady::width_of(&card.title, ts::BASE, font) > room;
        let icon_at = r.x + r.width - PAD - ICON;
        match &card.tag {
            Some(tag) if tagged && at.x >= icon_at - 6.0 => {
                let beside = Rectangle::new(Point::new(icon_at, r.y), Size::new(ICON, r.height));
                Some((beside, tag.clone()))
            }
            _ => cut.then(|| (r, card.title.clone())),
        }
    }
}

/// How a card is drawn: as it is, as the one picked, or stepped back from
/// what is picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    Plain,
    Picked,
    Away,
}

fn draw_icon(frame: &mut Frame, name: &str, color: Color, left: f32, middle: f32) {
    let at = Rectangle::new(Point::new(left, middle - ICON / 2.0), Size::new(ICON, ICON));
    // A mark is drawn in a colour with no alpha: what is faded is itself.
    let whole = theme::with_alpha(color, 1.0);
    let mark = crate::glyph::handle(super::plugins::plugin_icon(name), whole);
    let mark = iced::advanced::svg::Svg::new(mark).opacity(color.a);
    frame.draw_svg(at, mark);
}

impl canvas::Program<Message> for Cards<'_> {
    type State = State;

    fn update(
        &self,
        state: &mut State,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Option<Action<Message>> {
        let under = self.under(bounds, cursor);
        let pressed = canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
        if *event == pressed && cursor.is_over(bounds) {
            let picked = self.picked(state);
            let card = under.and_then(|card| self.diagram.cards.get(card));
            let goes = card.is_some_and(goes);
            if under.is_some() && under == picked && goes {
                let open = (self.open)(under.unwrap_or_default());
                return Some(Action::publish(open).and_capture());
            }
            // Picked; or, with nothing to go to or none under the pointer,
            // no longer.
            let now = under.filter(|_| under != picked);
            state.picked = Some(now);
            return (picked != now).then(|| Action::request_redraw().and_capture());
        }
        let at = cursor.position_in(bounds);
        let tip = under.zip(at).and_then(|(card, at)| {
            self.tip(self.across(bounds.width), card, at)
                .map(|(_, words)| (card, words))
        });
        let changed = state.said != tip;
        state.said = tip;
        changed.then(Action::request_redraw)
    }

    fn draw(
        &self,
        state: &State,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let across = self.across(bounds.width);
        let picked = self.picked(state);
        let ground = Path::rounded_rectangle(
            Point::new(0.5, 0.5),
            Size::new(bounds.width - 1.0, bounds.height - 1.0),
            GROUND_RADIUS.into(),
        );
        frame.fill(&ground, self::ground());
        let pen = Stroke::default().with_width(1.0);
        frame.stroke(&ground, pen.with_color(theme::hairline()));
        self.draw_lines(&mut frame, across, picked);
        for (group, column, middle) in &self.arranged.heads {
            let title = &self.diagram.groups[*group].title;
            frame.fill_text(Text {
                content: fit(title, ts::SMALL, crate::fonts::UI_MEDIUM, across.step - 8.0),
                // Nearer its first card than the middle of its room.
                position: Point::new(
                    across.left(*column) + 1.0,
                    MARGIN + middle + HEAD / 2.0 - 15.0,
                ),
                color: theme::dim(),
                size: Pixels(ts::SMALL),
                font: crate::fonts::UI_MEDIUM,
                align_y: iced::alignment::Vertical::Center,
                ..Text::default()
            });
        }
        let near = picked.map(|card| {
            let mut near = self.reached(card, true);
            near.extend(self.reached(card, false));
            near
        });
        for (n, card) in self.diagram.cards.iter().enumerate() {
            let look = match &near {
                _ if picked == Some(n) => Look::Picked,
                Some(near) if !near.contains(&n) => Look::Away,
                _ => Look::Plain,
            };
            self.draw_card(&mut frame, self.rect(across, n), card, look);
        }
        // Jump mode's codes: on each card that goes somewhere, what a
        // press of it, picked, sends.
        if super::jump::spotting() {
            for (n, card) in self.diagram.cards.iter().enumerate() {
                let r = self.rect(across, n);
                if goes(card) && r.width >= 8.0 && r.height >= 8.0 {
                    let place = r + iced::Vector::new(bounds.x, bounds.y);
                    super::jump::spot(place, bounds, (self.open)(n));
                }
            }
        }
        if let Some(card) = picked {
            self.draw_labels(&mut frame, across, card);
            // Over the cards' edges, which they are on.
            for end in self
                .lit(card)
                .into_iter()
                .flat_map(|n| self.ends(across, n))
            {
                frame.fill(&Path::circle(end, 2.8), theme::accent());
            }
        }
        let mut layers = vec![frame.into_geometry()];
        let over = self.under(bounds, cursor).zip(cursor.position_in(bounds));
        if let Some((card, words)) = over.and_then(|(card, at)| self.tip(across, card, at)) {
            let mut over = Frame::new(renderer, bounds.size());
            draw_tip(&mut over, bounds.size(), card, words);
            layers.push(over.into_geometry());
        }
        layers
    }

    fn mouse_interaction(
        &self,
        _state: &State,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> mouse::Interaction {
        match self.under(bounds, cursor) {
            Some(_) => mouse::Interaction::Pointer,
            None => mouse::Interaction::default(),
        }
    }
}

/// `words` in a box over the card `card`, or under it where there is no
/// room over it.
pub(super) fn draw_tip(frame: &mut Frame, size: Size, card: Rectangle, words: String) {
    let wide = super::steady::width_of(&words, ts::SMALL, crate::fonts::UI) + 16.0;
    let tall = 24.0;
    let y = match card.y - tall - 6.0 >= 0.0 {
        true => card.y - tall - 6.0,
        false => card.y + card.height + 6.0,
    };
    let x = (card.center_x() - wide / 2.0).clamp(0.0, (size.width - wide).max(0.0));
    let body = Path::rounded_rectangle(Point::new(x, y), Size::new(wide, tall), 6.0.into());
    frame.fill(&body, theme::raised());
    frame.stroke(
        &body,
        Stroke::default()
            .with_width(1.0)
            .with_color(theme::border()),
    );
    frame.fill_text(Text {
        content: words,
        position: Point::new(x + 8.0, y + tall / 2.0),
        color: theme::fg(),
        size: Pixels(ts::SMALL),
        font: crate::fonts::UI,
        align_y: iced::alignment::Vertical::Center,
        ..Text::default()
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use clew_plugin::runtime::{DiagramGroup, DiagramLine, Location};
    use iced::widget::canvas::Program;

    /// Two pages that use a function and a table, the function the table
    /// too; each opens its own file but the last, which opens nothing.
    fn drawn(about: Option<u32>) -> Diagram {
        let group = |title: &str, column| DiagramGroup {
            title: title.into(),
            icon: Some("code".into()),
            column,
        };
        let card = |title: &str, group, opens: bool| DiagramCard {
            title: title.into(),
            group,
            at: opens.then(|| Location {
                path: format!("{title}.ts"),
                line: 1,
            }),
            tag: Some("Anyone".into()),
            tag_icon: Some("globe".into()),
            level: None,
            action: None,
        };
        let line = |from, to, label: &str| DiagramLine {
            from,
            to,
            label: label.into(),
        };
        Diagram {
            groups: vec![group("Code", 0), group("Functions", 1), group("Tables", 2)],
            cards: vec![
                card("home", 0, true),
                card("team", 0, true),
                card("send", 1, true),
                card("invoices", 2, true),
                card("teams", 2, false),
            ],
            lines: vec![
                line(0, 2, ""),
                line(2, 3, "Read"),
                line(1, 4, "Read"),
                line(0, 3, "Insert"),
            ],
            about,
        }
    }

    const BOUNDS: Rectangle = Rectangle {
        x: 40.0,
        y: 100.0,
        width: 900.0,
        height: 400.0,
    };

    /// What a press of the left button over `card` (or over none) sends,
    /// and the card picked after it.
    fn press(cards: &Cards<'_>, state: &mut State, card: Option<usize>) -> (bool, Option<usize>) {
        let at = match card {
            Some(card) => cards.rect(cards.across(BOUNDS.width), card).center(),
            None => Point::new(BOUNDS.width - 1.0, BOUNDS.height - 1.0),
        };
        let cursor = Cursor::Available(Point::new(BOUNDS.x + at.x, BOUNDS.y + at.y));
        let down = canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
        let sent = cards
            .update(state, &down, BOUNDS, cursor)
            .is_some_and(|action| action.into_inner().0.is_some());
        (sent, cards.picked(state))
    }

    /// The first press picks a card, the next on it opens what it is; one
    /// that opens nothing is let go of again, as any is by a press beside
    /// the cards.
    #[test]
    fn a_press_picks_a_card_and_the_next_opens_it() {
        let diagram = drawn(None);
        let arranged = arranged(&diagram);
        let cards = Cards {
            diagram: &diagram,
            arranged: &arranged,
            open: Box::new(|_| Message::Noop),
        };
        let mut state = State::default();
        assert_eq!(cards.picked(&state), None);
        assert_eq!(press(&cards, &mut state, Some(2)), (false, Some(2)));
        assert_eq!(press(&cards, &mut state, Some(2)), (true, Some(2)));
        assert_eq!(press(&cards, &mut state, Some(4)), (false, Some(4)));
        assert_eq!(press(&cards, &mut state, Some(4)), (false, None));
        assert_eq!(press(&cards, &mut state, Some(0)), (false, Some(0)));
        assert_eq!(press(&cards, &mut state, None), (false, None));
    }

    /// The page's own card is picked to begin with, until a press says
    /// otherwise; a card that is no longer there is not.
    #[test]
    fn the_card_a_page_is_about_is_picked_to_begin_with() {
        let mut diagram = drawn(Some(3));
        let arranged = arranged(&diagram);
        {
            let cards = Cards {
                diagram: &diagram,
                arranged: &arranged,
                open: Box::new(|_| Message::Noop),
            };
            let mut state = State::default();
            assert_eq!(cards.picked(&state), Some(3));
            assert_eq!(press(&cards, &mut state, None), (false, None));
            let gone = State {
                picked: Some(Some(12)),
                said: None,
            };
            assert_eq!(cards.picked(&gone), None);
        }
        diagram.about = Some(40);
        let cards = Cards {
            diagram: &diagram,
            arranged: &arranged,
            open: Box::new(|_| Message::Noop),
        };
        assert_eq!(cards.picked(&State::default()), None);
    }

    /// On the icon at a card's end its tip says what that is for; on the
    /// rest of the card, its name, and only where it is cut.
    #[test]
    fn a_tip_says_only_what_the_card_has_no_room_for() {
        let mut diagram = drawn(None);
        diagram.cards[1].title =
            "a name far longer than its card has room for, at any width".into();
        let arranged = arranged(&diagram);
        let cards = Cards {
            diagram: &diagram,
            arranged: &arranged,
            open: Box::new(|_| Message::Noop),
        };
        let across = cards.across(BOUNDS.width);
        let said = |card: usize, right: bool| {
            let r = cards.rect(across, card);
            let x = if right {
                r.x + r.width - PAD - 4.0
            } else {
                r.x + 20.0
            };
            cards
                .tip(across, card, Point::new(x, r.center_y()))
                .map(|(_, words)| words)
        };
        assert_eq!(said(0, false), None);
        assert_eq!(said(0, true).as_deref(), Some("Anyone"));
        assert_eq!(said(1, false), Some(diagram.cards[1].title.clone()));
        assert_eq!(said(1, true).as_deref(), Some("Anyone"));
    }

    /// What a card is joined to is what it uses in turn and what uses it,
    /// not what else those use.
    #[test]
    fn a_picked_card_keeps_what_leads_to_it_and_from_it() {
        let diagram = drawn(None);
        let arranged = arranged(&diagram);
        let cards = Cards {
            diagram: &diagram,
            arranged: &arranged,
            open: Box::new(|_| Message::Noop),
        };
        assert_eq!(cards.reached(0, true), BTreeSet::from([0, 2, 3]));
        assert_eq!(cards.reached(3, false), BTreeSet::from([0, 2, 3]));
        assert_eq!(cards.reached(4, false), BTreeSet::from([1, 4]));
        assert_eq!(cards.reached(2, true), BTreeSet::from([2, 3]));
    }

    /// A card that fourteen others use, each by arguments of its own, some
    /// long: the others in the first column, it in the second.
    fn used_by_many() -> Diagram {
        let group = |title: &str, column| DiagramGroup {
            title: title.into(),
            icon: Some("globe".into()),
            column,
        };
        let card = |title: String, group| DiagramCard {
            title,
            group,
            at: None,
            tag: None,
            tag_icon: None,
            level: None,
            action: None,
        };
        let says = [
            "vpc_id",
            "ipv6_cidr_block, vpc_id",
            "default_route_table_id",
            "vpc_id",
            "vpc_id",
            "default_network_acl_id",
            "name",
        ];
        let mut cards: Vec<DiagramCard> = (0..14).map(|n| card(format!("user {n}"), 0)).collect();
        cards.push(card("this".into(), 1));
        Diagram {
            groups: vec![group("Network", 0), group("VPC", 1)],
            lines: (0..14)
                .map(|n| DiagramLine {
                    from: n,
                    to: 14,
                    label: says[n as usize % says.len()].into(),
                })
                .collect(),
            cards,
            about: Some(14),
        }
    }

    /// What the lines of a picked card say is read where many meet it: no
    /// label over another, each in the room between the columns and level
    /// with the card its line leaves.
    #[test]
    fn the_labels_of_a_picked_card_keep_clear_of_each_other() {
        let diagram = used_by_many();
        let arranged = arranged(&diagram);
        let cards = Cards {
            diagram: &diagram,
            arranged: &arranged,
            open: Box::new(|_| Message::Noop),
        };
        for width in [700.0, 900.0, 1400.0] {
            let across = cards.across(width);
            let labels = cards.labels(across, 14);
            assert_eq!(labels.len(), 14, "one for each line, at {width}");
            let own = cards.rect(across, 14);
            for (n, (r, words)) in labels.iter().enumerate() {
                let user = cards.rect(across, n);
                assert!(
                    r.x >= user.x + user.width && r.x + r.width <= own.x,
                    "{words} between the columns at {width}: {r:?}"
                );
                assert!(
                    (r.center_y() - user.center_y()).abs() < 0.5,
                    "{words} level with its card at {width}: {r:?} {user:?}"
                );
                for (other, _) in &labels[..n] {
                    assert!(!r.intersects(other), "{words} over another at {width}");
                }
            }
        }
        // From the other side: what the picked card uses says it at its
        // own end too.
        let mut turned = used_by_many();
        for line in &mut turned.lines {
            (line.from, line.to) = (line.to, line.from);
        }
        turned.groups[0].column = 1;
        turned.groups[1].column = 0;
        let arranged = self::arranged(&turned);
        let cards = Cards {
            diagram: &turned,
            arranged: &arranged,
            open: Box::new(|_| Message::Noop),
        };
        let across = cards.across(900.0);
        let labels = cards.labels(across, 14);
        assert_eq!(labels.len(), 14);
        let own = cards.rect(across, 14);
        for (n, (r, words)) in labels.iter().enumerate() {
            let used = cards.rect(across, n);
            assert!(
                r.x >= own.x + own.width && r.x + r.width <= used.x,
                "{words}: {r:?}"
            );
            assert!((r.center_y() - used.center_y()).abs() < 0.5, "{words}");
            for (other, _) in &labels[..n] {
                assert!(!r.intersects(other), "{words} over another");
            }
        }
    }

    /// The cards keep their size and stand in the middle of a wide ground,
    /// within its margins; on a narrow one they give way, not each other's
    /// room.
    #[test]
    fn the_cards_stand_in_the_middle_of_the_ground() {
        for columns in 1..=5 {
            for width in [640.0, 900.0, 1600.0] {
                for beside in [false, true] {
                    let across = Across::of(columns, beside, width);
                    let side = if beside { BESIDE } else { 0.0 };
                    let (left, right) = (across.first, across.left(columns - 1) + across.card);
                    let free = width - side - right;
                    assert!(
                        (left - free).abs() < 0.1,
                        "{columns} in {width}: {left} {free}"
                    );
                    assert!(left >= MARGIN - 0.1 && across.card <= WIDEST);
                    assert!(columns == 1 || across.gap() >= 16.0);
                }
            }
        }
        // With no room for them, they keep the least they can be read at.
        assert_eq!(Across::of(5, false, 200.0).card, NARROWEST);
    }
}
