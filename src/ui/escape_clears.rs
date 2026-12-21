//! A field Escape clears while it has the keyboard (see [`EscapeClears`]).

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::operation::Focusable;
use iced::advanced::widget::{Id, Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::keyboard::{self, key};
use iced::{Element, Event, Length, Rectangle, Size, Vector};

/// `content` — a text field, with what is around it — that sends
/// `on_escape` when Escape is pressed while the field has the keyboard.
///
/// The app cannot ask afterwards: a field gives up the keyboard on the
/// Escape that reaches the app's key handler, and nothing says which field
/// that was, so the Files view's filter stayed filled however often Escape
/// was pressed in it. This sees the press first and asks its own field.
pub(crate) struct EscapeClears<'a, Message> {
    content: Element<'a, Message>,
    on_escape: Message,
    /// The corner radius of the edge lit while the field has the keyboard,
    /// when its content is the field's well ([`Self::ringed`]).
    ring: Option<f32>,
    /// What ↓ sends while the field has the keyboard, if anything
    /// ([`Self::on_down`]).
    on_down: Option<Message>,
    /// What ↑ sends likewise.
    on_up: Option<Message>,
}

impl<'a, Message> EscapeClears<'a, Message> {
    pub(crate) fn new(content: impl Into<Element<'a, Message>>, on_escape: Message) -> Self {
        Self {
            content: content.into(),
            on_escape,
            ring: None,
            on_down: None,
            on_up: None,
        }
    }

    /// ↓ while the field has the keyboard sends `message`, and goes no
    /// further: the list under the field takes the keyboard from it.
    pub(crate) fn on_down(mut self, message: Option<Message>) -> Self {
        self.on_down = message;
        self
    }

    /// Likewise ↑: for a list the arrows walk while the field keeps the
    /// keyboard.
    pub(crate) fn on_up(mut self, message: Option<Message>) -> Self {
        self.on_up = message;
        self
    }

    /// Its content is the field's whole well, rounded by `radius`: its edge
    /// lit in the accent while the field has the keyboard, as every other
    /// field's is — the Files filter, reached by a key, showed only a caret.
    pub(crate) fn ringed(mut self, radius: f32) -> Self {
        self.ring = Some(radius);
        self
    }
}

/// Whether its field had the keyboard when last asked.
#[derive(Default)]
struct State {
    focused: bool,
}

/// Whether any field under the widget it is run on has the keyboard.
struct AnyFocused(bool);

impl Operation for AnyFocused {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn focusable(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Focusable) {
        self.0 |= state.is_focused();
    }
}

impl<Message: Clone> Widget<Message, iced::Theme, iced::Renderer> for EscapeClears<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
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
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
        if let Some(radius) = self.ring
            && tree.state.downcast_ref::<State>().focused
        {
            use iced::advanced::Renderer as _;
            renderer.fill_quad(
                renderer::Quad {
                    bounds: layout.bounds(),
                    border: iced::Border {
                        color: crate::theme::with_alpha(crate::theme::accent(), 0.65),
                        width: 1.0,
                        radius: radius.into(),
                    },
                    ..renderer::Quad::default()
                },
                iced::Color::TRANSPARENT,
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
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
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
        if let Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(key::Named::Escape),
            ..
        }) = event
        {
            // Asked before the field sees the press, which takes its focus.
            let mut focused = AnyFocused(false);
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout,
                renderer,
                &mut focused,
            );
            if focused.0 {
                shell.publish(self.on_escape.clone());
            }
        }
        let walks = match event {
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(named),
                modifiers,
                ..
            }) if !(modifiers.command() || modifiers.control() || modifiers.alt()) => match named {
                key::Named::ArrowDown => self.on_down.as_ref(),
                key::Named::ArrowUp => self.on_up.as_ref(),
                _ => None,
            },
            _ => None,
        };
        if let Some(walks) = walks {
            let mut focused = AnyFocused(false);
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout,
                renderer,
                &mut focused,
            );
            if focused.0 {
                shell.publish(walks.clone());
                shell.capture_event();
                return;
            }
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        // Whether the field has the keyboard now, for the edge drawn: the
        // keyboard can come to it by a key elsewhere (its code in jump mode), as well as by a
        // click on it.
        if self.ring.is_some() {
            let mut focused = AnyFocused(false);
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout,
                renderer,
                &mut focused,
            );
            let state = tree.state.downcast_mut::<State>();
            if state.focused != focused.0 {
                state.focused = focused.0;
                shell.request_redraw();
            }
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
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: Clone + 'a> From<EscapeClears<'a, Message>> for Element<'a, Message> {
    fn from(widget: EscapeClears<'a, Message>) -> Self {
        Element::new(widget)
    }
}
