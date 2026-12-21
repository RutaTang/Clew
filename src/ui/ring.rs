//! What the keyboard goes between in a window, read off it as it is laid
//! out ([`Census`]): the rows of a menu, and the input boxes.
//!
//! In a menu the ring goes from row to row: ↓ and ↑ move it, Enter or Space
//! presses the row it is on, Esc closes the menu. Tab goes from input box to
//! input box, and to nothing else: a button is pressed by its code
//! ([`super::jump`]), never reached by Tab. What is scrolled away is read
//! too, which drawing never visits, and scrolled to when it is reached —
//! all of it of the layer on top: a dialog's own, while one is up.

use iced::advanced::widget::Operation;
use iced::advanced::widget::operation::Focusable;
use iced::advanced::widget::operation::scrollable::{AbsoluteOffset, Scrollable};
use iced::widget::Id;
use iced::{Rectangle, Vector};

use super::heard::Layer;

/// What a mark says of itself to an operation: which mark it is, by the
/// number it was built with, its layer, what pressing it sends, and the
/// name its control offered as it was built.
pub(crate) struct MarkSeen {
    pub(crate) id: usize,
    pub(crate) layer: Layer,
    pub(crate) press: crate::Message,
    pub(crate) name: Option<String>,
}

/// What a part of the window that takes the keys as a whole says of
/// itself ([`super::jump::panel`]): which it is, by the number it was built
/// with, and its layer. Dealt a code of jump mode's as a mark is, and no
/// stop of the ring, which goes between a menu's rows.
pub(crate) struct PanelSeen {
    pub(crate) id: usize,
    pub(crate) layer: Layer,
}

/// A part of the window a stop's place is read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScopeTag {
    /// One of the window's layers ([`Layer`]).
    Layer(Layer),
    /// The Files view's tree, its rows walked by its own keys.
    Tree,
}

/// Where a part begins and ends, said to an operation.
pub(crate) enum Edge {
    Begin(ScopeTag),
    End(ScopeTag),
}

/// What floats over the window and takes its clicks — Ask's card in its
/// corner, voice's pill — said to the census where it begins
/// ([`super::jump::cover`]): what was read before it and lies under it is
/// out of a click's reach, and has no code of jump mode's.
pub(crate) struct Covering;

/// What a widget drawn as one — a canvas — says of the places in it a
/// click presses ([`super::jump::spots`]): how many, and its layer. Each
/// is dealt a code of jump mode's as it is drawn; none is a stop of the
/// ring, which the canvas's own keys or panel stand in for.
pub(crate) struct Spots {
    pub(crate) count: usize,
    pub(crate) layer: Layer,
}

/// Where the window asks the ring to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RingAsk {
    /// On the first row (`forward`) or the last: ↓ or ↑ in a menu.
    Start { forward: bool },
    /// Where it was put last.
    Kept,
}

/// What a stop is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StopKind {
    /// A mark, by the number it was built with.
    Mark(usize),
    /// A field — or the tree — by its place among the window's focusable
    /// widgets, and whether it holds the keys now.
    Field { index: usize, focused: bool },
}

/// A scrollable a stop is in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Scroll {
    /// Its place among the window's scrollables.
    index: usize,
    bounds: Rectangle,
    content: Rectangle,
    translation: Vector,
}

/// One place the keyboard can be put: a control, or a field.
#[derive(Debug, Clone)]
pub(crate) struct Stop {
    pub(crate) kind: StopKind,
    pub(crate) layer: Layer,
    bounds: Rectangle,
    scroll: Option<Scroll>,
    /// What shows of it in the window, as it is scrolled: nothing, scrolled
    /// out of sight.
    pub(crate) seen: Option<Rectangle>,
    /// What pressing it sends: a mark's own press — none for a field,
    /// which holds the keys.
    pub(crate) press: Option<crate::Message>,
    /// What its control is called, as it said when built.
    pub(crate) name: Option<String>,
    /// A field's own id, when it has one.
    pub(crate) id: Option<Id>,
}

/// A stop as it is found again once the window has changed under the
/// ring — a press adding or taking stops before it: a mark by what it
/// presses, a field by its id (else its place among the fields), and how
/// many alike come before it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StopKey {
    what: KeyOf,
    nth: usize,
}

#[derive(Debug, Clone, PartialEq)]
enum KeyOf {
    Press(String),
    Field(Id),
    FieldAt(usize),
}

impl Stop {
    fn key_of(&self) -> KeyOf {
        match (&self.kind, &self.press, &self.id) {
            (_, Some(press), _) => KeyOf::Press(format!("{press:?}")),
            (_, None, Some(id)) => KeyOf::Field(id.clone()),
            (StopKind::Field { index, .. }, None, None) => KeyOf::FieldAt(*index),
            (StopKind::Mark(id), None, None) => KeyOf::FieldAt(usize::MAX - id),
        }
    }
}

