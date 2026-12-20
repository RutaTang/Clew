//! A row left out where only a crumb of it is seen (see [`Crumbless`]).

use std::cell::Cell;

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, overlay};
use iced::{Element, Event, Length, Rectangle, Size, Vector};

/// The least of a row that is drawn at the foot of what is seen: of its words
/// no more than the tops of the letters are in less.
pub(crate) const CRUMB: f32 = 12.0;

/// Whether no more than a crumb of what stands at `bounds` is seen, at the
/// foot of `viewport`.
fn is_crumb(bounds: Rectangle, viewport: &Rectangle) -> bool {
    viewport.y + viewport.height - bounds.y < CRUMB.min(bounds.height)
}

/// `content`, a row of what is scrolled, drawn where more than a crumb of it
/// is seen: the tops of a next row's letters at the foot of a list read as
/// a mistake. What is not drawn is not pressed either.
pub(crate) struct Crumbless<'a, Message> {
    content: Element<'a, Message>,
}

impl<'a, Message> Crumbless<'a, Message> {
    pub(crate) fn new(content: impl Into<Element<'a, Message>>) -> Self {
        Self {
            content: content.into(),
        }
    }
}

/// What was seen of the list it is in when it was drawn last. A scroll tells
/// what is in it of an event with all of its own bounds, and as it draws only
/// with what is seen of those: of a list that runs on under the page's foot
/// the row there was pressed though it was not drawn.
#[derive(Default)]
struct Drawn(Cell<Option<Rectangle>>);

/// Whether what `tree` is of, at `bounds`, is left out.
fn is_left_out(tree: &Tree, bounds: Rectangle, viewport: &Rectangle) -> bool {
    let drawn = tree.state.downcast_ref::<Drawn>().0.get();
    is_crumb(bounds, &drawn.unwrap_or(*viewport))
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Crumbless<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Drawn>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Drawn::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let state = &mut tree.children[0];
        self.content.as_widget_mut().layout(state, renderer, limits)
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
        let drawn = tree.state.downcast_ref::<Drawn>();
        drawn.0.set(Some(*viewport));
        if is_crumb(layout.bounds(), viewport) {
            return;
        }
        let state = &tree.children[0];
        self.content
            .as_widget()
            .draw(state, renderer, theme, style, layout, cursor, viewport);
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
        let cursor = match is_left_out(tree, layout.bounds(), viewport) {
            true => mouse::Cursor::Unavailable,
            false => cursor,
        };
        let state = &mut tree.children[0];
        self.content.as_widget_mut().update(
            state, event, layout, cursor, renderer, clipboard, shell, viewport,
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
        if is_left_out(tree, layout.bounds(), viewport) {
            return mouse::Interaction::default();
        }
        let state = &tree.children[0];
        self.content
            .as_widget()
            .mouse_interaction(state, layout, cursor, viewport, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        let state = &mut tree.children[0];
        self.content
            .as_widget_mut()
            .overlay(state, layout, renderer, viewport, translation)
    }
}

impl<'a, Message: 'a> From<Crumbless<'a, Message>> for Element<'a, Message> {
    fn from(crumbless: Crumbless<'a, Message>) -> Self {
        Element::new(crumbless)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::Point;

    /// A row is drawn from where its first words show, a low one only whole,
    /// and one scrolled half out at the top stays.
    #[test]
    fn the_tops_of_letters_are_a_crumb() {
        let seen = Rectangle::new(Point::new(0.0, 100.0), Size::new(300.0, 400.0));
        let row = |y: f32, tall: f32| Rectangle::new(Point::new(0.0, y), Size::new(300.0, tall));
        assert!(!is_crumb(row(100.0, 44.0), &seen));
        assert!(!is_crumb(row(80.0, 44.0), &seen));
        assert!(!is_crumb(row(488.0, 44.0), &seen));
        assert!(is_crumb(row(489.0, 44.0), &seen));
        assert!(is_crumb(row(600.0, 44.0), &seen));
        assert!(!is_crumb(row(492.0, 8.0), &seen));
        assert!(is_crumb(row(493.0, 8.0), &seen));
    }
}
