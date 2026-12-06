//! A walkthrough drawn as the graph it is: a row for each stop, in the
//! order it is read, and the ways between the stops in lanes beside the
//! rows — the main way in the first lane, a way that forks off in the next
//! from where it leaves to where it joins again, as a history's branches
//! are drawn (`walkthrough::lanes`). A solid line where a stop calls the
//! next, a dotted one where the next is read on to. A row is pressed to
//! walk to its stop, in the Walkthroughs tab where it is drawn.
//!
//! Every walkthrough is drawn so: a tour that is a path is one rail of
//! dots, and a reading guide its tree, each step a lane in from the one it
//! is read from. A path's stops were numbered rows ("1", "2", "3", a tick
//! where one was walked) and a guide's a list of marks, beside a graph of
//! dots for the one that forks: three looks for one thing.

use iced::widget::canvas::{self, Frame, LineDash, Path as Shape, Stroke, Text};
use iced::{Color, Point, Rectangle, Size};

use super::*;
use crate::walkthrough::{self, Walkthrough};

/// A stop's row of one line of words.
const ROW_H: f32 = 28.0;
/// What a second line of its words adds to it.
const LINE_H: f32 = 17.0;
/// Where the dot is down a row: on its first line.
const DOT_Y: f32 = 14.0;
const LANE_W: f32 = 13.0;
/// How far in the first lane is.
const FIRST_LANE: f32 = 22.0;
/// From a stop's dot to its words, and from its words to the graph's edge.
const WORDS_GAP: f32 = 14.0;
const WORDS_END: f32 = 8.0;
/// A stop's dot, and how far from its middle a way to it stops.
pub(crate) const DOT_R: f32 = 3.5;
pub(crate) const DOT_CLEAR: f32 = 5.0;
/// How far above a stop a way starts to turn into its lane.
pub(crate) const BEND: f32 = ROW_H * 0.4;
/// The pen's width for a way, and for a dot's ring.
pub(crate) const RAIL_W: f32 = 1.5;

/// The colour of the ways between stops: quieter than the dots they join.
pub(crate) fn rail_color() -> Color {
    theme::with_alpha(theme::fg_muted(), 0.55)
}

/// The deepest lane a reading guide's step is drawn in: one written
/// deeper than its tree goes keeps room for its words.
const TREE_LANES: usize = 6;

/// The graph of `tour`; `current`, the stop being walked.
pub(crate) struct WalkGraph<'a> {
    pub tour: &'a Walkthrough,
    pub current: Option<usize>,
}

/// A stop's row as laid out.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Row {
    /// Where its top is down the graph, and how tall it is.
    pub top: f32,
    pub height: f32,
    /// Where its dot's middle is across, and where its words start.
    pub dot_x: f32,
    pub words_x: f32,
    /// Its words, a line each: one, or two where they run past the first.
    pub lines: Vec<String>,
}

/// The graph of a walkthrough laid out for a width ([`laid`]).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Laid {
    pub rows: Vec<Row>,
    /// The ways between its stops, and across, the lane each runs down.
    ways: Vec<walkthrough::Link>,
    runs: Vec<f32>,
}

impl Laid {
    /// How tall the graph is.
    pub(crate) fn height(&self) -> f32 {
        self.rows.last().map_or(0.0, |row| row.top + row.height)
    }

    /// The row `y` down the graph is in.
    fn row_at(&self, y: f32) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| y >= row.top && y < row.top + row.height)
    }

    fn dot(&self, i: usize) -> Point {
        Point::new(self.rows[i].dot_x, self.rows[i].top + DOT_Y)
    }
}

fn lane_x(lane: usize) -> f32 {
    FIRST_LANE + lane as f32 * LANE_W
}

