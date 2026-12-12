//! A picture in the room it is given, playing where it is a GIF (see
//! [`picture`]).

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget, image as core_image, mouse, renderer};
use iced::widget::image::{self, Handle};
use iced::{ContentFit, Element, Event, Length, Rectangle, Size};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use crate::editor::media::{Film, Frame};

/// How soon a frame not yet decoded is looked for again.
const SOON: Duration = Duration::from_millis(8);

/// The picture `still`, `size` large, as `fit` fits it there — and where it
/// is a `film`, played in its place, `still` being its first frame.
///
/// Where there is less room than `size` it is made smaller, its shape kept
/// ([`within`]): a picture a narrow pane narrows is as tall as that width
/// makes it. It kept the height it was asked at, and stood in the middle
/// of that with nothing above and below it.
///
/// A film plays for as long as any of it is in sight, begins each time from
/// its first frame, and costs nothing out of sight: no frame of it is
/// decoded, or kept.
pub(super) fn picture<'a, Message: 'a>(
    still: Handle,
    film: Option<Film>,
    size: Size,
    fit: ContentFit,
) -> Element<'a, Message> {
    Element::new(Shown {
        film,
        still,
        size,
        fit,
    })
}

/// `size`, or where `room` is less in either direction, as much of it as
/// fits there with its shape kept.
pub(super) fn within(size: Size, room: Size) -> Size {
    let scale = (room.width / size.width)
        .min(room.height / size.height)
        .min(1.0);
    if scale.is_finite() && scale > 0.0 {
        Size::new(size.width * scale, size.height * scale)
    } else {
        // No room at all, or a picture of no size: nothing to keep the
        // shape of.
        Size::new(size.width.min(room.width), size.height.min(room.height))
    }
}

/// See [`picture`].
struct Shown {
    film: Option<Film>,
    still: Handle,
    size: Size,
    fit: ContentFit,
}

/// How far a film has played.
struct Reel {
    /// The film this is of.
    id: core_image::Id,
    /// Its frames to come, once it is in sight.
    frames: Option<Receiver<Frame>>,
    /// The frame shown: none until the first is decoded.
    shown: Option<Handle>,
    /// When the next takes over.
    until: Option<Instant>,
}

impl Reel {
    fn of(film: &Film) -> Self {
        Reel {
            id: film.id(),
            frames: None,
            shown: None,
            until: None,
        }
    }

    /// Show what is due at `now`, and say when to look again: never, for a
    /// film that is over.
    fn turn(&mut self, film: &Film, now: Instant) -> Option<Instant> {
        if let Some(until) = self.until.filter(|until| now < *until) {
            return Some(until);
        }
        match self.frames.get_or_insert_with(|| film.play()).try_recv() {
            Ok(frame) => {
                // Counted from when it was due, so that a film keeps its
                // time; from now after a wait longer than a frame.
                let from = self.until.filter(|due| now < *due + frame.lasts);
                self.shown = Some(frame.handle);
                self.until = Some(from.unwrap_or(now) + frame.lasts);
                self.until
            }
            Err(TryRecvError::Empty) => Some(now + SOON),
            Err(TryRecvError::Disconnected) => None,
        }
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Shown {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Option<Reel>>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(self.film.as_ref().map(Reel::of))
    }

    fn diff(&self, tree: &mut Tree) {
        let reel = tree.state.downcast_mut::<Option<Reel>>();
        // Another film here, its file written anew, or a still in its
        // place.
        let film = self.film.as_ref().map(Film::id);
        if reel.as_ref().map(|reel| &reel.id) != film.as_ref() {
            *reel = self.film.as_ref().map(Reel::of);
        }
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let size = within(self.size, limits.max());
        layout::atomic(limits, size.width, size.height)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let Event::Window(iced::window::Event::RedrawRequested(now)) = event else {
            return;
        };
        let (Some(film), Some(reel)) = (
            self.film.as_ref(),
            tree.state.downcast_mut::<Option<Reel>>(),
        ) else {
            return;
        };
        if layout.bounds().intersection(viewport).is_none() {
            // Its frames go, and the thread that decodes them.
            *reel = Reel::of(film);
        } else if let Some(next) = reel.turn(film, *now) {
            shell.request_redraw_at(next);
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &iced::Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let reel = tree.state.downcast_ref::<Option<Reel>>();
        let shown = reel.as_ref().and_then(|reel| reel.shown.as_ref());
        image::draw(
            renderer,
            layout,
            shown.unwrap_or(&self.still),
            None,
            iced::border::Radius::default(),
            self.fit,
            image::FilterMethod::default(),
            iced::Rotation::default(),
            1.0,
            1.0,
        );
    }
}
