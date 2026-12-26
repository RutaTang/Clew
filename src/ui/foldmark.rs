//! What heads a part of a page that folds (`mddoc::Fold`), with the mark
//! that folds it: a `<details>`' summary behind its arrow, pressed as a
//! whole ([`summary`]), and a heading with the arrow of its section in the
//! page's margin before it ([`in_margin`]) — there while the pointer is over
//! the heading, and for as long as the section is folded, so that a page
//! read from top to bottom is not an arrow a heading.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget, mouse, overlay, renderer};
use iced::widget::{container, row};
use iced::{Element, Event, Fill, Length, Point, Rectangle, Size, Vector};

use super::{Glyph, button, glyph, theme};
use crate::Message;

/// The arrow's size, and that of the mark it is pressed by.
const ARROW: f32 = 14.0;
const MARK: f32 = 20.0;
/// Between the mark in the margin and the heading.
const BEFORE: f32 = 6.0;
/// Between a summary's arrow and its words.
const AFTER: f32 = 6.0;

/// The arrow of a fold: down while it is `open`, and to the right folded.
fn arrow<'a, Message: 'a>(open: bool) -> Element<'a, Message> {
    let which = match open {
        true => Glyph::ChevronDown,
        false => Glyph::ChevronRight,
    };
    glyph::icon(which, theme::fg_muted(), ARROW)
}

/// `words`, the summary of a `<details>`, behind its arrow: pressed
/// anywhere in its row, it publishes `pressed`. `line`: how tall a line of
/// its words is, the arrow in the middle of the first, which is `over`
/// under the summary's top.
pub(super) fn summary<'a>(
    words: Element<'a, Message>,
    open: bool,
    line: f32,
    over: f32,
    pressed: Option<Message>,
) -> Element<'a, Message> {
    let arrow = container(arrow(open)).height(line).center_y(line);
    let arrow = container(arrow).padding(iced::padding::top(over));
    button(row![arrow, words].spacing(AFTER).width(Fill))
        .padding(0)
        .width(Fill)
        .style(|_, _| super::press::button::Style::default())
        .on_press_maybe(pressed)
        .into()
}

/// `heading` with the arrow of its section in the margin before it, level
/// with `middle` of it (so far under its top): shown while the pointer is
/// over the heading, and always while the section is not `open`. Pressed,
/// the arrow publishes `pressed`.
pub(super) fn in_margin<'a>(
    heading: Element<'a, Message>,
    open: bool,
    middle: f32,
    pressed: Option<Message>,
) -> Element<'a, Message> {
    let mark = button(container(arrow(open)).center(MARK))
        .padding(0)
        .style(|_, _| super::press::button::Style::default())
        .on_press_maybe(pressed);
    Element::new(InMargin {
        heading,
        mark: Element::from(mark),
        always: !open,
        middle,
    })
}

/// See [`in_margin`].
struct InMargin<'a, Message> {
    heading: Element<'a, Message>,
    mark: Element<'a, Message>,
    always: bool,
    middle: f32,
}

/// Whether the pointer is over the heading, or its mark.
#[derive(Default)]
struct Over(bool);

impl<Message> InMargin<'_, Message> {
    /// The heading's row, out to its mark in the margin.
    fn row(layout: Layout<'_>) -> Rectangle {
        let bounds = layout.bounds();
        let out = MARK + BEFORE;
        Rectangle {
            x: bounds.x - out,
            width: bounds.width + out,
            ..bounds
        }
    }

    fn shown(&self, tree: &Tree) -> bool {
        self.always || tree.state.downcast_ref::<Over>().0
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for InMargin<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Over>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Over::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.heading), Tree::new(&self.mark)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.heading, &self.mark]);
    }

    fn size(&self) -> Size<Length> {
        self.heading.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.heading.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let [heading, mark] = tree.children.as_mut_slice() else {
            return layout::Node::new(Size::ZERO);
        };
        let heading = self
            .heading
            .as_widget_mut()
            .layout(heading, renderer, limits);
        let room = layout::Limits::new(Size::ZERO, Size::new(MARK, MARK));
        let mark = self.mark.as_widget_mut().layout(mark, renderer, &room);
        let size = mark.size();
        let mark = mark.move_to(Point::new(
            -(size.width + BEFORE),
            self.middle - size.height / 2.0,
        ));
        layout::Node::with_children(heading.size(), vec![heading, mark])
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
        let mut parts = layout.children();
        let (Some(heading), Some(mark)) = (parts.next(), parts.next()) else {
            return;
        };
        self.heading.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            heading,
            cursor,
            viewport,
        );
        if self.shown(tree) {
            // (The margin it stands in is not of what the heading is in,
            // and not of what that holds in view.)
            let bounds = mark.bounds();
            self.mark.as_widget().draw(
                &tree.children[1],
                renderer,
                theme,
                style,
                mark,
                cursor,
                &bounds,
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
        let shown = self.shown(tree);
        let mut parts = layout.children();
        let (Some(heading), Some(mark)) = (parts.next(), parts.next()) else {
            return;
        };
        self.heading
            .as_widget_mut()
            .operate(&mut tree.children[0], heading, renderer, operation);
        if shown {
            self.mark
                .as_widget_mut()
                .operate(&mut tree.children[1], mark, renderer, operation);
        }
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
        let mut parts = layout.children();
        let (Some(heading), Some(mark)) = (parts.next(), parts.next()) else {
            return;
        };
        let over = cursor.is_over(Self::row(layout));
        let was = std::mem::replace(&mut tree.state.downcast_mut::<Over>().0, over);
        if was != over {
            shell.request_redraw();
        }
        if self.always || over {
            let bounds = mark.bounds();
            self.mark.as_widget_mut().update(
                &mut tree.children[1],
                event,
                mark,
                cursor,
                renderer,
                clipboard,
                shell,
                &bounds,
            );
        }
        self.heading.as_widget_mut().update(
            &mut tree.children[0],
            event,
            heading,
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
        let mut parts = layout.children();
        let (Some(heading), Some(mark)) = (parts.next(), parts.next()) else {
            return mouse::Interaction::default();
        };
        if self.shown(tree) && cursor.is_over(mark.bounds()) {
            let bounds = mark.bounds();
            return self.mark.as_widget().mouse_interaction(
                &tree.children[1],
                mark,
                cursor,
                &bounds,
                renderer,
            );
        }
        self.heading.as_widget().mouse_interaction(
            &tree.children[0],
            heading,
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
        let heading = layout.children().next()?;
        self.heading.as_widget_mut().overlay(
            &mut tree.children[0],
            heading,
            renderer,
            viewport,
            translation,
        )
    }
}
