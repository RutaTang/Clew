//! A walkthrough drawn as the graph it is: a row for each stop, in the
//! order it is read, and the ways between the stops in lanes beside the
//! rows — the main way in the first lane, a way that forks off in the next
//! from where it leaves to where it joins again, as a history's branches
//! are drawn (`walkthrough::lanes`). A solid line where a stop calls the
//! next, a dotted one where the next is read on to. A row is pressed to
//! walk to its stop, in the Walkthroughs tab where it is drawn.

use iced::widget::canvas::{self, Frame, LineDash, Path as Shape, Stroke, Text};
use iced::{Color, Point, Rectangle, Size};

use super::*;
use crate::walkthrough::{self, Walkthrough};

/// A stop's row: a line of its words.
const ROW_H: f32 = 28.0;
/// Where the dot is down a row.
const DOT_Y: f32 = 14.0;
const LANE_W: f32 = 13.0;
/// How far in the first lane is.
const FIRST_LANE: f32 = 22.0;

/// The graph of `tour`; `current`, the stop being walked.
pub(crate) struct WalkGraph<'a> {
    pub tour: &'a Walkthrough,
    pub current: Option<usize>,
}

/// How tall the graph of `tour` is.
pub(crate) fn height(tour: &Walkthrough) -> f32 {
    tour.steps.len() as f32 * ROW_H
}

/// The graph of `tour`, as wide as it is given.
pub(crate) fn walk_graph(tour: &Walkthrough, current: Option<usize>) -> Element<'_, Message> {
    super::layered::Layered::new(WalkGraph { tour, current })
        .width(Fill)
        .height(iced::Length::Fixed(height(tour)))
        .into()
}

#[derive(Debug, Default)]
pub(crate) struct WalkGraphState {
    hover: Option<usize>,
}

impl WalkGraph<'_> {
    fn lane_x(&self, lane: usize) -> f32 {
        FIRST_LANE + lane as f32 * LANE_W
    }

    fn row_at(&self, at: Point) -> Option<usize> {
        let i = (at.y / ROW_H).floor();
        (i >= 0.0 && (i as usize) < self.tour.steps.len()).then_some(i as usize)
    }

    /// What pressing row `i` says: walk to its stop.
    fn pick(&self, i: usize) -> Message {
        Message::Walk(WalkMsg::Goto {
            scope: self.tour.scope.clone(),
            step: i,
        })
    }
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
        match event {
            iced::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let hover = cursor.position_in(bounds).and_then(|at| self.row_at(at));
                let changed = hover != state.hover;
                state.hover = hover;
                changed.then(Action::request_redraw)
            }
            iced::Event::Mouse(mouse::Event::CursorLeft) => {
                state.hover.take().is_some().then(Action::request_redraw)
            }
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let i = cursor.position_in(bounds).and_then(|at| self.row_at(at))?;
                Some(Action::publish(self.pick(i)).and_capture())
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
        let n = tour.steps.len();
        let ways = walkthrough::edges(tour);
        let lanes = walkthrough::lanes(n, &ways);
        let row_h = ROW_H;
        let dot = |i: usize| Point::new(self.lane_x(lanes.stop[i]), i as f32 * row_h + DOT_Y);
        let text_x = self.lane_x(lanes.count.saturating_sub(1)) + 14.0;
        let width = bounds.width;
        // Under the rows: the one pointed at, and the stop being walked.
        for (i, wash) in [
            (self.current, theme::with_alpha(theme::accent(), 0.12)),
            (state.hover, theme::with_alpha(theme::fg(), 0.05)),
        ] {
            if let Some(i) = i.filter(|&i| i < n) {
                frame.fill(
                    &Shape::rounded_rectangle(
                        Point::new(0.0, i as f32 * row_h),
                        Size::new(width, row_h),
                        5.0.into(),
                    ),
                    wash,
                );
            }
        }
        // The ways: out of a stop's lane into the one the way runs down,
        // down it, and into the next stop's.
        let rail = theme::with_alpha(theme::fg_muted(), 0.55);
        let bend = (row_h * 0.4).min(16.0);
        for (k, way) in ways.iter().enumerate() {
            let (a, b) = (dot(way.from), dot(way.to));
            let run = self.lane_x(lanes.way[k]);
            let path = Shape::new(|p| {
                p.move_to(Point::new(a.x, a.y + 5.0));
                let mut y = a.y + 5.0;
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
                        Point::new(b.x, b.y - 5.0),
                    );
                } else {
                    p.line_to(Point::new(b.x, b.y - 5.0));
                }
            });
            let mut pen = Stroke::default().with_width(1.5).with_color(rail);
            if !way.calls {
                pen.line_dash = LineDash {
                    segments: &[2.0, 3.0],
                    offset: 0,
                };
            }
            frame.stroke(&path, pen);
        }
        // The stops: the first filled, the one being walked in the accent.
        for i in 0..n {
            let at = dot(i);
            let circle = Shape::circle(at, 3.5);
            let (fill, ring) = if self.current == Some(i) {
                (theme::accent(), theme::accent())
            } else if i == 0 {
                (theme::fg(), theme::fg())
            } else {
                (theme::bg(), theme::fg_muted())
            };
            frame.fill(&circle, fill);
            frame.stroke(&circle, Stroke::default().with_width(1.5).with_color(ring));
        }
        // The words: what happens at each stop — a way's condition beside
        // the stop it leads to, when it fits whole.
        let room = (width - text_x - 8.0).max(0.0);
        let ui = crate::fonts::UI;
        for (i, step) in tour.steps.iter().enumerate() {
            let top = i as f32 * row_h;
            let when: Option<&str> = {
                let into: Vec<&walkthrough::Link> = ways.iter().filter(|w| w.to == i).collect();
                match into.as_slice() {
                    [one] => one.when.as_deref(),
                    _ => None,
                }
            };
            let shown = if self.current == Some(i) {
                theme::fg()
            } else {
                theme::fg_muted()
            };
            // A way's condition beside it only whole: cut, it says
            // nothing (the stop before it lists the ways on).
            let words = match when {
                Some(when) => {
                    let both = format!("{} ({when})", step.title);
                    if super::steady::width_of(&both, ts::BODY, ui) <= room {
                        both
                    } else {
                        step.title.clone()
                    }
                }
                None => step.title.clone(),
            };
            say(
                &mut frame,
                fit(&words, ts::BODY, ui, room),
                Point::new(text_x, top + row_h / 2.0),
                ts::BODY,
                ui,
                shown,
            );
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