/// `tour`'s graph laid out `width` wide: each stop's row, its dot in its
/// lane and its words whole — on a second line where they run past the
/// first, and cut only past that. Cut at one line, a stop of five words
/// said three of them and an ellipsis in a sidebar as wide as it opens.
pub(crate) fn laid(tour: &Walkthrough, width: f32) -> Laid {
    let n = tour.steps.len();
    let ways = walkthrough::edges(tour);
    let tree = walkthrough::is_guide(tour);
    let lanes = if tree {
        // A tree: each step a lane in from the one it is read from, and
        // its way down that one's lane — a trunk, a branch off it to each
        // step read from there. No row between the two is in that lane:
        // each is deeper than the one they are read from.
        let stop: Vec<usize> = tour
            .steps
            .iter()
            .map(|step| step.depth.min(TREE_LANES))
            .collect();
        let way = ways.iter().map(|way| stop[way.from]).collect();
        let count = stop.iter().copied().max().map_or(1, |deepest| deepest + 1);
        walkthrough::Lanes { stop, way, count }
    } else {
        walkthrough::lanes(n, &ways)
    };
    let ui = crate::fonts::UI;
    let after_lanes = lane_x(lanes.count.saturating_sub(1)) + WORDS_GAP;
    let mut rows = Vec::with_capacity(n);
    let mut top = 0.0;
    for (i, step) in tour.steps.iter().enumerate() {
        let dot_x = lane_x(lanes.stop[i]);
        // A tree's words go in with its dots, as a tree's are read; a
        // graph's stand in one column past its lanes.
        let words_x = if tree { dot_x + WORDS_GAP } else { after_lanes };
        let room = (width - words_x - WORDS_END).max(0.0);
        let title = super::sidebar::step_title(step);
        // A way's condition beside the stop it leads to only where both
        // fit a line whole: cut, it says nothing (the stop before it lists
        // the ways on).
        let when: Option<&str> = {
            let into: Vec<&walkthrough::Link> = ways.iter().filter(|w| w.to == i).collect();
            match into.as_slice() {
                [one] => one.when.as_deref(),
                _ => None,
            }
        };
        let lines = match when.map(|when| format!("{title} ({when})")) {
            Some(both) if super::steady::width_of(&both, ts::BODY, ui) <= room => vec![both],
            _ => wrapped(&title, ts::BODY, ui, room),
        };
        let height = ROW_H + LINE_H * lines.len().saturating_sub(1) as f32;
        rows.push(Row {
            top,
            height,
            dot_x,
            words_x,
            lines,
        });
        top += height;
    }
    let runs = lanes.way.iter().map(|&lane| lane_x(lane)).collect();
    Laid { rows, ways, runs }
}

/// The graph of `tour`, as wide as it is given and as tall as its rows
/// are at that width.
pub(crate) fn walk_graph(tour: &Walkthrough, current: Option<usize>) -> Element<'_, Message> {
    // Each stop's row is said by the name it shows, as a list's rows are:
    // drawn, not built of buttons, it offered a voice none of them.
    if super::heard::gathering() {
        for (i, step) in tour.steps.iter().enumerate() {
            drop(super::heard::row(
                || super::sidebar::step_title(step),
                pick(tour, i),
            ));
        }
    }
    super::layered::Layered::fitted(WalkGraph { tour, current })
        .width(Fill)
        .into()
}

impl super::layered::Fitted for WalkGraph<'_> {
    fn height_for(&self, width: f32) -> f32 {
        laid(self.tour, width).height()
    }
}

#[derive(Debug, Default)]
pub(crate) struct WalkGraphState {
    hover: Option<usize>,
}

/// What pressing row `i` of `tour`'s graph says: walk to its stop.
fn pick(tour: &Walkthrough, i: usize) -> Message {
    Message::Walk(WalkMsg::Goto {
        scope: tour.scope.clone(),
        step: i,
    })
}

