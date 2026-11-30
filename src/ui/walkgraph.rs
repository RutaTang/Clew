//! A walkthrough drawn as the graph it is: a row for each stop, in the
//! order it is read, and the ways between the stops in lanes beside the
//! rows — the main way in the first lane, a way that forks off in the next
//! from where it leaves to where it joins again, as a history's branches
//! are drawn (`walkthrough::lanes`). A solid line where a stop calls the
//! next, a dotted one where the next is read on to. A row is pressed to
//! open its stop: on the overview, its code; in the Walkthroughs tab, the
//! stop itself, walked to.

use iced::widget::canvas::{self, Frame, LineDash, Path as Shape, Stroke, Text};
use iced::{Color, Point, Rectangle, Size};

use super::*;
use crate::walkthrough::{self, Walkthrough};

/// How the rows are drawn: the overview's — each stop's name, its file and
/// what happens there — or the Walkthroughs tab's, a line each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Rows {
    Full,
    Compact,
}

impl Rows {
    fn height(self) -> f32 {
        match self {
            Rows::Full => 60.0,
            Rows::Compact => 28.0,
        }
    }

    /// Where the dot is down a row.
    fn dot_y(self) -> f32 {
        match self {
            Rows::Full => 12.0,
            Rows::Compact => 14.0,
        }
    }

    fn lane_w(self) -> f32 {
        match self {
            Rows::Full => 18.0,
            Rows::Compact => 13.0,
        }
    }

    /// How far in the first lane is.
    fn first_lane(self) -> f32 {
        match self {
            Rows::Full => 8.0,
            Rows::Compact => 22.0,
        }
    }
}

/// The graph of `tour`, its rows drawn as `rows` say; `current`, the stop
/// being walked (the Walkthroughs tab's).
pub(crate) struct WalkGraph<'a> {
    pub tour: &'a Walkthrough,
    pub rows: Rows,
    pub current: Option<usize>,
}

/// How tall the graph of `tour` is, its rows drawn as `rows` say.
pub(crate) fn height(tour: &Walkthrough, rows: Rows) -> f32 {
    tour.steps.len() as f32 * rows.height()
}

/// The graph of `tour`, as wide as it is given.
pub(crate) fn walk_graph<'a>(
    tour: &'a Walkthrough,
    rows: Rows,
    current: Option<usize>,
) -> Element<'a, Message> {
    super::layered::Layered::new(WalkGraph {
        tour,
        rows,
        current,
    })
    .width(Fill)
    .height(iced::Length::Fixed(height(tour, rows)))
    .into()
}

#[derive(Debug, Default)]
pub(crate) struct WalkGraphState {
    hover: Option<usize>,
}

impl WalkGraph<'_> {
    fn lane_x(&self, lane: usize) -> f32 {
        self.rows.first_lane() + lane as f32 * self.rows.lane_w()
    }

    fn row_at(&self, at: Point) -> Option<usize> {
        let i = (at.y / self.rows.height()).floor();
        (i >= 0.0 && (i as usize) < self.tour.steps.len()).then_some(i as usize)
    }

    /// What pressing row `i` says.
    fn pick(&self, i: usize) -> Message {
        let scope = self.tour.scope.clone();
        match self.rows {
            Rows::Full => Message::Overview(OverviewMsg::OpenStop { scope, stop: i }),
            Rows::Compact => Message::Walk(WalkMsg::Goto { scope, step: i }),
        }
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
        let row_h = self.rows.height();
        let dot = |i: usize| {
            Point::new(
                self.lane_x(lanes.stop[i]),
                i as f32 * row_h + self.rows.dot_y(),
            )
        };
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
            let circle = Shape::circle(at, if self.rows == Rows::Full { 4.5 } else { 3.5 });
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
        // The words: each stop's name, file and what happens there — a
        // way's condition beside the stop it leads to.
        let room = (width - text_x - 8.0).max(0.0);
        let code = crate::fonts::CODE;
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
            match self.rows {
                Rows::Full => {
                    let name = step.symbol.clone().unwrap_or_else(|| step.title.clone());
                    let name = fit(&name, 13.0, code, room * 0.6);
                    let name_w = super::steady::width_of(&name, 13.0, code);
                    let y = top + self.rows.dot_y();
                    say(
                        &mut frame,
                        name,
                        Point::new(text_x, y),
                        13.0,
                        code,
                        theme::accent(),
                    );
                    if let Some(when) = when {
                        let w = fit(when, 11.5, ui, room - name_w - 14.0);
                        say(
                            &mut frame,
                            w,
                            Point::new(text_x + name_w + 12.0, y),
                            11.5,
                            ui,
                            theme::dim(),
                        );
                    }
                    let place = match step.line {
                        Some(line) => format!("{}:{line}", step.file),
                        None => step.file.clone(),
                    };
                    say(
                        &mut frame,
                        fit(&place, 11.0, code, room),
                        Point::new(text_x, top + 29.0),
                        11.0,
                        code,
                        theme::dim(),
                    );
                    say(
                        &mut frame,
                        fit(&step.title, 12.5, ui, room),
                        Point::new(text_x, top + 46.0),
                        12.5,
                        ui,
                        theme::fg_muted(),
                    );
                }
                Rows::Compact => {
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
                            if super::steady::width_of(&both, 12.5, ui) <= room {
                                both
                            } else {
                                step.title.clone()
                            }
                        }
                        None => step.title.clone(),
                    };
                    say(
                        &mut frame,
                        fit(&words, 12.5, ui, room),
                        Point::new(text_x, top + row_h / 2.0),
                        12.5,
                        ui,
                        shown,
                    );
                }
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
