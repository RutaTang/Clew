//! Jump: every control on screen a few keys away. ⌘J puts a short code of
//! letters on each button, switch and row the window offers — of the layer
//! on top, as a click reaches — and typing a code presses it, sending the
//! very message its click sends. Esc, or a letter no code goes on with,
//! puts the codes away. A field has a code too, which gives it the keys,
//! and so has each part of the window that takes them as a whole — a
//! pane's code, the Files view's tree, the terminal — larger, in its
//! middle ([`panel`]): every place the keys can be is a code away.
//! A menu dropped from a control has them on its rows, alone, while it is
//! down; and what lies under Ask's card has none, as no click reaches it.
//! The keys the codes take from a field go back to it when the codes are
//! put away with nothing pressed.
//!
//! A control is marked where it is built: [`crate::ui::button()`]'s press is,
//! and [`mark`] wraps any other (a row a pointer presses). The codes are
//! dealt as the window is drawn, in the order it is drawn, to the marks
//! that are on screen ([`root`]), and kept for the keys typed next
//! ([`pressed`]). Off, a mark costs a look at a thread-local: the press it
//! holds is kept only while the codes are up, or while [`heard::gather`]
//! reads the window.
//!
//! The same marks are the rows a menu's ring walks ([`super::ring`]): the
//! window, at the root of its view ([`root`]), moves it among them with the
//! arrows, and takes Tab, which goes between its input boxes.
//!
//! [`heard::gather`]: crate::ui::heard::gather

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use iced::advanced::layout::{self, Layout};
use iced::advanced::text::Renderer as _;
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::{Border, Color, Element, Event, Length, Pixels, Point, Rectangle, Size, Vector, window};

use crate::Message;
use crate::ui::heard::{self, Layer};
use crate::ui::ring::{self, RingAsk, StopKind};

/// The letters codes are made of: the home row's first, as the hand rests.
const LETTERS: &[u8] = b"asdfjklghqwertyuiopzxcvbnm";

/// A badge's text size.
const BADGE_SIZE: f32 = 10.0;

/// The text size of the badge of a part of the window ([`panel`]):
/// larger than a control's, which it is told from by that.
const PANEL_BADGE_SIZE: f32 = 15.0;

/// How far a badge stands out left of its control's left edge.
const BADGE_OUT: f32 = 4.0;

/// How much of a badge's height comes down over its control: the rest
/// stands above the control's top edge, over its padding and what is above
/// it. Set on the corner 4 in, a badge hid the first letters of a crumb, a
/// status bar's "Python", and the icons of the sidebar's views.
const BADGE_OVER: f32 = 5.0;

/// What the view being built marks: whether the codes are up, the layer
/// it is in, and how many marks each layer has.
#[derive(Default)]
struct Build {
    on: bool,
    layer: Option<Layer>,
    marks: [usize; 4],
    /// The number the next mark is built with: counted on past the view's
    /// own by marks built as the window is laid out (a `responsive`'s), so
    /// that no two marks of a window share one.
    next: usize,
}

/// The first number of a mark built as the window is laid out, past those
/// built with the view: a window laid out again after another's view was
/// built counts on from that one's, past its own view's still.
const LAID_OUT_MARKS: usize = usize::MAX / 2;

/// The codes being dealt as the window is drawn.
struct Dealing {
    /// What has been typed of a code.
    typed: String,
    /// Which layers' marks a press reaches now.
    reach: Reach,
    /// How many letters a code has.
    len: usize,
    /// The marks dealt a code so far, with their presses.
    dealt: Vec<(String, Message)>,
    /// Where their badges went: a badge goes clear of them.
    badges: Vec<Rectangle>,
    /// The controls marked so far, as seen: a badge keeps off them where
    /// it can.
    controls: Vec<Rectangle>,
    /// A menu is dropped over the window: its rows alone are dealt codes.
    menu: bool,
    /// What the window draws over itself — that menu — is being drawn.
    over: bool,
    /// The marks under what floats over the window (`ring::Covering`).
    covered: HashSet<usize>,
    /// Where each thing floating over the window is: a place on a canvas
    /// under one has no code ([`spot`]).
    covers: Vec<Rectangle>,
    /// The badges of the places on canvases, drawn once the window is:
    /// a canvas draws shapes, not this.
    late: Vec<(Rectangle, String)>,
}

/// The field a window gives the keys to as it is next laid out: by its
/// own id, or with none by its place among the window's fields.
#[derive(Debug, Clone)]
enum Give {
    Nth(usize),
    Named(iced::widget::Id),
}

/// The field that held the keys when a window's codes came up: one of the
/// window's, or one of a menu dropped over it (its search), by its id.
#[derive(Debug, Clone)]
enum Held {
    Field(Give),
    Over(iced::widget::Id),
}

/// The layers a press reaches: the one on top only, when it holds the
/// keys — a dialog, the tutorial, Ask large over the window — else all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Reach {
    only: Option<Layer>,
}

impl Reach {
    fn of(top: Layer, ask_large: bool) -> Reach {
        Reach {
            only: (top >= Layer::Overlay || (ask_large && top == Layer::Ask)).then_some(top),
        }
    }

    fn reaches(self, layer: Layer) -> bool {
        self.only.is_none_or(|only| only == layer)
    }
}

/// Each window's codes on screen, with what each does.
type Dealt = HashMap<Option<window::Id>, Vec<(String, Message)>>;

/// What the marks are up for: codes to type, or a menu's ring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Up<'a> {
    /// Jump mode's codes, with what has been typed of one.
    Codes(&'a str),
    /// The ring, where the window asks it to be.
    Ring(RingAsk),
}

thread_local! {
    static BUILD: RefCell<Build> = RefCell::new(Build::default());
    static DEALING: RefCell<Option<Dealing>> = const { RefCell::new(None) };
    /// The codes on screen in each window, dealt when it was last drawn.
    /// Kept apart: another window drawn after this one, with codes or
    /// without, leaves this one's as they are.
    static DEALT: RefCell<Dealt> = RefCell::new(HashMap::new());
    /// Where each window's ring is (`ring::Placed`).
    static PLACED: RefCell<HashMap<Option<window::Id>, ring::Placed>> =
        RefCell::new(HashMap::new());
    /// The mark the ring is on in the window being drawn.
    static RINGED: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    /// The field that held the keys in each window when its codes came up
    /// (none, where none did): kept while they are up.
    static HELD: RefCell<HashMap<Option<window::Id>, Option<Held>>> =
        RefCell::new(HashMap::new());
    /// The field each window gives the keys to as it is next laid out.
    static GIVE: RefCell<HashMap<Option<window::Id>, Give>> = RefCell::new(HashMap::new());
    /// The layer of the canvas being drawn whose places are offered to
    /// the codes ([`spots`]).
    static SPOTTING: std::cell::Cell<Option<Layer>> = const { std::cell::Cell::new(None) };
}

/// `content`, a widget drawn as one — a canvas — with `count` places in it
/// a click presses (a diagram's boxes, a graph's nodes): each is offered
/// to the codes as it is drawn ([`spot`]), and all are counted here, for
/// the codes to be long enough.
pub(crate) fn spots<'a>(
    content: impl Into<Element<'a, Message>>,
    count: usize,
) -> Element<'a, Message> {
    let content = content.into();
    let Some(layer) = BUILD.with(|b| {
        let b = b.borrow();
        b.on.then(|| b.layer.unwrap_or(Layer::Window))
    }) else {
        return content;
    };
    Element::new(Spots {
        content,
        count,
        layer,
    })
}

/// Whether the canvas being drawn offers its places to the codes now
/// ([`spot`]): the codes are up, and it is one of [`spots`].
pub(crate) fn spotting() -> bool {
    SPOTTING.with(std::cell::Cell::get).is_some() && DEALING.with(|d| d.borrow().is_some())
}

/// A place on the canvas being drawn that a click presses, sending
/// `message` — `seen`, what shows of it in the window, within `room`, the
/// canvas: dealt a code, as a mark is, its badge drawn once the window is.
pub(crate) fn spot(seen: Rectangle, room: Rectangle, message: Message) {
    let Some(layer) = SPOTTING.with(std::cell::Cell::get) else {
        return;
    };
    DEALING.with(|d| {
        let mut d = d.borrow_mut();
        let Some(d) = d.as_mut() else {
            return;
        };
        if d.menu || d.over || !d.reach.reaches(layer) {
            return;
        }
        // Under what floats over the window, no click reaches it.
        if layer == Layer::Window && d.covers.iter().any(|c| c.contains(seen.center())) {
            return;
        }
        if d.dealt.len() >= codes_of(d.len) {
            return;
        }
        let code = code(d.dealt.len(), d.len);
        d.dealt.push((code.clone(), message));
        let at = place(seen, room, code.len(), &d.badges, &d.controls);
        d.badges.push(at);
        d.controls.push(seen);
        if code.starts_with(&d.typed) {
            d.late.push((at, code));
        }
    });
}

