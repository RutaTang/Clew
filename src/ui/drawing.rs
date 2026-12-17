//! A drawing in a pane — what Mermaid makes of a file — moved about and
//! looked at closer as the diagrams of cards are ([`super::schema`]): the
//! wheel zooms about the pointer, a drag moves it, and "Fit to View" has
//! the whole of it back.

use iced::widget::canvas::{self, Frame};
use iced::{Point, Rectangle, Size, Vector};

use super::*;

/// The smallest it opens at: smaller, its words are not read, and it opens
/// at its top.
const OPEN_ZOOM: f32 = 0.6;
const MIN_ZOOM: f32 = 0.05;
/// The largest it is drawn, in points a side: it is drawn anew at each size
/// it is looked at.
const LARGEST: f32 = 2400.0;
const MARGIN: f32 = 32.0;

/// `drawn`, in all the room there is. The whole of it is in view again each
/// time `fitted` moves on.
pub(super) fn drawing(drawn: &crate::ExplainSvg, fitted: u64) -> Element<'_, Message> {
    let scale = drawn.full_width / drawn.width.max(1.0);
    canvas::Canvas::new(Drawing {
        svg: drawn.handle.clone(),
        size: Size::new(drawn.full_width.max(1.0), (drawn.height * scale).max(1.0)),
        fitted,
    })
    .width(Fill)
    .height(Fill)
    .into()
}

struct Drawing {
    svg: iced::widget::svg::Handle,
    size: Size,
    fitted: u64,
}

#[derive(Default)]
struct State {
    /// How large it is looked at, and where its corner is; `None` until it
    /// has been given a size.
    view: Option<(f32, Vector)>,
    fitted: u64,
    /// Where the pointer was, while it is dragged.
    drag: Option<Point>,
}

impl Drawing {
    fn most(&self) -> f32 {
        (LARGEST / self.size.width.max(self.size.height)).clamp(1.0, 3.0)
    }

    /// The whole of it, in the middle, at most as large as it is.
    fn fit(&self, room: Size) -> (f32, Vector) {
        let across = (room.width - 2.0 * MARGIN).max(1.0) / self.size.width;
        let down = (room.height - 2.0 * MARGIN).max(1.0) / self.size.height;
        let zoom = across.min(down).clamp(MIN_ZOOM, 1.0);
        let middle = Vector::new(
            (room.width - self.size.width * zoom) / 2.0,
            (room.height - self.size.height * zoom) / 2.0,
        );
        (zoom, middle)
    }

    /// The whole of it, if its words are read so — or its top, its start.
    fn opening(&self, room: Size) -> (f32, Vector) {
        let (zoom, at) = self.fit(room);
        if zoom >= OPEN_ZOOM {
            return (zoom, at);
        }
        let zoom = OPEN_ZOOM;
        let aside = room.width - self.size.width * zoom;
        let x = if aside >= 0.0 { aside / 2.0 } else { MARGIN };
        let above = room.height - self.size.height * zoom;
        let y = if above >= 0.0 { above / 2.0 } else { MARGIN };
        (zoom, Vector::new(x, y))
    }
}

impl canvas::Program<Message> for Drawing {
    type State = State;