/// The key of `stops[at]` ([`StopKey`]).
pub(crate) fn key_at(stops: &[Stop], at: usize) -> Option<StopKey> {
    let what = stops.get(at)?.key_of();
    let nth = stops[..at].iter().filter(|s| s.key_of() == what).count();
    Some(StopKey { what, nth })
}

/// Where the stop `key` names is among `stops`, if it is still there.
pub(crate) fn find(stops: &[Stop], key: &StopKey) -> Option<usize> {
    stops
        .iter()
        .enumerate()
        .filter(|(_, s)| s.key_of() == key.what)
        .nth(key.nth)
        .map(|(at, _)| at)
}

impl Stop {
    fn focused(&self) -> bool {
        matches!(self.kind, StopKind::Field { focused: true, .. })
    }
}

/// The operation that reads the window's stops, in the order it is laid
/// out.
#[derive(Default)]
pub(crate) struct Census {
    pub(crate) stops: Vec<Stop>,
    /// The layer of every mark seen, the tree's rows too: how many codes
    /// jump mode deals.
    pub(crate) marks: Vec<Layer>,
    /// The number each of those marks was built with.
    pub(crate) ids: Vec<usize>,
    /// What shows of each in the window, as it is scrolled.
    spots: Vec<Option<Rectangle>>,
    /// The marks under what floats over the window ([`Covering`]), by the
    /// number each was built with.
    pub(crate) covered: std::collections::HashSet<usize>,
    /// The fields under it, by their place among the focusable widgets.
    pub(crate) covered_fields: std::collections::HashSet<usize>,
    /// Where each thing floating over the window is.
    pub(crate) covers: Vec<Rectangle>,
    layers: Vec<Layer>,
    tree: usize,
    focusables: usize,
    scrollables: usize,
    pending: Option<Scroll>,
    stack: Vec<Scroll>,
}

impl Census {
    fn push(&mut self, kind: StopKind, layer: Layer, bounds: Rectangle) -> &mut Stop {
        let seen = self.in_window(bounds);
        self.stops.push(Stop {
            kind,
            layer,
            bounds,
            scroll: self.stack.last().copied(),
            seen,
            press: None,
            name: None,
            id: None,
        });
        self.stops.last_mut().expect("just pushed")
    }

    /// The layer of the part of the window being read: the layer the
    /// scope round it says, else `fallback`.
    fn layer(&self, fallback: Layer) -> Layer {
        self.layers.last().copied().unwrap_or(fallback)
    }

    /// `bounds`, of what is being read, as it is in the window: moved by
    /// every scrollable it is in, and cut to what each shows of it. `None`
    /// scrolled out of sight.
    fn in_window(&self, bounds: Rectangle) -> Option<Rectangle> {
        let mut at = bounds;
        for scroll in self.stack.iter().rev() {
            at = (at - scroll.translation).intersection(&scroll.bounds)?;
        }
        Some(at)
    }
}