/// Whether a row a drop-down builds now is marked for a code alone: the
/// codes (or the ring) are up, and the window is not being read for what
/// a word presses — each of its choices is said by its name already.
pub(crate) fn coding() -> bool {
    BUILD.with(|b| b.borrow().on) && !heard::gathering()
}

/// `window`'s field at `index` among its fields takes the keys as the
/// window is next laid out: its code was typed.
pub(crate) fn focus_field(window: Option<window::Id>, index: usize) {
    GIVE.with(|g| g.borrow_mut().insert(window, Give::Nth(index)));
}

/// `window`'s codes are put away with nothing pressed: the field that held
/// the keys when they came up has them again, as the window is next laid
/// out — if it is still in reach, not under a dialog come up since. One of
/// a menu dropped over the window is given back by its id, for the app to
/// give the keys to.
pub(crate) fn give_back(window: Option<window::Id>) -> Option<iced::widget::Id> {
    match HELD.with(|h| h.borrow_mut().remove(&window)).flatten()? {
        Held::Field(from) => {
            GIVE.with(|g| g.borrow_mut().insert(window, from));
            None
        }
        Held::Over(id) => Some(id),
    }
}

/// `content`, said to float over the window and take its clicks — Ask's
/// card in its corner, voice's pill: what lies under it has no code, as no
/// click reaches it.
pub(crate) fn cover<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    Element::new(Cover {
        content: content.into(),
    })
}

/// The view is built afresh: with the codes up (`on`) or not.
pub(crate) fn begin(on: bool) {
    BUILD.with(|b| {
        *b.borrow_mut() = Build {
            on,
            ..Build::default()
        }
    });
}

/// Nothing built from here on is marked: the tour's card, over the codes
/// it shows.
pub(crate) fn quiet() {
    BUILD.with(|b| b.borrow_mut().on = false);
}

/// What is built from here on is in `layer`.
pub(crate) fn layer(layer: Layer) {
    BUILD.with(|b| b.borrow_mut().layer = Some(layer));
}

/// Whether what a control is called is kept as it is built
/// ([`super::heard::name_of`]): while the codes or the ring are up, for the
/// ring to say the name of the row it is on.
pub(crate) fn naming() -> bool {
    BUILD.with(|b| b.borrow().on)
}

/// Whether a control built now keeps its press for a mark: while the codes
/// are up, or while the window is read for what can be pressed.
pub(crate) fn wanted() -> bool {
    BUILD.with(|b| b.borrow().on) || heard::gathering()
}

/// `content`, marked as pressed with `message`: a code is put on it while
/// the codes are up, and typing that code sends `message`.
pub(crate) fn mark<'a>(
    content: impl Into<Element<'a, Message>>,
    message: Message,
) -> Element<'a, Message> {
    mark_named(content, message, None)
}

/// [`mark`], `name` what its control was called when it was given its
/// press — a button kept aside and made an element after others were
/// built had another's name, or none, looked up only now.
pub(crate) fn mark_named<'a>(
    content: impl Into<Element<'a, Message>>,
    message: Message,
    name: Option<String>,
) -> Element<'a, Message> {
    let content = content.into();
    if !wanted() {
        return content;
    }
    heard::marked(&message);
    // The name its control offered as it was built, just now.
    let name = name.or_else(|| naming().then(|| heard::name_of(&message)).flatten());
    let (layer, id) = BUILD.with(|b| {
        let mut b = b.borrow_mut();
        let layer = b.layer.unwrap_or(Layer::Window);
        b.marks[layer as usize] += 1;
        let id = b.next;
        b.next += 1;
        (layer, id)
    });
    Element::new(Mark {
        content,
        message,
        layer,
        id,
        name,
    })
}

/// `content`, a part of the window that takes the keys as a whole — a
/// pane's code, the Files view's tree, the terminal — and `message`, what
/// gives them to it, as a click in it does: while the codes are up it has
/// one of its own, larger than a control's and in its middle
/// ([`place_panel`]), and typing it sends `message`.
pub(crate) fn panel<'a>(
    content: impl Into<Element<'a, Message>>,
    message: Message,
) -> Element<'a, Message> {
    let content = content.into();
    let built = BUILD.with(|b| {
        let mut b = b.borrow_mut();
        if !b.on {
            return None;
        }
        let layer = b.layer.unwrap_or(Layer::Window);
        b.marks[layer as usize] += 1;
        let id = b.next;
        b.next += 1;
        Some((layer, id))
    });
    let Some((layer, id)) = built else {
        return content;
    };
    Element::new(Panel {
        content,
        message,
        layer,
        id,
    })
}

/// `content`, said to be the part `tag` of the window — a layer, the
/// Files view's tree — for the census of it ([`ring`]).
pub(crate) fn scope<'a>(
    content: impl Into<Element<'a, Message>>,
    tag: ring::ScopeTag,
) -> Element<'a, Message> {
    Element::new(Scope {
        content: content.into(),
        tag,
    })
}

/// How the window being built stands: the layer on top — the tutorial, a
/// dialog holding the keys, else Ask over the window — and, for a dialog,
/// which one it is.
pub(crate) struct OnTop {
    pub(crate) layer: Layer,
    pub(crate) scene: Option<String>,
}

/// `view`, the whole of `window`, drawn with a code on each mark on screen
/// while the codes are `up` — or the ring round the one it is on;
/// `ask_large`, whether Ask is large over the window, leaving nothing under
/// it to press; `tab`, whether Tab and the arrows are the window's (not while
/// the tutorial or a terminal holds the keys, a shortcut is being typed for
/// a command, or jump mode's codes are up); `top`, what is on top of it — what a
/// press reaches, a dialog with no control of its own as well as one with.
pub(crate) fn root<'a>(
    view: Element<'a, Message>,
    up: Option<Up<'_>>,
    ask_large: bool,
    window: Option<window::Id>,
    tab: bool,
    top: OnTop,
) -> Element<'a, Message> {
    if up.is_none() {
        forget(window);
    }
    // Marks built from here on — as the window is laid out — are numbered
    // past the view's.
    BUILD.with(|b| {
        let mut b = b.borrow_mut();
        b.next = b.next.max(LAID_OUT_MARKS);
    });
    let counts = BUILD.with(|b| b.borrow().marks);
    let OnTop { layer: top, scene } = top;
    let reach = Reach::of(top, ask_large);
    let marks = match reach.only {
        Some(only) => counts[only as usize],
        None => counts.iter().sum(),
    };
    let (typed, ring) = match up {
        Some(Up::Codes(typed)) => (Some(typed.to_string()), None),
        Some(Up::Ring(ask)) => (None, Some(ask)),
        None => (None, None),
    };
    Element::new(Root {
        content: view,
        window,
        typed,
        ring,
        tab,
        scene,
        reach,
        len: code_len(marks),
        choosing: super::picker::is_open(),
        menu: false,
        covered: HashSet::new(),
        covers: Vec::new(),
        fields: Vec::new(),
        over_fields: Vec::new(),
    })
}

/// What pressing the row `window`'s ring is on sends, as its click sends;
/// nothing while it is not up.
pub(crate) fn ring_press(window: Option<window::Id>) -> Option<Message> {
    PLACED.with(|p| {
        p.borrow()
            .get(&window)
            .and_then(|placed| placed.press.clone())
    })
}

/// Which mark `window`'s ring is on.
#[cfg(test)]
pub(crate) fn ring_target(window: Option<window::Id>) -> Option<ring::StopKind> {
    PLACED.with(|p| p.borrow().get(&window).and_then(|placed| placed.target))
}

/// Where `window`'s ring is: its place among the rows, how many there are,
/// and what pressing it sends.
#[cfg(test)]
pub(crate) fn ring_placed(
    window: Option<window::Id>,
) -> Option<(Option<usize>, usize, Option<Message>)> {
    PLACED.with(|p| {
        p.borrow()
            .get(&window)
            .map(|placed| (placed.at, placed.count, placed.press.clone()))
    })
}

/// How many letters each code has for `marks` marks built: one while one
/// each will do, else two. Two tell 676 apart, more than a window shows at
/// once; a long tree builds its every row, most of them scrolled away, and
/// counted by those would make every code longer than any needs to be.
fn code_len(marks: usize) -> usize {
    if marks <= LETTERS.len() { 1 } else { 2 }
}

/// How many codes of `len` letters there are.
fn codes_of(len: usize) -> usize {
    LETTERS.len().pow(len as u32)
}

