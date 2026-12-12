//! A question's answers, reporting where they are laid out (see [`placed`]).

use std::cell::Cell;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget, mouse, overlay, renderer};
use iced::{Element, Event, Length, Rectangle, Size, Vector};

use crate::Message;
use crate::app::model::Question;

/// What a question's view needs of the gate its Allow goes through
/// (`App::may_allow`): whether the Allow counts, whether it is drawn as a
/// button to press all the same (`App::looks_ready`), and — to report where
/// the answers are now ([`placed`]) — which question it is and where its
/// answers were last laid out. A bare `bool` (a view drawn on its own, in a
/// test) reports nothing.
#[derive(Debug, Clone)]
pub(crate) struct Asked {
    pub ready: bool,
    /// A button to press to look at, whether or not it counts yet
    /// (`ui::press::Press::on_press_held`).
    pub lit: bool,
    pub report: Option<(Question, Option<Option<Rectangle>>)>,
    /// Report the pointer moving over it too (`App::arm_on_enter`).
    pub arm: bool,
}

impl From<bool> for Asked {
    fn from(ready: bool) -> Self {
        Asked {
            ready,
            lit: ready,
            report: None,
            arm: false,
        }
    }
}

/// `content` — a question, its answers in it — reporting where it is laid
/// out, as `Message::Placed`, whenever that is not where `asked` last had
/// it: its bounds, or none when not all of it is in view (past the window
/// or a scrollable's edge) or it was given less room than it takes (a panel
/// too low for it). The gate counts a question's delay from when its
/// answers last moved: one that moved — the window resized, the panel
/// dragged, what is around it wrapped anew — or came into view was not read
/// where it is. Each question is drawn once: two views of one, at two
/// places, would each report against the other's.
pub(crate) fn placed<'a>(
    asked: &Asked,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let content = content.into();
    match &asked.report {
        None => content,
        Some((question, known)) => Element::new(Placed {
            question: question.clone(),
            known: *known,
            arm: asked.arm,
            content,
        }),
    }
}

thread_local! {
    /// The window is being asked for its overlays inside a question's own
    /// view (`Placed::overlay`).
    static IN_QUESTION: Cell<bool> = const { Cell::new(false) };
    /// A question's own tooltip gave its bubble in this asking.
    static OWN_TIP: Cell<bool> = const { Cell::new(false) };
    /// This asking leaves a question's own tooltips out: what else is open.
    static WITHOUT_OWN_TIPS: Cell<bool> = const { Cell::new(false) };
}

/// `flag` set for as long as this lives, then as it was.
struct Set(&'static std::thread::LocalKey<Cell<bool>>, bool);

impl Set {
    fn on(flag: &'static std::thread::LocalKey<Cell<bool>>) -> Self {
        Set(flag, flag.replace(true))
    }
}

impl Drop for Set {
    fn drop(&mut self) {
        self.0.set(self.1);
    }
}

/// A tooltip shown where the pointer rests on what it names, about to
/// give its bubble: whether to. A question's own is noted — it hides none
/// of the question's answers from the pointer that rests on one of its
/// controls, so the question stays within reach under it
/// ([`watch_overlays`]) — and left out of the asking that looks for what
/// else is open. Not for a tooltip clicked to stay: that one keeps its
/// place while the pointer goes elsewhere, over an answer perhaps.
pub(crate) fn hover_tip_given() -> bool {
    if !IN_QUESTION.get() {
        return true;
    }
    OWN_TIP.set(true);
    !WITHOUT_OWN_TIPS.get()
}

/// See [`placed`].
struct Placed<'a> {
    question: Question,
    /// Where the app has it (`None`: nowhere yet).
    known: Option<Option<Rectangle>>,
    /// Report the pointer moving over it, as `Message::Armed`.
    arm: bool,
    content: Element<'a, Message>,
}

/// What [`Placed`] keeps between frames.
#[derive(Default)]
struct State {
    /// Laid out in less room than it takes.
    squeezed: bool,
    /// What it reported in this view, for which question: said once for
    /// all the events of a frame, and again in the next view if the app
    /// does not have it (it dropped it: the window moved).
    reported: Option<(Question, Option<Rectangle>)>,
    /// Where over it the mouse pointer was when last told (see `update`):
    /// `None` off it, gone from the window, or not told yet.
    pointer: Option<iced::Point>,
    /// It has had an event (where `arm` is): where the pointer was at the
    /// first is told then, whatever the event.
    seen: bool,
    /// A mouse button is held, pressed over it: what moves with it is the
    /// user's own (a click's wobble), and where it ended is told at the
    /// next press or the release.
    held: bool,
}

