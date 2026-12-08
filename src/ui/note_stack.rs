//! The margin's notes, each placed level with its function (see [`stack`]).

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::{Element, Event, Length, Point, Rectangle, Size, Vector};

/// Where a note of the [`stack`] stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Place {
    /// A note `height` tall with its top at `y` — or under the note above
    /// it, where the two would overlap. One over the raised card's `y` is
    /// left out where it would lie under the card; one from there on goes
    /// under the card.
    Plain { y: f32, height: f32 },
    /// The raised card: as tall as it lays out — what it says and its
    /// actions — up to the stack's foot, where what it says scrolls (and
    /// never under `least`); or `height` tall, where it is given one. Its
    /// top at `y`, or as much higher as keeps it whole above the foot.
    Raised {
        y: f32,
        height: Option<f32>,
        least: f32,
    },
}

/// `notes`, each where its [`Place`] puts it, in a stack as large as it is
/// given; `foot` is kept clear under the raised card, and `gap` between
/// notes that would touch.
///
/// The raised card is placed first, at the height it lays out at: a column
/// of fixed heights had to be told how tall the card would be before it was
/// drawn, and the guess — its words measured as plain text, where they are
/// set with chips of code wider than their letters — came out lines short,
/// the summary's last line cut through over the card's actions. The notes
/// round it then keep clear of it: one that would lie under it is left out,
/// where it pushed the card down, off its function and past the foot.
pub(crate) fn stack<'a, Message: 'a>(
    notes: Vec<(Place, Element<'a, Message>)>,
    foot: f32,
    gap: f32,
) -> Element<'a, Message> {
    let (places, notes) = notes.into_iter().unzip();
    Element::new(Stack {
        places,
        notes,
        foot,
        gap,
    })
}

struct Stack<'a, Message> {
    places: Vec<Place>,
    notes: Vec<Element<'a, Message>>,
    foot: f32,
    gap: f32,
}

/// Which notes the last layout left out.
#[derive(Debug, Default)]
struct State {
    left_out: Vec<bool>,
}