/// The `i`th code of `len` letters.
fn code(mut i: usize, len: usize) -> String {
    let n = LETTERS.len();
    let mut out = vec![0u8; len];
    for slot in out.iter_mut().rev() {
        *slot = LETTERS[i % n];
        i /= n;
    }
    String::from_utf8(out).unwrap_or_default()
}

/// What typing `typed` does with the codes on screen: the press of the mark
/// whose code it is, or whether some code still goes on from it.
#[derive(Debug, Clone)]
pub(crate) enum Typed {
    /// The code of a mark: its press.
    Press(Box<Message>),
    /// A code goes on from it: wait for the next letter.
    More,
    /// No code goes on from it.
    Nothing,
}

/// `typed` against the codes dealt when `window` was last drawn. Before
/// it is drawn with them, every letter waits (the codes are on their way);
/// drawn with nothing to put one on, no code goes on from any letter — it
/// waited for ever, every key taken and nothing said.
pub(crate) fn pressed(window: Option<window::Id>, typed: &str) -> Typed {
    DEALT.with(|d| {
        let all = d.borrow();
        let Some(dealt) = all.get(&window) else {
            return Typed::More;
        };
        if let Some((_, message)) = dealt.iter().find(|(code, _)| code == typed) {
            return Typed::Press(Box::new(message.clone()));
        }
        if dealt.iter().any(|(code, _)| code.starts_with(typed)) {
            Typed::More
        } else {
            Typed::Nothing
        }
    })
}

/// `window`'s codes are put away: its codes are down, or it is closed.
pub(crate) fn forget(window: Option<window::Id>) {
    DEALT.with(|d| d.borrow_mut().remove(&window));
    PLACED.with(|p| p.borrow_mut().remove(&window));
    HELD.with(|h| h.borrow_mut().remove(&window));
}

/// The codes dealt when `window` was last drawn, in the order drawn.
#[cfg(test)]
pub(crate) fn dealt(window: Option<window::Id>) -> Vec<(String, Message)> {
    DEALT.with(|d| d.borrow().get(&window).cloned().unwrap_or_default())
}

/// The window, dealing codes to its marks as it is drawn; and the
/// keyboard's ring, placed as it is laid out and moved by its arrows.
struct Root<'a> {
    content: Element<'a, Message>,
    window: Option<window::Id>,
    /// Jump mode's: what has been typed of a code.
    typed: Option<String>,
    /// The ring's: where the window asks it to be ([`Up::Ring`]).
    ring: Option<RingAsk>,
    /// Whether Tab and the arrows are the window's.
    tab: bool,
    /// The dialog or menu on top, and the layers a press reaches.
    scene: Option<String>,
    reach: Reach,
    len: usize,
    /// A drop-down is open: the arrows walk its rows, not the ring; Tab
    /// puts it away.
    choosing: bool,
    /// Jump mode's: a menu is dropped over the window, whose rows alone
    /// have the codes (read as the window is laid out).
    menu: bool,
    /// Jump mode's: the marks under what floats over the window, and
    /// where each such thing is.
    covered: HashSet<usize>,
    covers: Vec<Rectangle>,
    /// Jump mode's: the fields in reach, each by its place among the
    /// window's and what shows of it — a code each.
    fields: Vec<(usize, Rectangle)>,
    /// Jump mode's: the fields of the menu dropped over the window (its
    /// search), each by its id.
    over_fields: Vec<(iced::widget::Id, Rectangle)>,
}

/// What floats over the window ([`cover`]).
struct Cover<'a> {
    content: Element<'a, Message>,
}

/// A canvas whose places are offered to the codes ([`spots`]).
struct Spots<'a> {
    content: Element<'a, Message>,
    count: usize,
    layer: Layer,
}

/// What the window draws over itself — a menu dropped from a control, a
/// tip — while the codes are up: a menu's rows are dealt theirs as it is
/// drawn, after the window; and a press of the pointer on it puts the
/// codes away, as one on the window does.
struct Over<'a> {
    inner: overlay::Element<'a, Message, iced::Theme, iced::Renderer>,
    window: Option<window::Id>,
    /// The menu's own fields ([`Root::over_fields`]).
    fields: Vec<(iced::widget::Id, Rectangle)>,
}

/// A control marked with its press.
struct Mark<'a> {
    content: Element<'a, Message>,
    message: Message,
    layer: Layer,
    /// The number it was built with.
    id: usize,
    /// What its control is called, as it said when built (while the ring
    /// or the codes are up).
    name: Option<String>,
}

/// A part of the window that takes the keys as a whole ([`panel`]).
struct Panel<'a> {
    content: Element<'a, Message>,
    message: Message,
    layer: Layer,
    /// The number it was built with.
    id: usize,
}

/// A part of the window, said to the census of it ([`scope`]).
struct Scope<'a> {
    content: Element<'a, Message>,
    tag: ring::ScopeTag,
}

/// `transparent!`, but for what the content draws over the window.
macro_rules! transparent_base {
    () => {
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
    };
}

/// `transparent!`'s overlay: the content's own.
macro_rules! transparent_overlay {
    () => {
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
    };
}

/// Both widgets are the content they wrap to everything but drawing: the
/// same tree, the same layout, the same events.
macro_rules! transparent {
    () => {
        transparent_base!();
        transparent_overlay!();
    };
}

/// `transparent!`'s layout: the content's own.
macro_rules! transparent_layout {
    () => {
        fn layout(
            &mut self,
            tree: &mut Tree,
            renderer: &iced::Renderer,
            limits: &layout::Limits,
        ) -> layout::Node {
            self.content.as_widget_mut().layout(tree, renderer, limits)
        }
    };
}

/// `transparent!`'s drawing: the content's own.
macro_rules! transparent_draw {
    () => {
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
            self.content
                .as_widget()
                .draw(tree, renderer, theme, style, layout, cursor, viewport);
        }
    };
}

/// `transparent!`'s events: the content's own.
macro_rules! transparent_update {
    () => {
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
        }
    };
}

impl Root<'_> {
    /// What the keyboard goes between in the window as laid out (`layout`),
    /// where a click reaches.
    fn census(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
    ) -> ring::Census {
        let mut census = ring::Census::default();
        self.content
            .as_widget_mut()
            .operate(tree, layout, renderer, &mut census);
        let reach = self.reach;
        census.stops.retain(|s| reach.reaches(s.layer));
        census
    }

    /// The rows of the menu on top, which its ring walks.
    fn rows(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
    ) -> Vec<ring::Stop> {
        let mut stops = self.census(tree, layout, renderer).stops;
        stops.retain(|s| matches!(s.kind, StopKind::Mark(_)));
        stops
    }

    /// The input boxes Tab goes between: not the Files view's tree or the
    /// terminal, which take keys as a field does, nor one under what floats
    /// over the window.
    fn inputs(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
    ) -> Vec<ring::Stop> {
        let census = self.census(tree, layout, renderer);
        let others = [super::files_tree_keys_id(), super::terminal::view_id()];
        let mut stops = census.stops;
        stops.retain(|s| match s.kind {
            StopKind::Field { index, focused } => {
                !s.id.as_ref().is_some_and(|id| others.contains(id))
                    && (focused || !census.covered_fields.contains(&index))
            }
            StopKind::Mark(_) => false,
        });
        stops
    }

    /// Tab, or Shift-Tab (`forward` or not): from the input box holding the
    /// keys to the next. With none holding them, the first of what is on
    /// top and holds the window — a dialog; the window itself has the code
    /// to read then, and Tab takes the keys from it for nothing.
    fn tab(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        forward: bool,
    ) -> bool {
        let inputs = self.inputs(tree, layout, renderer);
        let held = ring::focused(&inputs);
        let to = match held {
            Some(at) => ring::step(at, forward, inputs.len()),
            None if self.reach.only.is_some() && !inputs.is_empty() => {
                ring::start(forward, inputs.len())
            }
            None => return false,
        };
        if held == Some(to) {
            return false;
        }
        self.put_on(tree, layout, renderer, &inputs[to]);
        true
    }

    /// The keyboard put on `stop`: a field takes the keys, and every other
    /// gives them up; one scrolled away is scrolled to.
    fn put_on(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        stop: &ring::Stop,
    ) {
        let target = match stop.kind {
            StopKind::Field { index, .. } => Some(index),
            StopKind::Mark(_) => None,
        };
        let mut focus = ring::FocusNth { target, seen: 0 };
        self.content
            .as_widget_mut()
            .operate(tree, layout, renderer, &mut focus);
        if let Some(mut reveal) = ring::Reveal::of(stop) {
            self.content
                .as_widget_mut()
                .operate(tree, layout, renderer, &mut reveal);
        }
    }

    /// The ring kept at `at` among `rows`, asked `ask`: the window told
    /// where it is when `announce`.
    fn keep(&self, ask: RingAsk, at: Option<usize>, rows: &[ring::Stop], announce: bool) {
        let row = at.and_then(|at| rows.get(at));
        let placed = ring::Placed {
            ask,
            at,
            #[cfg(test)]
            count: rows.len(),
            target: row.map(|s| s.kind),
            key: at.and_then(|at| ring::key_at(rows, at)),
            scene: self.scene.clone(),
            press: row.and_then(|s| s.press.clone()),
            name: row.and_then(|s| s.name.clone()),
            announce,
        };
        PLACED.with(|p| p.borrow_mut().insert(self.window, placed));
    }
}