    fn update(
        &self,
        state: &mut State,
        event: &iced::Event,
        bounds: Rectangle,
        cursor: iced::advanced::mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        use iced::mouse;
        use iced::widget::canvas::Action;
        let room = bounds.size();
        let mut redraw = false;
        let (zoom, at) = match state.view {
            Some(view) if state.fitted == self.fitted => view,
            before => {
                redraw = true;
                state.fitted = self.fitted;
                match before {
                    Some(_) => self.fit(room),
                    None => self.opening(room),
                }
            }
        };
        state.view = Some((zoom, at));
        let action = match event {
            iced::Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let pointer = cursor.position_in(bounds)?;
                let by = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => *y,
                    mouse::ScrollDelta::Pixels { y, .. } => *y / 40.0,
                };
                let to = (zoom * 1.1f32.powf(by.clamp(-3.0, 3.0))).clamp(MIN_ZOOM, self.most());
                // The point under the pointer stays under it.
                let k = to / zoom;
                let at = Vector::new(
                    pointer.x - (pointer.x - at.x) * k,
                    pointer.y - (pointer.y - at.y) * k,
                );
                state.view = Some((to, at));
                Some(Action::request_redraw().and_capture())
            }
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                state.drag = Some(cursor.position_over(bounds)?);
                Some(Action::request_redraw().and_capture())
            }
            iced::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let (from, to) = (state.drag?, cursor.land().position()?);
                state.drag = Some(to);
                state.view = Some((zoom, at + (to - from)));
                Some(Action::request_redraw().and_capture())
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if state.drag.take().is_some() =>
            {
                Some(Action::request_redraw().and_capture())
            }
            _ => None,
        };
        action.or_else(|| redraw.then(Action::request_redraw))
    }

    fn draw(
        &self,
        state: &State,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: iced::advanced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let (zoom, at) = state.view.unwrap_or_else(|| self.opening(bounds.size()));
        // On whole points: between them its lines blur.
        let place = Rectangle {
            x: at.x.round(),
            y: at.y.round(),
            width: self.size.width * zoom,
            height: self.size.height * zoom,
        };
        frame.draw_svg(place, iced::advanced::svg::Svg::new(self.svg.clone()));
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        state: &State,
        bounds: Rectangle,
        cursor: iced::advanced::mouse::Cursor,
    ) -> iced::advanced::mouse::Interaction {
        match (state.drag, cursor.is_over(bounds)) {
            (Some(_), _) => iced::advanced::mouse::Interaction::Grabbing,
            (None, true) => iced::advanced::mouse::Interaction::Grab,
            (None, false) => iced::advanced::mouse::Interaction::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawing(width: f32, height: f32) -> Drawing {
        Drawing {
            svg: iced::widget::svg::Handle::from_memory(&b"<svg/>"[..]),
            size: Size::new(width, height),
            fitted: 0,
        }
    }

    #[test]
    fn a_drawing_opens_whole_where_it_is_read_so_and_at_its_top_else() {
        let room = Size::new(800.0, 600.0);
        // No larger than it is.
        assert_eq!(
            drawing(200.0, 100.0).opening(room),
            (1.0, Vector::new(300.0, 250.0))
        );
        let (zoom, at) = drawing(900.0, 400.0).opening(room);
        assert!(zoom < 1.0 && at.x == MARGIN, "{zoom} {at:?}");
        let long = drawing(400.0, 4000.0);
        assert_eq!(long.opening(room), (OPEN_ZOOM, Vector::new(280.0, MARGIN)));
        let (zoom, at) = long.fit(room);
        assert!(at.y >= MARGIN - 0.1 && at.y + 4000.0 * zoom <= 600.0 - MARGIN + 0.1);
    }

    /// The wheel zooms about the pointer, a drag moves it, and the whole is
    /// back when it is asked for.
    #[test]
    fn a_drawing_is_zoomed_about_the_pointer_and_dragged() {
        use iced::widget::canvas::Program as _;
        use iced::{Event, mouse};
        let bounds = Rectangle::new(Point::new(10.0, 20.0), Size::new(800.0, 600.0));
        let mut drawing = drawing(400.0, 300.0);
        let mut state = State::default();
        let mut send = |drawing: &Drawing, event: mouse::Event, at: Point| {
            let cursor = mouse::Cursor::Available(at);
            let _ = drawing.update(&mut state, &Event::Mouse(event), bounds, cursor);
            state.view.unwrap()
        };
        let at = Point::new(310.0, 220.0);
        let before = send(&drawing, mouse::Event::CursorMoved { position: at }, at);
        assert_eq!(before, drawing.fit(bounds.size()));
        let delta = mouse::ScrollDelta::Lines { x: 0.0, y: 2.0 };
        let after = send(&drawing, mouse::Event::WheelScrolled { delta }, at);
        assert!(after.0 > before.0);
        let under = |(zoom, pan): (f32, Vector)| ((300.0 - pan.x) / zoom, (200.0 - pan.y) / zoom);
        let (a, b) = (under(before), under(after));
        assert!((a.0 - b.0).abs() < 0.1 && (a.1 - b.1).abs() < 0.1);
        send(
            &drawing,
            mouse::Event::ButtonPressed(mouse::Button::Left),
            at,
        );
        let to = Point::new(330.0, 190.0);
        let moved = send(&drawing, mouse::Event::CursorMoved { position: to }, to);
        assert_eq!(moved.1, after.1 + Vector::new(20.0, -30.0));
        send(
            &drawing,
            mouse::Event::ButtonReleased(mouse::Button::Left),
            to,
        );
        drawing.fitted = 1;
        let back = send(&drawing, mouse::Event::CursorMoved { position: at }, at);
        assert_eq!(back, drawing.fit(bounds.size()));
    }
}
