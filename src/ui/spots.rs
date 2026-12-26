//! The blocks of a page where they are, and a notebook's cells: which of
//! them are in view, told at each frame and as they are drawn ([`spot`]),
//! and the page scrolled to one of them ([`scroll_page_to`]).

use std::cell::Cell;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::operation::scrollable::{AbsoluteOffset, Scrollable};
use iced::advanced::widget::operation::{Operation, Outcome};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::widget::Id;
use iced::{Element, Event, Length, Rectangle, Size, Task, Vector, border, window};

use super::theme;
use crate::editor::mddoc::Seen;
use crate::editor::viewer::read_at;

/// How far under the top of the view a block may begin and be the one read
/// there: the page's margin, and a little more.
const UNDER_TOP: f32 = 40.0;

/// The room left over a block the page is scrolled to.
pub(crate) const OVER: f32 = 24.0;

/// How far past its block on each side the wash goes over one gone to.
const PAST: f32 = 10.0;

/// The pane a page is read in.
#[derive(Clone, Copy)]
pub(crate) struct InPane<'a> {
    pub pane: usize,
    /// What of the page is in view: told as it is drawn.
    pub seen: &'a Cell<Seen>,
    /// The block a jump landed on, washed as the line of code one lands on
    /// is.
    pub gone_to: Option<usize>,
    /// The folds of the page the reader turned (`viewer::Page::flipped`):
    /// none of what has none, a notebook's cells.
    pub flipped: Option<&'a std::collections::HashSet<u64>>,
}

/// `content`, block `item` of the page in `pane`, or its `last`: `pressed` is
/// published as it is pressed, where nothing in it takes the press.
pub(super) fn spot<'a, Message: Clone + 'a>(
    item: usize,
    last: bool,
    pane: InPane<'a>,
    pressed: Option<Message>,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    Element::new(Spot {
        item,
        last,
        pane,
        pressed,
        content: content.into(),
    })
}

/// See [`spot`].
struct Spot<'a, Message> {
    item: usize,
    last: bool,
    pane: InPane<'a>,
    pressed: Option<Message>,
    content: Element<'a, Message>,
}

impl<Message> Spot<'_, Message> {
    /// Note that it is at `bounds` of a page that has `viewport` in view.
    /// The blocks are met in their order — at a frame all of them, drawn
    /// those in view — so of those that begin by a height the last met is
    /// the one there.
    fn note(&self, bounds: Rectangle, viewport: &Rectangle) {
        let mut seen = self.pane.seen.get();
        if bounds.y <= viewport.y + UNDER_TOP {
            seen.top = self.item;
            seen.into = viewport.y - bounds.y;
        }
        if bounds.y <= viewport.y + viewport.height / 3.0 {
            seen.third = self.item;
        }
        if self.item == 0 {
            seen.begins = bounds.y;
        }
        // (Where it ends is known of the frame before.)
        let scrolled = (viewport.y - seen.begins).max(0.0);
        let left = match seen.ends > seen.begins {
            true => (seen.ends - viewport.y - viewport.height).max(0.0),
            false => f32::INFINITY,
        };
        let down = read_at(scrolled, scrolled + left, viewport.height);
        if self.item == 0 || bounds.y <= viewport.y + down {
            seen.read = self.item;
        }
        if self.last {
            seen.ends = bounds.y + bounds.height;
        }
        if bounds.y < viewport.y + viewport.height {
            seen.foot = self.item;
        }
        self.pane.seen.set(seen);
    }
}

/// What a [`Spot`] says to an operation that looks for one.
struct Number(usize);

impl<Message: Clone> Widget<Message, iced::Theme, iced::Renderer> for Spot<'_, Message> {
    fn tag(&self) -> tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> tree::State {
        self.content.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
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
        self.content.as_widget_mut().layout(tree, renderer, limits)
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
        let bounds = layout.bounds();
        self.note(bounds, viewport);
        if self.pane.gone_to == Some(self.item) {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: bounds.x - PAST,
                        y: bounds.y - PAST / 2.0,
                        width: bounds.width + 2.0 * PAST,
                        height: bounds.height + PAST,
                    },
                    border: border::rounded(6),
                    ..Default::default()
                },
                theme::read_line(),
            );
        }
        self.content
            .as_widget()
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.custom(None, layout.bounds(), &mut Number(self.item));
        self.content
            .as_widget_mut()
            .operate(tree, layout, renderer, operation);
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
        self.content.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
        match (event, &self.pressed) {
            (Event::Window(window::Event::RedrawRequested(_)), _) => {
                self.note(layout.bounds(), viewport);
            }
            (Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)), Some(pressed))
                if !shell.is_event_captured() && cursor.is_over(layout.bounds()) =>
            {
                shell.publish(pressed.clone());
            }
            _ => {}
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
        self.content
            .as_widget()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.content
            .as_widget_mut()
            .overlay(tree, layout, renderer, viewport, translation)
    }
}