/// Whether `inner` lies within `outer`, give or take rounding.
fn within(outer: &Rectangle, inner: &Rectangle) -> bool {
    const SLACK: f32 = 0.5;
    inner.x >= outer.x - SLACK
        && inner.y >= outer.y - SLACK
        && inner.x + inner.width <= outer.x + outer.width + SLACK
        && inner.y + inner.height <= outer.y + outer.height + SLACK
}

impl Widget<Message, iced::Theme, iced::Renderer> for Placed<'_> {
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
        // A view built anew, from what the app has now.
        tree.state.downcast_mut::<State>().reported = None;
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        // The room it takes, as wide as it may be and as tall as it likes;
        // then the room it has — last, so its widgets keep what that left.
        let free = layout::Limits::new(Size::ZERO, Size::new(limits.max().width, f32::INFINITY));
        let wanted = self
            .content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, &free)
            .size();
        let node = self
            .content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        let got = node.size();
        tree.state.downcast_mut::<State>().squeezed =
            got.height + 0.5 < wanted.height || got.width + 0.5 < wanted.width;
        node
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
        // Where it is, said ahead of what the event does to it: a release
        // that is the first event after a move is an Allow only after the
        // move.
        let bounds = layout.bounds();
        let state = tree.state.downcast_mut::<State>();
        let place = (!state.squeezed
            && bounds.width > 0.0
            && bounds.height > 0.0
            && within(viewport, &bounds))
        .then_some(bounds);
        // Where nothing tells the window it moved (Wayland), the window
        // moved under a resting pointer is seen only as the pointer moving
        // over what is in it — onto it, or within it, an Allow coming under
        // the pointer while it rested on the question's text or on Deny:
        // then that counts its delay anew, as a move would.
        // The mouse's own moves only: a finger presses where its user
        // looks, its tap moving the cursor there (iced's touch is the
        // cursor too) — taken for a move, no tap would ever answer.
        // A hold over it ended: where the pointer is now is told after the
        // release is judged.
        let mut released = false;
        // Moved to where it is now: the delay anew, where it came over.
        let moved = |state: &mut State, shell: &mut Shell<'_, Message>| {
            let pointer = cursor.position_over(bounds);
            if pointer.is_some() && pointer != state.pointer {
                shell.publish(Message::Armed(self.question.clone()));
            }
            state.pointer = pointer;
        };
        if self.arm {
            // Where the pointer is as it comes up, told at its first event,
            // whatever that is (a redraw, a scroll): the delay anew, which its
            // coming up began already, and the pointer resting there known —
            // so its first click there, once the delay has run, is no move
            // onto it. Left untold, the next card drawn where the last was
            // answered lost its first click.
            if !std::mem::replace(&mut state.seen, true) {
                moved(state, shell);
            }
            match event {
                // Where a press is is where the pointer is, told before the
                // press reaches the Allow: a frame's events come in a batch
                // with the pointer where it ended, so a press and a release
                // around a move onto the Allow (the window moved under the
                // press) are seen at once, on the Allow; and a press of
                // another button during a hold, the pointer moved onto the
                // Allow since, is a press on an Allow not seen to come under
                // it. A first press over it begins a hold.
                Event::Mouse(mouse::Event::ButtonPressed(_)) => {
                    moved(state, shell);
                    state.held |= cursor.is_over(bounds);
                }
                // Let go of where it was taken: what it lands on answers only
                // if the press began on it (a button's way), and a press on
                // an Allow that counted was the user's own — wherever the
                // pointer went while held. Where it is now is told after.
                Event::Mouse(mouse::Event::ButtonReleased(_)) => {
                    released = std::mem::take(&mut state.held);
                }
                // A hold ends with the pointer gone from the window, its
                // release seen elsewhere (a drag of the window, which the
                // window system takes over).
                Event::Mouse(mouse::Event::CursorLeft) => {
                    state.pointer = None;
                    state.held = false;
                }
                Event::Mouse(mouse::Event::CursorEntered) => {
                    state.held = false;
                    moved(state, shell);
                }
                Event::Mouse(mouse::Event::CursorMoved { .. }) if !state.held => {
                    moved(state, shell)
                }
                _ => {}
            }
        }
        if self.known != Some(place)
            && state.reported.as_ref() != Some(&(self.question.clone(), place))
        {
            // Once for this view: one frame's events come in a batch. For
            // this question: another drawn in its place, alike, is not the
            // one reported.
            state.reported = Some((self.question.clone(), place));
            shell.publish(Message::Placed {
                question: self.question.clone(),
                place,
            });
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
        // A hold over it ended: where the pointer is now counts its delay
        // anew for what comes next — after the release itself is judged, so
        // a click's own wobble does not void it.
        if released {
            moved(tree.state.downcast_mut::<State>(), shell);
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
        // What is asked under here is the question's own (`hover_tip_given`).
        let _within = Set::on(&IN_QUESTION);
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

/// What the app has of what [`watch_overlays`] reports, and the window's
/// corners it draws `content` with.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Known {
    /// Whether a widget draws an overlay of its own.
    pub(crate) overlay_open: bool,
    /// Whether iced's software renderer draws the window.
    pub(crate) software_renderer: bool,
    /// The radius of the window's corners inside its frame, for what
    /// reaches them to round its own to (`theme::window_corners`).
    pub(crate) corners: f32,
}

/// `content` — the whole window — reporting the window's focus and its
/// moves as they come, ahead of the events after them; as
/// `Message::OverlayOpen`, whether a widget in it draws an overlay of its
/// own now (a picker's menu, a tooltip, …) whenever that is not what the
/// app has (`known`); and which of iced's renderers draws the window, when
/// that is not what the app has either (`WindowMsg::SoftwareRenderer`):
/// the software one leaves no corner clear. iced
/// draws such an overlay over everything, so it may hide any question:
/// read from what is drawn, frame by frame, it cannot be left standing by
/// a picker taken away with its menu open, nor dropped by one picker's
/// close while another opens. Not a question's own tooltip, shown where
/// the pointer rests on one of its controls ([`hover_tip_given`]): it
/// comes up beside what the pointer is on, and a press there lands on that
/// — counted, "Open Without Setup" went dead under the pointer as its
/// tooltip came up, and again each time the pointer came back. `content`
/// is drawn with the window's corners as `known` says
/// (`theme::with_window_corners`).
pub(crate) fn watch_overlays<'a>(
    known: Known,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    Element::new(Overlays {
        known,
        content: content.into(),
    })
}