impl Operation for Census {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        // A scrollable says itself, then goes through its content: what is
        // in it is in it.
        let entered = self.pending.take();
        if let Some(scroll) = entered {
            self.stack.push(scroll);
        }
        operate(self);
        if entered.is_some() {
            self.stack.pop();
        }
    }

    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        bounds: Rectangle,
        content_bounds: Rectangle,
        translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        self.pending = Some(Scroll {
            index: self.scrollables,
            bounds,
            content: content_bounds,
            translation,
        });
        self.scrollables += 1;
    }

    fn focusable(&mut self, id: Option<&Id>, bounds: Rectangle, state: &mut dyn Focusable) {
        let index = self.focusables;
        self.focusables += 1;
        if self.tree == 0 {
            let layer = self.layer(Layer::Window);
            let focused = state.is_focused();
            let stop = self.push(StopKind::Field { index, focused }, layer, bounds);
            stop.id = id.cloned();
        }
    }

    fn custom(&mut self, _id: Option<&Id>, bounds: Rectangle, state: &mut dyn std::any::Any) {
        if let Some(seen) = state.downcast_ref::<MarkSeen>() {
            // Its layer is the scope's it is in: a control built as the
            // window was laid out was built knowing none.
            let layer = self.layer(seen.layer);
            self.marks.push(layer);
            self.ids.push(seen.id);
            self.spots.push(self.in_window(bounds));
            // The tree's rows are walked by its own keys.
            if self.tree == 0 {
                let stop = self.push(StopKind::Mark(seen.id), layer, bounds);
                stop.press = Some(seen.press.clone());
                stop.name = seen.name.clone();
            }
            return;
        }
        if let Some(seen) = state.downcast_ref::<PanelSeen>() {
            // Counted with the marks, and under what floats over its
            // middle as a mark is.
            let layer = self.layer(seen.layer);
            self.marks.push(layer);
            self.ids.push(seen.id);
            self.spots.push(self.in_window(bounds));
            return;
        }
        if let Some(spots) = state.downcast_ref::<Spots>() {
            // Counted with the marks, for codes long enough for all.
            let layer = self.layer(spots.layer);
            for _ in 0..spots.count {
                self.marks.push(layer);
                self.ids.push(usize::MAX);
                self.spots.push(None);
            }
            return;
        }
        if state.downcast_ref::<Covering>().is_some() {
            self.covers.push(bounds);
            // Under it: whose middle it lies over.
            let under =
                |seen: &Option<Rectangle>| seen.is_some_and(|s| bounds.contains(s.center()));
            for (id, spot) in self.ids.iter().zip(&self.spots) {
                if under(spot) {
                    self.covered.insert(*id);
                }
            }
            for stop in &self.stops {
                if let StopKind::Field { index, .. } = stop.kind
                    && under(&stop.seen)
                {
                    self.covered_fields.insert(index);
                }
            }
            return;
        }
        if let Some(edge) = state.downcast_ref::<Edge>() {
            match edge {
                Edge::Begin(ScopeTag::Layer(layer)) => self.layers.push(*layer),
                Edge::End(ScopeTag::Layer(_)) => {
                    self.layers.pop();
                }
                Edge::Begin(ScopeTag::Tree) => self.tree += 1,
                Edge::End(ScopeTag::Tree) => self.tree = self.tree.saturating_sub(1),
            }
        }
    }
}

/// The place of the field holding the keys among `stops`.
pub(crate) fn focused(stops: &[Stop]) -> Option<usize> {
    stops.iter().position(Stop::focused)
}

/// The place after (`forward`) or before `from` among `n`, round the ends.
pub(crate) fn step(from: usize, forward: bool, n: usize) -> usize {
    if forward {
        (from + 1) % n
    } else {
        (from + n - 1) % n
    }
}

/// The first place among `n` (`forward`), or the last.
pub(crate) fn start(forward: bool, n: usize) -> usize {
    if forward { 0 } else { n - 1 }
}

/// Where the ring was last placed in a window.
#[derive(Debug, Clone)]
pub(crate) struct Placed {
    pub(crate) ask: RingAsk,
    pub(crate) at: Option<usize>,
    /// How many rows there were.
    #[cfg(test)]
    pub(crate) count: usize,
    pub(crate) target: Option<StopKind>,
    /// The row it is on, as found again once the menu changes.
    pub(crate) key: Option<StopKey>,
    /// The menu it was placed in.
    pub(crate) scene: Option<String>,
    /// What pressing the row it is on sends.
    pub(crate) press: Option<crate::Message>,
    /// What the row it is on is called.
    pub(crate) name: Option<String>,
    /// Whether the window is to be told where it is now.
    pub(crate) announce: bool,
}

/// Where the ring goes among `rows`, asked to be at `ask`, `scene` the menu
/// on top, `last` where it was placed before: on the first row of a menu
/// come in another's place — else where it was asked to be: kept on the row
/// it was on, wherever that is now.
pub(crate) fn resolve(
    ask: RingAsk,
    rows: &[Stop],
    scene: Option<&str>,
    last: Option<&Placed>,
) -> Option<usize> {
    let n = rows.len();
    if n == 0 {
        return None;
    }
    if let Some(last) = last
        && last.scene.as_deref() != scene
    {
        return Some(0);
    }
    // Where it was: on the same row, found again — else at the same place.
    let kept = |last: &Placed| {
        let at = last.at?;
        Some(
            last.key
                .as_ref()
                .and_then(|key| find(rows, key))
                .unwrap_or(at.min(n - 1)),
        )
    };
    // What was asked is placed once; kept there since.
    if let Some(last) = last
        && last.ask == ask
        && let Some(at) = kept(last)
    {
        return Some(at);
    }
    Some(match ask {
        RingAsk::Start { forward } => start(forward, n),
        RingAsk::Kept => last.and_then(kept).unwrap_or(0),
    })
}

/// The operation that gives the keys to the `target`th focusable widget —
/// none of them, for `None` — taking them from every other.
pub(crate) struct FocusNth {
    pub(crate) target: Option<usize>,
    pub(crate) seen: usize,
}

