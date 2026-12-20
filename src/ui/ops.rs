//! Widget operations the key handler runs against the live widget tree:
//! scrolling a list just enough to reveal a row, and cycling keyboard focus.

use iced::Rectangle;
use iced::Vector;
use iced::advanced::widget::operation::Operation;
use iced::advanced::widget::operation::scrollable::{AbsoluteOffset, Scrollable};
use iced::widget::Id;

use super::*;

/// The vertical offset that brings the content span `top..bottom` into a
/// viewport `viewport_h` tall currently scrolled to `offset`, moving as little
/// as possible — or `None` when the span is already fully visible. A span
/// taller than the viewport is aligned by its top.
pub(crate) fn reveal_offset(
    offset: f32,
    viewport_h: f32,
    content_h: f32,
    top: f32,
    bottom: f32,
) -> Option<f32> {
    let max = (content_h - viewport_h).max(0.0);
    let target = if top < offset || bottom - top > viewport_h {
        top
    } else if bottom > offset + viewport_h {
        bottom - viewport_h
    } else {
        return None;
    };
    Some(target.clamp(0.0, max))
}

/// Scrolls the scrollable `id` minimally so that the content span
/// `top..bottom` (in content coordinates) is visible.
pub(crate) fn reveal(id: Id, top: f32, bottom: f32) -> Task<Message> {
    iced::advanced::widget::operate(reveal_operation(id, top, bottom)).discard()
}

/// The widget operation behind [`reveal`].
pub(crate) fn reveal_operation(target: Id, top: f32, bottom: f32) -> impl Operation {
    struct Reveal {
        target: Id,
        top: f32,
        bottom: f32,
    }
    impl Operation for Reveal {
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
            if id != Some(&self.target) {
                return;
            }
            if let Some(y) = reveal_offset(
                translation.y,
                bounds.height,
                content_bounds.height,
                self.top,
                self.bottom,
            ) {
                state.scroll_to(AbsoluteOffset {
                    x: None,
                    y: Some(y),
                });
            }
        }
    }
    Reveal {
        target,
        top,
        bottom,
    }
}

/// How much of a list [`follow`] keeps in view on each side of a row.
const ROUND: f32 = 2.0 * super::sidebar::TREE_ROW_H;

/// Where a list in a view `viewport_h` tall, scrolled to `offset`, is to be
/// for the row at `top..bottom` to be in view with a little on each side of
/// it: as near as that is, or, for a row a view away, with the row a third of
/// the way down. `None` where it is so.
fn follow_offset(
    offset: f32,
    viewport_h: f32,
    content_h: f32,
    top: f32,
    bottom: f32,
) -> Option<f32> {
    let max = (content_h - viewport_h).max(0.0);
    let round = ROUND.min((viewport_h - (bottom - top)).max(0.0) / 2.0);
    let to = if top - round < offset {
        top - round
    } else if bottom + round > offset + viewport_h {
        bottom + round - viewport_h
    } else {
        return None;
    };
    let to = match (to - offset).abs() > viewport_h {
        true => top - viewport_h / 3.0,
        false => to,
    };
    let to = to.clamp(0.0, max);
    (to != offset).then_some(to)
}

/// Scrolls the list `id` so that its row at `top..bottom` is in view, with a
/// little on each side of it.
pub(crate) fn follow(id: Id, top: f32, bottom: f32) -> Task<Message> {
    struct Follow {
        id: Id,
        top: f32,
        bottom: f32,
    }
    impl Operation for Follow {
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
            if id != Some(&self.id) {
                return;
            }
            let (seen, all) = (bounds.height, content_bounds.height);
            if let Some(y) = follow_offset(translation.y, seen, all, self.top, self.bottom) {
                state.scroll_to(AbsoluteOffset {
                    x: None,
                    y: Some(y),
                });
            }
        }
    }
    iced::advanced::widget::operate(Follow { id, top, bottom }).discard()
}

/// How far down the scrollable `id` is.
pub(crate) fn how_far_down(id: Id) -> Task<f32> {
    struct Read {
        id: Id,
        down: Option<f32>,
    }
    impl Operation<f32> for Read {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<f32>)) {
            operate(self);
        }
        fn scrollable(
            &mut self,
            id: Option<&Id>,
            _bounds: Rectangle,
            _content_bounds: Rectangle,
            translation: Vector,
            _state: &mut dyn Scrollable,
        ) {
            if id == Some(&self.id) {
                self.down = Some(translation.y);
            }
        }
        fn finish(&self) -> iced::advanced::widget::operation::Outcome<f32> {
            use iced::advanced::widget::operation::Outcome;
            self.down.map_or(Outcome::None, Outcome::Some)
        }
    }
    iced::advanced::widget::operate(Read { id, down: None })
}