impl Widget<Message, iced::Theme, iced::Renderer> for Root<'_> {
    transparent_base!();

    /// What the content draws over the window, taken in hand while the
    /// codes are up ([`Over`]).
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        let inner =
            self.content
                .as_widget_mut()
                .overlay(tree, layout, renderer, viewport, translation)?;
        if self.typed.is_none() {
            return Some(inner);
        }
        Some(overlay::Element::new(Box::new(Over {
            inner,
            window: self.window,
            fields: self.over_fields.clone(),
        })))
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
            .operate(tree, layout, renderer, operation);
    }

    /// Laid out, the ring is placed: where the window asks it to be, among
    /// the stops as they are now.
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        // What is built as the window is laid out — a `responsive`'s
        // controls — is built as the view was: marked while the codes or the
        // ring are up, as this window's are, and numbered past its view's.
        BUILD.with(|b| {
            let mut b = b.borrow_mut();
            b.on = self.typed.is_some() || self.ring.is_some();
            b.next = b.next.max(LAID_OUT_MARKS);
        });
        let node = self.content.as_widget_mut().layout(tree, renderer, limits);
        let at = Layout::new(&node);
        // A field given the keys: its code typed, or the codes put away
        // with nothing pressed and the keys given back — to a field in
        // reach still, not one a dialog has come up over since.
        if let Some(give) = GIVE.with(|g| g.borrow_mut().remove(&self.window)) {
            let mut census = ring::Census::default();
            self.content
                .as_widget_mut()
                .operate(tree, at, renderer, &mut census);
            let reach = self.reach;
            let index = census.stops.iter().find_map(|s| match (s.kind, &give) {
                (StopKind::Field { index, .. }, Give::Nth(nth)) if index == *nth => {
                    Some((index, s.layer))
                }
                (StopKind::Field { index, .. }, Give::Named(id)) if s.id.as_ref() == Some(id) => {
                    Some((index, s.layer))
                }
                _ => None,
            });
            if let Some((index, layer)) = index
                && reach.reaches(layer)
            {
                let mut focus = ring::FocusNth {
                    target: Some(index),
                    seen: 0,
                };
                self.content
                    .as_widget_mut()
                    .operate(tree, at, renderer, &mut focus);
            }
        }
        if self.typed.is_some() {
            let mut census = ring::Census::default();
            self.content
                .as_widget_mut()
                .operate(tree, at, renderer, &mut census);
            // A menu dropped over the window — drawn over it, not laid out
            // with it — has marks of its own: its rows.
            let window = node.size();
            let mut rows = ring::Census::default();
            if let Some(mut over) = self.content.as_widget_mut().overlay(
                tree,
                at,
                renderer,
                &Rectangle::with_size(window),
                Vector::ZERO,
            ) {
                let laid = over.as_overlay_mut().layout(renderer, window);
                over.as_overlay_mut()
                    .operate(Layout::new(&laid), renderer, &mut rows);
            }
            self.menu = !rows.marks.is_empty();
            // The keys are the codes' as they come up: taken from the field
            // that held them, which is kept to give them back to — a field
            // of the menu's (the app takes them from it, `start_jump`).
            if HELD.with(|h| !h.borrow().contains_key(&self.window)) {
                let held = |s: &ring::Stop| matches!(s.kind, StopKind::Field { focused: true, .. });
                let from = census
                    .stops
                    .iter()
                    .find(|s| held(s))
                    .and_then(|s| match (s.kind, s.id.clone()) {
                        (_, Some(id)) => Some(Held::Field(Give::Named(id))),
                        (StopKind::Field { index, .. }, None) => {
                            Some(Held::Field(Give::Nth(index)))
                        }
                        _ => None,
                    })
                    .or_else(|| {
                        rows.stops
                            .iter()
                            .find(|s| held(s))
                            .and_then(|s| s.id.clone())
                            .map(Held::Over)
                    });
                HELD.with(|h| h.borrow_mut().insert(self.window, from));
                let mut none = ring::FocusNth {
                    target: None,
                    seen: 0,
                };
                self.content
                    .as_widget_mut()
                    .operate(tree, at, renderer, &mut none);
            }
            self.over_fields = if self.menu {
                rows.stops
                    .iter()
                    .filter_map(|s| match (s.kind, s.id.clone(), s.seen) {
                        (StopKind::Field { .. }, Some(id), Some(seen))
                            if seen.width >= 1.0 && seen.height >= 1.0 =>
                        {
                            Some((id, seen))
                        }
                        _ => None,
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let reach = self.reach;
            let parts = [super::files_tree_keys_id(), super::terminal::view_id()];
            self.fields = if self.menu {
                Vec::new()
            } else {
                census
                    .stops
                    .iter()
                    .filter(|s| reach.reaches(s.layer))
                    // Not the Files view's tree or the terminal, which
                    // take keys as a field does: each has the code of a
                    // part of the window ([`panel`]). A field's, for all
                    // of the tree, stood over its first row, a badge on
                    // nothing.
                    .filter(|s| !s.id.as_ref().is_some_and(|id| parts.contains(id)))
                    .filter_map(|s| match (s.kind, s.seen) {
                        (StopKind::Field { index, .. }, Some(seen))
                            if seen.width >= 1.0
                                && seen.height >= 1.0
                                && !census.covered_fields.contains(&index) =>
                        {
                            Some((index, seen))
                        }
                        _ => None,
                    })
                    .collect()
            };
            // The codes dealt are as long as tell apart every mark there
            // is, those built as the window was laid out too — the menu's
            // rows, while one is down; else all a click reaches, and the
            // fields.
            let marks = if self.menu {
                rows.marks.len() + self.over_fields.len()
            } else {
                census
                    .marks
                    .iter()
                    .zip(&census.ids)
                    .filter(|(layer, id)| reach.reaches(**layer) && !census.covered.contains(id))
                    .count()
                    + self.fields.len()
            };
            self.len = code_len(marks);
            self.covered = census.covered;
            self.covers = census.covers;
        }
        let Some(ask) = self.ring else {
            return node;
        };
        let rows = self.rows(tree, at, renderer);
        let last = PLACED.with(|p| p.borrow().get(&self.window).cloned());
        let place = ring::resolve(ask, &rows, self.scene.as_deref(), last.as_ref());
        let key = place.and_then(|i| ring::key_at(&rows, i));
        // Moved: on another row, or asked anew (↓ in a menu).
        let moved = last
            .as_ref()
            .is_none_or(|l| l.key != key || (ask != RingAsk::Kept && l.ask != ask));
        // The same row at another place (rows came in above it): brought
        // into view again, not said again.
        let shifted = last.as_ref().is_some_and(|l| l.at != place);
        if (moved || shifted)
            && let Some(row) = place.and_then(|i| rows.get(i)).cloned()
        {
            self.put_on(tree, at, renderer, &row);
        }
        let announce = moved || last.is_some_and(|l| l.announce);
        self.keep(ask, place, &rows, announce);
        node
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
        use iced::keyboard::{self, key::Named};
        // Put away by this event: not said to be anywhere after.
        let mut ended = false;
        match event {
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. })
                if self.tab && !(modifiers.command() || modifiers.control() || modifiers.alt()) =>
            {
                let step = match key.as_ref() {
                    keyboard::Key::Named(Named::Tab) => {
                        // An open drop-down is put away, nothing picked.
                        if self.choosing {
                            shell.publish(Message::Picker(crate::app::pickers::PickerMsg::Close));
                        } else if self.tab(tree, layout, renderer, !modifiers.shift()) {
                            shell.publish(Message::Window(crate::WindowMsg::InputTabbed));
                            shell.request_redraw();
                        }
                        shell.capture_event();
                        return;
                    }
                    // The arrows walk the menu the ring is in, unless a
                    // drop-down is open: they walk its rows then.
                    _ if self.ring.is_none() || self.choosing => None,
                    keyboard::Key::Named(Named::ArrowDown | Named::ArrowRight) => Some(true),
                    keyboard::Key::Named(Named::ArrowUp | Named::ArrowLeft) => Some(false),
                    _ => None,
                };
                if let Some(forward) = step {
                    let rows = self.rows(tree, layout, renderer);
                    if !rows.is_empty() {
                        let from = PLACED.with(|p| p.borrow().get(&self.window)?.at);
                        let to = from.map_or_else(
                            || ring::start(forward, rows.len()),
                            |at| ring::step(at, forward, rows.len()),
                        );
                        self.put_on(tree, layout, renderer, &rows[to]);
                        self.keep(RingAsk::Kept, Some(to), &rows, true);
                    }
                    shell.capture_event();
                    shell.request_redraw();
                }
            }
            // A press of the pointer puts the codes away, as it does the
            // ring: left up, the keys stayed the codes' after a click had
            // done what one of them was for.
            Event::Mouse(mouse::Event::ButtonPressed(_)) if self.typed.is_some() => {
                shell.publish(Message::Window(crate::WindowMsg::JumpEnd));
            }
            // A press of the pointer puts the ring away: the pointer has
            // the window now.
            Event::Mouse(mouse::Event::ButtonPressed(_)) if self.ring.is_some() => {
                shell.publish(Message::Window(crate::WindowMsg::RingEnd));
                ended = true;
            }
            _ => {}
        }
        // The window told where the ring is, once it is put somewhere new.
        let told = PLACED.with(|p| {
            let mut p = p.borrow_mut();
            let placed = p.get_mut(&self.window)?;
            if !std::mem::take(&mut placed.announce) {
                return None;
            }
            Some((placed.press.clone(), placed.name.clone()))
        });
        if self.ring.is_some()
            && !ended
            && let Some((press, name)) = told
        {
            shell.publish(Message::Window(crate::WindowMsg::RingMoved(
                press.map(Box::new),
                name,
            )));
        }
        if shell.is_event_captured() {
            return;
        }
        self.content.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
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
        // The mark the ring is on, for it to draw the ring round itself.
        let ringed = self.ring.and_then(|_| {
            PLACED.with(|p| {
                p.borrow()
                    .get(&self.window)
                    .and_then(|placed| match placed.target {
                        Some(StopKind::Mark(id)) => Some(id),
                        _ => None,
                    })
            })
        });
        RINGED.with(|r| r.set(ringed));
        // None left over from a window whose menu was never drawn.
        DEALING.with(|d| {
            *d.borrow_mut() = self.typed.as_ref().map(|typed| Dealing {
                typed: typed.clone(),
                reach: self.reach,
                len: self.len,
                dealt: Vec::new(),
                badges: Vec::new(),
                controls: Vec::new(),
                menu: self.menu,
                over: false,
                covered: self.covered.clone(),
                covers: self.covers.clone(),
                late: Vec::new(),
            });
        });
        self.content
            .as_widget()
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
        RINGED.with(|r| r.set(None));
        if self.typed.is_none() {
            return;
        }
        // The fields, after the controls: a code each, which gives it the
        // keys.
        let mut badges = Vec::new();
        let dealt = DEALING.with(|d| {
            let mut dealing = d.borrow_mut();
            let Some(d) = dealing.as_mut() else {
                return Vec::new();
            };
            // The places on canvases, dealt as each was drawn.
            let typed = d.typed.len();
            badges.extend(d.late.drain(..).map(|(at, code)| (at, code, typed)));
            for (index, seen) in &self.fields {
                if d.dealt.len() >= codes_of(d.len) {
                    break;
                }
                let code = code(d.dealt.len(), d.len);
                let press = Message::Window(crate::WindowMsg::JumpField(*index));
                d.dealt.push((code.clone(), press));
                let at = place_field(*seen, *viewport, code.len(), &d.badges);
                d.badges.push(at);
                d.controls.push(*seen);
                if code.starts_with(&d.typed) {
                    badges.push((at, code, d.typed.len()));
                }
            }
            let dealt = d.dealt.clone();
            // A menu's rows are dealt theirs as it is drawn, after this
            // ([`Over`]).
            if !d.menu {
                *dealing = None;
            }
            dealt
        });
        for (at, code, typed) in badges {
            badge(renderer, at, &code, typed);
        }
        DEALT.with(|d| d.borrow_mut().insert(self.window, dealt));
    }
}

