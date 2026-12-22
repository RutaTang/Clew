//! What a wait says of itself, held back until the wait is long enough to
//! need saying (see [`late`]).

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget, mouse, overlay, renderer};
use iced::{Element, Event, Length, Rectangle, Size, Vector};
use std::time::{Duration, Instant};

/// How long a wait goes unsaid. Most of what a view is read from — an API
/// index, a file's history, a graph — is there within it.
pub(crate) const UNSAID: Duration = Duration::from_millis(800);

/// `content` — the mark or the words of a wait — drawn only once it has
/// stood where it is for [`UNSAID`]: what a view waits for mostly comes
/// sooner, and a mark drawn at once was then on screen for a moment and
/// gone, a flash in the middle of every view opened for the first time.
/// Nothing is drawn in its place until then, and nothing moves when it
/// comes: it has its room from the start.
///
/// `what` is what is waited for: another wait in the same place starts
/// its own count, the next stage of the same one does not.
pub(crate) fn late<'a, Message: 'a>(
    what: &(impl std::hash::Hash + ?Sized),
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    use std::hash::Hasher;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    what.hash(&mut hasher);
    Element::new(Late {
        key: hasher.finish(),
        content: content.into(),
    })
}

/// [`late`], of the app's busy mark ([`super::meter::working`]).
pub(crate) fn working<'a, Message: 'a>(
    what: &(impl std::hash::Hash + ?Sized),
) -> Element<'a, Message> {
    late(what, super::meter::working())
}

/// [`late`], where the wait's place said something before it and will say
/// it again after — the status line, its counts: `meanwhile` is drawn there
/// until the wait is said. Drawn empty, the place blinked: each file opened
/// took the counts away for the moment its "Loading…" was not yet drawn,
/// and drawn at once the words themselves were the blink.
pub(crate) fn late_over<'a, Message: 'a>(
    what: &(impl std::hash::Hash + ?Sized),
    content: impl Into<Element<'a, Message>>,
    meanwhile: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    use std::hash::Hasher;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    what.hash(&mut hasher);
    Element::new(Over {
        key: hasher.finish(),
        parts: [content.into(), meanwhile.into()],
    })
}

/// See [`late_over`]: the wait's words, and what is drawn until they are.
struct Over<'a, Message> {
    key: u64,
    parts: [Element<'a, Message>; 2],
}

/// The wait an [`Over`] stands for: a [`Waited`] of its own kind, so that
/// the waits a view holds back with nothing in their place are counted
/// apart (the tests' `waits_in`).
struct Stood(Waited);

impl<Message> Over<'_, Message> {
    /// Which of its parts is drawn: the wait's words once said, what
    /// stood there until then.
    fn shown(tree: &Tree) -> usize {
        usize::from(!tree.state.downcast_ref::<Stood>().0.said())
    }
}

/// The layout of an [`Over`]'s part `at`.
fn part<'l>(layout: Layout<'l>, at: usize) -> Layout<'l> {
    layout.children().nth(at).expect("both parts are laid out")
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Over<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Stood>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Stood(Waited::of(self.key)))
    }

    fn size(&self) -> Size<Length> {
        self.parts[0].as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.parts[0].as_widget().size_hint()
    }

    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        if tree.state.downcast_ref::<Stood>().0.key == self.key {
            tree.diff_children(&self.parts);
        } else {
            tree.state = self.state();
            tree.children = self.children();
        }
    }

    /// Both laid out where it is, in the room of the larger: nothing moves
    /// when the one gives way to the other.
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let nodes: Vec<layout::Node> = self
            .parts
            .iter_mut()
            .zip(&mut tree.children)
            .map(|(part, tree)| part.as_widget_mut().layout(tree, renderer, limits))
            .collect();
        let size = nodes.iter().fold(Size::ZERO, |size, node| {
            Size::new(
                size.width.max(node.size().width),
                size.height.max(node.size().height),
            )
        });
        layout::Node::with_children(size, nodes)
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
        let at = Self::shown(tree);
        self.parts[at].as_widget().draw(
            &tree.children[at],
            renderer,
            theme,
            style,
            part(layout, at),
            cursor,
            viewport,
        );
    }

    /// The wait's words are there to be found from the start, as a
    /// [`Late`]'s are.
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.parts[0].as_widget_mut().operate(
            &mut tree.children[0],
            part(layout, 0),
            renderer,
            operation,
        );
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
        let state = &mut tree.state.downcast_mut::<Stood>().0;
        if let Event::Window(iced::window::Event::RedrawRequested(now)) = event {
            let since = *state.since.get_or_insert(*now);
            state.now = Some(*now);
            if !state.said() {
                // One frame more, when the wait is to be said.
                shell.request_redraw_at(since + UNSAID);
            }
        }
        let at = Self::shown(tree);
        self.parts[at].as_widget_mut().update(
            &mut tree.children[at],
            event,
            part(layout, at),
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
        let at = Self::shown(tree);
        self.parts[at].as_widget().mouse_interaction(
            &tree.children[at],
            part(layout, at),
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
        let at = Self::shown(tree);
        self.parts[at].as_widget_mut().overlay(
            &mut tree.children[at],
            part(layout, at),
            renderer,
            viewport,
            translation,
        )
    }
}