/// Scroll the scrollable `scroll` minimally so the container `row` in it
/// is seen: where the row is is found where it is laid out, then it is
/// revealed (Settings opened about one plugin, at its row).
pub(crate) fn reveal_container(scroll: Id, row: Id) -> Task<Message> {
    struct Find {
        scroll: Id,
        row: Id,
        /// The scrollable's content's top, where its rows are laid out from.
        content_top: Option<f32>,
        /// The row's span, laid out.
        span: Option<(f32, f32)>,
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
            if id == Some(&self.scroll) {
                self.content_top = Some(content_bounds.y);
            }
        }
        fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
            if id == Some(&self.row) {
                self.span = Some((bounds.y, bounds.y + bounds.height));
            }
        }
        fn finish(&self) -> iced::advanced::widget::operation::Outcome<()> {
            use iced::advanced::widget::operation::Outcome;
            match (self.content_top, self.span) {
                (Some(origin), Some((top, bottom))) => Outcome::Chain(Box::new(reveal_operation(
                    self.scroll.clone(),
                    top - origin,
                    bottom - origin,
                ))),
                _ => Outcome::None,
            }
        }
    }
    iced::advanced::widget::operate(Find {
        scroll,
        row,
        content_top: None,
        span: None,
    })
    .discard()
}

/// Keep the finder's selected row in view (arrow keys move the selection past
/// the visible rows). Rows have a fixed height, so row `i` spans
/// `i * FINDER_ROW_H ..` in the list's content, plus a [`FINDER_HEAD_H`] for
/// each of the `headings` over it (the command bar's suggestions have them).
pub(crate) fn reveal_finder_selection(selected: usize, headings: usize) -> Task<Message> {
    let top = selected as f32 * FINDER_ROW_H + headings as f32 * FINDER_HEAD_H;
    reveal(finder_list_id(), top, top + FINDER_ROW_H)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_visible_row_does_not_scroll() {
        assert_eq!(reveal_offset(100.0, 300.0, 2000.0, 150.0, 176.0), None);
        // Touching both edges exactly still counts as visible.
        assert_eq!(reveal_offset(100.0, 300.0, 2000.0, 100.0, 400.0), None);
    }

    #[test]
    fn a_row_below_the_viewport_scrolls_just_enough_to_show_its_bottom() {
        assert_eq!(reveal_offset(0.0, 300.0, 2000.0, 390.0, 416.0), Some(116.0));
    }

    #[test]
    fn a_row_above_the_viewport_scrolls_to_its_top() {
        assert_eq!(reveal_offset(500.0, 300.0, 2000.0, 52.0, 78.0), Some(52.0));
    }

    /// A list kept at a row: still while the row and two on each side are in
    /// view, then as far as that takes; a row a view away is put a third of
    /// the way down; the list's ends are no reason to move.
    #[test]
    fn a_list_is_kept_at_a_row_with_a_little_round_it() {
        let row = |at: usize| (at as f32 * 28.0, (at + 1) as f32 * 28.0);
        let to = |offset: f32, at: usize| {
            let (top, bottom) = row(at);
            follow_offset(offset, 280.0, 2800.0, top, bottom)
        };
        assert_eq!(to(0.0, 5), None);
        assert_eq!(to(0.0, 7), None);
        assert_eq!(to(0.0, 8), Some(28.0));
        assert_eq!(to(280.0, 12), None);
        assert_eq!(to(280.0, 11), Some(252.0));
        assert_eq!(to(0.0, 50), Some(1400.0 - 280.0 / 3.0));
        assert_eq!(to(0.0, 0), None);
        assert_eq!(to(2520.0, 99), None);
        // One that fits has nowhere to go.
        assert_eq!(follow_offset(0.0, 280.0, 140.0, 112.0, 140.0), None);
    }

    #[test]
    fn reveal_offsets_never_leave_the_scrollable_range() {
        // The last row of a short list cannot scroll past the content end.
        assert_eq!(reveal_offset(0.0, 300.0, 320.0, 294.0, 320.0), Some(20.0));
        // A span taller than the viewport aligns its top.
        assert_eq!(reveal_offset(0.0, 100.0, 2000.0, 400.0, 700.0), Some(400.0));
    }
}