impl Widget<Message, iced::Theme, iced::Renderer> for Spots<'_> {
    transparent!();
    transparent_layout!();
    transparent_update!();

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.custom(
            None,
            layout.bounds(),
            &mut ring::Spots {
                count: self.count,
                layer: self.layer,
            },
        );
        self.content
            .as_widget_mut()
            .operate(tree, layout, renderer, operation);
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
        let outer = SPOTTING.with(|s| s.replace(Some(self.layer)));
        self.content
            .as_widget()
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
        SPOTTING.with(|s| s.set(outer));
    }
}

impl Widget<Message, iced::Theme, iced::Renderer> for Cover<'_> {
    transparent!();
    transparent_layout!();
    transparent_update!();
    transparent_draw!();

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.custom(None, layout.bounds(), &mut ring::Covering);
        self.content
            .as_widget_mut()
            .operate(tree, layout, renderer, operation);
    }
}

impl overlay::Overlay<Message, iced::Theme, iced::Renderer> for Over<'_> {
    fn layout(&mut self, renderer: &iced::Renderer, bounds: Size) -> layout::Node {
        self.inner.as_overlay_mut().layout(renderer, bounds)
    }

    fn draw(
        &self,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        DEALING.with(|d| {
            if let Some(d) = d.borrow_mut().as_mut() {
                d.over = true;
            }
        });
        self.inner
            .as_overlay()
            .draw(renderer, theme, style, layout, cursor);
        // A menu's rows dealt, and its own fields after them: the window's
        // codes are theirs.
        let Some(mut d) = DEALING.with(|d| d.borrow_mut().take()) else {
            return;
        };
        let room = layout.bounds();
        for (id, seen) in &self.fields {
            if d.dealt.len() >= codes_of(d.len) {
                break;
            }
            let code = code(d.dealt.len(), d.len);
            let press = Message::Window(crate::WindowMsg::JumpFocus(id.clone()));
            d.dealt.push((code.clone(), press));
            let at = place_field(*seen, room, code.len(), &d.badges);
            d.badges.push(at);
            if code.starts_with(&d.typed) {
                badge(renderer, at, &code, d.typed.len());
            }
        }
        DEALT.with(|all| all.borrow_mut().insert(self.window, d.dealt));
    }

    fn operate(
        &mut self,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.inner
            .as_overlay_mut()
            .operate(layout, renderer, operation);
    }

    fn update(
        &mut self,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) {
        // A press on it puts the codes away, as one on the window does:
        // taken by the menu, it never reaches the window.
        if matches!(event, Event::Mouse(mouse::Event::ButtonPressed(_))) {
            shell.publish(Message::Window(crate::WindowMsg::JumpEnd));
        }
        self.inner
            .as_overlay_mut()
            .update(event, layout, cursor, renderer, clipboard, shell);
    }

    fn mouse_interaction(
        &self,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.inner
            .as_overlay()
            .mouse_interaction(layout, cursor, renderer)
    }

    fn overlay<'c>(
        &'c mut self,
        layout: Layout<'c>,
        renderer: &iced::Renderer,
    ) -> Option<overlay::Element<'c, Message, iced::Theme, iced::Renderer>> {
        self.inner.as_overlay_mut().overlay(layout, renderer)
    }

    fn index(&self) -> f32 {
        self.inner.as_overlay().index()
    }
}

impl Widget<Message, iced::Theme, iced::Renderer> for Scope<'_> {
    transparent!();
    transparent_update!();
    transparent_draw!();

    /// A control built as its layer is laid out (a `responsive`'s) is in
    /// that layer, as one built with the view is.
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let ring::ScopeTag::Layer(layer) = self.tag else {
            return self.content.as_widget_mut().layout(tree, renderer, limits);
        };
        let outer = BUILD.with(|b| b.borrow_mut().layer.replace(layer));
        let node = self.content.as_widget_mut().layout(tree, renderer, limits);
        BUILD.with(|b| b.borrow_mut().layer = outer);
        node
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        let bounds = layout.bounds();
        operation.custom(None, bounds, &mut ring::Edge::Begin(self.tag));
        self.content
            .as_widget_mut()
            .operate(tree, layout, renderer, operation);
        operation.custom(None, bounds, &mut ring::Edge::End(self.tag));
    }
}