/// Scroll the page `page` so that the view begins `into` its block `item`:
/// less than nothing, that much over it.
pub(crate) fn scroll_page_to(page: Id, item: usize, into: f32) -> Task<crate::Message> {
    iced::advanced::widget::operate(to_spot(page, item, into)).discard()
}

/// The operation of [`scroll_page_to`].
pub(crate) fn to_spot(page: Id, item: usize, into: f32) -> impl Operation {
    struct Find {
        page: Id,
        item: usize,
        into: f32,
        /// Whether what is met is in the page: of the scrollables with a name,
        /// it is the last met.
        within: bool,
        content_top: f32,
        top: Option<f32>,
    }
    impl Operation for Find {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
        fn scrollable(
            &mut self,
            id: Option<&Id>,
            _bounds: Rectangle,
            content_bounds: Rectangle,
            _translation: Vector,
            _state: &mut dyn Scrollable,
        ) {
            let Some(id) = id else { return };
            self.within = *id == self.page;
            if self.within {
                self.content_top = content_bounds.y;
            }
        }
        fn custom(&mut self, _id: Option<&Id>, bounds: Rectangle, state: &mut dyn std::any::Any) {
            if self.within
                && let Some(Number(item)) = state.downcast_ref()
                && *item == self.item
            {
                self.top = Some(bounds.y);
            }
        }
        fn finish(&self) -> Outcome<()> {
            match self.top {
                Some(top) => Outcome::Chain(Box::new(scrolled(
                    self.page.clone(),
                    Scroll::To(top - self.content_top + self.into),
                ))),
                None => Outcome::None,
            }
        }
    }
    Find {
        page,
        item,
        into,
        within: false,
        content_top: 0.0,
        top: None,
    }
}

/// Each of a page's items that is drawn, with where it is: what a test
/// asks of a page.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct Drawn(pub Vec<(usize, Rectangle)>);

#[cfg(test)]
impl Operation for Drawn {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn custom(&mut self, _id: Option<&Id>, bounds: Rectangle, state: &mut dyn std::any::Any) {
        if let Some(Number(item)) = state.downcast_ref() {
            self.0.push((*item, bounds));
        }
    }
}

/// How far a page is scrolled.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Scroll {
    /// To so far from its top.
    To(f32),
    /// By so many pixels, down.
    By(f32),
    /// By so many of what is in view at a time, down.
    Views(f32),
    /// To its end.
    End,
}

/// Scroll the page `page` so far.
pub(crate) fn scroll_page(page: Id, by: Scroll) -> Task<crate::Message> {
    iced::advanced::widget::operate(scrolled(page, by)).discard()
}

/// The operation of [`scroll_page`].
pub(crate) fn scrolled(page: Id, by: Scroll) -> impl Operation {
    /// How much of a view stays in it as the next is scrolled to.
    const KEPT: f32 = 48.0;
    struct Go {
        page: Id,
        by: Scroll,
    }
    impl Operation for Go {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
        fn scrollable(
            &mut self,
            id: Option<&Id>,
            bounds: Rectangle,
            content_bounds: Rectangle,
            translation: Vector,
            state: &mut dyn Scrollable,
        ) {
            if id != Some(&self.page) {
                return;
            }
            let end = (content_bounds.height - bounds.height).max(0.0);
            let view = (bounds.height - KEPT).max(bounds.height / 2.0);
            let y = match self.by {
                Scroll::To(y) => y,
                Scroll::By(y) => translation.y + y,
                Scroll::Views(many) => translation.y + many * view,
                Scroll::End => end,
            };
            state.scroll_to(AbsoluteOffset {
                x: None,
                y: Some(y.clamp(0.0, end)),
            });
        }
    }
    Go { page, by }
}
