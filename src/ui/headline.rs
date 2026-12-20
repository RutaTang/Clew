//! The head of a plugin's page, or of a panel on it: what it is at the left
//! and what may be done with it at the right (see [`Headline`]).

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::{Element, Event, Length, Padding, Point, Rectangle, Size, Vector};

/// How wide what may be done with something is.
#[derive(Clone, Copy)]
pub(super) enum Wide {
    /// As wide as it is by itself.
    Own,
    /// What there is room for, but no less and no more than these.
    Between(f32, f32),
}

/// How wide a line is that has a search beside its words. It goes by the line
/// and not by the words in it, so that the search is in one place on every
/// page of a window.
const ROOMY: f32 = 500.0;

/// Words, controls and what ends their line, in one line where there is room
/// for all of them. Where there is not, the controls have the line under it
/// to themselves: in a narrow window a title was pushed out by the choices
/// beside it, and a search was as wide as a letter.
pub(super) struct Headline<'a, Message> {
    /// The words, the controls, and what stays at the end of the first line.
    parts: [Element<'a, Message>; 3],
    /// How wide the words are: none, as they are by themselves.
    words: Option<f32>,
    controls: Wide,
    /// How tall the first line is: none, as tall as what is in it.
    tall: Option<f32>,
    /// What is between the words and the controls, between those and what
    /// ends the line, and over the line of their own.
    gaps: [f32; 3],
    padding: Padding,
}

impl<'a, Message: 'a> Headline<'a, Message> {
    pub(super) fn new(
        words: impl Into<Element<'a, Message>>,
        controls: impl Into<Element<'a, Message>>,
        end: impl Into<Element<'a, Message>>,
    ) -> Self {
        Headline {
            parts: [words.into(), controls.into(), end.into()],
            words: None,
            controls: Wide::Own,
            tall: None,
            gaps: [0.0; 3],
            padding: Padding::ZERO,
        }
    }

    /// The words need `words` to be read, whatever they are given.
    pub(super) fn words(mut self, words: f32) -> Self {
        self.words = Some(words);
        self
    }

    pub(super) fn controls(mut self, controls: Wide) -> Self {
        self.controls = controls;
        self
    }

    pub(super) fn tall(mut self, tall: f32) -> Self {
        self.tall = Some(tall);
        self
    }

    pub(super) fn gaps(mut self, gaps: [f32; 3]) -> Self {
        self.gaps = gaps;
        self
    }

    pub(super) fn padding(mut self, padding: impl Into<Padding>) -> Self {
        self.padding = padding.into();
        self
    }
}

