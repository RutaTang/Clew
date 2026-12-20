//! A canvas whose geometries are each drawn in a layer of their own, the
//! later over the earlier (see [`Layered`]).

use std::marker::PhantomData;

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Renderer as _};
use iced::advanced::widget::{Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget, mouse};
use iced::widget::canvas;
use iced::{Element, Event, Length, Rectangle, Size, Vector, window};

/// A canvas drawn as layers: each geometry its program draws in a layer of
/// its own, clipped to the canvas, over the ones before it. A canvas draws
/// all its words over all its shapes, so in one layer a card's words showed
/// through a tip drawn over the card — and leaving out the words a tip
/// touched left a part's name blank beside the tip, and a description cut
/// to its first line. A tip in a layer of its own covers what is under it,
/// words and all, and nothing beside it is lost.
pub(crate) struct Layered<P, Message>
where
    P: canvas::Program<Message>,
{
    program: P,
    width: Length,
    height: Length,
    /// How tall its program is for a width ([`Layered::fitted`]).
    tall: Option<fn(&P, f32) -> f32>,
    /// How tall it is where nothing says ([`Layered::usual`]).
    usual: f32,
    last_interaction: Option<mouse::Interaction>,
    message: PhantomData<Message>,
}

/// A program that says how tall it is drawn for the width it is given
/// ([`Layered::fitted`]): a list whose rows' words go on to a second line
/// where they run past the first.
pub(crate) trait Fitted {
    fn height_for(&self, width: f32) -> f32;
}

impl<P, Message> Layered<P, Message>
where
    P: canvas::Program<Message>,
{
    pub(crate) fn new(program: P) -> Self {
        Self {
            program,
            width: Length::Fill,
            height: Length::Fill,
            tall: None,
            usual: 0.0,
            last_interaction: None,
            message: PhantomData,
        }
    }

    /// [`Layered::new`], as tall as `program` says it is for the width it
    /// is laid out at: its height known only once its width is.
    pub(crate) fn fitted(program: P) -> Self
    where
        P: Fitted,
    {
        let mut layered = Self::new(program);
        layered.height = Length::Shrink;
        layered.tall = Some(P::height_for);
        layered
    }

    pub(crate) fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }

    /// As tall as the room it is given, and `usual` tall where it is asked
    /// how tall it would be: a chart has no height of its own, and one in a
    /// card as tall as what it holds had none.
    pub(crate) fn usual(mut self, usual: f32) -> Self {
        self.usual = usual;
        self
    }

    pub(crate) fn height(mut self, height: impl Into<Length>) -> Self {
        self.height = height.into();
        self
    }
}

impl<P, Message> Widget<Message, iced::Theme, iced::Renderer> for Layered<P, Message>
where
    P: canvas::Program<Message>,
{
    fn tag(&self) -> tree::Tag {
        struct Tag<T>(T);
        tree::Tag::of::<Tag<P::State>>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(P::State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.width, self.height)
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let height = match self.tall {
            Some(tall) => {
                let width = limits.resolve(self.width, Length::Shrink, Size::ZERO).width;
                Length::Fixed(tall(
                    &self.program,
                    if width.is_finite() { width } else { 0.0 },
                ))
            }
            None => self.height,
        };
        let usual = Size::new(0.0, self.usual);
        layout::Node::new(limits.resolve(self.width, height, usual))
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let state = tree.state.downcast_mut::<P::State>();
        if let Some(action) = self.program.update(state, event, bounds, cursor) {
            let (message, redraw, status) = action.into_inner();
            shell.request_redraw_at(redraw);
            if let Some(message) = message {
                shell.publish(message);
            }
            if status == iced::event::Status::Captured {
                shell.capture_event();
            }
        }
        // The pointer's shape follows what it is over, as a canvas's does.
        if shell.redraw_request() != window::RedrawRequest::NextFrame {
            let interaction = self.mouse_interaction(tree, layout, cursor, viewport, renderer);
            if matches!(event, Event::Window(window::Event::RedrawRequested(_))) {
                self.last_interaction = Some(interaction);
            } else if self
                .last_interaction
                .is_some_and(|last| last != interaction)
            {
                shell.request_redraw();
            }
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<P::State>();
        self.program
            .mouse_interaction(state, layout.bounds(), cursor)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        if bounds.width < 1.0 || bounds.height < 1.0 {
            return;
        }
        // Each layer clipped to what is seen of the canvas: a layer is
        // clipped to its own bounds alone, not to the page's scrolled view.
        let Some(seen) = bounds.intersection(viewport) else {
            return;
        };
        let state = tree.state.downcast_ref::<P::State>();
        let layers = self.program.draw(state, renderer, theme, bounds, cursor);
        for geometry in layers {
            renderer.with_layer(seen, |renderer| {
                renderer.with_translation(Vector::new(bounds.x, bounds.y), |renderer| {
                    use iced::advanced::graphics::geometry::Renderer as _;
                    renderer.draw_geometry(geometry);
                });
            });
        }
    }
}

impl<'a, P, Message> From<Layered<P, Message>> for Element<'a, Message>
where
    P: canvas::Program<Message> + 'a,
    Message: 'a,
{
    fn from(layered: Layered<P, Message>) -> Self {
        Element::new(layered)
    }
}