/// `text` cut to `max` wide, an ellipsis where it was cut.
fn fit(text: &str, size: f32, font: iced::Font, max: f32) -> String {
    if max <= 0.0 {
        return String::new();
    }
    if super::steady::width_of(text, size, font) <= max {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let candidate: String = chars[..mid].iter().collect::<String>() + "…";
        if super::steady::width_of(&candidate, size, font) <= max {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect::<String>() + "…"
}

/// `text` on the lines it takes `max` wide, two at most: broken after a
/// word — or, where no word ends in the first line's room (a title with
/// no spaces in it), after the last letter that fits — and the second
/// line cut where it runs on ([`fit`]).
fn wrapped(text: &str, size: f32, font: iced::Font, max: f32) -> Vec<String> {
    let fits = |words: &str| super::steady::width_of(words, size, font) <= max;
    if max <= 0.0 || fits(text) {
        return vec![fit(text, size, font, max)];
    }
    // The last space the words before it fit the line at.
    let at_word = text
        .char_indices()
        .filter(|&(_, c)| c == ' ')
        .map(|(at, _)| at)
        .take_while(|&at| fits(&text[..at]))
        .last()
        .filter(|&at| at > 0);
    let (first, rest) = match at_word {
        Some(at) => (&text[..at], text[at..].trim_start()),
        None => {
            let at = text
                .char_indices()
                .map(|(at, c)| at + c.len_utf8())
                .take_while(|&end| fits(&text[..end]))
                .last()
                .unwrap_or(0);
            (&text[..at], &text[at..])
        }
    };
    if first.is_empty() || rest.is_empty() {
        return vec![fit(text, size, font, max)];
    }
    vec![first.to_string(), fit(rest, size, font, max)]
}

fn say(frame: &mut Frame, content: String, at: Point, size: f32, font: iced::Font, color: Color) {
    frame.fill_text(Text {
        content,
        position: at,
        color,
        size: size.into(),
        font,
        align_y: iced::alignment::Vertical::Center,
        ..Text::default()
    });
}

impl canvas::Program<Message> for WalkGraph<'_> {
    type State = WalkGraphState;

    fn update(
        &self,
        state: &mut WalkGraphState,
        event: &iced::Event,
        bounds: Rectangle,
        cursor: iced::advanced::mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        use iced::mouse;
        use iced::widget::canvas::Action;
        let row_at = || {
            let at = cursor.position_in(bounds)?;
            laid(self.tour, bounds.width).row_at(at.y)
        };
        match event {
            iced::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let hover = row_at();
                let changed = hover != state.hover;
                state.hover = hover;
                changed.then(Action::request_redraw)
            }
            iced::Event::Mouse(mouse::Event::CursorLeft) => {
                state.hover.take().is_some().then(Action::request_redraw)
            }
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let i = row_at()?;
                Some(Action::publish(pick(self.tour, i)).and_capture())
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &WalkGraphState,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: iced::advanced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let tour = self.tour;
        let laid = laid(tour, bounds.width);
        let n = laid.rows.len();
        let width = bounds.width;
        // Under the rows: the one pointed at, and the stop being walked —
        // each lit as a whole, from the graph's one edge to the other.
        for (i, wash) in [
            (self.current, theme::with_alpha(theme::accent(), 0.12)),
            (state.hover, theme::with_alpha(theme::fg(), 0.05)),
        ] {
            if let Some(row) = i.and_then(|i| laid.rows.get(i)) {
                frame.fill(
                    &Shape::rounded_rectangle(
                        Point::new(0.0, row.top),
                        Size::new(width, row.height),
                        5.0.into(),
                    ),
                    wash,
                );
            }
        }
        // The ways: out of a stop's lane into the one the way runs down,
        // down it, and into the next stop's.
        let rail = rail_color();
        let bend = BEND;
        for (way, &run) in laid.ways.iter().zip(&laid.runs) {
            let (a, b) = (laid.dot(way.from), laid.dot(way.to));
            let path = Shape::new(|p| {
                p.move_to(Point::new(a.x, a.y + DOT_CLEAR));
                let mut y = a.y + DOT_CLEAR;
                if (run - a.x).abs() > 0.5 {
                    p.bezier_curve_to(
                        Point::new(a.x, a.y + bend * 0.7),
                        Point::new(run, a.y + bend * 0.3),
                        Point::new(run, a.y + bend),
                    );
                    y = a.y + bend;
                }
                if (run - b.x).abs() > 0.5 {
                    let end = (b.y - bend).max(y);
                    p.line_to(Point::new(run, end));
                    p.bezier_curve_to(
                        Point::new(run, b.y - bend * 0.3),
                        Point::new(b.x, b.y - bend * 0.7),
                        Point::new(b.x, b.y - DOT_CLEAR),
                    );
                } else {
                    p.line_to(Point::new(b.x, b.y - DOT_CLEAR));
                }
            });
            let mut pen = Stroke::default().with_width(RAIL_W).with_color(rail);
            if !way.calls {
                pen.line_dash = LineDash {
                    segments: &[2.0, 3.0],
                    offset: 0,
                };
            }
            frame.stroke(&path, pen);
        }
        // The stops: one walked filled, the one being walked in the
        // accent, one not walked yet a ring.
        for i in 0..n {
            let circle = Shape::circle(laid.dot(i), DOT_R);
            let (fill, ring) = if self.current == Some(i) {
                (theme::accent(), theme::accent())
            } else if tour.has_walked(i) {
                (theme::fg_muted(), theme::fg_muted())
            } else {
                (theme::bg(), theme::fg_muted())
            };
            frame.fill(&circle, fill);
            frame.stroke(
                &circle,
                Stroke::default().with_width(RAIL_W).with_color(ring),
            );
        }
        // The words: what happens at each stop, its first line beside its
        // dot.
        let ui = crate::fonts::UI;
        for (i, row) in laid.rows.iter().enumerate() {
            let shown = if self.current == Some(i) {
                theme::fg()
            } else {
                theme::fg_muted()
            };
            for (k, line) in row.lines.iter().enumerate() {
                say(
                    &mut frame,
                    line.clone(),
                    Point::new(row.words_x, row.top + DOT_Y + k as f32 * LINE_H),
                    ts::BODY,
                    ui,
                    shown,
                );
            }
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        state: &WalkGraphState,
        _bounds: Rectangle,
        _cursor: iced::advanced::mouse::Cursor,
    ) -> iced::advanced::mouse::Interaction {
        if state.hover.is_some() {
            iced::advanced::mouse::Interaction::Pointer
        } else {
            iced::advanced::mouse::Interaction::default()
        }
    }
}
