//! Where a thing on screen was last drawn (see [`seen`]): what is as tall
//! as what it holds — Ask's card, a sheet, a menu's row — for the tour's
//! spotlight to frame it as it is, and not the room it may grow to.

use std::cell::RefCell;
use std::collections::HashMap;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::{Element, Event, Length, Rectangle, Size, Vector, window};

use crate::Message;

/// What is noted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum What {
    /// The dialog a project's graph is in.
    Graph,
    /// Ask's card, in the window's corner.
    AskCard,
    /// Fake Run's sheet.
    FakeSheet,
    /// "Why Is This Here?" in the code's menu.
    WhyRow,
}

thread_local! {
    /// Where each was last drawn, in each window.
    static SEEN: RefCell<HashMap<(Option<window::Id>, What), Rectangle>> =
        RefCell::new(HashMap::new());
}

/// Where `what` was last drawn in `window`; `None` before it ever was.
pub(crate) fn place(window: Option<window::Id>, what: What) -> Option<Rectangle> {
    SEEN.with(|s| s.borrow().get(&(window, what)).copied())
}

/// `content`, its place in `window` noted as `what`'s at every frame, and
/// another frame asked for where it moved.
pub(crate) fn seen<'a>(
    window: Option<window::Id>,
    what: What,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    Element::new(Seen {
        window,
        what,
        content: content.into(),
    })
}

struct Seen<'a> {
    window: Option<window::Id>,
    what: What,
    content: Element<'a, Message>,
}

impl Widget<Message, iced::Theme, iced::Renderer> for Seen<'_> {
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
        if matches!(
            event,
            Event::Window(iced::window::Event::RedrawRequested(..))
        ) {
            let at = layout.bounds();
            let before = SEEN.with(|s| s.borrow_mut().insert((self.window, self.what), at));
            // What frames it is over it, and had this event first.
            if before != Some(at) {
                shell.request_redraw();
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