/// How wide controls that are `own` wide by themselves are in a line of
/// `room` where the words leave them `left`; none where they have no place
/// beside those.
fn beside(room: f32, left: f32, controls: Wide, own: f32) -> Option<f32> {
    match controls {
        // With nothing to press they are in nobody's way; and none is moved
        // for a part of a point.
        Wide::Own => (own == 0.0 || left >= own - 0.5).then_some(own),
        Wide::Between(least, most) => (room >= ROOMY).then(|| left.clamp(least, most)),
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Headline<'_, Message> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.parts);
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let room = (limits.max().width - self.padding.x()).max(0.0);
        let at_most = |wide: f32, tall: f32| layout::Limits::new(Size::ZERO, Size::new(wide, tall));
        let mut lay = |part: usize, limits: layout::Limits| {
            let (part, tree) = (&mut self.parts[part], &mut tree.children[part]);
            part.as_widget_mut().layout(tree, renderer, &limits)
        };
        let free = at_most(f32::INFINITY, f32::INFINITY);
        let [before, after, over] = self.gaps;
        let gap = |wide: f32, gap: f32| if wide > 0.0 { gap } else { 0.0 };
        // What the words and the controls have of the first line.
        let end = lay(2, free);
        let line = room - end.size().width - gap(end.size().width, after);
        let words = match self.words {
            Some(words) => words,
            // Not broken for a part of a point.
            None => lay(0, free).size().width.ceil() + 1.0,
        };
        let own = match self.controls {
            Wide::Own => lay(1, free).size().width,
            Wide::Between(_, most) => most,
        };
        let before = gap(own, before);
        let tall = self.tall.unwrap_or(f32::INFINITY);
        let wide = beside(room, line - words - before, self.controls, own);
        let controls = match wide {
            Some(wide) => lay(1, at_most(wide, tall)),
            None => lay(1, at_most(room, f32::INFINITY)),
        };
        let controls_size = controls.size();
        let left = match wide {
            Some(_) => line - controls_size.width - before,
            None => line,
        };
        let words = lay(0, at_most(left.max(0.0), tall));
        // Everything in the first line has its middle on the line's.
        let in_line = wide.map_or(0.0, |_| controls_size.height);
        let in_line = in_line.max(words.size().height).max(end.size().height);
        let first = self.tall.unwrap_or(in_line);
        let Padding { left, top, .. } = self.padding;
        let middle = |node: &layout::Node| top + (first - node.size().height) / 2.0;
        let (controls_at, whole) = match wide {
            Some(_) => {
                let at = Point::new(left + line - controls_size.width, middle(&controls));
                (at, first)
            }
            None => {
                let under = first + over;
                (Point::new(left, top + under), under + controls_size.height)
            }
        };
        let words_at = Point::new(left, middle(&words));
        let end_at = Point::new(left + room - end.size().width, middle(&end));
        layout::Node::with_children(
            Size::new(limits.max().width, whole + self.padding.y()),
            vec![
                words.move_to(words_at),
                controls.move_to(controls_at),
                end.move_to(end_at),
            ],
        )
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            let children = self.parts.iter_mut().zip(&mut tree.children);
            for ((part, state), layout) in children.zip(layout.children()) {
                let part = part.as_widget_mut();
                part.operate(state, layout, renderer, operation);
            }
        });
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
        let children = self.parts.iter_mut().zip(&mut tree.children);
        for ((part, state), layout) in children.zip(layout.children()) {
            part.as_widget_mut().update(
                state, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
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
        let children = self.parts.iter().zip(&tree.children);
        let each = children
            .zip(layout.children())
            .map(|((part, state), layout)| {
                let part = part.as_widget();
                part.mouse_interaction(state, layout, cursor, viewport, renderer)
            });
        each.max().unwrap_or_default()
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
        let children = self.parts.iter().zip(&tree.children);
        for ((part, state), layout) in children.zip(layout.children()) {
            let part = part.as_widget();
            part.draw(state, renderer, theme, style, layout, cursor, viewport);
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        overlay::from_children(
            &mut self.parts,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Headline<'a, Message>> for Element<'a, Message> {
    fn from(headline: Headline<'a, Message>) -> Self {
        Element::new(headline)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Beside the words while both are read whole, and under them else.
    #[test]
    fn controls_stand_beside_words_that_leave_room() {
        // Choices: as wide as they are, or on a line of their own.
        assert_eq!(beside(900.0, 300.0, Wide::Own, 300.0), Some(300.0));
        assert_eq!(beside(400.0, 299.0, Wide::Own, 300.0), None);
        // None at all: under no words, however long those are.
        assert_eq!(beside(400.0, -20.0, Wide::Own, 0.0), Some(0.0));
        // A search: what there is, and never less than can be typed in.
        let search = Wide::Between(180.0, 320.0);
        assert_eq!(beside(900.0, 600.0, search, 320.0), Some(320.0));
        assert_eq!(beside(600.0, 250.0, search, 320.0), Some(250.0));
        assert_eq!(beside(600.0, 90.0, search, 320.0), Some(180.0));
        // In a narrow page under the words, though they may be short.
        assert_eq!(beside(400.0, 250.0, search, 320.0), None);
    }
}