impl Widget<Message, iced::Theme, iced::Renderer> for Mark<'_> {
    transparent!();
    transparent_layout!();
    transparent_update!();

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        // Said to the ring's census: a stop.
        operation.custom(
            None,
            layout.bounds(),
            &mut ring::MarkSeen {
                id: self.id,
                layer: self.layer,
                press: self.message.clone(),
                name: self.name.clone(),
            },
        );
        self.content
            .as_widget_mut()
            .operate(tree, layout, renderer, operation);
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
        self.content
            .as_widget()
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
        let bounds = layout.bounds();
        // Off screen — scrolled away, clipped out — it is no place to go.
        let Some(seen) = bounds.intersection(viewport) else {
            return;
        };
        if seen.width < 1.0 || seen.height < 1.0 {
            return;
        }
        if RINGED.with(|r| r.get()) == Some(self.id) {
            ring_round(renderer, bounds, *viewport);
        }
        let shown = DEALING.with(|d| {
            let mut d = d.borrow_mut();
            let d = d.as_mut()?;
            // A menu down, its rows alone — drawn over the window — are
            // dealt codes; else what a click reaches: of the layer on top,
            // and not under what floats over the window.
            if d.menu != d.over {
                return None;
            }
            if !d.over && (!d.reach.reaches(self.layer) || d.covered.contains(&self.id)) {
                return None;
            }
            // Past the last code, a mark goes without (see `code_len`).
            if d.dealt.len() >= codes_of(d.len) {
                return None;
            }
            let code = code(d.dealt.len(), d.len);
            d.dealt.push((code.clone(), self.message.clone()));
            // Placed whether shown or not, so a badge stays where it is as
            // the codes are typed.
            let at = place(seen, *viewport, code.len(), &d.badges, &d.controls);
            d.badges.push(at);
            d.controls.push(seen);
            let shown = code.starts_with(&d.typed);
            shown.then_some((at, code, d.typed.len()))
        });
        if let Some((at, code, typed)) = shown {
            badge(renderer, at, &code, typed);
        }
    }
}

impl Widget<Message, iced::Theme, iced::Renderer> for Panel<'_> {
    transparent!();
    transparent_layout!();
    transparent_update!();

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.custom(
            None,
            layout.bounds(),
            &mut ring::PanelSeen {
                id: self.id,
                layer: self.layer,
            },
        );
        self.content
            .as_widget_mut()
            .operate(tree, layout, renderer, operation);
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
        self.content
            .as_widget()
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
        let Some(seen) = layout.bounds().intersection(viewport) else {
            return;
        };
        if seen.width < 1.0 || seen.height < 1.0 {
            return;
        }
        let shown = DEALING.with(|d| {
            let mut d = d.borrow_mut();
            let d = d.as_mut()?;
            // As a mark: none while a menu is down, nor out of a click's
            // reach.
            if d.menu || d.over || !d.reach.reaches(self.layer) || d.covered.contains(&self.id) {
                return None;
            }
            if d.dealt.len() >= codes_of(d.len) {
                return None;
            }
            let code = code(d.dealt.len(), d.len);
            d.dealt.push((code.clone(), self.message.clone()));
            // Its badge is kept off by those dealt after it; not all of
            // it, as a control is: what is in it has badges of its own.
            let at = place_panel(seen, code.len(), &d.badges);
            d.badges.push(at);
            let shown = code.starts_with(&d.typed);
            shown.then_some((at, code, d.typed.len()))
        });
        if let Some((at, code, typed)) = shown {
            badge_of(renderer, at, &code, typed, PANEL_BADGE_SIZE);
        }
    }
}

/// How far the ring stands out round its control.
const RING_OUT: f32 = 2.0;

/// The ring round `at`, the control the keyboard is on: the accent edge a
/// field holding the keys has, a little outside the control, within
/// `room` (what of the window is seen).
fn ring_round(renderer: &mut iced::Renderer, at: Rectangle, room: Rectangle) {
    let palette = crate::theme::active();
    // Kept within what is seen: on the first row of a list it stood out
    // past the list's top edge and was cut off there.
    let bounds = ring_bounds(at, room);
    let Some(seen) = bounds.expand(1.0).intersection(&room) else {
        return;
    };
    renderer.with_layer(seen, |renderer| {
        renderer.fill_quad(
            renderer::Quad {
                bounds,
                border: Border {
                    color: palette.accent,
                    width: 2.0,
                    radius: 7.0.into(),
                },
                ..renderer::Quad::default()
            },
            Color::TRANSPARENT,
        );
    });
}

/// The ring's bounds round `at`: [`RING_OUT`] outside it, drawn in from
/// any edge of `room` it would cross.
fn ring_bounds(at: Rectangle, room: Rectangle) -> Rectangle {
    let out = at.expand(RING_OUT);
    let left = out.x.max(room.x);
    let top = out.y.max(room.y);
    let right = (out.x + out.width).min(room.x + room.width);
    let bottom = (out.y + out.height).min(room.y + room.height);
    Rectangle {
        x: left,
        y: top,
        width: (right - left).max(0.0),
        height: (bottom - top).max(0.0),
    }
}

/// Where the badge of a `letters`-long code goes for the control at `at`:
/// on its top-left corner, mostly above it — only [`BADGE_OVER`] of it
/// down over the control — and inside `room`, what of the window is seen.
fn badge_bounds(at: Rectangle, room: Rectangle, letters: usize) -> Rectangle {
    let width = (letters as f32 * BADGE_SIZE * 0.62 + 2.0 * badge_pad(BADGE_SIZE)).round();
    let height = (BADGE_SIZE + 4.0).round();
    let above = at.y + BADGE_OVER - height;
    let x = (at.x - BADGE_OUT).max(room.x).round();
    let at_y = |y: f32| Rectangle {
        x,
        y: y.round(),
        width,
        height,
    };
    if above >= room.y {
        return at_y(above);
    }
    // A bar that clips what it holds (the status bar): its controls fill
    // it, so there is no room above them in it — the badge stands above
    // the bar, over the edge of what is above it, clear of the words it
    // marks. Set beside a control, it lay over the words of the one
    // before ("DG y aga DH Settin DQ" for "Try again  Settings ×"); pushed
    // down, over its own; down as far as others, its edge touched their
    // first letters.
    if in_bar(at, room) {
        return at_y(at.y + BAR_OVER - height);
    }
    // At the window's top (the title bar), nothing above: below it, just
    // over its lower edge, as above it would have been.
    let below = at.y + at.height - BADGE_OVER;
    if above < 0.0 && below + height <= room.y + room.height {
        return at_y(below);
    }
    // Else (a row scrolled half out of its list): kept in what is seen,
    // over its corner.
    at_y(above.max(room.y))
}

/// The tallest a clipping bar is whose controls' badges stand above it:
/// the title bar's height.
const BAR_MAX_H: f32 = super::toolbar::TOOLBAR_H;

/// How much of a badge comes down over a bar's control: its padding, with
/// room left above the words in it.
const BAR_OVER: f32 = 1.0;

/// Whether `at` is a control of a bar that clips what it holds (the status
/// bar), whose badge stands above the bar.
fn in_bar(at: Rectangle, room: Rectangle) -> bool {
    at.y + BADGE_OVER - (BADGE_SIZE + 4.0).round() < room.y
        && room.height <= BAR_MAX_H
        && at.y + BAR_OVER - (BADGE_SIZE + 4.0).round() >= 0.0
}

/// How tall a control's words or icon are, in the middle of it: the rest
/// of it is room round them, which a badge may be over.
const WORDS_H: f32 = 16.0;

/// The tallest a control is that is a line of words with no room round
/// them (a step of a chain of calls, a link): its badge goes before it,
/// where it can — above it, it lay over its first letters and the line
/// above.
const INLINE_MAX_H: f32 = 20.0;

/// How many times wider than tall a control is to be a row of a list,
/// whose badge goes on it ([`place`]).
const ROW_WIDE: f32 = 4.0;

/// A row's first line: a badge on a row of two lines (a note card's) is
/// on its first.
const ROW_LINE_H: f32 = 26.0;