/// See [`late`].
struct Late<'a, Message> {
    key: u64,
    content: Element<'a, Message>,
}

/// The wait a [`Late`] stands for, and how long it has been drawn for.
struct Waited {
    key: u64,
    /// The first frame it was part of, and the latest.
    since: Option<Instant>,
    now: Option<Instant>,
}

impl Waited {
    fn of(key: u64) -> Self {
        Self {
            key,
            since: None,
            now: None,
        }
    }

    /// Whether the wait has lasted long enough to be said.
    fn said(&self) -> bool {
        matches!(
            (self.since, self.now),
            (Some(since), Some(now)) if now.saturating_duration_since(since) >= UNSAID
        )
    }
}

/// A frame at `now`, as [`Late`] is told of one: for a view drawn by a test
/// as it stands once its wait has been said, pass one [`UNSAID`] before the
/// frame that draws it.
#[cfg(test)]
pub(crate) fn frame(now: Instant) -> Event {
    Event::Window(iced::window::Event::RedrawRequested(now))
}

/// How many waits `element` holds back ([`late`]).
#[cfg(test)]
pub(crate) fn waits_in<Message>(element: &Element<'_, Message>) -> usize {
    fn walk(tree: &Tree) -> usize {
        usize::from(tree.tag == tree::Tag::of::<Waited>())
            + tree.children.iter().map(walk).sum::<usize>()
    }
    walk(&Tree::new(element))
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Late<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Waited>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Waited::of(self.key))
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
        if tree.state.downcast_ref::<Waited>().key == self.key {
            tree.diff_children(std::slice::from_ref(&self.content));
        } else {
            tree.state = tree::State::new(Waited::of(self.key));
            tree.children = vec![Tree::new(&self.content)];
        }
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
        if !tree.state.downcast_ref::<Waited>().said() {
            return;
        }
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

    /// Its words are there to be found from the start, by what reads the
    /// view rather than looks at it.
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
        let state = tree.state.downcast_mut::<Waited>();
        if let Event::Window(iced::window::Event::RedrawRequested(now)) = event {
            let since = *state.since.get_or_insert(*now);
            state.now = Some(*now);
            if !state.said() {
                // One frame more, when the wait is to be said: nothing
                // else may ask for one while the view only waits.
                shell.request_redraw_at(since + UNSAID);
            }
        }
        if !state.said() {
            // Not drawn: a mark that turns asks for no frames, and there
            // is nothing under the pointer.
            return;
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
        if !tree.state.downcast_ref::<Waited>().said() {
            return mouse::Interaction::default();
        }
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
        if !tree.state.downcast_ref::<Waited>().said() {
            return None;
        }
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::window::RedrawRequest;
    use iced_test::runtime::user_interface::{Cache, State, UserInterface};

    /// What a view asked for after each frame at `at` milliseconds from the
    /// first, the wait it shows named by `what(k)` at frame `k`: the frame
    /// it asked for next, and whether its wait was drawn.
    fn frames(at: &[u64], what: impl Fn(usize) -> &'static str) -> Vec<(RedrawRequest, bool)> {
        let mut renderer = iced_test::futures::futures::executor::block_on(
            <iced::Renderer as iced::advanced::renderer::Headless>::new(
                iced::Font::default(),
                iced::Pixels(16.0),
                None,
            ),
        )
        .expect("a headless renderer");
        let t0 = Instant::now();
        let mut cache = Cache::default();
        let mut out = Vec::new();
        for (k, &ms) in at.iter().enumerate() {
            let view = iced::widget::center(working::<()>(what(k)));
            let mut ui = UserInterface::build(view, Size::new(100.0, 40.0), cache, &mut renderer);
            let (state, _) = ui.update(
                &[frame(t0 + Duration::from_millis(ms))],
                mouse::Cursor::Unavailable,
                &mut renderer,
                &mut iced::advanced::clipboard::Null,
                &mut Vec::new(),
            );
            let asked = match state {
                State::Updated { redraw_request, .. } => redraw_request,
                State::Outdated => RedrawRequest::Wait,
            };
            cache = ui.into_cache();
            // The mark turns, and so asks for every frame, only once it is
            // drawn.
            out.push((asked, asked == RedrawRequest::NextFrame));
        }
        out
    }

    /// A wait shorter than [`UNSAID`] draws nothing and asks for one frame:
    /// the one at which it would be said. Past it, its mark turns.
    #[test]
    fn a_wait_is_said_only_once_it_has_lasted() {
        let unsaid = UNSAID.as_millis() as u64;
        let got = frames(&[0, 16, unsaid / 2, unsaid, unsaid + 16], |_| "docs");
        for (asked, said) in &got[..3] {
            assert!(!said, "nothing is drawn yet");
            assert!(
                matches!(asked, RedrawRequest::At(_)),
                "one frame, when the wait is to be said: {asked:?}"
            );
        }
        assert!(got[3].1 && got[4].1, "said from there on: {got:?}");
    }

    /// What stood in a wait's place is drawn there until the wait is said,
    /// and the wait's own from then on ([`late_over`]): each where it would
    /// stand alone.
    #[test]
    fn what_stood_there_is_drawn_until_the_wait_is_said() {
        use iced::advanced::renderer::{Headless, Style};
        use iced::widget::{container, space};
        const SIDE: u32 = 40;
        let mut renderer = iced_test::futures::futures::executor::block_on(
            <iced::Renderer as Headless>::new(iced::Font::default(), iced::Pixels(16.0), None),
        )
        .expect("a headless renderer");
        let filled = |color: iced::Color, side: f32| {
            container(space().width(side).height(side))
                .style(move |_| container::Style::default().background(color))
        };
        let (red, blue) = (
            iced::Color::from_rgb8(255, 0, 0),
            iced::Color::from_rgb8(0, 0, 255),
        );
        let t0 = Instant::now();
        let unsaid = UNSAID.as_millis() as u64;
        let mut cache = Cache::default();
        // What is drawn at (10, 10) and at (30, 30) after each frame.
        let mut seen = Vec::new();
        for ms in [0, unsaid / 2, unsaid + 16] {
            let view: Element<'_, ()> = late_over("load", filled(red, 20.0), filled(blue, 40.0));
            let size = Size::new(SIDE as f32, SIDE as f32);
            let mut ui = UserInterface::build(view, size, cache, &mut renderer);
            let _ = ui.update(
                &[frame(t0 + Duration::from_millis(ms))],
                mouse::Cursor::Unavailable,
                &mut renderer,
                &mut iced::advanced::clipboard::Null,
                &mut Vec::new(),
            );
            let style = Style {
                text_color: iced::Color::BLACK,
            };
            let cursor = mouse::Cursor::Unavailable;
            ui.draw(&mut renderer, &iced::Theme::Light, &style, cursor);
            let pixels = renderer.screenshot(Size::new(SIDE, SIDE), 1.0, iced::Color::WHITE);
            let at = |x: u32, y: u32| {
                let at = 4 * (y * SIDE + x) as usize;
                [pixels[at], pixels[at + 1], pixels[at + 2]]
            };
            seen.push((at(10, 10), at(30, 30)));
            cache = ui.into_cache();
        }
        let (red, blue, white) = ([255, 0, 0], [0, 0, 255], [255, 255, 255]);
        assert_eq!(seen[0], (blue, blue), "what stood there, at first");
        assert_eq!(seen[1], (blue, blue), "and until the wait has lasted");
        assert_eq!(seen[2], (red, white), "then the wait's own, alone");
    }

    /// Another wait in the same place starts its own count; the same one,
    /// drawn again, goes on with its own.
    #[test]
    fn another_wait_in_its_place_starts_again() {
        let unsaid = UNSAID.as_millis() as u64;
        let got = frames(&[0, unsaid, unsaid + 16, 2 * unsaid + 16], |k| match k {
            0 | 1 => "docs",
            _ => "history",
        });
        assert!(!got[0].1 && got[1].1, "the first, said in its time");
        assert!(!got[2].1, "the next is not said on the first one's count");
        assert!(got[3].1, "and is, in its own time");
    }
}
