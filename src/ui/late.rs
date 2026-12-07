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