/// Where the badge of a `letters`-long code goes for the control at `at`,
/// within `room`: where [`badge_bounds`] puts it, unless that is over a
/// badge already placed (`badges`) or a control already marked
/// (`controls`) — then before the control, along its top past the badge
/// in the way, or under it, the first of those that is clear. Over a
/// badge, one of them could not be read ("A" under "DH" on the strip,
/// "AJ" and "SP" over each other on the margin's tabs), so not typed;
/// over a control, which a code was for was a guess.
fn place(
    at: Rectangle,
    room: Rectangle,
    letters: usize,
    badges: &[Rectangle],
    controls: &[Rectangle],
) -> Rectangle {
    let first = badge_bounds(at, room, letters);
    let (width, height) = (first.width, first.height);
    // A badge apart from another by a pixel at least.
    let clear_of_badges = |b: &Rectangle| !badges.iter().any(|o| o.intersects(&b.expand(1.0)));
    // Off a control's words (or icon): its padding may be under a badge —
    // the room round a line's height of words, and a little at its sides.
    // One the control is in (a card it is a link of) is not in the way.
    let clear_of_controls = |b: &Rectangle| {
        !controls.iter().any(|c| {
            let holds = c.x <= at.x
                && c.y <= at.y
                && c.x + c.width >= at.x + at.width
                && c.y + c.height >= at.y + at.height;
            let side = 4.0_f32.min(c.width / 4.0);
            let round = ((c.height - WORDS_H) / 2.0).max(2.0_f32.min(c.height / 4.0));
            let words = Rectangle {
                x: c.x + side,
                y: c.y + round,
                width: (c.width - 2.0 * side).max(0.0),
                height: (c.height - 2.0 * round).max(0.0),
            };
            !holds && words.intersects(b)
        })
    };
    let before = Rectangle {
        x: (at.x + 2.0 - width).round(),
        y: (at.center_y() - height / 2.0).round(),
        width,
        height,
    };
    let under = Rectangle {
        y: (at.y + at.height - BADGE_OVER).round(),
        ..first
    };
    let bar = in_bar(at, room);
    let mut tries = Vec::with_capacity(7);
    let has_before = !bar && before.x >= room.x;
    let inline = at.height <= INLINE_MAX_H;
    // A row of a list (a tree's, a card's), or a control as wide (a
    // drop-down's well, a link of a line): its badge on its first line —
    // stacked rows have no room between them, and a badge above or under
    // one read as the next one's ("AU" under `__init__.py`, just over
    // `api.py`, opened `__init__.py`). Beside it where there is room: on
    // it, the badge hid its first letters ("Wnglish" for English). Else on
    // it, at its start, past the badges in the way along its line — never
    // up or down to a neighbour.
    if !bar && !inline && at.width >= ROW_WIDE * at.height {
        let line_y = (at.y + (at.height.min(ROW_LINE_H) - height) / 2.0).round();
        if has_before {
            tries.push(Rectangle {
                y: line_y,
                ..before
            });
        }
        let mut on = Rectangle {
            x: (at.x + 2.0).round(),
            y: line_y,
            width,
            height,
        };
        while let Some(o) = badges.iter().find(|o| o.intersects(&on.expand(1.0))) {
            on.x = (o.x + o.width + 2.0).round();
        }
        if on.x + on.width <= at.x + at.width {
            tries.push(on);
        }
    }
    if has_before && inline {
        tries.push(before);
    }
    tries.push(first);
    if has_before && !inline {
        tries.push(before);
    }
    // Along its top, past the badges in the way, as far as it reaches.
    let mut along = first;
    while let Some(o) = badges.iter().find(|o| o.intersects(&along.expand(1.0))) {
        along.x = (o.x + o.width + 2.0).round();
        if along.x + along.width > at.x + at.width {
            break;
        }
    }
    if along.x + along.width <= at.x + at.width {
        tries.push(along);
    }
    if !bar {
        tries.push(under);
    }
    tries
        .iter()
        .find(|b| clear_of_badges(b) && clear_of_controls(b))
        .or_else(|| tries.iter().find(|b| clear_of_badges(b)))
        .copied()
        .unwrap_or(first)
}

/// Where the badge of a field's `letters`-long code goes: on its top-left
/// corner, as a button's — never on its first line, where a row's goes and
/// what is typed in it begins — along its top past a badge in the way.
fn place_field(at: Rectangle, room: Rectangle, letters: usize, badges: &[Rectangle]) -> Rectangle {
    let corner = badge_bounds(at, room, letters);
    // Above the field, all but its edge: a field has little room over its
    // words, and as far down over it as over a button the badge touched
    // the first letters of what it asks for ("Search Files").
    let above = (at.y + BAR_OVER - corner.height).round();
    let first = if above >= room.y {
        Rectangle { y: above, ..corner }
    } else {
        corner
    };
    let mut along = first;
    while let Some(o) = badges.iter().find(|o| o.intersects(&along.expand(1.0))) {
        along.x = (o.x + o.width + 2.0).round();
        if along.x + along.width > at.x + at.width {
            return first;
        }
    }
    along
}

/// How much room a badge's letters have at either side, for letters of
/// `size`.
fn badge_pad(size: f32) -> f32 {
    (size * 0.3).round()
}

/// Where the badge of a `letters`-long code goes for a part of the window
/// of which `seen` shows ([`panel`]): in its middle, where no control's
/// is — on a corner it read as the code of the control nearest to it,
/// and at the right edge of the Files view's tree, clear of its files'
/// names, as out of place: every part's is in its middle — and under a
/// badge that is there already.
fn place_panel(seen: Rectangle, letters: usize, badges: &[Rectangle]) -> Rectangle {
    let size = PANEL_BADGE_SIZE;
    let width = (letters as f32 * size * 0.62 + 2.0 * badge_pad(size)).round();
    let height = (size + 8.0).round();
    let middle = Rectangle {
        x: (seen.center_x() - width / 2.0).round(),
        y: (seen.center_y() - height / 2.0).round(),
        width,
        height,
    };
    let mut at = middle;
    while let Some(o) = badges.iter().find(|o| o.intersects(&at.expand(1.0))) {
        at.y = (o.y + o.height + 2.0).round();
        if at.y + at.height > seen.y + seen.height {
            return middle;
        }
    }
    at
}

/// A code's badge at `bounds` (see [`place`]), the letters already typed
/// dimmed.
fn badge(renderer: &mut iced::Renderer, bounds: Rectangle, code: &str, typed: usize) {
    badge_of(renderer, bounds, code, typed, BADGE_SIZE);
}