impl<Message> Stack<'_, Message> {
    /// Whether the `index`th note is drawn, as the last layout left it.
    fn shown(tree: &Tree, index: usize) -> bool {
        !tree
            .state
            .downcast_ref::<State>()
            .left_out
            .get(index)
            .copied()
            .unwrap_or(false)
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Stack<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn children(&self) -> Vec<Tree> {
        self.notes.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.notes);
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let size = limits.max();
        let width = size.width;
        let exact =
            |height: f32| layout::Limits::new(Size::new(width, height), Size::new(width, height));
        let mut nodes = vec![layout::Node::default(); self.notes.len()];
        let mut left_out = vec![false; self.notes.len()];
        // The raised card first: the rest stand round it. Where its
        // function is, and where the card itself begins and ends.
        let mut card: Option<(f32, f32, f32)> = None;
        for (i, place) in self.places.iter().enumerate() {
            let Place::Raised { y, height, least } = *place else {
                continue;
            };
            let note = self.notes[i].as_widget_mut();
            let state = &mut tree.children[i];
            let room = (size.height - self.foot).max(least);
            let node = match height {
                Some(height) => note.layout(state, renderer, &exact(height)),
                None => {
                    // As tall as it is: every height in it that fills is
                    // its content's (what it says does not scroll).
                    let whole = note.layout(
                        state,
                        renderer,
                        &layout::Limits::with_compression(
                            Size::new(width, 0.0),
                            Size::new(width, f32::INFINITY),
                            Size::new(false, true),
                        ),
                    );
                    if whole.size().height <= room {
                        whole
                    } else {
                        note.layout(state, renderer, &exact(room))
                    }
                }
            };
            let height = node.size().height;
            let top = y.min(size.height - self.foot - height).max(0.0);
            card = Some((y, top, top + height));
            nodes[i] = node.move_to(Point::new(0.0, top));
        }
        // The plain notes from the top down, each level with its function
        // or just under the one above.
        let mut plain: Vec<(usize, f32, f32)> = self
            .places
            .iter()
            .enumerate()
            .filter_map(|(i, place)| match *place {
                Place::Plain { y, height } => Some((i, y, height)),
                Place::Raised { .. } => None,
            })
            .collect();
        plain.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut floor = 0.0_f32;
        for (i, y, height) in plain {
            let mut top = y.max(floor);
            if let Some((card_y, card_top, card_end)) = card {
                // By its function's place, not the card's: raised to stay
                // above the foot, the card had the note of the function
                // over its own under it.
                if y < card_y {
                    if top + height + self.gap > card_top {
                        left_out[i] = true;
                        continue;
                    }
                } else {
                    top = top.max(card_end + self.gap);
                }
            }
            nodes[i] = self.notes[i]
                .as_widget_mut()
                .layout(&mut tree.children[i], renderer, &exact(height))
                .move_to(Point::new(0.0, top));
            floor = top + height + self.gap;
        }
        tree.state.downcast_mut::<State>().left_out = left_out;
        layout::Node::with_children(size, nodes)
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
            for (i, (note, layout)) in self.notes.iter_mut().zip(layout.children()).enumerate() {
                if Self::shown(tree, i) {
                    note.as_widget_mut().operate(
                        &mut tree.children[i],
                        layout,
                        renderer,
                        operation,
                    );
                }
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
        for (i, (note, layout)) in self.notes.iter_mut().zip(layout.children()).enumerate() {
            if Self::shown(tree, i) {
                note.as_widget_mut().update(
                    &mut tree.children[i],
                    event,
                    layout,
                    cursor,
                    renderer,
                    clipboard,
                    shell,
                    viewport,
                );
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
        self.notes
            .iter()
            .zip(layout.children())
            .enumerate()
            .filter(|(i, _)| Self::shown(tree, *i))
            .map(|(i, (note, layout))| {
                note.as_widget().mouse_interaction(
                    &tree.children[i],
                    layout,
                    cursor,
                    viewport,
                    renderer,
                )
            })
            .max()
            .unwrap_or_default()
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
        let Some(seen) = layout.bounds().intersection(viewport) else {
            return;
        };
        for (i, (note, layout)) in self.notes.iter().zip(layout.children()).enumerate() {
            if Self::shown(tree, i) && layout.bounds().intersects(&seen) {
                note.as_widget().draw(
                    &tree.children[i],
                    renderer,
                    theme,
                    style,
                    layout,
                    cursor,
                    &seen,
                );
            }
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
        let left_out = tree.state.downcast_ref::<State>().left_out.clone();
        let over: Vec<_> = self
            .notes
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
            .enumerate()
            .filter(|(i, _)| !left_out.get(*i).copied().unwrap_or(false))
            .filter_map(|(_, ((note, state), layout))| {
                note.as_widget_mut()
                    .overlay(state, layout, renderer, viewport, translation)
            })
            .collect();
        (!over.is_empty()).then(|| overlay::Group::with_children(over).overlay())
    }
}

#[cfg(test)]
mod tests {
    use super::{Place, stack};
    use iced::advanced::layout::Limits;
    use iced::advanced::widget::Tree;
    use iced::widget::{column, container, scrollable, space};
    use iced::{Fill, Size};

    /// Where the stack lays `notes` out in 300 by 400: each note's top and
    /// height, in the order given (`None` for one left out).
    fn laid(notes: Vec<(Place, iced::Element<'_, ()>)>, foot: f32) -> Vec<Option<(f32, f32)>> {
        let renderer = iced_test::futures::futures::executor::block_on(
            <iced::Renderer as iced::advanced::renderer::Headless>::new(
                iced::Font::DEFAULT,
                iced::Pixels(16.0),
                None,
            ),
        )
        .expect("a headless renderer");
        let mut element = stack(notes, foot, 8.0);
        let mut tree = Tree::new(&element);
        let node = element.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &Limits::new(Size::ZERO, Size::new(300.0, 400.0)),
        );
        let left_out = tree.state.downcast_ref::<super::State>().left_out.clone();
        node.children()
            .iter()
            .zip(left_out)
            .map(|(n, out)| (!out).then(|| (n.bounds().y, n.bounds().height)))
            .collect()
    }

    /// A card as the margin's is built: words that scroll, filling what
    /// height it is given, over a row of actions.
    fn card<'a>(words: f32) -> iced::Element<'a, ()> {
        container(column![
            scrollable(space().height(words)).height(Fill),
            space().height(30.0)
        ])
        .height(Fill)
        .into()
    }

    fn plain<'a>() -> iced::Element<'a, ()> {
        space().height(Fill).into()
    }

    fn raised(y: f32) -> Place {
        Place::Raised {
            y,
            height: None,
            least: 60.0,
        }
    }

    /// The raised card is as tall as what it says and its actions, level
    /// with its function — raised only as far as keeps it above the foot,
    /// and no taller than the room there is.
    #[test]
    fn the_raised_card_is_as_tall_as_it_lays_out() {
        assert_eq!(
            laid(vec![(raised(50.0), card(70.0))], 0.0),
            [Some((50.0, 100.0))]
        );
        // Low in the stack: raised to end at the foot.
        assert_eq!(
            laid(vec![(raised(350.0), card(70.0))], 20.0),
            [Some((280.0, 100.0))]
        );
        // More than the stack holds: all of it, and its words scroll.
        assert_eq!(
            laid(vec![(raised(50.0), card(900.0))], 20.0),
            [Some((0.0, 380.0))]
        );
        // Given a height, it has that.
        assert_eq!(
            laid(
                vec![(
                    Place::Raised {
                        y: 10.0,
                        height: Some(250.0),
                        least: 60.0
                    },
                    card(70.0)
                )],
                0.0
            ),
            [Some((10.0, 250.0))]
        );
    }

    /// The notes round the card keep clear of it: one above that would lie
    /// under it is left out — it pushed the card down, past the foot — and
    /// those level with it go under it; notes that would overlap each
    /// other stand one under the other.
    #[test]
    fn plain_notes_keep_clear_of_the_raised_card() {
        let note = |y| (Place::Plain { y, height: 100.0 }, plain());
        assert_eq!(
            laid(
                vec![
                    note(0.0),
                    note(150.0),
                    (raised(200.0), card(70.0)),
                    note(220.0),
                    note(240.0),
                ],
                0.0
            ),
            [
                Some((0.0, 100.0)),
                None,
                Some((200.0, 100.0)),
                Some((308.0, 100.0)),
                Some((416.0, 100.0)),
            ]
        );
        // Raised to stay above the foot, the card keeps the note of the
        // function over its own from under it.
        assert_eq!(
            laid(
                vec![note(320.0), (raised(350.0), card(70.0)), note(360.0)],
                0.0
            ),
            [None, Some((300.0, 100.0)), Some((408.0, 100.0))]
        );
        // With no card, each under the one above where they would overlap.
        assert_eq!(
            laid(vec![note(0.0), note(50.0), note(300.0)], 0.0),
            [
                Some((0.0, 100.0)),
                Some((108.0, 100.0)),
                Some((300.0, 100.0))
            ]
        );
    }
}