impl Operation for FocusNth {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn focusable(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Focusable) {
        if self.target == Some(self.seen) {
            state.focus();
        } else {
            state.unfocus();
        }
        self.seen += 1;
    }
}

/// The operation that scrolls the scrollable a stop is in so the stop shows
/// whole, when it does not.
pub(crate) struct Reveal {
    scroll: usize,
    y: f32,
    seen: usize,
}

impl Reveal {
    /// The scroll that brings `stop` into sight, if it is out of it.
    pub(crate) fn of(stop: &Stop) -> Option<Reveal> {
        let scroll = stop.scroll?;
        let top = stop.bounds.y - scroll.content.y;
        let y = super::reveal_offset(
            scroll.translation.y,
            scroll.bounds.height,
            scroll.content.height,
            top,
            top + stop.bounds.height,
        )?;
        Some(Reveal {
            scroll: scroll.index,
            y,
            seen: 0,
        })
    }
}

impl Operation for Reveal {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        _bounds: Rectangle,
        _content_bounds: Rectangle,
        _translation: Vector,
        state: &mut dyn Scrollable,
    ) {
        if self.seen == self.scroll {
            state.scroll_to(AbsoluteOffset {
                x: None,
                y: Some(self.y),
            });
        }
        self.seen += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(presses: &[crate::Message]) -> Vec<Stop> {
        presses
            .iter()
            .enumerate()
            .map(|(id, press)| Stop {
                kind: StopKind::Mark(id),
                layer: Layer::Overlay,
                bounds: Rectangle::default(),
                scroll: None,
                seen: None,
                press: Some(press.clone()),
                name: None,
                id: None,
            })
            .collect()
    }

    fn five() -> Vec<Stop> {
        rows(&[0, 1, 2, 3, 4].map(|i| crate::Message::Window(crate::WindowMsg::JumpField(i))))
    }

    fn placed(ask: RingAsk, at: usize) -> Placed {
        Placed {
            ask,
            at: Some(at),
            count: 5,
            target: None,
            key: None,
            scene: None,
            press: None,
            name: None,
            announce: false,
        }
    }

    /// ↓ in a menu starts on its first row, ↑ on its last; moved since, the
    /// ring stays where it was moved to.
    #[test]
    fn the_ring_goes_where_it_is_asked() {
        let rows = five();
        let at = |ask, last| resolve(ask, &rows, None, last);
        assert_eq!(at(RingAsk::Start { forward: true }, None), Some(0));
        assert_eq!(at(RingAsk::Start { forward: false }, None), Some(4));
        let moved = placed(RingAsk::Kept, 4);
        assert_eq!(at(RingAsk::Kept, Some(&moved)), Some(4));
        // Asked to start again, it starts again; asked the same, it stays.
        let again = RingAsk::Start { forward: true };
        assert_eq!(at(again, Some(&moved)), Some(0));
        assert_eq!(at(again, Some(&placed(again, 3))), Some(3));
        assert_eq!(resolve(RingAsk::Kept, &[], None, None), None);
        // Round the ends.
        assert_eq!(step(4, true, 5), 0);
        assert_eq!(step(0, false, 5), 4);
    }

    /// Kept, the ring stays on the row it was on — not at its place, when
    /// rows went from before it or more came there — and only with that row
    /// gone does it keep the place. One of several rows pressing the same
    /// thing is the same one of them.
    #[test]
    fn the_ring_is_kept_on_its_row_wherever_it_goes() {
        let all = five();
        let mut last = placed(RingAsk::Kept, 3);
        last.key = key_at(&all, 3);
        let at = |rows: &[Stop], last: &Placed| resolve(RingAsk::Kept, rows, None, Some(last));
        assert_eq!(at(&all[2..], &last), Some(1), "fewer before it");
        let more = [&all[..1], &all[..]].concat();
        assert_eq!(at(&more, &last), Some(4), "more before it");
        assert_eq!(at(&all[..3], &last), Some(2), "gone: the last there is");
        let twice = [&all[..1], &all[1..2], &all[1..3]].concat();
        let mut second = placed(RingAsk::Kept, 2);
        second.key = key_at(&twice, 2);
        assert_eq!(at(&twice[1..], &second), Some(1), "the second of two");
    }

    /// Another menu come up in the place of the one the ring was in takes
    /// the ring to its own first row.
    #[test]
    fn a_menu_in_anothers_place_starts_the_ring_over() {
        let rows = five();
        let mut menu = placed(RingAsk::Kept, 4);
        menu.scene = Some("tools-menu".into());
        let at = |scene| resolve(RingAsk::Kept, &rows, Some(scene), Some(&menu));
        assert_eq!(at("tools-menu"), Some(4));
        assert_eq!(at("view-menu"), Some(0));
    }
}