/// [`badge`], its letters of `size`.
fn badge_of(renderer: &mut iced::Renderer, bounds: Rectangle, code: &str, typed: usize, size: f32) {
    let palette = crate::theme::active();
    let height = bounds.height;
    let room = Rectangle {
        x: bounds.x - 1.0,
        y: bounds.y - 1.0,
        width: bounds.width + 2.0,
        height: bounds.height + 2.0,
    };
    renderer.with_layer(room, |renderer| {
        renderer.fill_quad(
            renderer::Quad {
                bounds,
                border: Border {
                    color: palette.on_accent,
                    width: 1.0,
                    radius: (size * 0.4).into(),
                },
                ..renderer::Quad::default()
            },
            palette.accent,
        );
        let upper = code.to_uppercase();
        let (done, rest) = upper.split_at(typed.min(upper.len()));
        let advance = size * 0.62;
        let mut x = bounds.x + badge_pad(size);
        for (part, color) in [
            (
                done,
                Color {
                    a: 0.55,
                    ..palette.on_accent
                },
            ),
            (rest, palette.on_accent),
        ] {
            if part.is_empty() {
                continue;
            }
            let w = part.chars().count() as f32 * advance;
            renderer.fill_text(
                iced::advanced::Text {
                    content: part.to_string(),
                    bounds: Size::new(w + 2.0, height),
                    size: Pixels(size),
                    line_height: iced::widget::text::LineHeight::Absolute(Pixels(height)),
                    font: crate::fonts::CODE_BOLD,
                    align_x: iced::advanced::text::Alignment::Left,
                    align_y: iced::alignment::Vertical::Center,
                    shaping: iced::advanced::text::Shaping::Basic,
                    wrapping: iced::advanced::text::Wrapping::None,
                },
                Point::new(x, bounds.center_y()),
                color,
                room,
            );
            x += w;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ring is drawn in from the edges of what is seen: round the
    /// first row of a list it stood out past the list's top and was cut.
    #[test]
    fn the_ring_stays_within_what_is_seen() {
        let room = Rectangle {
            x: 0.0,
            y: 100.0,
            width: 300.0,
            height: 400.0,
        };
        let first = Rectangle {
            x: 10.0,
            y: 100.0,
            width: 200.0,
            height: 24.0,
        };
        let ring = ring_bounds(first, room);
        assert_eq!(ring.y, 100.0, "inside the list's top");
        assert_eq!(
            ring.x,
            10.0 - RING_OUT,
            "out from the row where there is room"
        );
        assert_eq!(ring.y + ring.height, 124.0 + RING_OUT);
    }

    /// A badge comes down over its control by no more than a sliver —
    /// most of it stands above — and stays in the window: pinned to its
    /// top, it is as low as it must be, no lower.
    #[test]
    fn a_badge_stands_above_what_it_marks() {
        let room = Rectangle::new(Point::ORIGIN, Size::new(800.0, 600.0));
        let at = Rectangle::new(Point::new(100.0, 100.0), Size::new(32.0, 32.0));
        let b = badge_bounds(at, room, 2);
        assert!(b.y + b.height - at.y <= BADGE_OVER, "{b:?}");
        assert!(b.x < at.x && b.y < at.y, "{b:?}");
        // A bar that clips what it holds (the status bar): above the bar,
        // over what is above it — not beside a control, over the words of
        // the one before ("DG y aga DH Settin DQ"), nor down over its own.
        let bar = Rectangle::new(Point::new(0.0, 868.0), Size::new(1440.0, 32.0));
        let again = Rectangle::new(Point::new(600.0, 872.0), Size::new(70.0, 24.0));
        let b = badge_bounds(again, bar, 2);
        // Clear of its words: down as far as elsewhere, its edge touched
        // their first letters.
        assert!(b.y + b.height <= again.y + BAR_OVER, "above: {b:?}");
        assert!(b.y < bar.y, "out of the bar: {b:?}");
        assert!(b.x >= again.x - BADGE_OUT, "not over the one before: {b:?}");
        // At the window's top (the title bar): below the control, over its
        // lower edge only.
        let top = Rectangle::new(Point::new(100.0, 4.0), Size::new(32.0, 32.0));
        let b = badge_bounds(top, room, 2);
        assert!(b.y >= top.y + top.height - BADGE_OVER, "below it: {b:?}");
        assert!(b.x >= top.x - BADGE_OUT, "{b:?}");
        // A row scrolled half out of its list: kept in what is seen.
        let list = Rectangle::new(Point::new(0.0, 200.0), Size::new(300.0, 400.0));
        let row = Rectangle::new(Point::new(0.0, 200.0), Size::new(300.0, 10.0));
        let b = badge_bounds(row, list, 2);
        assert_eq!((b.x, b.y), (0.0, 200.0), "kept in the list");
    }

    /// A badge goes clear of those placed before it: over one, one of
    /// them could not be read ("A" under "DH" on the strip, "AJ" and "SP"
    /// over each other on the margin's tabs), so not typed. A step of a
    /// chain of calls has its badge before it, off the step before; above
    /// it, the badge lay over its first letters and the line above.
    #[test]
    fn badges_go_clear_of_each_other_and_of_the_words_marked() {
        let room = Rectangle::new(Point::ORIGIN, Size::new(800.0, 600.0));
        // Two buttons side by side, close: the second's badge is not over
        // the first's.
        let one = Rectangle::new(Point::new(100.0, 100.0), Size::new(24.0, 24.0));
        let two = Rectangle::new(Point::new(112.0, 100.0), Size::new(40.0, 24.0));
        let first = place(one, room, 2, &[], &[]);
        assert_eq!(first, badge_bounds(one, room, 2), "nothing in the way");
        let second = place(two, room, 2, &[first], &[one]);
        assert!(
            !second.intersects(&first.expand(1.0)),
            "{first:?} {second:?}"
        );
        // A third, under the first, after both: clear of both.
        let three = Rectangle::new(Point::new(104.0, 106.0), Size::new(24.0, 24.0));
        let third = place(three, room, 2, &[first, second], &[one, two]);
        assert!(!third.intersects(&first.expand(1.0)), "{third:?}");
        assert!(!third.intersects(&second.expand(1.0)), "{third:?}");
        // A chain "checkout() › total()": total()'s badge goes before it,
        // over the arrow, clear of checkout()'s words; above it, it lay
        // over the line above and total()'s first letters.
        let checkout = Rectangle::new(Point::new(40.0, 200.0), Size::new(70.0, 18.0));
        let total = Rectangle::new(Point::new(123.0, 200.0), Size::new(50.0, 18.0));
        let first = place(checkout, room, 2, &[], &[]);
        let b = place(total, room, 2, &[first], &[checkout]);
        assert!(b.x + b.width <= total.x + 2.0, "before it: {b:?}");
        assert!(
            b.y >= total.y - 1.0 && b.y + b.height <= total.y + total.height + 1.0,
            "on its line: {b:?}"
        );
        assert!(
            b.x >= checkout.x + checkout.width - 3.0,
            "off checkout(): {b:?}"
        );
        // Buttons stacked 4 apart (the strip): each badge above its own,
        // in a line, over the room round the one above's icon — sent
        // before some and above others, they did not line up.
        let a = Rectangle::new(Point::new(1064.0, 100.0), Size::new(28.0, 28.0));
        let b2 = Rectangle::new(Point::new(1064.0, 132.0), Size::new(28.0, 28.0));
        let first = place(a, room_wide(), 2, &[], &[]);
        let second = place(b2, room_wide(), 2, &[first], &[a]);
        assert_eq!(second, badge_bounds(b2, room_wide(), 2), "{second:?}");
        assert_eq!(first.x, second.x);
        // At the edge of what is seen, there is no room before it: above.
        let edge = Rectangle::new(Point::new(4.0, 300.0), Size::new(50.0, 18.0));
        let b = place(edge, room, 2, &[], &[]);
        assert_eq!(b, badge_bounds(edge, room, 2));
        // In a bar, never before it, over the words of the one before.
        let bar = Rectangle::new(Point::new(0.0, 868.0), Size::new(1440.0, 32.0));
        let again = Rectangle::new(Point::new(600.0, 875.0), Size::new(70.0, 18.0));
        let b = place(again, bar, 2, &[], &[]);
        assert!(b.y + b.height <= again.y + BAR_OVER, "{b:?}");
        assert!(b.x >= again.x - BADGE_OUT, "{b:?}");
    }

    /// A row of a list has its badge on it, at its start, on its first
    /// line — within the row, nearer it than either neighbour: above or
    /// under it, a badge read as the next row's, and pressing it opened
    /// that one. One in the way is passed along the row, not up or down.
    #[test]
    fn a_rows_badge_is_on_its_own_row() {
        let room = Rectangle::new(Point::ORIGIN, Size::new(800.0, 600.0));
        let rows: Vec<Rectangle> = (0..4)
            .map(|i| {
                Rectangle::new(
                    Point::new(10.0, 100.0 + 22.0 * i as f32),
                    Size::new(220.0, 22.0),
                )
            })
            .collect();
        let mut placed: Vec<Rectangle> = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            let b = place(*row, room, 2, &placed, &rows[..i]);
            assert!(
                b.y >= row.y && b.y + b.height <= row.y + row.height,
                "row {i}: {b:?} off {row:?}"
            );
            assert!(b.x >= row.x && b.x < row.x + 8.0, "at its start: {b:?}");
            placed.push(b);
        }
        // A card's row of two lines: on its first.
        let card = Rectangle::new(Point::new(10.0, 300.0), Size::new(260.0, 44.0));
        let b = place(card, room, 2, &[], &[]);
        assert!(
            b.y + b.height <= card.y + ROW_LINE_H,
            "on its first line: {b:?}"
        );
        // One in the way: along the row.
        let b2 = place(card, room, 2, &[b], &[]);
        assert!(b2.x > b.x + b.width && (b2.y - b.y).abs() < 1.0, "{b2:?}");
        // A drop-down's well with room before it: beside it, on its line,
        // off its value — on it, its first letters were under the badge.
        let well = Rectangle::new(Point::new(400.0, 200.0), Size::new(220.0, 26.0));
        let b = place(well, room, 2, &[], &[]);
        assert!(b.x + b.width <= well.x + 2.0, "over its value: {b:?}");
        assert!(
            b.y >= well.y && b.y + b.height <= well.y + well.height,
            "off its line: {b:?}"
        );
    }

    fn room_wide() -> Rectangle {
        Rectangle::new(Point::ORIGIN, Size::new(1100.0, 700.0))
    }

    #[test]
    fn codes_are_as_short_as_tell_the_marks_apart() {
        assert_eq!(code_len(0), 1);
        assert_eq!(code_len(26), 1);
        assert_eq!(code_len(27), 2);
        assert_eq!(code_len(26 * 26), 2);
        assert_eq!(code_len(5000), 2, "never longer than two");
        assert_eq!(codes_of(2), 676);
        assert_eq!(code(0, 1), "a");
        assert_eq!(code(1, 1), "s");
        assert_eq!(code(0, 2), "aa");
        assert_eq!(code(27, 2), "ss");
        // Every code of a length is another.
        let all: std::collections::HashSet<String> = (0..26 * 26).map(|i| code(i, 2)).collect();
        assert_eq!(all.len(), 26 * 26);
    }

    #[test]
    fn a_dialog_or_large_ask_takes_the_codes_from_what_is_under_it() {
        assert!(Reach::of(Layer::Ask, false).reaches(Layer::Window));
        assert!(Reach::of(Layer::Ask, true).reaches(Layer::Ask));
        assert!(!Reach::of(Layer::Ask, true).reaches(Layer::Window));
        assert!(!Reach::of(Layer::Overlay, false).reaches(Layer::Ask));
        assert!(Reach::of(Layer::Tutorial, false).reaches(Layer::Tutorial));
        assert!(!Reach::of(Layer::Tutorial, false).reaches(Layer::Overlay));
    }
}