/// See [`watch_overlays`].
struct Overlays<'a> {
    known: Known,
    content: Element<'a, Message>,
}

/// What [`Overlays`] keeps between frames.
#[derive(Default)]
struct Seen {
    /// Whether the content gave an overlay when last asked (iced asks at
    /// the start of every frame's events, and to draw).
    open: bool,
    /// What it reported in this view.
    reported: Option<bool>,
    /// Whether it reported the renderer in this view.
    renderer_told: bool,
}

impl Widget<Message, iced::Theme, iced::Renderer> for Overlays<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Seen>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Seen::default())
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
        let seen = tree.state.downcast_mut::<Seen>();
        seen.reported = None;
        seen.renderer_told = false;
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
        crate::theme::with_window_corners(self.known.corners, || {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                layout,
                cursor,
                viewport,
            );
        });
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
        // The window's focus coming or going, and the window moving, told
        // from here — not from a subscription to them, whose messages come
        // after the ones the same batch's press and release send: the tap
        // that raised the window, landing on an Allow, came before the
        // focus that makes its question wait.
        use iced::window::Event as Window;
        match event {
            Event::Window(Window::Focused) => {
                shell.publish(Message::Window(crate::WindowMsg::FocusChanged(true)));
            }
            Event::Window(Window::Unfocused) => {
                shell.publish(Message::Window(crate::WindowMsg::FocusChanged(false)));
            }
            Event::Window(Window::Moved(_) | Window::Rescaled(_)) => {
                shell.publish(Message::Window(crate::WindowMsg::Moved));
            }
            _ => {}
        }
        // Said ahead of what the event does, as `placed` says where it is.
        let seen = tree.state.downcast_mut::<Seen>();
        if seen.open != self.known.overlay_open && seen.reported != Some(seen.open) {
            seen.reported = Some(seen.open);
            shell.publish(Message::OverlayOpen(seen.open));
        }
        // The renderer the window is drawn with (iced falls back to its
        // software one where it finds no GPU to draw with).
        let software = matches!(renderer, iced::Renderer::Secondary(_));
        if software != self.known.software_renderer && !seen.renderer_told {
            seen.renderer_told = true;
            shell.publish(Message::Window(crate::WindowMsg::SoftwareRenderer(
                software,
            )));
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
        let (seen, children) = (&mut tree.state, &mut tree.children);
        // Asked first for what is open: anything, and whether a question's
        // own tooltip is among it — then, where one is, asked without
        // those for what else is.
        OWN_TIP.set(false);
        let any = self
            .content
            .as_widget_mut()
            .overlay(&mut children[0], layout, renderer, viewport, translation)
            .is_some();
        let open = if any && OWN_TIP.replace(false) {
            let _without = Set::on(&WITHOUT_OWN_TIPS);
            self.content
                .as_widget_mut()
                .overlay(&mut children[0], layout, renderer, viewport, translation)
                .is_some()
        } else {
            any
        };
        seen.downcast_mut::<Seen>().open = open;
        if !any {
            return None;
        }
        self.content.as_widget_mut().overlay(
            &mut children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Asked, placed, watch_overlays};
    use crate::Message;
    use crate::app::model::Question;
    use iced::advanced::clipboard;
    use iced::widget::{button, column, space};
    use iced::{Event, Font, Pixels, Point, Rectangle, Size, mouse};
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    use std::cell::Cell;

    /// A release that is the first event after a move — what is above the
    /// question grew while its Allow was held — is told after where the
    /// Allow is now: the gate has the move before it has the answer.
    #[test]
    fn where_it_is_is_said_before_what_the_event_does() {
        let mut renderer = iced_test::futures::futures::executor::block_on(
            <iced::Renderer as iced::advanced::renderer::Headless>::new(
                Font::with_name("Fira Sans"),
                Pixels(16.0),
                None,
            ),
        )
        .expect("a headless renderer");
        let question = Question::LspConsent(1);
        let view =
            |above: f32, known: Option<Option<Rectangle>>| -> iced::Element<'static, Message> {
                let asked = Asked {
                    ready: true,
                    lit: true,
                    report: Some((question.clone(), known)),
                    arm: false,
                };
                column![
                    space().height(above),
                    placed(&asked, button("Allow").height(60).on_press(Message::Noop)),
                ]
                .into()
            };
        let cursor = mouse::Cursor::Available(Point::new(20.0, 30.0));
        let mut sent: Vec<Message> = Vec::new();
        let size = Size::new(200.0, 200.0);
        // (Not of no height: a column leaves that out, and the button's
        // state would move with it.)
        let mut ui = UserInterface::build(view(1.0, None), size, Cache::default(), &mut renderer);
        let press = [Event::Mouse(mouse::Event::ButtonPressed(
            mouse::Button::Left,
        ))];
        let _ = ui.update(
            &press,
            cursor,
            &mut renderer,
            &mut clipboard::Null,
            &mut sent,
        );
        let first = match sent.as_slice() {
            [
                Message::Placed {
                    place: Some(at), ..
                },
            ] => *at,
            other => panic!("{other:?}"),
        };
        let cache = ui.into_cache();
        sent.clear();
        let mut ui = UserInterface::build(view(5.0, Some(Some(first))), size, cache, &mut renderer);
        let release = [Event::Mouse(mouse::Event::ButtonReleased(
            mouse::Button::Left,
        ))];
        let _ = ui.update(
            &release,
            cursor,
            &mut renderer,
            &mut clipboard::Null,
            &mut sent,
        );
        assert!(
            matches!(
                sent.as_slice(),
                [Message::Placed { place: Some(at), .. }, Message::Noop] if at.y == first.y + 4.0
            ),
            "{sent:?}"
        );

        // So with the window's overlays: a release that is the first event
        // after a menu went is told after it went.
        // Told the renderer it has: what it would say of that is not what
        // this is about.
        let software = matches!(renderer, iced::Renderer::Secondary(_));
        let view = |known: bool| -> iced::Element<'static, Message> {
            let known = super::Known {
                overlay_open: known,
                software_renderer: software,
                corners: 0.0,
            };
            watch_overlays(known, button("Allow").height(60).on_press(Message::Noop))
        };
        sent.clear();
        let mut ui = UserInterface::build(view(true), size, Cache::default(), &mut renderer);
        let _ = ui.update(
            &press,
            cursor,
            &mut renderer,
            &mut clipboard::Null,
            &mut sent,
        );
        assert!(
            matches!(sent.as_slice(), [Message::OverlayOpen(false)]),
            "{sent:?}"
        );
        let cache = ui.into_cache();
        sent.clear();
        // The app has not had it yet.
        let mut ui = UserInterface::build(view(true), size, cache, &mut renderer);
        let _ = ui.update(
            &release,
            cursor,
            &mut renderer,
            &mut clipboard::Null,
            &mut sent,
        );
        assert!(
            matches!(
                sent.as_slice(),
                [Message::OverlayOpen(false), Message::Noop]
            ),
            "{sent:?}"
        );
    }

    /// A question's own tooltip, shown where the pointer rests on one of
    /// its controls, is no overlay over it; a tooltip elsewhere is, one of
    /// its own clicked to stay is, and its own is not counted out while
    /// another overlay is up beside it.
    #[test]
    fn a_questions_own_resting_tooltip_is_no_overlay_over_it() {
        use crate::ui::tip::tip;
        use iced::widget::text;
        use iced::widget::tooltip::Position;
        let mut renderer = iced_test::futures::futures::executor::block_on(
            <iced::Renderer as iced::advanced::renderer::Headless>::new(
                Font::with_name("Fira Sans"),
                Pixels(16.0),
                None,
            ),
        )
        .expect("a headless renderer");
        let software = matches!(renderer, iced::Renderer::Secondary(_));
        let question = Question::LspConsent(1);
        // Four controls, each 40 high, each with a tooltip: one outside the
        // question, one outside clicked to stay, the question's Allow, and
        // the question's ⓘ, clicked to stay.
        let view = |open: bool| -> iced::Element<'static, Message> {
            let control = |name: &'static str| button(name).height(40).on_press(Message::Noop);
            let asked = Asked {
                ready: true,
                lit: true,
                report: None,
                arm: false,
            };
            let asked = Asked {
                report: Some((question.clone(), Some(None))),
                ..asked
            };
            let known = super::Known {
                overlay_open: open,
                software_renderer: software,
                corners: 0.0,
            };
            watch_overlays(
                known,
                column![
                    tip(control("Outside"), text("outside"), Position::Right),
                    tip(control("Pin"), text("pinned"), Position::Right).sticky(),
                    placed(
                        &asked,
                        column![
                            tip(control("Allow"), text("allow"), Position::Right),
                            tip(control("Info"), text("info"), Position::Right).sticky(),
                        ],
                    ),
                    space().height(140),
                ],
            )
        };
        let size = Size::new(300.0, 300.0);
        let mut cache = Cache::default();
        let open = Cell::new(false);
        // The pointer at `y`, with `events`, then a frame drawn: what the
        // window says of its overlays, taken as the app takes it.
        let mut frame = |events: &[Event], y: f32| -> Vec<bool> {
            let cursor = mouse::Cursor::Available(Point::new(20.0, y));
            let redraw = [Event::Window(iced::window::Event::RedrawRequested(
                std::time::Instant::now(),
            ))];
            let mut said = Vec::new();
            for events in [events, &redraw, &redraw] {
                let mut sent: Vec<Message> = Vec::new();
                let mut ui = UserInterface::build(
                    view(open.get()),
                    size,
                    std::mem::take(&mut cache),
                    &mut renderer,
                );
                let _ = ui.update(
                    events,
                    cursor,
                    &mut renderer,
                    &mut clipboard::Null,
                    &mut sent,
                );
                cache = ui.into_cache();
                for message in sent {
                    if let Message::OverlayOpen(now) = message {
                        open.set(now);
                        said.push(now);
                    }
                }
            }
            said
        };
        let moved = |y: f32| {
            [Event::Mouse(mouse::Event::CursorMoved {
                position: Point::new(20.0, y),
            })]
        };
        let click = [
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        ];
        let (outside, pin, allow, info, nowhere) = (20.0, 60.0, 100.0, 140.0, 250.0);
        crate::ui::tip::warm_now();

        // Resting on the question's Allow: its tooltip, and nothing said.
        assert_eq!(frame(&moved(allow), allow), [] as [bool; 0]);
        // On a control outside it: an overlay, as before.
        assert_eq!(frame(&moved(outside), outside), [true]);
        assert_eq!(frame(&moved(nowhere), nowhere), [false]);
        // The question's ⓘ rested on is its own too; clicked to stay, its
        // words keep their place wherever the pointer goes: an overlay.
        assert_eq!(frame(&moved(info), info), [] as [bool; 0]);
        let _ = frame(&moved(info), info);
        assert_eq!(frame(&click, info), [true]);
        assert_eq!(frame(&moved(allow), allow), [] as [bool; 0]);
        assert!(open.get(), "still up, the pointer elsewhere");
        let _ = frame(&moved(nowhere), nowhere);
        assert_eq!(frame(&click, nowhere), [false]);
        // Another's kept up, the question's own beside it is not counted
        // out: the other is still over the window.
        assert_eq!(frame(&moved(pin), pin), [true]);
        assert_eq!(frame(&click, pin), [] as [bool; 0], "kept up");
        assert_eq!(frame(&moved(allow), allow), [] as [bool; 0]);
        assert!(open.get(), "the other one is still up");
        let _ = frame(&moved(nowhere), nowhere);
        assert_eq!(frame(&click, nowhere), [false]);
    }
}
