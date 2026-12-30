//! The architecture page (see `app::archpage`): a level of the project —
//! the whole of it first — drawn as what it is made of inside a dashed
//! boundary, who uses it in a row above, and what it is built on in a row
//! below, arrows from each to what it uses. Clicked, a box is picked: lit
//! with its arrows, and said in the panel beside. Clicked again — a double
//! click is both — it is gone into: its own parts, its own boundary, the
//! same way. Under the pointer it is only shown to be there: a diagram that
//! lit and said whatever the pointer crossed changed all the way to the
//! panel. The panel says how the level works, as the model writes it, its
//! main path numbered on the boxes.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use iced::widget::canvas::{self, Frame, LineCap, LineDash, Path as Shape, Stroke, Text};
use iced::widget::{column, row};
use iced::{Color, Point, Rectangle, Size, Vector};

use super::archview::{bezier, files_said, fit, head_base, kept, role_color, wrap};
use super::*;
use crate::ArchMsg;
use crate::architecture::Role;
use crate::archlevel::{Band, Edge, Level, Made, Node, Subject, What};

mod road;
pub(crate) use road::{road_home, road_shown_zoom};

/// Round the diagram.
const MARGIN: f32 = 30.0;
/// Between two boxes in a row.
const GAP: f32 = 18.0;
/// Between two boxes side by side inside the boundary: room for an arrow
/// past them between one's cards and the next one's number.
const IN_GAP: f32 = 32.0;
/// Between two rows inside the boundary: room for the arrows.
const ROW_GAP: f32 = 48.0;
/// Between a band and the boundary.
const BAND_GAP: f32 = 60.0;
/// A band's name, over it.
const LABEL_H: f32 = 24.0;
/// Inside the boundary, at its sides.
const BOUND_PAD: f32 = 24.0;
/// The boundary's title, over its boxes.
const BOUND_HEAD: f32 = 58.0;
const BOUND_FOOT: f32 = 26.0;
/// How near its line an arrow inside it comes.
const BOUND_EDGE: f32 = 10.0;
const BOUND_RADIUS: f32 = 18.0;
/// The narrowest and the widest a box inside is.
const IN_MIN_W: f32 = 190.0;
const IN_MAX_W: f32 = 250.0;
/// A box above or below.
const OUT_W: f32 = 184.0;
const OUT_H: f32 = 60.0;
/// The narrowest a neighbour's box is drawn, where its row is wider than
/// the frame: its name still whole.
const OUT_MIN_W: f32 = 140.0;
/// How much wider than a neighbour whoever uses the level from outside
/// is: its icon's room.
const ACTOR_EXTRA_W: f32 = 24.0;
/// A library's pill.
const LIB_H: f32 = 32.0;
/// Inside a box, at its sides.
const PAD: f32 = 13.0;
const RADIUS: f32 = 10.0;
/// The lines of what a box inside is for.
const ABOUT_LINES: usize = 2;
// The diagram's words, on the app's type scale (`ts`), as the diagram is
// drawn at 100%: a box's name, its lines, its notes, the words on a wire.
const TITLE: f32 = ts::READING;
const LINE: f32 = ts::BODY;
const NOTE: f32 = ts::SMALL;
const EDGE_WORDS: f32 = ts::CAPTION;
/// The boundary's title, over the parts inside it.
const BOUND_TITLE: f32 = ts::SUBTITLE;
/// A box's number on the main path, on its corner: how far out it reaches.
const STEP_R: f32 = 10.5;
/// How far a press may move and still be a click.
const CLICK_SLOP: f32 = 4.0;
/// How far a row's words are set in from the panel's edge, past its hover.
pub(super) const ROW_PAD: u16 = 6;
/// The widest a library's pill is drawn.
const LIB_MAX_W: f32 = 220.0;
/// The most rows a level's inside is drawn in before its short rows run
/// on into each other.
const MOST_ROWS: usize = 4;
/// The least a level opens fitted at: below it, its words do not read.
const FIT_LEAST: f32 = 0.6;
/// The side panel's width.
pub(super) const PANEL_W: f32 = 330.0;
/// From the panel's edge to its rows' hover, inside it.
pub(super) const PANEL_PAD_X: f32 = 12.0;
/// What a panel keeps clear above and under what it says.
const PANEL_PAD_Y: f32 = 18.0;
/// Between what a panel scrolls and the foot that stays under it.
const PANEL_FOOT_GAP: f32 = 12.0;
/// From a panel's edge to its scrollbar, and from its top and its end to
/// where the bar's run starts and stops: inside the frame's hairline and
/// clear of its corners' curve (`theme::SHEET_RADIUS`).
const PANEL_BAR_INSET: f32 = 3.0;
const PANEL_BAR_END: f32 = 6.0;
/// The dot at a panel's title, and what parts it from the title.
pub(super) const PANEL_DOT: f32 = 8.0;
/// The room a panel's line has, inside the panel's own and a row's.
const LINE_ROOM: f32 = PANEL_W - 2.0 - 2.0 * PANEL_PAD_X - 2.0 * ROW_PAD as f32;
pub(super) const PANEL_DOT_GAP: f32 = 8.0;
/// The page header's height: its title, the way in, the zoom and ×.
const HEADER_H: f32 = 28.0;
/// From the page header down to the diagram and the panel.
const HEADER_GAP: f32 = 14.0;

/// How a box is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    /// A part inside the boundary.
    Inner,
    /// A group inside it: a part over the others it holds.
    Group,
    /// A part outside it, above or below.
    Outer,
    Library,
    /// Whoever uses the project from outside.
    Actor {
        program: bool,
    },
    /// The rest of a side, as one.
    More,
}

/// A box, placed.
#[derive(Debug, Clone)]
struct Boxed {
    rect: Rectangle,
    look: Look,
    title: String,
    /// Small, at its right: what it is.
    badge: String,
    lines: Vec<String>,
    foot: String,
    /// Its roles' colours.
    dots: Vec<Color>,
    /// Its number on the main path.
    step: Option<usize>,
    /// The level turns on it, as the model wrote: it wears the roadmap's
    /// label for that.
    key: bool,
    /// It has a level of its own to go into.
    enters: bool,
}

/// An arrow: the edge it draws, and its curve, in stretches end to end.
#[derive(Debug, Clone)]
struct Wire {
    edge: usize,
    path: Vec<[Point; 4]>,
}

impl Wire {
    /// Where it leaves its box.
    fn start(&self) -> Point {
        self.path[0][0]
    }

    /// Its last stretch, the one its head is on.
    fn last(&self) -> &[Point; 4] {
        self.path.last().expect("a wire has a stretch")
    }

    /// The point `t` (0 to 1) of the way along it, stretch by stretch.
    fn at(&self, t: f32) -> Point {
        let n = self.path.len() as f32;
        let x = (t.clamp(0.0, 1.0) * n).min(n - 1e-4);
        let k = x.floor() as usize;
        bezier(&self.path[k], x - k as f32)
    }
}

/// A row of boxes an arrow may pass: how far down it runs, and each box's
/// span across, left to right (a group's cards behind it and its number on
/// the main path included).
struct BoxRow {
    top: f32,
    bottom: f32,
    spans: Vec<(f32, f32)>,
}

/// A way through a row of boxes.
#[derive(Debug, Clone, Copy)]
enum Gap {
    /// Before its first box, which starts at this.
    Before(f32),
    /// Between two boxes: where one ends and the next starts.
    Between(f32, f32),
    /// After its last box, which ends at this.
    After(f32),
}

impl Gap {
    /// How far from a box an arrow beside the row goes.
    const CLEAR: f32 = 14.0;
    /// How far apart arrows through one gap are.
    const APART: f32 = 6.0;

    /// Where an arrow through it goes, alone.
    fn middle(self) -> f32 {
        match self {
            Gap::Before(x) => x - Self::CLEAR,
            Gap::Between(a, b) => (a + b) / 2.0,
            Gap::After(x) => x + Self::CLEAR,
        }
    }

    /// Where the `i`th of `n` arrows through it goes, left to right:
    /// spread about its middle between two boxes, out from the box
    /// beside the row.
    fn place(self, i: usize, n: usize) -> f32 {
        let (i, n) = (i as f32, n as f32);
        match self {
            Gap::Before(x) => x - Self::CLEAR - (n - 1.0 - i) * Self::APART,
            Gap::Between(a, b) => {
                let apart = ((b - a) / (n + 1.0)).min(Self::APART);
                (a + b) / 2.0 + (i - (n - 1.0) / 2.0) * apart
            }
            Gap::After(x) => x + Self::CLEAR + i * Self::APART,
        }
    }
}

impl BoxRow {
    /// The ways through the row: before its first box, between each two,
    /// after its last.
    fn gaps(&self) -> Vec<Gap> {
        let mut out = Vec::with_capacity(self.spans.len() + 1);
        if let (Some(first), Some(last)) = (self.spans.first(), self.spans.last()) {
            out.push(Gap::Before(first.0));
            for w in self.spans.windows(2) {
                out.push(Gap::Between(w[0].1, w[1].0));
            }
            out.push(Gap::After(last.1));
        }
        out
    }
}

/// The rows of `boxes`, top to bottom.
fn box_rows(boxes: &[Boxed]) -> Vec<BoxRow> {
    let mut out: Vec<BoxRow> = Vec::new();
    for b in boxes.iter().filter(|b| b.rect.width > 0.0) {
        let r = b.rect;
        let cards = if b.look == Look::Group { 8.0 } else { 0.0 };
        let number = if b.step.is_some() { STEP_R } else { 0.0 };
        let span = (r.x - number, r.x + r.width + cards);
        match out.iter_mut().find(|band| (band.top - r.y).abs() < 1.0) {
            Some(band) => {
                band.bottom = band.bottom.max(r.y + r.height + cards);
                band.spans.push(span);
            }
            None => out.push(BoxRow {
                top: r.y,
                bottom: r.y + r.height + cards,
                spans: vec![span],
            }),
        }
    }
    for band in &mut out {
        band.spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    out.sort_by(|a, b| a.top.total_cmp(&b.top));
    out
}

/// A level laid out to a width.
#[derive(Debug, Clone, Default)]
pub(crate) struct Laid {
    /// A box for each of the level's, in its order.
    boxes: Vec<Boxed>,
    wires: Vec<Wire>,
    /// Whether each edge's arrow is drawn while no box is lit
    /// ([`backbone`]).
    backbone: Vec<bool>,
    boundary: Rectangle,
    title: String,
    /// The bands' names, where they are.
    labels: Vec<(Point, String)>,
    width: f32,
    height: f32,
}

/// What the page says over the project's words: what each part is for, by
/// its name, the main path's parts in order, and the parts the level
/// turns on.
#[derive(Debug, Clone, Default, Hash)]
pub(crate) struct Said {
    pub abouts: Vec<(String, String)>,
    pub path: Vec<String>,
    /// The parts the level turns on, by their names.
    pub key: Vec<String>,
}

impl Said {
    fn about(&self, name: &str) -> Option<&str> {
        self.abouts
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, a)| a.as_str())
    }
}

/// A layout, by what it was laid out for: the level's revision, the
/// width, and the hash of what was said over it.
type LaidFor = (u64, u32, u64, Rc<Laid>);

thread_local! {
    /// The last layout: the view is built at every frame, and a layout
    /// measures every word it wraps.
    static LAID: RefCell<Option<LaidFor>> = const { RefCell::new(None) };
}

/// `level` laid out `width` wide, saying `said` (cached by `rev`).
fn laid(level: &Level, said: &Said, rev: u64, width: f32) -> Rc<Laid> {
    use std::hash::{Hash, Hasher};
    let key = width.round() as u32;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    said.hash(&mut h);
    let said_hash = h.finish();
    if let Some(hit) = LAID.with(|l| {
        l.borrow()
            .as_ref()
            .filter(|(r, w, s, _)| *r == rev && *w == key && *s == said_hash)
            .map(|(_, _, _, laid)| laid.clone())
    }) {
        return hit;
    }
    let laid = Rc::new(lay_out(level, said, width));
    LAID.with(|l| *l.borrow_mut() = Some((rev, key, said_hash, laid.clone())));
    laid
}

/// What a level's parts are called, `n` of them, as its title counts them.
fn made_words(made: Made, language: Option<&str>, n: usize) -> String {
    match made {
        Made::Groups => trn!("1 group", "{n} groups", n),
        Made::Packages if matches!(language, Some("rust" | "rattle")) => {
            trn!("1 crate", "{n} crates", n)
        }
        Made::Packages => trn!("1 package", "{n} packages", n),
        Made::Folders => trn!("1 part", "{n} parts", n),
        Made::Files => files_said(n),
    }
}

/// A language's name, as the page says it.
fn language_name(key: &str) -> String {
    clew_core::highlight::lang_name(key)
        .map(str::to_string)
        .unwrap_or_else(|| key.to_string())
}

/// A fact a label says, and the colour it is said in: a kind is in its
/// role's, the rest in none.
pub(super) type Fact = (String, Option<Color>);

/// What a level is, as its labels say: its kind, its language, what it is
/// made of and its size.
fn level_facts(level: &Level) -> Vec<Fact> {
    let mut out: Vec<Fact> = Vec::new();
    match level.subject {
        Subject::System => {}
        Subject::Group => out.push((tr!("Group").to_string(), None)),
        Subject::Part => {
            if let Some(k) = level.kind {
                out.push((
                    crate::i18n::lookup(k.label()).to_string(),
                    level.role.map(role_color),
                ));
            }
        }
    }
    if let Some(lang) = level.language {
        out.push((language_name(lang), None));
    }
    if level.made != Made::Files {
        let inside = level.in_band(Band::Inside).len();
        out.push((made_words(level.made, level.language, inside), None));
    }
    out.push((files_said(level.files), None));
    out
}

/// What box `node` is, as its labels say: its kind (or role), its
/// language, what it holds and its size.
fn node_facts(level: &Level, node: &Node) -> Vec<Fact> {
    let mut out: Vec<Fact> = Vec::new();
    let tint = node.role().map(role_color);
    match &node.what {
        What::Library => out.push((tr!("Library").to_string(), None)),
        What::Group(_) => out.push((tr!("Group").to_string(), tint)),
        What::Part => match (node.kind, node.role()) {
            (Some(k), _) => out.push((crate::i18n::lookup(k.label()).to_string(), tint)),
            (None, Some(r)) if !matches!(r, Role::Feature | Role::Other) => {
                out.push((crate::i18n::lookup(r.label()).to_string(), tint))
            }
            _ => {}
        },
        _ => {}
    }
    if let Some(lang) = node.language {
        out.push((language_name(lang), None));
    }
    let held = match &node.what {
        What::Group(members) => members.len(),
        _ => node.members,
    };
    if held > 1 {
        let crates = |language: Option<&str>| matches!(language, Some("rust" | "rattle"));
        let made = if crates(level.language) || crates(node.language) {
            Made::Packages
        } else {
            Made::Folders
        };
        out.push((
            made_words(made, node.language.or(level.language), held),
            None,
        ));
    }
    if node.files > 0 && !is_file(node) {
        out.push((files_said(node.files), None));
    }
    out
}

/// The ink and the wash a fact's label is drawn in.
fn fact_colours(tint: Option<Color>) -> (Color, Color) {
    match tint {
        Some(c) => (c, theme::with_alpha(c, 0.14)),
        None => (theme::fg_muted(), theme::with_alpha(theme::fg(), 0.06)),
    }
}

/// The roles' order, the colours of a group's dots.
fn dots_of(node: &Node) -> Vec<Color> {
    node.roles.iter().take(4).map(|r| role_color(*r)).collect()
}

/// Whether a box is a file itself, and not a folder of one.
fn is_file(node: &Node) -> bool {
    node.files == 1 && node.open.as_deref() == Some(node.rel.as_str())
}

/// What a box says of its size: its files, where it is no file itself.
fn size_words(node: &Node) -> String {
    if is_file(node) {
        String::new()
    } else {
        files_said(node.files)
    }
}

/// The names of the boxes `n` has arrows to, as a line.
fn names_used(level: &Level, n: usize) -> String {
    level
        .uses(n)
        .into_iter()
        .map(|m| level.nodes[m].name.clone())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

/// What an actor of `level` is called.
fn actor_title(level: &Level, program: bool) -> &'static str {
    match (level.is_of_texts(), program) {
        (false, true) => tr!("People Who Run It"),
        (false, false) => tr!("Code That Uses It"),
        (true, true) => tr!("People Who Read It"),
        (true, false) => tr!("Documents That Use It"),
    }
}

/// The box of node `n`, its words fitted to `w` (its height set later).
fn boxed(level: &Level, n: usize, said: &Said, w: f32) -> Boxed {
    let node = &level.nodes[n];
    let inner = (w - 2.0 * PAD).max(20.0);
    let about = said.about(&node.name).or(node.about.as_deref());
    let step = said
        .path
        .iter()
        .position(|p| *p == node.name)
        .map(|k| k + 1);
    // What the level turns on, of the parts inside it.
    let key = node.band == Band::Inside
        && matches!(node.what, What::Part | What::Group(_))
        && said.key.contains(&node.name);
    let key_room = if key {
        road::chip_width(tr!("Key")) + road::CHIP_GAP
    } else {
        0.0
    };
    let badge = || -> String {
        match (node.kind, node.role()) {
            (Some(k), _) => crate::i18n::lookup(k.label()).to_string(),
            (None, Some(r)) if !matches!(r, Role::Feature | Role::Other) => {
                crate::i18n::lookup(r.label()).to_string()
            }
            _ => String::new(),
        }
    };
    let (look, title, lines, foot, badge) = match &node.what {
        What::Part if node.band == Band::Inside => {
            let lines = about
                .map(|a| wrap(a, LINE, crate::fonts::UI, inner, ABOUT_LINES).0)
                .unwrap_or_default();
            (
                Look::Inner,
                node.name.clone(),
                lines,
                size_words(node),
                badge(),
            )
        }
        What::Group(members) if node.band == Band::Inside => {
            let words = about
                .map(str::to_string)
                .unwrap_or_else(|| members.join(", "));
            let lines = wrap(&words, LINE, crate::fonts::UI, inner, ABOUT_LINES).0;
            (
                Look::Group,
                node.name.clone(),
                lines,
                size_words(node),
                String::new(),
            )
        }
        // Outside the boundary a part or a group is a neighbour: flat, its
        // name and one line — what it is for, else what it holds or how big
        // it is. A group's stacked cards, lines and foot are the inside's:
        // in the band's height its foot fell on its line.
        What::Part | What::Group(_) => {
            let line = about
                .map(str::to_string)
                .unwrap_or_else(|| match &node.what {
                    What::Group(members) => members.join(", "),
                    _ => size_words(node),
                });
            (
                Look::Outer,
                node.name.clone(),
                vec![fit(&line, NOTE, crate::fonts::UI, inner)],
                String::new(),
                String::new(),
            )
        }
        What::Library => (
            Look::Library,
            node.name.clone(),
            Vec::new(),
            String::new(),
            String::new(),
        ),
        What::Outside { program } => {
            let names = names_used(level, n);
            let line = match program {
                true if level.is_of_texts() => tr!("Reads {names}", names = names),
                true => tr!("Runs {names}", names = names),
                false => tr!("Uses {names}", names = names),
            };
            (
                Look::Actor { program: *program },
                actor_title(level, *program).to_string(),
                vec![fit(&line, NOTE, crate::fonts::UI, inner - 22.0)],
                String::new(),
                String::new(),
            )
        }
        What::More(k) => (
            Look::More,
            trn!("1 more", "{n} more", *k),
            vec![files_said(node.files)],
            String::new(),
            String::new(),
        ),
    };
    Boxed {
        rect: Rectangle::new(Point::ORIGIN, Size::new(w, 0.0)),
        look,
        // A library's name is drawn in code letters after its icon.
        title: if look == Look::Library {
            fit(&title, LINE, crate::fonts::CODE, inner - 14.0)
        } else {
            fit(
                &title,
                TITLE,
                crate::fonts::UI_SEMIBOLD,
                inner - 18.0 - key_room,
            )
        },
        badge,
        lines,
        foot,
        dots: dots_of(node),
        step,
        key,
        enters: node.enter.is_some(),
    }
}

/// How strongly an edge uses what it points at: its imports and calls.
fn weight(e: &crate::archlevel::Edge) -> usize {
    (e.imports + e.called.max(e.calls.len())).max(1)
}

/// The uses between the parts inside the rows are laid by, each cycle
/// cut where it is weakest: of two parts that use each other the lesser
/// use goes, and of what is left, the use that closes a walk from what
/// the outside enters by back on itself — so what runs is on top.
fn forward(level: &Level, inside: &[usize]) -> HashSet<(usize, usize)> {
    let set: HashSet<usize> = inside.iter().copied().collect();
    let mut uses: HashMap<(usize, usize), usize> = HashMap::new();
    for e in &level.edges {
        let inside = set.contains(&e.from) && set.contains(&e.to);
        if e.from != e.to && inside && !e.dev_only && !e.aside {
            *uses.entry((e.from, e.to)).or_default() += weight(e);
        }
    }
    let mut kept: Vec<(usize, usize, usize)> = uses
        .iter()
        .filter(|&(&(a, b), &n)| uses.get(&(b, a)).is_none_or(|&m| n >= m))
        .map(|(&(a, b), &n)| (a, b, n))
        .collect();
    kept.sort_by(|x, y| y.2.cmp(&x.2).then(x.0.cmp(&y.0)).then(x.1.cmp(&y.1)));
    let mut out: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut used: HashSet<usize> = HashSet::new();
    for &(a, b, _) in &kept {
        out.entry(a).or_default().push(b);
        used.insert(b);
    }
    // The walk starts where the outside comes in, then at what nothing
    // inside uses, then anywhere left.
    let mut starts: Vec<usize> = level
        .edges
        .iter()
        .filter(|e| level.nodes[e.from].band == Band::Above && set.contains(&e.to))
        .map(|e| e.to)
        .collect();
    starts.extend(inside.iter().copied().filter(|n| !used.contains(n)));
    starts.extend(inside.iter().copied());
    /// 1: on the walk's way; 2: done.
    fn walk(
        n: usize,
        out: &HashMap<usize, Vec<usize>>,
        seen: &mut HashMap<usize, u8>,
        back: &mut HashSet<(usize, usize)>,
    ) {
        seen.insert(n, 1);
        for &m in out.get(&n).into_iter().flatten() {
            match seen.get(&m) {
                Some(1) => {
                    back.insert((n, m));
                }
                Some(_) => {}
                None => walk(m, out, seen, back),
            }
        }
        seen.insert(n, 2);
    }
    let mut seen: HashMap<usize, u8> = HashMap::new();
    let mut back: HashSet<(usize, usize)> = HashSet::new();
    for n in starts {
        if !seen.contains_key(&n) {
            walk(n, &out, &mut seen, &mut back);
        }
    }
    kept.into_iter()
        .map(|(a, b, _)| (a, b))
        .filter(|ab| !back.contains(ab))
        .collect()
}

/// The parts inside in rows, top to bottom: each a row below the lowest
/// of what uses it (by the `forward` uses), each row in the order of
/// where what uses it is, above, then of its `step` on the main path.
fn layers(
    inside: &[usize],
    forward: &HashSet<(usize, usize)>,
    step: &HashMap<usize, usize>,
) -> Vec<Vec<usize>> {
    let mut preds: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut pairs: Vec<&(usize, usize)> = forward.iter().collect();
    pairs.sort();
    for &(a, b) in pairs {
        preds.entry(b).or_default().push(a);
    }
    fn depth(
        n: usize,
        preds: &HashMap<usize, Vec<usize>>,
        memo: &mut HashMap<usize, usize>,
        on: &mut HashSet<usize>,
    ) -> usize {
        if let Some(&d) = memo.get(&n) {
            return d;
        }
        // No cycle is left; were one, it is cut where it closes.
        if !on.insert(n) {
            return 0;
        }
        let d = preds
            .get(&n)
            .map(|ps| {
                ps.iter()
                    .map(|&p| depth(p, preds, memo, on) + 1)
                    .max()
                    .unwrap_or(0)
            })
            .unwrap_or(0);
        on.remove(&n);
        memo.insert(n, d);
        d
    }
    let mut memo = HashMap::new();
    let mut on = HashSet::new();
    let mut rows: Vec<Vec<usize>> = Vec::new();
    for &n in inside {
        let d = depth(n, &preds, &mut memo, &mut on);
        if rows.len() <= d {
            rows.resize(d + 1, Vec::new());
        }
        rows[d].push(n);
    }
    rows.retain(|r| !r.is_empty());
    // Each row in the order of where what uses it is, above.
    let mut at: HashMap<usize, f32> = HashMap::new();
    for row in rows.iter_mut() {
        let place = |n: &usize| -> f32 {
            let ps: Vec<f32> = preds
                .get(n)
                .map(|ps| ps.iter().filter_map(|p| at.get(p).copied()).collect())
                .unwrap_or_default();
            if ps.is_empty() {
                f32::MAX
            } else {
                ps.iter().sum::<f32>() / ps.len() as f32
            }
        };
        let mut keyed: Vec<(f32, usize, usize, usize)> = row
            .iter()
            .enumerate()
            .map(|(k, n)| (place(n), step.get(n).copied().unwrap_or(usize::MAX), k, *n))
            .collect();
        keyed.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        *row = keyed.into_iter().map(|(.., n)| n).collect();
        let len = row.len().max(1) as f32;
        for (k, n) in row.iter().enumerate() {
            at.insert(*n, (k as f32 + 0.5) / len);
        }
    }
    rows
}

/// `rows` of a text's level: what nothing loads and that is no text of its
/// own — a folder of scripts, the rest — at the foot, and not beside the
/// documents.
fn with_texts_first(level: &Level, rows: &mut Vec<Vec<usize>>) {
    let Some(first) = rows.first_mut() else {
        return;
    };
    let read = |n: &usize| matches!(level.nodes[*n].role(), Some(Role::App | Role::Feature));
    let loads = |n: &usize| level.edges.iter().any(|e| e.from == *n && !e.aside);
    let (top, mut foot): (Vec<usize>, Vec<usize>) =
        first.iter().copied().partition(|n| read(n) || loads(n));
    if top.is_empty() || foot.is_empty() {
        return;
    }
    foot.sort_by_key(|n| level.nodes[*n].role() == Some(Role::Other));
    *first = top;
    match rows.last_mut() {
        Some(last) => last.extend(foot),
        None => rows.push(foot),
    }
}

/// The arrows drawn while no box is lit: inside, only the uses the rows
/// are laid by (so every one points down), and of all, only those no
/// other way round says already — a → c goes where a → b → c is drawn.
/// The rest are drawn as a box at either end is lit.
fn backbone(level: &Level, inside: &[usize], forward: &HashSet<(usize, usize)>) -> Vec<bool> {
    let set: HashSet<usize> = inside.iter().copied().collect();
    let mut keep: Vec<bool> = level
        .edges
        .iter()
        .map(|e| {
            e.from != e.to
                && !e.aside
                && (!(set.contains(&e.from) && set.contains(&e.to))
                    || forward.contains(&(e.from, e.to)))
        })
        .collect();
    let reaches = |keep: &[bool], from: usize, to: usize| -> bool {
        let mut seen: HashSet<usize> = HashSet::from([from]);
        let mut todo = vec![from];
        while let Some(n) = todo.pop() {
            for (k, e) in level.edges.iter().enumerate() {
                if keep[k] && e.from == n && seen.insert(e.to) {
                    if e.to == to {
                        return true;
                    }
                    todo.push(e.to);
                }
            }
        }
        false
    };
    // The weakest first: what is left of a cycle-free graph says every
    // reach it said.
    let mut order: Vec<usize> = (0..level.edges.len()).filter(|&k| keep[k]).collect();
    order.sort_by_key(|&k| (weight(&level.edges[k]), k));
    for k in order {
        keep[k] = false;
        let e = &level.edges[k];
        if !reaches(&keep, e.from, e.to) {
            keep[k] = true;
        }
    }
    keep
}

/// `rows`, at most `fits` boxes across, and how many across they are
/// drawn: as they are, where that is at most [`MOST_ROWS`] rows; else each
/// row run on into the next while there is room, so a long chain of
/// narrow rows reads across, then down.
fn packed(rows: Vec<Vec<usize>>, fits: usize) -> (Vec<Vec<usize>>, usize) {
    let across = |rows: &[Vec<usize>]| rows.iter().map(Vec::len).max().unwrap_or(1).clamp(1, fits);
    let cols = across(&rows);
    let tall: usize = rows.iter().map(|r| r.len().div_ceil(cols)).sum();
    if tall <= MOST_ROWS || fits < 2 {
        return (rows, cols);
    }
    let mut out: Vec<Vec<usize>> = Vec::new();
    for row in rows {
        match out.last_mut() {
            Some(last) if last.len() + row.len() <= fits => last.extend(row),
            _ => out.push(row),
        }
    }
    let cols = across(&out);
    (out, cols)
}

/// Whether edge `k`'s arrow is drawn, the box `lit` lit.
fn drawn(level: &Level, laid: &Laid, k: usize, lit: Option<usize>) -> bool {
    let e = &level.edges[k];
    laid.backbone.get(k).copied().unwrap_or(true) || lit.is_some_and(|l| e.from == l || e.to == l)
}

/// Boxes of `widths` in rows at most `room` wide, each row centred in
/// `room` from `x`, from `y`: where each box is, and the rows' bottom.
fn in_rows(widths: &[f32], h: f32, x: f32, room: f32, y: f32) -> (Vec<Point>, f32) {
    let mut out = Vec::with_capacity(widths.len());
    let mut rows: Vec<Vec<usize>> = vec![Vec::new()];
    let mut used = 0.0;
    for (k, w) in widths.iter().enumerate() {
        let last = rows.last_mut().expect("a row");
        let need = if last.is_empty() { *w } else { used + GAP + w };
        if !last.is_empty() && need > room {
            rows.push(vec![k]);
            used = *w;
        } else {
            last.push(k);
            used = need;
        }
    }
    let mut top = y;
    let mut at = vec![Point::ORIGIN; widths.len()];
    for r in &rows {
        let total: f32 =
            r.iter().map(|&k| widths[k]).sum::<f32>() + GAP * (r.len().saturating_sub(1)) as f32;
        let mut left = x + (room - total).max(0.0) / 2.0;
        for &k in r {
            at[k] = Point::new(left, top);
            left += widths[k] + GAP;
        }
        top += h + GAP;
    }
    out.extend(at);
    (out, top - GAP)
}

/// Which of a box's neighbours [`across`] is the middle of.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Across {
    /// What it uses.
    Uses,
    /// What uses it.
    UsedBy,
}

/// The middle, across, of the boxes laid out so far that `n` uses (or
/// that use it): where it goes in its row so its arrows run straight. None
/// laid out yet, the row's end.
fn across(level: &Level, boxes: &[Option<Boxed>], n: usize, way: Across) -> f32 {
    let xs: Vec<f32> = level
        .edges
        .iter()
        .filter_map(|e| match way {
            Across::Uses if e.from == n => Some(e.to),
            Across::UsedBy if e.to == n => Some(e.from),
            _ => None,
        })
        .filter_map(|m| boxes[m].as_ref().map(|b| b.rect.center_x()))
        .collect();
    if xs.is_empty() {
        f32::MAX
    } else {
        xs.iter().sum::<f32>() / xs.len() as f32
    }
}

/// The width of a library's pill.
fn library_width(name: &str) -> f32 {
    (super::steady::width_of(name, LINE, crate::fonts::CODE) + 2.0 * PAD + 18.0).min(LIB_MAX_W)
}

/// `level` laid out `width` wide: the band above, the boundary and its
/// rows, the band below — and the arrows between them.
fn lay_out(level: &Level, said: &Said, width: f32) -> Laid {
    let width = width.max(IN_MIN_W + 2.0 * (MARGIN + BOUND_PAD));
    let room = width - 2.0 * MARGIN;
    let above = level.in_band(Band::Above);
    let inside = level.in_band(Band::Inside);
    let below = level.in_band(Band::Below);
    let mut boxes: Vec<Option<Boxed>> = vec![None; level.nodes.len()];
    let mut labels: Vec<(Point, String)> = Vec::new();
    let mut y = MARGIN;
    // Each band outside the boundary lies in one row, however wide: a
    // second row's arrows ran under the first row's boxes and names, and
    // read as arrows from them. Each band is capped (`MOST_NEIGHBOURS`,
    // `MOST_LIBRARIES`), so a row stays a row.
    let in_one_row =
        |widths: &[f32]| widths.iter().sum::<f32>() + GAP * widths.len().saturating_sub(1) as f32;
    // A row of neighbours wider than the frame has them narrower, as far
    // as their names stay whole, before the diagram is: six at their full
    // width made a level of two parts twice its frame's width, drawn at
    // the least zoom with its last box cut off. Whoever uses it from
    // outside keeps its own width, its title the longest there.
    let narrowed = |n: usize, taken: f32| -> f32 {
        if n == 0 {
            return OUT_W;
        }
        ((room - taken - GAP * (n - 1) as f32) / n as f32).clamp(OUT_MIN_W, OUT_W)
    };
    let actor = |n: usize| matches!(level.nodes[n].what, What::Outside { .. });
    let actors = above.iter().filter(|&&n| actor(n)).count();
    let above_w = narrowed(
        above.len() - actors,
        actors as f32 * (OUT_W + ACTOR_EXTRA_W + GAP),
    );
    let above_width = |n: usize| {
        if actor(n) {
            OUT_W + ACTOR_EXTRA_W
        } else {
            above_w
        }
    };
    let above_row = in_one_row(&above.iter().map(|&n| above_width(n)).collect::<Vec<_>>());
    let below_parts = below
        .iter()
        .filter(|&&n| level.nodes[n].what != What::Library)
        .count();
    let below_w = narrowed(below_parts, 0.0);
    let parts_row = in_one_row(&vec![below_w; below_parts]);
    let lib_row = in_one_row(
        &below
            .iter()
            .filter(|&&n| level.nodes[n].what == What::Library)
            .map(|&n| library_width(&level.nodes[n].name))
            .collect::<Vec<_>>(),
    );
    let mut widest = room.max(above_row).max(parts_row).max(lib_row);

    // Above: its one row, laid once the inside is, over what each uses.
    let above_y = y + LABEL_H;
    if !above.is_empty() {
        labels.push((Point::new(MARGIN, y + 8.0), tr!("Used By").to_uppercase()));
        y = above_y + OUT_H + BAND_GAP;
    }

    // Inside: its rows, in the boundary.
    let bound_top = y;
    let inner_room = room - 2.0 * BOUND_PAD;
    let forward = forward(level, &inside);
    // As many across as fit at the narrower gap: the wider one's room for
    // arrows widens the diagram a little, rather than putting one of a row
    // under the rest, where it reads as one they use.
    let fits = (((inner_room + GAP) / (IN_MIN_W + GAP)).floor() as usize).max(1);
    let steps: HashMap<usize, usize> = inside
        .iter()
        .filter_map(|&n| {
            let name = &level.nodes[n].name;
            said.path.iter().position(|p| p == name).map(|k| (n, k))
        })
        .collect();
    let mut rows = layers(&inside, &forward, &steps);
    if level.is_of_texts() {
        with_texts_first(level, &mut rows);
    }
    let (rows, cols) = packed(rows, fits);
    let box_w = ((inner_room - IN_GAP * (cols - 1) as f32) / cols as f32).clamp(IN_MIN_W, IN_MAX_W);
    let lines = inside
        .iter()
        .map(|&n| boxed(level, n, said, box_w).lines.len())
        .max()
        .unwrap_or(0);
    let box_h = PAD + 20.0 + lines as f32 * 16.0 + 8.0 + 14.0 + PAD;
    let rows_w = (box_w * cols as f32 + IN_GAP * (cols - 1) as f32).max(box_w);
    widest = widest.max(rows_w + 2.0 * BOUND_PAD);
    let bound_w = (rows_w + 2.0 * BOUND_PAD).max(room.min(widest));
    let bound_x = MARGIN + (widest - bound_w) / 2.0;
    y += BOUND_HEAD;
    for row in &rows {
        for chunk in row.chunks(cols) {
            let total = box_w * chunk.len() as f32 + IN_GAP * (chunk.len() - 1) as f32;
            let mut left = bound_x + (bound_w - total) / 2.0;
            for &n in chunk {
                let mut b = boxed(level, n, said, box_w);
                b.rect = Rectangle::new(Point::new(left, y), Size::new(box_w, box_h));
                boxes[n] = Some(b);
                left += box_w + IN_GAP;
            }
            y += box_h + ROW_GAP;
        }
    }
    if rows.is_empty() {
        y += box_h;
    } else {
        y -= ROW_GAP;
    }
    y += BOUND_FOOT;
    let boundary = Rectangle::new(
        Point::new(bound_x, bound_top),
        Size::new(bound_w, y - bound_top),
    );

    // Each user over what it uses, so their arrows do not cross: in the
    // order of where those are, the one from outside first of any as far.
    if !above.is_empty() {
        let over = |n: usize| across(level, &boxes, n, Across::Uses);
        let mut order: Vec<(f32, bool, usize)> = above
            .iter()
            .map(|&n| {
                let outside = matches!(level.nodes[n].what, What::Outside { .. });
                (over(n), !outside, n)
            })
            .collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let order: Vec<usize> = order.into_iter().map(|(.., n)| n).collect();
        let widths: Vec<f32> = order.iter().map(|&n| above_width(n)).collect();
        let (at, _) = in_rows(&widths, OUT_H, MARGIN, widest, above_y);
        for (k, &n) in order.iter().enumerate() {
            let mut b = boxed(level, n, said, widths[k]);
            b.rect = Rectangle::new(at[k], Size::new(widths[k], OUT_H));
            boxes[n] = Some(b);
        }
    }

    // Below: the parts it uses, then the libraries it is built on.
    if !below.is_empty() {
        y += BAND_GAP;
        labels.push((Point::new(MARGIN, y + 8.0), tr!("Built On").to_uppercase()));
        y += LABEL_H;
        let mut order = below.clone();
        order.sort_by_key(|&n| level.nodes[n].what == What::Library);
        let parts: Vec<usize> = order
            .iter()
            .copied()
            .filter(|&n| level.nodes[n].what != What::Library)
            .collect();
        let mut libs: Vec<usize> = order
            .iter()
            .copied()
            .filter(|&n| level.nodes[n].what == What::Library)
            .collect();
        // Each under what uses it, as each user is over what it uses.
        let mut parts = parts;
        parts.sort_by(|&a, &b| {
            across(level, &boxes, a, Across::UsedBy).total_cmp(&across(
                level,
                &boxes,
                b,
                Across::UsedBy,
            ))
        });
        if !parts.is_empty() {
            let widths = vec![below_w; parts.len()];
            let (at, bottom) = in_rows(&widths, OUT_H, MARGIN, widest, y);
            for (k, &n) in parts.iter().enumerate() {
                let mut b = boxed(level, n, said, below_w);
                b.rect = Rectangle::new(at[k], Size::new(below_w, OUT_H));
                boxes[n] = Some(b);
            }
            y = bottom + if libs.is_empty() { 0.0 } else { 26.0 };
        }
        if !libs.is_empty() {
            libs.sort_by(|&a, &b| {
                across(level, &boxes, a, Across::UsedBy).total_cmp(&across(
                    level,
                    &boxes,
                    b,
                    Across::UsedBy,
                ))
            });
            let widths: Vec<f32> = libs
                .iter()
                .map(|&n| library_width(&level.nodes[n].name))
                .collect();
            let (at, bottom) = in_rows(&widths, LIB_H, MARGIN, widest, y);
            for (k, &n) in libs.iter().enumerate() {
                let mut b = boxed(level, n, said, widths[k]);
                b.rect = Rectangle::new(at[k], Size::new(widths[k], LIB_H));
                boxes[n] = Some(b);
            }
            y = bottom;
        }
    }
    let height = y + MARGIN;
    let mut boxes: Vec<Boxed> = boxes
        .into_iter()
        .map(|b| {
            b.unwrap_or_else(|| Boxed {
                rect: Rectangle::default(),
                look: Look::More,
                title: String::new(),
                badge: String::new(),
                lines: Vec::new(),
                foot: String::new(),
                dots: Vec::new(),
                step: None,
                key: false,
                enters: false,
            })
        })
        .collect();
    let mut wires = wires_apart(&level.edges, |edges| wires(edges, &boxes));
    let mut backbone = backbone(level, &inside, &forward);
    // An arrow down to the band below that runs behind another box of
    // that band waits for its own box to be lit, when it is drawn in the
    // lit box's colour: drawn at rest, it came out from under the box it
    // passed and read as that box's arrow.
    for w in &wires {
        let e = &level.edges[w.edge];
        if level.nodes[e.to].band != Band::Below {
            continue;
        }
        let behind = boxes.iter().enumerate().any(|(i, b)| {
            i != e.from
                && i != e.to
                && b.rect.width > 0.0
                && level.nodes[i].band == Band::Below
                && (1..24).any(|k| b.rect.contains(w.at(k as f32 / 24.0)))
        });
        if behind {
            backbone[w.edge] = false;
        }
    }
    // Room in the boundary for the arrows that go down beside its rows: the
    // third of them ran along its line, and the fourth outside it.
    let mut boundary = boundary;
    let within = |w: &&Wire| {
        let e = &level.edges[w.edge];
        let inside = |n: usize| level.nodes[n].band == Band::Inside;
        backbone[w.edge] && inside(e.from) && inside(e.to)
    };
    let past = wires
        .iter()
        .filter(within)
        .flat_map(|w| w.path.iter().flatten());
    let past = past
        .map(|p| (boundary.x - p.x).max(p.x - boundary.x - boundary.width) + BOUND_EDGE)
        .fold(0.0, f32::max);
    if past > 0.0 {
        boundary.x -= past;
        boundary.width += 2.0 * past;
        let aside = (boundary.width - widest).max(0.0) / 2.0;
        widest += 2.0 * aside;
        boundary.x += aside;
        for b in &mut boxes {
            b.rect.x += aside;
        }
        for p in wires.iter_mut().flat_map(|w| w.path.iter_mut().flatten()) {
            p.x += aside;
        }
    }
    Laid {
        boxes,
        wires,
        backbone,
        boundary,
        title: level.title.clone(),
        labels,
        width: widest + 2.0 * MARGIN,
        height,
    }
}

/// A side of a box an arrow leaves or comes in by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

/// The sides an arrow from `a` to `b` leaves and comes in by: down from
/// the bottom to the top, up from the top to the bottom, across a row
/// from side to side.
fn sides(a: Rectangle, b: Rectangle) -> (Side, Side) {
    if b.y >= a.y + a.height - 1.0 {
        (Side::Bottom, Side::Top)
    } else if b.y + b.height <= a.y + 1.0 {
        (Side::Top, Side::Bottom)
    } else if b.center_x() >= a.center_x() {
        (Side::Right, Side::Left)
    } else {
        (Side::Left, Side::Right)
    }
}

/// The arrows of `edges` as `lay` lays them, those drawn only as a box is
/// lit ([`Edge::aside`]) by themselves: they take no room of the rest's.
fn wires_apart(edges: &[Edge], lay: impl Fn(&[Edge]) -> Vec<Wire>) -> Vec<Wire> {
    let mut out = Vec::with_capacity(edges.len());
    for aside in [false, true] {
        let of: Vec<usize> = (0..edges.len())
            .filter(|&k| edges[k].aside == aside)
            .collect();
        let some: Vec<Edge> = of.iter().map(|&k| edges[k].clone()).collect();
        out.extend(lay(&some).into_iter().map(|mut wire| {
            wire.edge = of[wire.edge];
            wire
        }));
    }
    out
}

/// The arrows ending on each side of each box: the edge, whether it
/// starts there, and where along the side its other end is.
type Ends = HashMap<(usize, Side), Vec<(usize, bool, f32)>>;

/// The arrows of the level's edges: each from the side of its box facing
/// the other, the arrows on a side spread along it in the order of where
/// they go, so they do not cross where they start.
fn wires(edges: &[Edge], boxes: &[Boxed]) -> Vec<Wire> {
    let mut ends: Ends = HashMap::new();
    let mut sided: Vec<(Side, Side)> = Vec::new();
    for (k, e) in edges.iter().enumerate() {
        let (a, b) = (boxes[e.from].rect, boxes[e.to].rect);
        // Across a row past the boxes between: an arc over them.
        let between = |r: &Rectangle| {
            r.width > 0.0
                && (r.y - a.y).abs() < 1.0
                && r.center_x() > a.center_x().min(b.center_x()) + 1.0
                && r.center_x() < a.center_x().max(b.center_x()) - 1.0
        };
        let (from, to) = match sides(a, b) {
            (Side::Left | Side::Right, _) if boxes.iter().any(|o| between(&o.rect)) => {
                (Side::Top, Side::Top)
            }
            s => s,
        };
        sided.push((from, to));
        let along = |r: Rectangle, s: Side| match s {
            Side::Top | Side::Bottom => r.center_x(),
            Side::Left | Side::Right => r.center_y(),
        };
        ends.entry((e.from, from))
            .or_default()
            .push((k, true, along(b, from)));
        ends.entry((e.to, to))
            .or_default()
            .push((k, false, along(a, to)));
    }
    let mut start: Vec<Point> = vec![Point::ORIGIN; edges.len()];
    let mut end: Vec<Point> = vec![Point::ORIGIN; edges.len()];
    for ((n, side), mut list) in ends {
        list.sort_by(|a, b| a.2.total_cmp(&b.2).then(a.0.cmp(&b.0)));
        let r = boxes[n].rect;
        let m = list.len() as f32;
        for (i, (k, out, _)) in list.into_iter().enumerate() {
            let t = 0.2 + 0.6 * (i as f32 + 1.0) / (m + 1.0);
            let p = match side {
                Side::Top => Point::new(r.x + r.width * t, r.y),
                Side::Bottom => Point::new(r.x + r.width * t, r.y + r.height),
                Side::Left => Point::new(r.x, r.y + r.height * t),
                Side::Right => Point::new(r.x + r.width, r.y + r.height * t),
            };
            if out {
                start[k] = p;
            } else {
                end[k] = p;
            }
        }
    }
    let shown: Vec<usize> = (0..edges.len())
        .filter(|&k| {
            let e = &edges[k];
            boxes[e.from].rect.width > 0.0 && boxes[e.to].rect.width > 0.0
        })
        .collect();
    let simple: Vec<[Point; 4]> = shown
        .iter()
        .map(|&k| {
            let (a, b) = (start[k], end[k]);
            let (from, to) = sided[k];
            let pull = |d: f32| (d.abs() * 0.5).max(28.0);
            // An arc's top is three quarters of the way to its handles.
            let lift = ((16.0 + (b.x - a.x).abs() * 0.08).min(ROW_GAP - 10.0)) / 0.75;
            match from {
                Side::Top if to == Side::Top => [
                    a,
                    Point::new(a.x, a.y - lift),
                    Point::new(b.x, b.y - lift),
                    b,
                ],
                Side::Bottom => {
                    let d = pull(b.y - a.y);
                    [a, Point::new(a.x, a.y + d), Point::new(b.x, b.y - d), b]
                }
                Side::Top => {
                    let d = pull(a.y - b.y);
                    [a, Point::new(a.x, a.y - d), Point::new(b.x, b.y + d), b]
                }
                Side::Right => {
                    let d = pull(b.x - a.x);
                    [a, Point::new(a.x + d, a.y), Point::new(b.x - d, b.y), b]
                }
                Side::Left => {
                    let d = pull(a.x - b.x);
                    [a, Point::new(a.x - d, a.y), Point::new(b.x + d, b.y), b]
                }
            }
        })
        .collect();

    // An arrow down (or up) past a row of boxes between its ends goes
    // through the row where it has room, not under a box: run under one,
    // it came out of that box's other side and read as that box's arrow.
    // Arrows through one gap are spread across it, in the order they come.
    let rows = box_rows(boxes);
    // From each end to the next, a curve leaving and coming in upright;
    // through a row, straight.
    let stretch = |p: Point, q: Point| -> [Point; 4] {
        if (p.x - q.x).abs() < 0.01 {
            let third = (q.y - p.y) / 3.0;
            [
                p,
                Point::new(p.x, p.y + third),
                Point::new(q.x, q.y - third),
                q,
            ]
        } else {
            let d = (q.y - p.y) * 0.5;
            [p, Point::new(p.x, p.y + d), Point::new(q.x, q.y - d), q]
        }
    };
    const CLEAR: f32 = 6.0;
    // Whether a curve sampled as `at` runs under a box of `band`.
    let under = |band: &BoxRow, at: &[Point]| {
        at.iter().any(|p| {
            p.y >= band.top
                && p.y <= band.bottom
                && band
                    .spans
                    .iter()
                    .any(|&(left, right)| p.x >= left - 3.0 && p.x <= right + 3.0)
        })
    };
    // Where a curve sampled as `at` is, half-way down `band`, and the way
    // through the row nearest that.
    let way = |band: &BoxRow, at: &[Point], or: f32| -> Option<(usize, f32)> {
        let middle = (band.top + band.bottom) / 2.0;
        let want = at
            .iter()
            .min_by(|a, b| (a.y - middle).abs().total_cmp(&(b.y - middle).abs()))
            .map_or(or, |p| p.x);
        band.gaps()
            .iter()
            .enumerate()
            .min_by(|a, b| {
                (a.1.middle() - want)
                    .abs()
                    .total_cmp(&(b.1.middle() - want).abs())
            })
            .map(|(g, _)| (g, want))
    };
    // A curve's points, near enough together that none steps over a row:
    // a count fixed for every curve, one down a tall level stepped over
    // the row it ran under.
    let sampled = |c: &[Point; 4]| -> Vec<Point> {
        let n = (((c[3].y - c[0].y).abs() / 12.0).ceil() as usize).clamp(24, 400);
        (0..=n).map(|t| bezier(c, t as f32 / n as f32)).collect()
    };
    // The rows each arrow goes through, with the way through each and
    // where the arrow would have been, in the order it comes to them:
    // first those the arrow straight from end to end runs under a box of.
    let upright = |w: usize| {
        matches!(
            sided[shown[w]],
            (Side::Bottom, Side::Top) | (Side::Top, Side::Bottom)
        )
    };
    let down = |w: usize| sided[shown[w]].0 == Side::Bottom;
    let between = |w: usize, r: usize| {
        let c = &simple[w];
        let (high, low) = (c[0].y.min(c[3].y), c[0].y.max(c[3].y));
        rows[r].top >= high - 0.5 && rows[r].bottom <= low + 0.5
    };
    let in_order = |w: usize, picked: &mut Vec<(usize, usize, f32)>| {
        picked.sort_by(|a, b| rows[a.0].top.total_cmp(&rows[b.0].top));
        if !down(w) {
            picked.reverse();
        }
    };
    let mut picked: Vec<Vec<(usize, usize, f32)>> = (0..shown.len())
        .map(|w| {
            if !upright(w) {
                return Vec::new();
            }
            let c = &simple[w];
            let samples = sampled(c);
            let mut picked: Vec<(usize, usize, f32)> = (0..rows.len())
                .filter(|&r| between(w, r) && under(&rows[r], &samples))
                .filter_map(|r| way(&rows[r], &samples, c[0].x).map(|(g, want)| (r, g, want)))
                .collect();
            in_order(w, &mut picked);
            picked
        })
        .collect();
    // Where each arrow goes through each gap: those through one gap spread
    // across it, in the order they come.
    let placed = |picked: &[Vec<(usize, usize, f32)>]| -> HashMap<(usize, usize, usize), f32> {
        let mut by_gap: HashMap<(usize, usize), Vec<(f32, usize)>> = HashMap::new();
        for (w, list) in picked.iter().enumerate() {
            for &(r, g, want) in list {
                by_gap.entry((r, g)).or_default().push((want, w));
            }
        }
        let mut gap_x = HashMap::new();
        for ((r, g), mut list) in by_gap {
            list.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            let gap = rows[r].gaps()[g];
            for (i, &(_, w)) in list.iter().enumerate() {
                gap_x.insert((r, g, w), gap.place(i, list.len()));
            }
        }
        gap_x
    };
    // The points an arrow turns at: its ends, and where it goes into and
    // comes out of each row on its way.
    let turns = |w: usize,
                 picked: &[(usize, usize, f32)],
                 gap_x: &HashMap<(usize, usize, usize), f32>|
     -> Vec<Point> {
        let k = shown[w];
        let mut at = vec![start[k]];
        for &(r, g, _) in picked {
            let x = gap_x[&(r, g, w)];
            let band = &rows[r];
            let (enter, leave) = if down(w) {
                (band.top - CLEAR, band.bottom + CLEAR)
            } else {
                (band.bottom + CLEAR, band.top - CLEAR)
            };
            at.push(Point::new(x, enter));
            at.push(Point::new(x, leave));
        }
        at.push(end[k]);
        at
    };
    // Then those it runs under a box of as it is drawn: turned aside
    // through one row — or moved out from the middle of its gap by the
    // arrows it shares the gap with — it comes to the next row somewhere
    // else, and ran under a box there the straight arrow had missed. Each
    // is looked at again where it is placed, till none does.
    let mut gap_x = placed(&picked);
    for _ in 0..=2 * rows.len() {
        let mut more = false;
        for (w, through) in picked.iter_mut().enumerate() {
            if through.is_empty() {
                continue;
            }
            let at = turns(w, through, &gap_x);
            let missed = at.windows(2).find_map(|ends| {
                let points = sampled(&stretch(ends[0], ends[1]));
                (0..rows.len())
                    .filter(|&r| between(w, r) && !through.iter().any(|p| p.0 == r))
                    .find(|&r| under(&rows[r], &points))
                    .and_then(|r| way(&rows[r], &points, ends[0].x).map(|(g, want)| (r, g, want)))
            });
            if let Some(missed) = missed {
                through.push(missed);
                in_order(w, through);
                more = true;
            }
        }
        if !more {
            break;
        }
        gap_x = placed(&picked);
    }
    shown
        .iter()
        .enumerate()
        .map(|(w, &k)| {
            if picked[w].is_empty() {
                return Wire {
                    edge: k,
                    path: vec![simple[w]],
                };
            }
            let at = turns(w, &picked[w], &gap_x);
            Wire {
                edge: k,
                path: at.windows(2).map(|p| stretch(p[0], p[1])).collect(),
            }
        })
        .collect()
}

#[derive(Debug, Default)]
pub(crate) struct LevelState {
    /// The box under the pointer: a hand over it, its border a little
    /// stronger. A click picks a box, not this.
    hover: Option<usize>,
    pointer: Option<Point>,
    rev: u64,
    /// Whether `zoom`, `pan` and `size` are the diagram's as last drawn.
    ready: bool,
    zoom: f32,
    pan: Vector,
    size: Size,
    press: Option<Press>,
    dragging: bool,
    modifiers: iced::keyboard::Modifiers,
    /// The box a click has just picked, till the diagram is built with it
    /// picked: a second click that comes before then goes in all the same.
    told: Option<usize>,
    /// When a click last went into a box. A press close behind it is the
    /// end of a double click on a box picked already, which its first
    /// click went into: it picks nothing of the level it lands in.
    entered: Option<std::time::Instant>,
}

/// How close behind a click its double's second press comes, at most: what
/// iced counts a double click by.
const DOUBLE_CLICK: std::time::Duration = std::time::Duration::from_millis(300);

/// A press on the diagram: where, on what, and how far it has moved since.
#[derive(Debug, Clone, Copy)]
struct Press {
    at: Point,
    hit: Option<usize>,
    last: Point,
    travel: f32,
    /// The end of a double click whose first click went in already
    /// ([`LevelState::entered`]): as a click, it does nothing more.
    tail: bool,
}

/// The canvas: a level, as [`lay_out`] lays it out, at `zoom`.
pub(crate) struct LevelCanvas<'a> {
    level: &'a Level,
    laid: Rc<Laid>,
    rev: u64,
    zoom: f32,
    about: Option<Point>,
    /// The box the side panel says.
    pointed: Option<usize>,
}

/// A diagram on a canvas, moved about and its boxes picked: the
/// architecture's level, the roadmap's. What it is laid out as, how it is
/// zoomed, and what its presses say; the moving, the picking and the going
/// in are the same for each.
trait Diagram {
    fn laid(&self) -> &Laid;
    /// Its revision: another diagram where it changed.
    fn rev(&self) -> u64;
    fn zoom(&self) -> f32;
    /// The point on the frame the last zoom was about.
    fn about(&self) -> Option<Point>;
    /// The box the side panel says.
    fn pointed(&self) -> Option<usize>;
    /// What going into box `n` is, where there is a way in.
    fn enter(&self, n: usize) -> Option<Message>;
    /// Box `n` is picked, or a click on nothing let it go.
    fn says_point(&self, n: Option<usize>) -> Message;
    /// What a press on box `n` does — a click, a code typed in jump mode:
    /// the first picks it, a second goes into it, as the Call Graph's do.
    /// A double click is both, with no hurry asked of it.
    fn press(&self, n: usize) -> Option<Message> {
        if self.pointed() == Some(n) {
            self.enter(n)
        } else {
            Some(self.says_point(Some(n)))
        }
    }
    /// The wheel zooms by `factor`, about the point `about` on the frame.
    fn says_zoom_by(&self, factor: f32, about: Option<Point>) -> Message;

    fn content(&self) -> Size {
        Size::new(self.laid().width, self.laid().height)
    }

    fn movable(&self, size: Size) -> bool {
        let c = self.content();
        c.width * self.zoom() > size.width + 0.5 || c.height * self.zoom() > size.height + 0.5
    }

    /// Where the diagram's corner is drawn in a frame of `size`.
    fn pan(&self, state: &LevelState, size: Size) -> Vector {
        let zoom = self.zoom();
        let content = self.content();
        // A level opens in the middle of its frame, or, wider than it, at
        // its left edge: its bands' names and the first of each row in
        // view, not both its sides cut off.
        let pan = if !state.ready || state.rev != self.rev() {
            Vector::ZERO
        } else if state.zoom != zoom && state.zoom > 0.0 {
            let middle = |s: Size| Point::new(s.width / 2.0, s.height / 2.0);
            let (from, to) = match self.about() {
                Some(at) => (at, at),
                None => (middle(state.size), middle(size)),
            };
            let x = (from.x - state.pan.x) / state.zoom;
            let y = (from.y - state.pan.y) / state.zoom;
            Vector::new(to.x - x * zoom, to.y - y * zoom)
        } else {
            state.pan
        };
        kept(pan, content, zoom, size)
    }

    /// The box under `at` on the frame, the diagram's corner at `pan`.
    fn hit(&self, pan: Vector, at: Point) -> Option<usize> {
        let at = Point::new((at.x - pan.x) / self.zoom(), (at.y - pan.y) / self.zoom());
        self.laid()
            .boxes
            .iter()
            .position(|b| b.rect.width > 0.0 && b.rect.contains(at))
    }

    /// What an event on the canvas does: the diagram moved by a drag or
    /// the wheel, zoomed with Ctrl or ⌘ held, a box picked or gone into by
    /// a click.
    fn handle(
        &self,
        state: &mut LevelState,
        event: &iced::Event,
        bounds: Rectangle,
        cursor: iced::advanced::mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        use iced::mouse;
        use iced::widget::canvas::Action;
        let size = bounds.size();
        let pan = self.pan(state, size);
        let fresh = state.rev != self.rev();
        if fresh {
            state.rev = self.rev();
            state.hover = None;
            state.press = None;
            state.dragging = false;
            state.told = None;
        }
        // The pick is the diagram's own now: no longer one only told.
        if state.told.is_some() && state.told == self.pointed() {
            state.told = None;
        }
        let moved = !state.ready || fresh || state.zoom != self.zoom() || pan != state.pan;
        state.pan = pan;
        state.zoom = self.zoom();
        state.size = size;
        state.ready = true;
        let action = match event {
            iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(m)) => {
                state.modifiers = *m;
                None
            }
            iced::Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let at = cursor.position_in(bounds)?;
                if state.modifiers.command() || state.modifiers.control() {
                    let steps = match delta {
                        mouse::ScrollDelta::Lines { y, .. } => *y,
                        mouse::ScrollDelta::Pixels { y, .. } => *y / 50.0,
                    };
                    let factor = 1.1f32.powf(steps.clamp(-3.0, 3.0));
                    return Some(
                        Action::publish(self.says_zoom_by(factor, Some(at))).and_capture(),
                    );
                }
                let shift = state.modifiers.shift();
                let step = match *delta {
                    mouse::ScrollDelta::Lines { x, y } => {
                        let (x, y) = if cfg!(target_os = "macos") && shift {
                            (y, x)
                        } else {
                            (x, y)
                        };
                        let (x, y) = if shift { (y, x) } else { (x, y) };
                        Vector::new(x * 60.0, y * 60.0)
                    }
                    mouse::ScrollDelta::Pixels { x, y } => Vector::new(x, y),
                };
                let next = kept(state.pan + step, self.content(), self.zoom(), size);
                if (next - state.pan).x.abs() < 0.01 && (next - state.pan).y.abs() < 0.01 {
                    return Some(Action::capture());
                }
                state.pan = next;
                state.hover = self.hit(next, at);
                Some(Action::request_redraw().and_capture())
            }
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let at = cursor.position_in(bounds)?;
                let tail = state
                    .entered
                    .take()
                    .is_some_and(|then| then.elapsed() <= DOUBLE_CLICK);
                state.press = Some(Press {
                    at,
                    hit: self.hit(state.pan, at),
                    last: at,
                    travel: 0.0,
                    tail,
                });
                state.dragging = false;
                Some(Action::capture())
            }
            iced::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let at = cursor.position_in(bounds);
                state.pointer = at;
                if let Some(press) = state.press.as_mut() {
                    let now = cursor
                        .position()
                        .map(|p| Point::new(p.x - bounds.x, p.y - bounds.y))
                        .unwrap_or(press.last);
                    let step = now - press.last;
                    press.travel += step.x.hypot(step.y);
                    press.last = now;
                    if press.travel < CLICK_SLOP || !self.movable(size) {
                        return None;
                    }
                    let by = if state.dragging { step } else { now - press.at };
                    state.dragging = true;
                    state.hover = None;
                    state.pan = kept(state.pan + by, self.content(), self.zoom(), size);
                    return Some(Action::request_redraw().and_capture());
                }
                let hover = at.and_then(|at| self.hit(state.pan, at));
                let changed = hover != state.hover;
                state.hover = hover;
                changed.then(Action::request_redraw)
            }
            iced::Event::Mouse(mouse::Event::CursorLeft) => {
                state.pointer = None;
                state.hover.take().map(|_| Action::request_redraw())
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let press = state.press.take()?;
                if state.dragging {
                    state.dragging = false;
                    return Some(Action::request_redraw().and_capture());
                }
                if press.travel >= CLICK_SLOP {
                    return None;
                }
                let Some(hit) = press.hit else {
                    // A click on nothing lets the box the panel says go.
                    return self
                        .pointed()
                        .map(|_| Action::publish(self.says_point(None)));
                };
                let over = cursor
                    .position_in(bounds)
                    .and_then(|at| self.hit(state.pan, at));
                if over != Some(hit) {
                    return None;
                }
                if press.tail {
                    return Some(Action::capture());
                }
                // The first click picks the box, a second goes into it.
                let picked = self.pointed() == Some(hit) || state.told == Some(hit);
                let message = if picked {
                    let message = self.enter(hit)?;
                    state.entered = Some(std::time::Instant::now());
                    message
                } else {
                    state.told = Some(hit);
                    self.says_point(Some(hit))
                };
                Some(Action::publish(message).and_capture())
            }
            _ => None,
        };
        match action {
            Some(a) => Some(a),
            None => moved.then(Action::request_redraw),
        }
    }

    /// The pointer over the canvas: a hand on what a click does
    /// something on — a box to pick, a picked one with a way in — a grip
    /// where the diagram can be moved.
    fn interaction(
        &self,
        state: &LevelState,
        bounds: Rectangle,
        cursor: iced::advanced::mouse::Cursor,
    ) -> iced::advanced::mouse::Interaction {
        use iced::advanced::mouse::Interaction;
        if state.dragging {
            return Interaction::Grabbing;
        }
        match state.hover {
            Some(n) if self.press(n).is_some() => Interaction::Pointer,
            _ if cursor.is_over(bounds) && self.movable(bounds.size()) => Interaction::Grab,
            _ => Interaction::default(),
        }
    }
}

impl Diagram for LevelCanvas<'_> {
    fn laid(&self) -> &Laid {
        &self.laid
    }

    fn rev(&self) -> u64 {
        self.rev
    }

    fn zoom(&self) -> f32 {
        self.zoom
    }

    fn about(&self) -> Option<Point> {
        self.about
    }

    fn pointed(&self) -> Option<usize> {
        self.pointed
    }

    fn says_point(&self, n: Option<usize>) -> Message {
        Message::Arch(ArchMsg::Point(n))
    }

    fn says_zoom_by(&self, factor: f32, about: Option<Point>) -> Message {
        Message::Arch(ArchMsg::ZoomBy { factor, about })
    }

    /// Going into box `n`: its own level, else its code.
    fn enter(&self, n: usize) -> Option<Message> {
        let node = self.level.nodes.get(n)?;
        if node.enter.is_some() {
            Some(Message::Arch(ArchMsg::Enter(n)))
        } else if node.open.is_some() {
            Some(Message::Arch(ArchMsg::Open(n)))
        } else {
            None
        }
    }
}

impl canvas::Program<Message> for LevelCanvas<'_> {
    type State = LevelState;

    fn update(
        &self,
        state: &mut LevelState,
        event: &iced::Event,
        bounds: Rectangle,
        cursor: iced::advanced::mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        self.handle(state, event, bounds, cursor)
    }

    fn draw(
        &self,
        state: &LevelState,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: iced::advanced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let size = bounds.size();
        let pan = self.pan(state, size);
        let laid = &self.laid;
        // The box lit: the one picked, which the panel says. Its arrows
        // are drawn strong, the boxes they join lit with it, the rest
        // faded. The one under the pointer is shown to be there, no more.
        let lit = self.pointed;
        let over = if state.dragging { None } else { state.hover };
        let near: HashSet<usize> = match lit {
            Some(l) => self
                .level
                .edges
                .iter()
                .filter(|e| e.from == l || e.to == l)
                .flat_map(|e| [e.from, e.to])
                .chain([l])
                .collect(),
            None => HashSet::new(),
        };
        let placing = |frame: &mut Frame| {
            frame.translate(pan);
            frame.scale(self.zoom);
        };
        let mut under = Frame::new(renderer, size);
        under.with_save(|frame| {
            placing(frame);
            draw_boundary(frame, laid);
            draw_wires(frame, self.level, laid, lit);
        });
        let mut boxes = Frame::new(renderer, size);
        boxes.with_save(|frame| {
            placing(frame);
            draw_boundary_head(frame, laid);
            for (i, b) in laid.boxes.iter().enumerate() {
                if b.rect.width <= 0.0 {
                    continue;
                }
                let dim = lit.is_some() && !near.contains(&i) && over != Some(i);
                draw_box(frame, b, lit == Some(i), dim, over == Some(i));
            }
        });
        // Jump mode's codes: each box a press does something on, by what
        // shows of it in the window.
        if super::jump::spotting() {
            for (i, b) in laid.boxes.iter().enumerate() {
                let in_window = Rectangle {
                    x: bounds.x + pan.x + b.rect.x * self.zoom,
                    y: bounds.y + pan.y + b.rect.y * self.zoom,
                    width: b.rect.width * self.zoom,
                    height: b.rect.height * self.zoom,
                };
                if let Some(seen) = in_window.intersection(&bounds)
                    && seen.width >= 8.0
                    && seen.height >= 8.0
                    && let Some(message) = self.press(i)
                {
                    super::jump::spot(seen, bounds, message);
                }
            }
        }
        let mut marks = Frame::new(renderer, size);
        marks.with_save(|frame| {
            placing(frame);
            draw_heads(frame, self.level, laid, lit);
            if let Some(l) = lit {
                draw_edge_words(frame, &self.level.edges, laid, l, self.level.is_of_texts());
            }
            for b in &laid.boxes {
                if let Some(k) = b.step {
                    draw_step(frame, b.rect, k);
                }
            }
        });
        vec![
            under.into_geometry(),
            boxes.into_geometry(),
            marks.into_geometry(),
        ]
    }

    fn mouse_interaction(
        &self,
        state: &LevelState,
        bounds: Rectangle,
        cursor: iced::advanced::mouse::Cursor,
    ) -> iced::advanced::mouse::Interaction {
        self.interaction(state, bounds, cursor)
    }
}

fn say(frame: &mut Frame, content: String, at: Point, size: f32, font: iced::Font, color: Color) {
    frame.fill_text(Text {
        content,
        position: at,
        color,
        size: size.into(),
        font,
        align_y: iced::alignment::Vertical::Center,
        ..Text::default()
    });
}

/// The boundary: a dashed line round what the level is made of, its
/// ground washed with the accent, and the bands' names over the rows
/// outside it. Its name is drawn over the arrows, by
/// [`draw_boundary_head`].
fn draw_boundary(frame: &mut Frame, laid: &Laid) {
    let r = laid.boundary;
    let body = Shape::rounded_rectangle(r.position(), r.size(), BOUND_RADIUS.into());
    let wash = boundary_wash(frame, &body);
    frame.fill(&body, wash);
    let mut pen = Stroke::default()
        .with_width(1.3)
        .with_color(theme::with_alpha(theme::accent(), 0.55));
    pen.line_dash = LineDash {
        segments: &[7.0, 5.0],
        offset: 0,
    };
    frame.stroke(&body, pen);
    for (at, words) in &laid.labels {
        say(
            frame,
            words.clone(),
            *at,
            ts::CAPTION,
            crate::fonts::UI_SEMIBOLD,
            theme::dim(),
        );
    }
}

/// The boundary's own colour: the page's, washed with the accent.
fn boundary_wash(frame: &mut Frame, under: &Shape) -> Color {
    frame.fill(under, theme::bg());
    theme::with_alpha(theme::accent(), 0.035)
}

/// The boundary's title, over the arrows that run in under it: on a patch
/// of the boundary's own colour, so an arrow passes behind it, not
/// through it. What the level is the panel says, under the same title.
fn draw_boundary_head(frame: &mut Frame, laid: &Laid) {
    let r = laid.boundary;
    let title_y = r.y + 27.0;
    let w = super::steady::width_of(&laid.title, BOUND_TITLE, crate::fonts::UI_SEMIBOLD);
    let patch = Shape::rounded_rectangle(
        Point::new(r.x + BOUND_PAD - 4.0, title_y - 12.0),
        Size::new(w + 8.0, 24.0),
        4.0.into(),
    );
    let wash = boundary_wash(frame, &patch);
    frame.fill(&patch, wash);
    say(
        frame,
        laid.title.clone(),
        Point::new(r.x + BOUND_PAD, title_y),
        BOUND_TITLE,
        crate::fonts::UI_SEMIBOLD,
        theme::fg(),
    );
}

/// The colour of an arrow: the accent where the box lit uses the other,
/// the text's quieter colour where it is used; quiet at rest, a library's
/// quieter still, and the outside's in the accent.
fn wire_colour(level: &Level, edge: usize, lit: Option<usize>) -> (Color, f32) {
    let e = &level.edges[edge];
    let to_library = level.nodes[e.to].what == What::Library;
    let from_outside = matches!(level.nodes[e.from].what, What::Outside { .. });
    match lit {
        Some(l) if e.from == l => (theme::accent(), 2.0),
        Some(l) if e.to == l => (theme::with_alpha(theme::fg_muted(), 0.95), 1.7),
        Some(_) => (theme::with_alpha(theme::fg_muted(), 0.1), 1.1),
        None if from_outside => (theme::with_alpha(theme::accent(), 0.6), 1.4),
        None if to_library => (theme::with_alpha(theme::fg_muted(), 0.22), 1.1),
        None => (theme::with_alpha(theme::fg_muted(), 0.42), 1.3),
    }
}

/// The arrows' lines, under the boxes ([`stroke_wire`]).
fn draw_wires(frame: &mut Frame, level: &Level, laid: &Laid, lit: Option<usize>) {
    // The lit box's arrows over the rest.
    let mut order: Vec<&Wire> = laid
        .wires
        .iter()
        .filter(|w| drawn(level, laid, w.edge, lit))
        .collect();
    order.sort_by_key(|w| {
        let e = &level.edges[w.edge];
        lit.is_some_and(|l| e.from == l || e.to == l)
    });
    for w in &order {
        let (colour, width) = wire_colour(level, w.edge, lit);
        stroke_wire(frame, w, colour, width, level.edges[w.edge].dev_only);
    }
}

/// One arrow's line, on a halo of the page's colour so two that cross
/// stay apart, a dot where it leaves its box; `dashed`, in dashes.
fn stroke_wire(frame: &mut Frame, w: &Wire, colour: Color, width: f32, dashed: bool) {
    let line = Shape::new(|p| {
        p.move_to(w.path[0][0]);
        for c in &w.path {
            p.bezier_curve_to(c[1], c[2], c[3]);
        }
    });
    frame.stroke(
        &line,
        Stroke::default()
            .with_width(5.0)
            .with_line_cap(LineCap::Round)
            .with_color(theme::with_alpha(theme::bg(), 0.75)),
    );
    let mut pen = Stroke::default()
        .with_width(width)
        .with_line_cap(LineCap::Round)
        .with_color(colour);
    if dashed {
        pen.line_dash = LineDash {
            segments: &[4.0, 4.0],
            offset: 0,
        };
    }
    frame.stroke(&line, pen);
    frame.fill(&Shape::circle(w.start(), width + 0.6), colour);
}

/// The arrows' heads, over the boxes they come into.
fn draw_heads(frame: &mut Frame, level: &Level, laid: &Laid, lit: Option<usize>) {
    for w in laid
        .wires
        .iter()
        .filter(|w| drawn(level, laid, w.edge, lit))
    {
        let (colour, width) = wire_colour(level, w.edge, lit);
        fill_head(frame, w, colour, width);
    }
}

/// One arrow's head, at its end, for a line `width` wide.
fn fill_head(frame: &mut Frame, w: &Wire, colour: Color, width: f32) {
    let long = 5.0 + width * 1.6;
    let tip = w.last()[3];
    let from = head_base(w.last(), long * 1.4);
    let (dx, dy) = (tip.x - from.x, tip.y - from.y);
    let len = dx.hypot(dy).max(1e-3);
    let (ux, uy) = (dx / len, dy / len);
    let base = Point::new(tip.x - ux * long, tip.y - uy * long);
    let half = long * 0.5;
    let head = Shape::new(|p| {
        p.move_to(tip);
        p.line_to(Point::new(base.x - uy * half, base.y + ux * half));
        p.line_to(Point::new(base.x + uy * half, base.y - ux * half));
        p.close();
    });
    frame.fill(&head, colour);
}

/// The words on the lit box's arrows: what one calls of the other, else
/// how many imports. Names in the code are in the code's face, and those of
/// `texts` in the window's.
fn draw_edge_words(frame: &mut Frame, edges: &[Edge], laid: &Laid, lit: usize, texts: bool) {
    let face = if texts {
        crate::fonts::UI
    } else {
        crate::fonts::CODE
    };
    let mut placed: Vec<Rectangle> = Vec::new();
    for w in &laid.wires {
        let e = &edges[w.edge];
        if e.from != lit && e.to != lit {
            continue;
        }
        let words = if !e.calls.is_empty() {
            let shown: Vec<&str> = e.calls.iter().take(2).map(String::as_str).collect();
            let more = e.called.max(e.calls.len()).saturating_sub(shown.len());
            if more > 0 {
                format!("{} +{more}", shown.join(", "))
            } else {
                shown.join(", ")
            }
        } else if e.imports > 0 {
            trn!("1 import", "{n} imports", e.imports)
        } else {
            continue;
        };
        let words = fit(&words, EDGE_WORDS, face, 200.0);
        let tw = super::steady::width_of(&words, EDGE_WORDS, face);
        let at = |t: f32| {
            let p = w.at(t);
            Rectangle::new(
                Point::new(p.x - tw / 2.0 - 7.0, p.y - 9.0),
                Size::new(tw + 14.0, 18.0),
            )
        };
        // Along the arrow where it covers no box and no other's words:
        // its middle, else nearer either end. Nowhere clear, it is left
        // unsaid rather than laid over a box: the panel names what the
        // lit box uses and what uses it.
        let clear = |r: &Rectangle| {
            !placed.iter().any(|p: &Rectangle| p.intersects(r))
                && !laid
                    .boxes
                    .iter()
                    .any(|b| b.rect.width > 0.0 && b.rect.intersects(r))
        };
        let Some(r) = [0.5, 0.38, 0.62, 0.28, 0.72, 0.2, 0.8, 0.13, 0.87]
            .into_iter()
            .map(at)
            .find(clear)
        else {
            continue;
        };
        placed.push(r);
        let body = Shape::rounded_rectangle(r.position(), r.size(), 9.0.into());
        let colour = if e.from == lit {
            theme::accent()
        } else {
            theme::fg_muted()
        };
        frame.fill(&body, theme::bg_panel());
        frame.stroke(
            &body,
            Stroke::default()
                .with_width(1.0)
                .with_color(theme::with_alpha(colour, 0.6)),
        );
        say(
            frame,
            words,
            Point::new(r.x + 7.0, r.center_y()),
            EDGE_WORDS,
            face,
            theme::fg(),
        );
    }
}

/// A box's number on the main path, at its corner.
fn draw_step(frame: &mut Frame, r: Rectangle, k: usize) {
    let at = Point::new(r.x + 1.0, r.y + 1.0);
    frame.fill(&Shape::circle(at, STEP_R), theme::bg());
    frame.fill(&Shape::circle(at, 9.0), theme::accent());
    let words = k.to_string();
    let w = super::steady::width_of(&words, NOTE, crate::fonts::UI_SEMIBOLD);
    say(
        frame,
        words,
        Point::new(at.x - w / 2.0, at.y),
        NOTE,
        crate::fonts::UI_SEMIBOLD,
        theme::on_accent(),
    );
}

/// A small figure of a person: who runs the program.
fn draw_person(frame: &mut Frame, at: Point, colour: Color) {
    frame.fill(&Shape::circle(Point::new(at.x, at.y - 4.0), 3.2), colour);
    let shoulders = Shape::new(|p| {
        p.move_to(Point::new(at.x - 6.0, at.y + 7.0));
        p.bezier_curve_to(
            Point::new(at.x - 6.0, at.y + 0.5),
            Point::new(at.x + 6.0, at.y + 0.5),
            Point::new(at.x + 6.0, at.y + 7.0),
        );
    });
    frame.stroke(
        &shoulders,
        Stroke::default()
            .with_width(1.8)
            .with_line_cap(LineCap::Round)
            .with_color(colour),
    );
}

/// A small `</>`: the code of those who use the library.
fn draw_code(frame: &mut Frame, at: Point, colour: Color) {
    let marks = Shape::new(|p| {
        p.move_to(Point::new(at.x - 3.5, at.y - 4.5));
        p.line_to(Point::new(at.x - 7.5, at.y));
        p.line_to(Point::new(at.x - 3.5, at.y + 4.5));
        p.move_to(Point::new(at.x + 3.5, at.y - 4.5));
        p.line_to(Point::new(at.x + 7.5, at.y));
        p.line_to(Point::new(at.x + 3.5, at.y + 4.5));
        p.move_to(Point::new(at.x + 1.5, at.y - 6.0));
        p.line_to(Point::new(at.x - 1.5, at.y + 6.0));
    });
    frame.stroke(
        &marks,
        Stroke::default()
            .with_width(1.6)
            .with_line_cap(LineCap::Round)
            .with_color(colour),
    );
}

/// A small box: a library's package.
fn draw_package(frame: &mut Frame, at: Point, colour: Color) {
    let s = 4.5;
    let cube = Shape::new(|p| {
        p.move_to(Point::new(at.x, at.y - s));
        p.line_to(Point::new(at.x + s, at.y - s * 0.5));
        p.line_to(Point::new(at.x + s, at.y + s * 0.6));
        p.line_to(Point::new(at.x, at.y + s * 1.1));
        p.line_to(Point::new(at.x - s, at.y + s * 0.6));
        p.line_to(Point::new(at.x - s, at.y - s * 0.5));
        p.close();
        p.move_to(Point::new(at.x - s, at.y - s * 0.5));
        p.line_to(Point::new(at.x, at.y));
        p.line_to(Point::new(at.x + s, at.y - s * 0.5));
        p.move_to(Point::new(at.x, at.y));
        p.line_to(Point::new(at.x, at.y + s * 1.1));
    });
    frame.stroke(&cube, Stroke::default().with_width(1.1).with_color(colour));
}

/// The border of a box under the pointer: the border's own, a step
/// stronger — there to be pressed, and nothing said of it yet.
fn over_border() -> Color {
    theme::mix(theme::border(), theme::fg(), 0.35)
}

fn draw_box(frame: &mut Frame, b: &Boxed, lit: bool, dim: bool, over: bool) {
    let fade = if dim { 0.4 } else { 1.0 };
    let a = |c: Color| theme::with_alpha(c, c.a * fade);
    let r = b.rect;
    let shape =
        |r: Rectangle, radius: f32| Shape::rounded_rectangle(r.position(), r.size(), radius.into());
    let shadow = theme::scrim(if theme::is_light() { 0.07 } else { 0.28 });
    let border = if lit {
        theme::accent()
    } else if over {
        over_border()
    } else {
        theme::border()
    };
    let width = if lit { 1.6 } else { 1.0 };
    match b.look {
        Look::Inner | Look::Group => {
            // A group holds more than shows: the cards it holds peek out
            // behind it.
            if b.look == Look::Group {
                for k in [2.0f32, 1.0] {
                    let back = Rectangle::new(Point::new(r.x + 4.0 * k, r.y + 4.0 * k), r.size());
                    frame.fill(&shape(back, RADIUS), theme::bg_panel());
                    frame.stroke(
                        &shape(back, RADIUS),
                        Stroke::default()
                            .with_width(1.0)
                            .with_color(a(theme::with_alpha(theme::border(), 0.8))),
                    );
                }
            }
            let below = Rectangle::new(Point::new(r.x, r.y + 2.0), r.size());
            frame.fill(&shape(below, RADIUS), a(shadow));
            frame.fill(&shape(r, RADIUS), theme::bg_panel());
            frame.stroke(
                &shape(r, RADIUS),
                Stroke::default().with_width(width).with_color(a(border)),
            );
            let title_y = r.y + PAD + 8.0;
            let mut x = r.x + PAD;
            for c in &b.dots {
                frame.fill(&Shape::circle(Point::new(x + 4.0, title_y), 4.0), a(*c));
                x += 10.0;
            }
            if !b.dots.is_empty() {
                x += 4.0;
            }
            say(
                frame,
                b.title.clone(),
                Point::new(x, title_y),
                TITLE,
                crate::fonts::UI_SEMIBOLD,
                a(theme::fg()),
            );
            // What the level turns on wears the roadmap's label for it, at
            // its name's end; what it is, before that where there is room.
            let mut right = r.x + r.width - PAD;
            if b.key {
                let words = tr!("Key");
                road::draw_chip(frame, words, crate::roadmap::Weight::Key, right, title_y, a);
                right -= road::chip_width(words) + road::CHIP_GAP;
            }
            if !b.badge.is_empty() {
                // Its kind, a fact's label of the weight's shape and size:
                // side by side, the two are one row of labels.
                let tw = super::steady::width_of(&b.title, TITLE, crate::fonts::UI_SEMIBOLD);
                if x + tw + 10.0 + road::chip_width(&b.badge) < right {
                    road::draw_label(frame, &b.badge, road::Label::fact(), right, title_y, a);
                }
            }
            let mut y = title_y + 22.0;
            for line in &b.lines {
                say(
                    frame,
                    line.clone(),
                    Point::new(r.x + PAD, y),
                    LINE,
                    crate::fonts::UI,
                    a(theme::fg_muted()),
                );
                y += 16.0;
            }
            let foot_y = r.y + r.height - PAD - 6.0;
            say(
                frame,
                b.foot.clone(),
                Point::new(r.x + PAD, foot_y),
                NOTE,
                crate::fonts::UI,
                a(theme::dim()),
            );
            if b.enters {
                // A way in: a chevron at its foot, the accent's when lit.
                let ink = if lit { theme::accent() } else { theme::dim() };
                let cx = r.x + r.width - PAD - 3.0;
                let chevron = Shape::new(|p| {
                    p.move_to(Point::new(cx - 3.0, foot_y - 4.5));
                    p.line_to(Point::new(cx + 1.5, foot_y));
                    p.line_to(Point::new(cx - 3.0, foot_y + 4.5));
                });
                frame.stroke(
                    &chevron,
                    Stroke::default()
                        .with_width(1.6)
                        .with_line_cap(LineCap::Round)
                        .with_color(a(ink)),
                );
            }
        }
        Look::Outer | Look::More => {
            let body = shape(r, RADIUS);
            frame.fill(&body, theme::bg());
            let mut pen = Stroke::default().with_width(width).with_color(a(border));
            if b.look == Look::More && !lit {
                pen.line_dash = LineDash {
                    segments: &[4.0, 3.0],
                    offset: 0,
                };
            }
            frame.stroke(&body, pen);
            let title_y = r.y + 20.0;
            let mut x = r.x + PAD;
            for c in b.dots.iter().take(1) {
                frame.fill(&Shape::circle(Point::new(x + 3.5, title_y), 3.5), a(*c));
                x += 13.0;
            }
            say(
                frame,
                b.title.clone(),
                Point::new(x, title_y),
                TITLE - 1.0,
                crate::fonts::UI_SEMIBOLD,
                a(theme::fg()),
            );
            for line in b.lines.iter().take(1) {
                say(
                    frame,
                    line.clone(),
                    Point::new(r.x + PAD, title_y + 20.0),
                    NOTE,
                    crate::fonts::UI,
                    a(theme::dim()),
                );
            }
        }
        Look::Library => {
            let body = shape(r, r.height / 2.0);
            // On the page's colour first: an arrow under it stays under it.
            frame.fill(&body, theme::bg());
            frame.fill(&body, a(theme::with_alpha(theme::fg(), 0.04)));
            let mut pen = Stroke::default().with_width(width).with_color(a(if lit {
                theme::accent()
            } else if over {
                over_border()
            } else {
                theme::with_alpha(theme::border(), 1.0)
            }));
            if !lit {
                pen.line_dash = LineDash {
                    segments: &[3.0, 3.0],
                    offset: 0,
                };
            }
            frame.stroke(&body, pen);
            draw_package(
                frame,
                Point::new(r.x + PAD + 3.0, r.center_y()),
                a(theme::dim()),
            );
            say(
                frame,
                b.title.clone(),
                Point::new(r.x + PAD + 14.0, r.center_y()),
                LINE,
                crate::fonts::CODE,
                a(theme::fg_muted()),
            );
        }
        Look::Actor { program } => {
            // Bordered as any box outside is: the accent's border is the
            // lit box's, and only its icon says it is where calls start.
            let body = shape(r, RADIUS);
            frame.fill(&body, theme::bg());
            frame.stroke(
                &body,
                Stroke::default().with_width(width).with_color(a(border)),
            );
            let icon = Point::new(r.x + PAD + 8.0, r.y + r.height / 2.0);
            if program {
                draw_person(frame, icon, a(theme::accent()));
            } else {
                draw_code(frame, icon, a(theme::accent()));
            }
            let x = r.x + PAD + 24.0;
            say(
                frame,
                b.title.clone(),
                Point::new(x, r.y + 20.0),
                TITLE - 1.0,
                crate::fonts::UI_SEMIBOLD,
                a(theme::fg()),
            );
            for line in b.lines.iter().take(1) {
                say(
                    frame,
                    line.clone(),
                    Point::new(x, r.y + 40.0),
                    NOTE,
                    crate::fonts::UI,
                    a(theme::fg_muted()),
                );
            }
        }
    }
}

/// What the page says over the project's words for the level shown: the
/// model's lines for it, then the overview's for the components, and the
/// main path the model wrote.
fn said_of(app: &App) -> Said {
    let mut said = Said::default();
    if let Some(w) = app.proj.arch.written_here() {
        said.abouts.extend(w.abouts.iter().cloned());
        said.path = w.path.iter().map(|(n, _)| n.clone()).collect();
        said.key = w.key.clone().unwrap_or_default();
    }
    if let Some(o) = app.proj.overview.content.as_ref() {
        said.abouts
            .extend(o.abouts.iter().map(|a| (a.name.clone(), a.about.clone())));
    }
    said
}

/// The page: its title and the way in to the level shown, the level's
/// diagram, and the panel beside it.
pub(crate) fn arch_home(app: &App) -> Element<'_, Message> {
    let page = &app.proj.arch;
    let close = Message::Arch(ArchMsg::Close);
    // The page's name and the way in, then — over the diagram's own
    // right edge — its zoom, where the graphs keep their map's controls:
    // in the header, not floating over the boxes they would cover.
    fn title<'a>(app: &'a App, zoom: Option<Element<'a, Message>>) -> Element<'a, Message> {
        row![
            text(tr!("Architecture"))
                .size(ts::HEADING)
                .color(theme::fg()),
            space().width(14),
            crumbs(&app.proj.arch.trail, |k| Message::Arch(ArchMsg::Up(k))),
            space().width(Fill),
        ]
        .push(zoom)
        .spacing(8)
        .height(HEADER_H)
        .align_y(iced::Center)
        .into()
    }
    // A level with no box in it is nothing to draw, as no level is: a
    // folder with no code drew its bare boundary, an empty frame with
    // "0 files" in the panel beside it.
    let Some(level) = page.level.as_ref().filter(|level| !level.nodes.is_empty()) else {
        let header = row![title(app, None), super::chrome::close_button(close.clone())]
            .spacing(8)
            .align_y(iced::Center);
        let said = if page.level.is_some() || app.proj.overview.architecture.is_some() {
            super::sidebar::empty_state(Glyph::Architecture, tr!("Nothing to Draw"), "", None)
        } else {
            super::sidebar::loading_state(Glyph::Architecture, tr!("Reading the Architecture…"))
        };
        return container(column![header, said].spacing(HEADER_GAP))
            .width(Fill)
            .height(Fill)
            .padding([20, 28])
            .into();
    };
    let said = said_of(app);
    let rev = page.level_rev;
    let chosen = page.zoom;
    let about = page.zoom.about;
    let pointed = page.pointed;
    let page = iced::widget::responsive(move |size| {
        let width = (size.width - PANEL_W - 16.0 - 2.0).max(240.0);
        let laid = laid(level, &said, rev, width);
        let content = Size::new(laid.width, laid.height);
        let room = Size::new(width, size.height - HEADER_H - HEADER_GAP - 2.0);
        // A level opens fitted to its frame, no larger than it is and no
        // smaller than reads.
        let zoom = if chosen.fit {
            fit_zoom(content, room).max(FIT_LEAST)
        } else {
            chosen.zoom
        };
        SHOWN_ZOOM.with(|z| z.set(zoom));
        // The parts in the order the diagram reads: row by row, left to
        // right.
        let mut reading = level.in_band(Band::Inside);
        reading.sort_by(|&a, &b| {
            let (ra, rb) = (laid.boxes[a].rect, laid.boxes[b].rect);
            ra.y.total_cmp(&rb.y).then(ra.x.total_cmp(&rb.x))
        });
        let canvas = super::layered::Layered::new(LevelCanvas {
            level,
            laid,
            rev,
            zoom,
            about,
            pointed,
        })
        .width(Fill)
        .height(Fill);
        // Its boxes have a code of jump mode's each: drawn on a canvas,
        // they were the one thing on the page a code did not reach.
        let canvas = super::jump::spots(canvas, level.nodes.len());
        let framed = container(canvas)
            .padding(1)
            .width(Fill)
            .height(Fill)
            .style(|_| iced::widget::container::Style {
                background: Some(theme::bg().into()),
                border: iced::Border {
                    color: theme::hairline(),
                    width: 1.0,
                    radius: theme::SHEET_RADIUS.into(),
                },
                ..Default::default()
            });
        let header = row![
            title(
                app,
                Some(zoom_controls(app, zoom, |zoom| {
                    Message::Arch(ArchMsg::Zoom { zoom, about: None })
                })),
            ),
            container(super::chrome::close_button(close.clone()))
                .width(PANEL_W)
                .align_x(iced::alignment::Horizontal::Right),
        ]
        .spacing(16)
        .align_y(iced::Center);
        let body = row![
            container(framed).width(Fill).height(Fill),
            side_panel(app, level, reading).width(PANEL_W).height(Fill),
        ]
        .spacing(16);
        container(column![header, body].spacing(HEADER_GAP))
            .width(Fill)
            .height(Fill)
            .into()
    });
    container(page)
        .width(Fill)
        .height(Fill)
        .padding([20, 28])
        .into()
}

/// The zoom the diagram, `content` at 1, is shown whole at in `room`: no
/// larger than it is.
fn fit_zoom(content: Size, room: Size) -> f32 {
    (room.width / content.width.max(1.0))
        .min(room.height / content.height.max(1.0))
        .clamp(ARCH_MIN_ZOOM, 1.0)
}

thread_local! {
    /// The zoom the diagram was last drawn at.
    static SHOWN_ZOOM: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
}

/// The zoom the architecture page's diagram was last drawn at: what a
/// zoom from a diagram fitted to its frame steps from.
pub(crate) fn arch_shown_zoom() -> f32 {
    SHOWN_ZOOM.with(std::cell::Cell::get)
}

/// The way in to the level shown: each level on the way, a click back out
/// to it, and the one shown.
fn crumbs<'a>(trail: &'a [String], up: fn(usize) -> Message) -> Element<'a, Message> {
    let mut r = row![].spacing(2).align_y(iced::Center);
    for (k, name) in trail.iter().enumerate() {
        if k > 0 {
            r = r.push(text("›").size(ts::BASE).color(theme::dim()));
        }
        if k + 1 == trail.len() {
            r = r.push(
                container(
                    text(name.clone())
                        .size(ts::BASE)
                        .font(crate::fonts::UI_SEMIBOLD)
                        .color(theme::fg())
                        .wrapping(Wrapping::None),
                )
                .padding([3, 6]),
            );
        } else {
            let shown = name.clone();
            r = r.push(
                button(
                    text(name.clone())
                        .size(ts::BASE)
                        .color(theme::fg_muted())
                        .wrapping(Wrapping::None),
                )
                .style(theme::toolbar_button)
                .padding([3, 6])
                .on_press(super::heard::row(move || shown.clone(), up(k))),
            );
        }
    }
    r.into()
}

/// The zoom's buttons, in the header over the diagram's right edge: out,
/// the zoom (a click, actual size) and in — the header's actions' size
/// (`toolbar::icon_action`), as the graphs' map controls are. No fit: a
/// level opens fitted, and actual size is a click on the zoom.
fn zoom_controls(app: &App, zoom: f32, to: fn(f32) -> Message) -> Element<'_, Message> {
    let keys = |action| Some(app.keymap.chord(action).caps());
    let icon = |g: Glyph, tip: &'static str, msg: Option<Message>, chord: Option<String>| {
        let ink = if msg.is_some() {
            theme::fg_muted()
        } else {
            theme::dim()
        };
        super::chrome_tip(
            button(container(glyph::icon(g, ink, 15.0)).center(Fill))
                .style(theme::icon_button(false))
                .padding(0)
                .width(24)
                .height(24)
                .on_press_maybe(msg.map(|m| super::heard::said(tip, m))),
            tip,
            chord,
        )
    };
    let near = |a: f32, b: f32| (a - b).abs() < 0.005;
    let percent = tr!("{percent}%", percent = (zoom * 100.0).round() as u32);
    let actual = super::chrome_tip(
        button(
            super::chrome::level_text(percent, ts::SMALL)
                .color(theme::fg_muted())
                .width(Fill)
                .height(Fill)
                .align_x(iced::Center)
                .align_y(iced::Center),
        )
        .style(theme::icon_button(false))
        .padding([0, 2])
        .width(46)
        .height(24)
        .on_press_maybe(
            (!near(zoom, 1.0)).then(|| super::heard::said(tr!("Actual Size"), to(1.0))),
        ),
        tr!("Actual Size"),
        keys(crate::keymap::Action::ZoomReset),
    );
    container(
        row![
            icon(
                Glyph::Minus,
                tr!("Zoom Out"),
                (zoom > ARCH_MIN_ZOOM * 1.001).then(|| to(arch_zoom_step(zoom, false))),
                keys(crate::keymap::Action::ZoomOut),
            ),
            actual,
            icon(
                Glyph::Plus,
                tr!("Zoom In"),
                (zoom < ARCH_MAX_ZOOM * 0.999).then(|| to(arch_zoom_step(zoom, true))),
                keys(crate::keymap::Action::ZoomIn),
            ),
        ]
        .spacing(2)
        .align_y(iced::Center),
    )
    .into()
}

/// A heading in the panel, as every panel's sub-heading is
/// (`explain_view::section_header`): small capitals, muted.
pub(super) fn panel_heading<'a>(words: &str) -> Element<'a, Message> {
    text(crate::i18n::caps(words))
        .size(ts::CAPTION)
        .color(theme::fg_muted())
        .into()
}

/// `e`, set in from the panel's edge as far as a row's words are: what is
/// not a row lines up with what is.
pub(super) fn inset<'a>(e: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(e).padding([0, ROW_PAD]).width(Fill).into()
}

/// A fact, as a label: small, on a quiet wash; a kind in its role's
/// colour.
fn fact_label<'a>((words, tint): Fact) -> Element<'a, Message> {
    let (ink, wash) = fact_colours(tint);
    container(
        text(words)
            .size(ts::CAPTION)
            .color(ink)
            .wrapping(Wrapping::None),
    )
    .padding(theme::chip_pad(6.0))
    .style(move |t| iced::widget::container::Style {
        background: Some(wash.into()),
        ..theme::chip(t)
    })
    .into()
}

/// Between a panel's title and what stands at its right.
pub(super) const PANEL_ACTION_GAP: f32 = 8.0;

/// A role's dot, `size` across.
pub(super) fn role_dot<'a>(colour: Color, size: f32) -> Element<'a, Message> {
    container(space().width(size).height(size))
        .style(move |_| iced::widget::container::Style {
            background: Some(colour.into()),
            border: iced::Border {
                radius: (size / 2.0).into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}

/// The panel's head: a dot and a title, at the title's right `action`,
/// and the facts as labels under them, the panel's width theirs.
pub(super) fn panel_head<'a>(
    dot: Option<Color>,
    title: String,
    code: bool,
    facts: Vec<Fact>,
    weight: Option<Element<'a, Message>>,
    action: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    panel_head_marked(
        dot.map(|c| role_dot(c, PANEL_DOT)),
        title,
        code,
        facts,
        weight,
        action,
    )
}

/// [`panel_head`], with `mark` where its dot is: what a row of the same
/// thing is marked with — the roadmap's ring, ticked once it is read.
/// `weight`, how much it matters on the route, is its card's own label
/// ([`road::weight_label`]) after the facts.
pub(super) fn panel_head_marked<'a>(
    mark: Option<Element<'a, Message>>,
    title: String,
    code: bool,
    facts: Vec<Fact>,
    weight: Option<Element<'a, Message>>,
    action: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    // The mark beside the title's first line: centred on the whole of a
    // title of two lines, it stood between them, beside neither.
    let mut name = row![].spacing(PANEL_DOT_GAP);
    if let Some(mark) = mark {
        name = name.push(container(mark).center_y(ts::SUBTITLE * 1.3));
    }
    name = name.push(
        text(title)
            .size(ts::SUBTITLE)
            .font(if code {
                crate::fonts::CODE
            } else {
                crate::fonts::UI_SEMIBOLD
            })
            .color(theme::fg()),
    );
    let labels = Row::with_children(facts.into_iter().map(fact_label).chain(weight))
        .spacing(5)
        .wrap()
        .vertical_spacing(5);
    let title = row![name.width(Fill)]
        .push(action)
        .spacing(PANEL_ACTION_GAP);
    inset(column![title, labels].spacing(9))
}

/// What a panel's subject is or does, in a paragraph under its head.
pub(super) fn panel_about<'a>(about: String) -> Element<'a, Message> {
    inset(
        text(about)
            .size(ts::BASE)
            .line_height(1.55)
            .color(theme::fg()),
    )
}

/// A section of the panel: its heading over what it says.
fn section<'a>(heading: &str, body: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    column![inset(panel_heading(heading)), body.into()]
        .spacing(4)
        .into()
}

/// The names a section lists, comma after comma, in lines that wrap
/// between names and never inside one: "tree-sitter" kept whole, not
/// broken at its hyphen. In the code's face where they are names in the
/// code.
fn said_names<'a>(names: Vec<String>, code: bool) -> Element<'a, Message> {
    let font = if code {
        crate::fonts::CODE
    } else {
        crate::fonts::UI
    };
    let last = names.len().saturating_sub(1);
    let words = names.into_iter().enumerate().map(|(k, name)| {
        let name = if k < last { format!("{name},") } else { name };
        text(name)
            .size(ts::SMALL)
            .line_height(1.5)
            .font(font)
            .color(theme::fg_muted())
            .wrapping(Wrapping::None)
            .into()
    });
    inset(
        iced::widget::Row::with_children(words)
            .spacing(super::steady::width_of(" ", ts::SMALL, font))
            .wrap(),
    )
}

/// Rows, a hairline between each.
pub(super) fn rows<'a>(items: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    let mut col = column![];
    for (k, item) in items.into_iter().enumerate() {
        if k > 0 {
            col = col.push(inset(super::panes::hairline()));
        }
        col = col.push(item);
    }
    col.into()
}

/// A row of the panel; with `point`, one a click on points at that box.
fn panel_row<'a>(
    content: impl Into<Element<'a, Message>>,
    point: Option<(usize, String)>,
) -> Element<'a, Message> {
    panel_link(
        content,
        point.map(|(n, name)| (name, Message::Arch(ArchMsg::Point(Some(n))))),
    )
}

/// A row of a panel beside a diagram or a map; with `press`, one a click
/// on sends its message, said by its name.
pub(super) fn panel_link<'a>(
    content: impl Into<Element<'a, Message>>,
    press: Option<(String, Message)>,
) -> Element<'a, Message> {
    match press {
        Some((name, message)) => button(content)
            .style(theme::toolbar_button)
            .padding([5, ROW_PAD])
            .width(Fill)
            .on_press(super::heard::row(move || name, message))
            .into(),
        None => container(content).padding([5, ROW_PAD]).width(Fill).into(),
    }
}

/// What the way into `file` is called: a text holds no code.
pub(super) fn open_words(file: &str) -> &'static str {
    if clew_core::highlight::is_document(std::path::Path::new(file)) {
        tr!("Open File")
    } else {
        tr!("Open Code")
    }
}

/// A way into what a panel is of, as a button: the app's secondary one,
/// as wide as its row gives it, its word in the middle. With no `message`
/// it leads nowhere now, and stays: faded as a control that can do nothing
/// is ([`super::toolbar::DISABLED_OPACITY`]), and not pressed.
pub(super) fn panel_way<'a>(label: &'static str, message: Option<Message>) -> Element<'a, Message> {
    let ink = match message {
        Some(_) => theme::fg(),
        None => theme::with_alpha(theme::fg(), super::toolbar::DISABLED_OPACITY),
    };
    button(
        container(
            text(label)
                .size(ts::SMALL)
                .color(ink)
                .wrapping(Wrapping::None),
        )
        .center_x(Fill),
    )
    .style(theme::secondary_button)
    .padding([5, 12])
    .width(Fill)
    .on_press_maybe(message.map(|message| super::heard::said(label, message)))
    .into()
}

/// The frame of a panel beside a diagram or a map: what it says, scrolled
/// where it is longer than its room, on the panels' ground inside a
/// hairline, its corners a sheet's. `foot` stays under what scrolls, at
/// the panel's end: a way into a function a hundred call is not to be
/// under the hundred. One that `floats` stands over what it is beside,
/// and casts the shadow of what does.
pub(super) fn panel_frame<'a>(
    inner: impl Into<Element<'a, Message>>,
    foot: Option<Element<'a, Message>>,
    floats: bool,
) -> iced::widget::Container<'a, Message> {
    // Its scrollbar inside the frame: flush with the panel's edge and as
    // tall as the panel, the bar lay over the hairline and stood out of
    // the rounded corner at its top. What scrolls starts and ends where
    // the bar's run does, a little inside the frame, and keeps the rest
    // of the panel's room over and under what it says. With a foot under
    // it, the foot is its end.
    let end = if foot.is_some() { 0.0 } else { PANEL_BAR_END };
    let said = scrollable(container(inner).padding(iced::Padding {
        top: PANEL_PAD_Y - PANEL_BAR_END,
        right: PANEL_PAD_X,
        bottom: PANEL_PAD_Y - end,
        left: PANEL_PAD_X,
    }))
    .direction(scrollable::Direction::Vertical(
        scrollable::Scrollbar::new()
            .width(super::chrome::SCROLLBAR_W)
            .scroller_width(super::chrome::SCROLLBAR_W)
            .margin(PANEL_BAR_INSET),
    ))
    .id(crate::ui::page_scroll_id())
    .style(theme::overlay_scrollbar)
    .height(Fill);
    let said = container(said).padding(iced::Padding {
        top: PANEL_BAR_END,
        bottom: end,
        ..iced::Padding::ZERO
    });
    let foot = foot.map(|foot| {
        container(foot).padding(iced::Padding {
            top: PANEL_FOOT_GAP,
            right: PANEL_PAD_X,
            bottom: PANEL_PAD_Y,
            left: PANEL_PAD_X,
        })
    });
    container(column![said].push(foot)).style(move |_| iced::widget::container::Style {
        background: Some(theme::bg_panel().into()),
        border: iced::Border {
            color: theme::hairline(),
            width: 1.0,
            radius: theme::SHEET_RADIUS.into(),
        },
        shadow: if floats {
            theme::panel_shadow()
        } else {
            iced::Shadow::default()
        },
        ..Default::default()
    })
}

/// `boxes`, whoever uses the level from outside first, as the diagram
/// has them: its title ("Code that uses it") a capital after the parts'
/// own names ("examples, tests, Code that uses it") where it came last.
fn outside_first(level: &Level, mut boxes: Vec<usize>) -> Vec<usize> {
    boxes.sort_by_key(|&m| !matches!(level.nodes[m].what, What::Outside { .. }));
    boxes
}

/// What box `m` is called in the panel.
fn named(level: &Level, m: usize) -> String {
    match &level.nodes[m].what {
        What::Outside { program } => actor_title(level, *program).to_string(),
        What::More(k) => trn!("1 more", "{n} more", *k),
        _ => level.nodes[m].name.clone(),
    }
}

/// A box as a row: its dot, its name, and `right` at the end.
fn box_row<'a>(level: &Level, m: usize, right: String) -> Element<'a, Message> {
    marked_box_row(level, m, right, false)
}

/// A box as a row ([`box_row`]), `key` with the label of what the level
/// turns on after its name, as its box wears it.
fn marked_box_row<'a>(level: &Level, m: usize, right: String, key: bool) -> Element<'a, Message> {
    let node = &level.nodes[m];
    let more = matches!(node.what, What::More(_));
    let mut line = row![].spacing(8).align_y(iced::Center);
    // The room its name has: the row's edge cut a long one mid-letter, and
    // its count with it.
    let mut room = LINE_ROOM - super::steady::width_of(&right, ts::SMALL, crate::fonts::UI) - 18.0;
    if let Some(r) = node.role().filter(|_| !more) {
        line = line.push(role_dot(role_color(r), 6.0));
        room -= 6.0 + 8.0;
    }
    if key {
        room -= road::chip_width(tr!("Key")) + 8.0;
    }
    line = line.push(
        text(fit(&named(level, m), ts::BASE, crate::fonts::UI, room))
            .size(ts::BASE)
            .color(if more { theme::dim() } else { theme::fg() })
            .wrapping(Wrapping::None),
    );
    if key {
        line = line.push(road::weight_label(tr!("Key"), crate::roadmap::Weight::Key));
    }
    line = line.push(space().width(Fill)).push(
        text(right)
            .size(ts::SMALL)
            .color(theme::dim())
            .wrapping(Wrapping::None),
    );
    panel_row(line, Some((m, named(level, m))))
}

/// The panel beside the diagram: what the box picked is, else the
/// level shown.
/// `reading` is the parts inside in the order the diagram reads.
fn side_panel<'a>(
    app: &'a App,
    level: &'a Level,
    reading: Vec<usize>,
) -> iced::widget::Container<'a, Message> {
    let page = &app.proj.arch;
    let inner: Element<'a, Message> = match page.pointed.filter(|&n| n < level.nodes.len()) {
        Some(n) => node_panel(app, level, n),
        None => level_panel(app, level, reading),
    };
    panel_frame(inner, None, false)
}

/// Where the model's words will be, while it writes them: a bar for each
/// of three lines, at the pitch its lines will have.
fn writing_bars<'a>() -> Element<'a, Message> {
    let line = (ts::BASE * HOW_LINE).round();
    let bar = |part: u16| -> Element<'a, Message> {
        let wash = theme::with_alpha(theme::fg(), 0.07);
        let body = container(space().height(8))
            .width(iced::Length::FillPortion(part))
            .style(move |_| iced::widget::container::Style {
                background: Some(wash.into()),
                border: iced::Border {
                    radius: 4.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            });
        row![body, space().width(iced::Length::FillPortion(100 - part))]
            .height(line)
            .align_y(iced::Center)
            .into()
    };
    inset(column![bar(99), bar(92), bar(64)])
}

/// The level shown, in one column of sections: what it is; how it works,
/// as the model wrote it; then its parts, who uses it and what it is built
/// on, there from the code alone. What the model wrote sits over the parts
/// and folds away; it never stands in place of them.
fn level_panel<'a>(app: &'a App, level: &'a Level, reading: Vec<usize>) -> Element<'a, Message> {
    let dot = match level.subject {
        Subject::Part => level.role.map(role_color),
        _ => None,
    };
    let mut col = column![panel_head(
        dot,
        level.title.clone(),
        false,
        level_facts(level),
        None,
        None
    )]
    .push(how_block(app, level))
    .spacing(22);
    let key = app
        .proj
        .arch
        .written_here()
        .and_then(|w| w.key.clone())
        .unwrap_or_default();
    for part in parts_block(level, reading, &key) {
        col = col.push(part);
    }
    col.into()
}

/// Why writing the level shown failed, said under where it was asked.
fn how_failed<'a>(app: &'a App) -> Option<Element<'a, Message>> {
    let page = &app.proj.arch;
    page.failed
        .as_ref()
        .filter(|(key, _)| *key == page.key())
        .map(|(_, why)| {
            inset(
                text(tr!("Could not explain it: {why}", why = why.clone()))
                    .size(ts::SMALL)
                    .color(theme::danger()),
            )
        })
}

/// How the level works, a section as the others are: its heading row is
/// the same before, while and after the model writes it, only what is at
/// its end changing — Explain, the turning mark, Write again. Under it,
/// what the model wrote, with its main path; while it writes the first
/// time, the bars its words will be in; before, that it is not explained
/// yet. With no model, and nothing written, no section.
fn how_block<'a>(app: &'a App, level: &'a Level) -> Option<Element<'a, Message>> {
    let page = &app.proj.arch;
    let writing = page.writing_here();
    let Some(w) = page.written_here() else {
        if app.no_code() && !writing {
            return None;
        }
        // Only the mark at the heading's end: the heading says what it
        // explains, the tip that it spends an AI call. While the model
        // writes, the mark turns in its place, the bars under it where its
        // words will be.
        let ask = head_action(
            Glyph::Sparkle,
            theme::accent(),
            tr!("Explain"),
            tr!("Explain This with AI (One AI Call)"),
            Message::Arch(ArchMsg::Write),
            writing,
        );
        // Never an empty section. What stands in for the words is set as
        // they are, only fainter, where they will be — as an unexplained
        // card says "Not explained." in its explanation's own type, and
        // a field's placeholder is the size of what is typed in it. Why the
        // last try failed, under it.
        let body = if writing {
            writing_bars()
        } else {
            column![inset(how_words(tr!("Not explained."), theme::dim()))]
                .push(how_failed(app))
                .spacing(6)
                .into()
        };
        let col = column![how_heading(None, ask), body].spacing(HEAD_GAP);
        return Some(col.into());
    };
    // Written again: the icon turns where it is pressed, and what was
    // written stays to read till the new words come.
    let again: Element<'a, Message> = if app.no_code() {
        space().into()
    } else {
        head_action(
            Glyph::Refresh,
            theme::fg_muted(),
            tr!("Write Again"),
            tr!("Write Again with AI (One AI Call)"),
            Message::Arch(ArchMsg::Write),
            writing,
        )
    };
    let heading = how_heading(Some(page.how_folded), again);
    if page.how_folded {
        return Some(
            column![heading]
                .push(how_failed(app))
                .spacing(HEAD_GAP)
                .into(),
        );
    }
    let mut col = column![how_failed(app)].spacing(10);
    let mut how = column![].spacing(10);
    for p in &w.how {
        how = how.push(how_words(p.clone(), theme::fg()));
    }
    col = col.push(inset(how));
    if !w.path.is_empty() {
        let steps = w
            .path
            .iter()
            .enumerate()
            .map(|(k, (name, does))| {
                let mut words = column![
                    text(fit(name, ts::BASE, crate::fonts::UI, LINE_ROOM - 24.0))
                        .size(ts::BASE)
                        .color(theme::fg())
                        .wrapping(Wrapping::None)
                ]
                .spacing(2);
                if !does.is_empty() {
                    words = words.push(text(does.clone()).size(ts::SMALL).color(theme::dim()));
                }
                let line = row![
                    text((k + 1).to_string())
                        .size(ts::SMALL)
                        .font(crate::fonts::CODE)
                        .color(theme::accent())
                        .width(16),
                    words,
                ]
                .spacing(6);
                let at = level.nodes.iter().position(|n| n.name == *name);
                panel_row(line, at.map(|i| (i, name.clone())))
            })
            .collect();
        col = col.push(
            column![section(tr!("Main Path"), rows(steps))].padding(iced::Padding {
                top: 8.0,
                ..Default::default()
            }),
        );
    }
    Some(column![heading, col].spacing(HEAD_GAP).into())
}

/// How the level works, in words: the model's, or what stands in for them
/// till it writes them, in `colour` — one size and measure for both.
fn how_words<'a>(words: impl text::IntoFragment<'a>, colour: Color) -> Element<'a, Message> {
    text(words)
        .size(ts::BASE)
        .line_height(HOW_LINE)
        .color(colour)
        .into()
}

/// The line height of the words on how the level works.
const HOW_LINE: f32 = 1.55;

/// The gap under the heading of how the level works: with its row's room
/// under its caption, as far as any section's words are under its heading.
const HEAD_GAP: f32 = 4.0;

/// How big the icons at the end of the heading of how the level works
/// are: scaled to its caption, as the fold chevron beside its words is. At
/// the toolbar's 15 the sparkle outweighed the heading it acts on.
const HEAD_ICON: f32 = 12.0;

/// An icon at the end of the heading of how the level works: `glyph` in
/// `colour`, its `tip` saying what it does and that it spends an AI call;
/// while `busy`,
/// turning in its place, and not to be pressed again.
fn head_action<'a>(
    glyph: Glyph,
    colour: Color,
    name: &'static str,
    tip: &'static str,
    message: Message,
    busy: bool,
) -> Element<'a, Message> {
    let mark = if busy {
        super::meter::spinning(glyph, colour, HEAD_ICON)
    } else {
        glyph::icon(glyph, colour, HEAD_ICON)
    };
    super::toolbar::chrome_tip(
        button(container(mark).center(Fill))
            .style(theme::icon_button(false))
            .padding(0)
            .width(HEAD_ROW_H)
            .height(HEAD_ROW_H)
            .on_press_maybe((!busy).then(|| super::heard::said(name, message))),
        tip,
        None,
    )
}

/// [`head_action`] where it cannot act: its mark stays in its place,
/// faded, under the name it has when it can.
fn head_action_faded<'a>(glyph: Glyph, colour: Color, tip: &'static str) -> Element<'a, Message> {
    let mark = glyph::icon_faded(glyph, colour, HEAD_ICON, super::toolbar::DISABLED_OPACITY);
    super::toolbar::chrome_tip(
        container(mark)
            .center(Fill)
            .width(HEAD_ROW_H)
            .height(HEAD_ROW_H),
        tip,
        None,
    )
}

/// How tall the heading row of how the level works is, and its end's icon
/// button: the row stays put as Explain turns into what the model wrote.
const HEAD_ROW_H: f32 = 24.0;

/// The heading of how the level works, `right` at its end. With `folded`,
/// the heading is what folds the section, its chevron saying which way.
fn how_heading<'a>(folded: Option<bool>, right: Element<'a, Message>) -> Element<'a, Message> {
    let label = tr!("How It Works");
    let title: Element<'a, Message> = match folded {
        None => inset(panel_heading(label)),
        Some(folded) => button(
            row![
                text(crate::i18n::caps(label))
                    .size(ts::CAPTION)
                    .color(theme::fg_muted()),
                glyph::icon(
                    if folded {
                        Glyph::ChevronRight
                    } else {
                        Glyph::ChevronDown
                    },
                    theme::fg_muted(),
                    10.0,
                ),
            ]
            .spacing(4)
            .align_y(iced::Center),
        )
        .style(theme::toolbar_button)
        .padding([2, ROW_PAD])
        .on_press(super::heard::said(label, Message::Arch(ArchMsg::FoldHow)))
        .into(),
    };
    row![title, space().width(Fill), right]
        .align_y(iced::Center)
        .height(HEAD_ROW_H)
        .into()
}

/// The level's parts in the order the diagram reads (`reading`), who uses
/// it and what it is built on: a section each.
fn parts_block<'a>(
    level: &'a Level,
    reading: Vec<usize>,
    key: &[String],
) -> Vec<Element<'a, Message>> {
    let mut out = Vec::new();
    // Each count says what it counts, as its box in the diagram does: a
    // bare "1" under "1 file" read as a number of something else.
    let parts: Vec<Element<'a, Message>> = reading
        .into_iter()
        .map(|m| {
            let node = &level.nodes[m];
            let right = match node.files {
                0 => String::new(),
                _ => size_words(node),
            };
            marked_box_row(level, m, right, key.contains(&level.nodes[m].name))
        })
        .collect();
    if !parts.is_empty() {
        out.push(section(tr!("Parts"), rows(parts)));
    }
    let above: Vec<String> = outside_first(level, level.in_band(Band::Above))
        .into_iter()
        .map(|m| named(level, m))
        .collect();
    if !above.is_empty() {
        out.push(section(tr!("Used By"), said_names(above, false)));
    }
    let (libs, sides): (Vec<usize>, Vec<usize>) = level
        .in_band(Band::Below)
        .into_iter()
        .partition(|&m| level.nodes[m].what == What::Library);
    if !libs.is_empty() || !sides.is_empty() {
        // As the diagram's band has them: the project's own parts as the
        // boxes they are there, rows like the parts above; then the
        // libraries, as their chips, by name in the code's face.
        let mut lines = column![].spacing(8);
        if !sides.is_empty() {
            let side_rows: Vec<Element<'a, Message>> = sides
                .iter()
                .map(|&m| box_row(level, m, String::new()))
                .collect();
            lines = lines.push(rows(side_rows));
        }
        if !libs.is_empty() {
            let names: Vec<String> = libs.iter().map(|&m| named(level, m)).collect();
            lines = lines.push(said_names(names, true));
        }
        out.push(section(tr!("Built On"), lines));
    }
    out
}

/// What box `n` is: what it is for, what others call of it, what it uses
/// and what uses it, and the ways into it.
fn node_panel<'a>(app: &'a App, level: &'a Level, n: usize) -> Element<'a, Message> {
    let node = &level.nodes[n];
    let said = said_of(app);
    let back_name = level.title.clone();
    let back = button(
        row![
            glyph::icon(Glyph::ChevronLeft, theme::accent(), 10.0),
            text(level.title.clone())
                .size(ts::SMALL)
                .color(theme::accent())
                .wrapping(Wrapping::None),
        ]
        .spacing(5)
        .align_y(iced::Center),
    )
    .style(theme::toolbar_button)
    .padding([2, ROW_PAD])
    .on_press(super::heard::row(
        move || back_name,
        Message::Arch(ArchMsg::Point(None)),
    ));
    let dot = match node.what {
        What::Part | What::Group(_) => node.role().map(role_color),
        _ => None,
    };
    let facts = node_facts(level, node);
    // The level turns on it: said with what it is, as the roadmap's panel
    // says it, in its box's own label.
    let key = (node.band == Band::Inside && said.key.contains(&node.name))
        .then(|| road::weight_label(tr!("Key"), crate::roadmap::Weight::Key));
    let head = panel_head(
        dot,
        named(level, n),
        node.what == What::Library,
        facts,
        key,
        None,
    );
    let mut col = column![container(back), head].spacing(18);
    let about = said
        .about(&node.name)
        .map(str::to_string)
        .or_else(|| node.about.clone());
    let about = match (&node.what, about) {
        (What::Outside { .. }, _) if level.is_of_texts() => None,
        (What::Outside { program: true }, _) => {
            Some(tr!("Every run starts with the people who run the program.").to_string())
        }
        (What::Outside { program: false }, _) => {
            Some(tr!("Calls come in from the code that uses this library.").to_string())
        }
        (What::Library, None) => {
            Some(tr!("A library it is built on, from outside the project.").to_string())
        }
        (_, about) => about,
    };
    if let Some(about) = about {
        col = col.push(panel_about(about));
    }
    if let What::Group(members) = &node.what {
        col = col.push(section(tr!("Holds"), said_names(members.to_vec(), false)));
    }
    let interface = level.interface(n);
    if !interface.is_empty() {
        let shown: Vec<String> = interface.into_iter().take(12).collect();
        col = col.push(if level.is_of_texts() {
            section(tr!("Used Elsewhere"), said_names(shown, false))
        } else {
            section(tr!("Interface"), said_names(shown, true))
        });
    }
    let (libs, uses): (Vec<usize>, Vec<usize>) = level
        .uses(n)
        .into_iter()
        .partition(|&m| level.nodes[m].what == What::Library);
    if !uses.is_empty() {
        let rows_of: Vec<Element<'a, Message>> = uses
            .into_iter()
            .map(|m| {
                let edge = level.edges.iter().find(|e| e.from == n && e.to == m);
                let (imports, called) = edge.map_or((0, 0), |e| (e.imports, e.called));
                // Each count says what it counts, as the parts' do. None
                // counted is said as a count too, not left blank.
                let right = if level.is_of_texts() && called > 0 {
                    trn!("1 reference", "{n} references", called)
                } else {
                    trn!("1 import", "{n} imports", imports)
                };
                box_row(level, m, right)
            })
            .collect();
        col = col.push(section(tr!("Uses"), rows(rows_of)));
    }
    let users: Vec<String> = outside_first(level, level.users(n))
        .into_iter()
        .map(|m| named(level, m))
        .collect();
    if !users.is_empty() {
        col = col.push(section(tr!("Used By"), said_names(users, false)));
    }
    if !libs.is_empty() {
        let names: Vec<String> = libs.iter().map(|&m| named(level, m)).collect();
        col = col.push(section(tr!("Built On"), said_names(names, true)));
    }
    // The ways into it, side by side and alike: the app's secondary button,
    // as the Overview's Walk through is.
    let way = |label, message| panel_way(label, Some(message));
    let mut ways = row![].spacing(6);
    if node.enter.is_some() {
        ways = ways.push(way(tr!("Go Inside"), Message::Arch(ArchMsg::Enter(n))));
    }
    if let Some(file) = &node.open {
        ways = ways.push(way(open_words(file), Message::Arch(ArchMsg::Open(n))));
    }
    if node.walk.is_some() && !app.no_code() {
        ways = ways.push(way(tr!("Walk Through"), Message::Arch(ArchMsg::Walk(n))));
    }
    col = col.push(inset(ways));
    col.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archlevel::{Edge, Step};

    fn node(name: &str, band: Band, what: What) -> Node {
        Node {
            name: name.to_string(),
            band,
            what,
            roles: vec![Role::Feature],
            kind: None,
            language: Some("rust"),
            about: Some("Does a thing.".into()),
            rel: format!("src/{name}"),
            files: 4,
            members: 1,
            open: Some(format!("src/{name}/mod.rs")),
            enter: Some(vec![Step::Part {
                name: name.into(),
                rel: format!("src/{name}"),
            }]),
            walk: None,
            built_on: Vec::new(),
        }
    }

    fn edge(from: usize, to: usize) -> Edge {
        Edge {
            from,
            to,
            imports: 1,
            ..Edge::default()
        }
    }

    /// app → ui, app → data, ui → data; a user above, a library below.
    fn level() -> Level {
        Level {
            title: "demo".into(),
            subject: Subject::System,
            made: Made::Folders,
            kind: None,
            role: None,
            language: Some("rust"),
            files: 12,
            nodes: vec![
                node("app", Band::Inside, What::Part),
                node("ui", Band::Inside, What::Part),
                node("data", Band::Inside, What::Part),
                node("", Band::Above, What::Outside { program: true }),
                node("serde", Band::Below, What::Library),
            ],
            edges: vec![edge(0, 1), edge(0, 2), edge(1, 2), edge(3, 0), edge(2, 4)],
        }
    }

    /// Every arrow between the parts stays inside the boundary, with a
    /// little room to its line: of a book's main file and its chapters, the
    /// third down the side ran along the line and the fourth outside it.
    #[test]
    fn the_arrows_inside_stay_inside_the_boundary() {
        let chapters = 17;
        let mut nodes = vec![node("main.tex", Band::Inside, What::Part)];
        nodes.extend((1..=chapters).map(|i| node(&format!("{i}.tex"), Band::Inside, What::Part)));
        let level = Level {
            nodes,
            edges: (1..=chapters).map(|i| edge(0, i)).collect(),
            ..level()
        };
        for width in [640.0, 900.0, 1400.0] {
            let laid = lay_out(&level, &Said::default(), width);
            let (left, right) = (laid.boundary.x, laid.boundary.x + laid.boundary.width);
            let drawn = laid.wires.iter().filter(|w| laid.backbone[w.edge]);
            for p in drawn.flat_map(|w| w.path.iter().flatten()) {
                let room = (p.x - left).min(right - p.x);
                assert!(
                    room >= BOUND_EDGE - 0.5,
                    "{p:?} in {left}..{right}, {width} wide"
                );
            }
            assert!(left >= MARGIN - 0.5 && right <= laid.width - MARGIN + 0.5);
            // The boxes in the middle of it still.
            let inside = laid.boxes.iter().map(|b| b.rect);
            let first = inside.clone().map(|r| r.x).fold(f32::MAX, f32::min);
            let last = inside.map(|r| r.x + r.width).fold(f32::MIN, f32::max);
            assert!((first - left - (right - last)).abs() < 1.0, "{width} wide");
        }
    }

    /// Boxes side by side read in the main path's order, each user is over
    /// what it uses — the one from outside, over the box it runs, is not
    /// first when that box is last — and each library under what uses it.
    #[test]
    fn a_row_reads_in_the_main_paths_order_under_its_users() {
        let level = Level {
            title: "demo".into(),
            subject: Subject::System,
            made: Made::Folders,
            kind: None,
            role: None,
            language: Some("rust"),
            files: 4,
            nodes: vec![
                node("lib", Band::Inside, What::Part),
                node("bin", Band::Inside, What::Part),
                node("", Band::Above, What::Outside { program: true }),
                node("examples", Band::Above, What::Part),
                node("tests", Band::Above, What::Part),
                node("rand", Band::Below, What::Library),
                node("bytemuck", Band::Below, What::Library),
            ],
            edges: vec![edge(2, 1), edge(3, 0), edge(4, 0), edge(1, 5), edge(0, 6)],
        };
        let path = |p: [&str; 2]| Said {
            abouts: Vec::new(),
            path: p.iter().map(|s| s.to_string()).collect(),
            key: Vec::new(),
        };
        let x = |laid: &Laid, n: usize| laid.boxes[n].rect.x;

        let laid = lay_out(&level, &path(["bin", "lib"]), 900.0);
        assert!(x(&laid, 1) < x(&laid, 0), "bin, the first step, first");
        assert!(x(&laid, 2) < x(&laid, 3) && x(&laid, 3) < x(&laid, 4));
        assert!(x(&laid, 5) < x(&laid, 6), "bin's library under bin");

        let laid = lay_out(&level, &path(["lib", "bin"]), 900.0);
        assert!(x(&laid, 0) < x(&laid, 1), "lib, the first step, first");
        assert!(
            x(&laid, 3) < x(&laid, 4) && x(&laid, 4) < x(&laid, 2),
            "who runs it over bin"
        );
        assert!(x(&laid, 6) < x(&laid, 5), "lib's library under lib");
    }

    /// An arrow past a row between its ends goes through the row beside
    /// the box in it, not under it; two through one gap are apart.
    #[test]
    fn an_arrow_goes_round_the_boxes_between_its_ends() {
        let level = Level {
            title: "demo".into(),
            subject: Subject::System,
            made: Made::Folders,
            kind: None,
            role: None,
            language: Some("rust"),
            files: 4,
            nodes: vec![
                node("top", Band::Inside, What::Part),
                node("middle", Band::Inside, What::Part),
                node("bottom", Band::Inside, What::Part),
                node("", Band::Above, What::Outside { program: true }),
            ],
            edges: vec![edge(0, 1), edge(1, 2), edge(0, 2), edge(3, 2)],
        };
        let laid = lay_out(&level, &Said::default(), 900.0);
        let middle = laid.boxes[1].rect;
        assert!(
            (laid.boxes[0].rect.center_x() - middle.center_x()).abs() < 1.0,
            "the rows are one over the other"
        );
        let mut beside: Vec<f32> = Vec::new();
        for k in [2, 3] {
            let w = laid.wires.iter().find(|w| w.edge == k).unwrap();
            for t in 0..=200 {
                let p = w.at(t as f32 / 200.0);
                assert!(
                    !middle.contains(p),
                    "edge {k} under the middle box at {p:?}"
                );
            }
            assert_eq!(w.last()[3].y, laid.boxes[2].rect.y, "it ends on its box");
            let level_with = (0..=200)
                .map(|t| w.at(t as f32 / 200.0))
                .min_by(|a, b| {
                    (a.y - middle.center_y())
                        .abs()
                        .total_cmp(&(b.y - middle.center_y()).abs())
                })
                .unwrap();
            beside.push(level_with.x);
        }
        assert!((beside[0] - beside[1]).abs() >= 3.0, "{beside:?}");
    }

    /// Inside, what uses is drawn over what it uses; the users above the
    /// boundary, the libraries below it.
    #[test]
    fn the_users_are_over_what_they_use() {
        let level = level();
        let laid = lay_out(&level, &Said::default(), 900.0);
        let y = |n: usize| laid.boxes[n].rect.y;
        assert!(y(0) < y(1) && y(1) < y(2), "app over ui over data");
        assert!(laid.boxes[3].rect.y + laid.boxes[3].rect.height < laid.boundary.y);
        assert!(laid.boxes[4].rect.y > laid.boundary.y + laid.boundary.height);
        for n in 0..3 {
            let r = laid.boxes[n].rect;
            assert!(laid.boundary.contains(r.position()), "{n} inside");
        }
        // An arrow for each edge, from its box to the other's.
        assert_eq!(laid.wires.len(), level.edges.len());
        let down = laid.wires.iter().find(|w| w.edge == 0).unwrap();
        assert!((down.start().y - (laid.boxes[0].rect.y + laid.boxes[0].rect.height)).abs() < 0.01);
        assert!((down.last()[3].y - laid.boxes[1].rect.y).abs() < 0.01);
    }

    /// A row wider than the boundary wraps; every box keeps its width.
    #[test]
    fn a_wide_row_wraps_inside_the_boundary() {
        let mut level = level();
        level.edges.clear();
        for k in 0..6 {
            level
                .nodes
                .push(node(&format!("part{k}"), Band::Inside, What::Part));
        }
        let laid = lay_out(&level, &Said::default(), 640.0);
        let inside = level.in_band(Band::Inside);
        let rows: HashSet<i32> = inside
            .iter()
            .map(|&n| laid.boxes[n].rect.y as i32)
            .collect();
        assert!(rows.len() >= 3, "wrapped into rows: {rows:?}");
        for &n in &inside {
            let r = laid.boxes[n].rect;
            assert!(
                r.x >= laid.boundary.x
                    && r.x + r.width <= laid.boundary.x + laid.boundary.width + 0.5
            );
        }
    }

    /// A row of neighbours wider than the frame has its boxes narrower
    /// before the diagram is: with six users over two parts the level
    /// still shows whole at the least zoom, each box in its row and none
    /// over the next. With room, each is as wide as it ever was.
    #[test]
    fn a_crowded_row_of_neighbours_narrows_to_stay_in_view() {
        let mut level = level();
        for k in 0..5 {
            level
                .nodes
                .push(node(&format!("user{k}"), Band::Above, What::Part));
            let from = level.nodes.len() - 1;
            level.edges.push(edge(from, 0));
        }
        let above = level.in_band(Band::Above);
        assert_eq!(above.len(), 6);
        let frame = 728.0;
        let laid = lay_out(&level, &Said::default(), frame);
        assert!(
            laid.width * FIT_LEAST <= frame,
            "shown whole at the least zoom: {} wide",
            laid.width
        );
        let mut row: Vec<Rectangle> = above.iter().map(|&n| laid.boxes[n].rect).collect();
        row.sort_by(|a, b| a.x.total_cmp(&b.x));
        assert!(row.iter().all(|r| r.y == row[0].y), "one row");
        for pair in row.windows(2) {
            assert!(pair[0].x + pair[0].width + GAP <= pair[1].x + 0.5);
        }
        for &n in &above {
            let w = laid.boxes[n].rect.width;
            match level.nodes[n].what {
                What::Outside { .. } => assert_eq!(w, OUT_W + ACTOR_EXTRA_W),
                _ => assert!((OUT_MIN_W..OUT_W).contains(&w), "narrowed: {w}"),
            }
        }
        let roomy = lay_out(&level, &Said::default(), 1600.0);
        for &n in &above {
            if !matches!(level.nodes[n].what, What::Outside { .. }) {
                assert_eq!(roomy.boxes[n].rect.width, OUT_W);
            }
        }
    }

    /// Whoever uses it from outside is listed first, before the parts that
    /// use it however much more they do: its title is a capital, mid-list
    /// after the parts' own names.
    #[test]
    fn the_outside_user_is_listed_first() {
        let mut level = level();
        level.nodes.push(node("examples", Band::Above, What::Part));
        level.edges.push(Edge {
            imports: 9,
            ..edge(5, 0)
        });
        assert_eq!(level.users(0), vec![5, 3], "by how much they use it");
        assert_eq!(outside_first(&level, level.users(0)), vec![3, 5]);
    }

    /// A group outside the boundary is a neighbour's flat box of one
    /// line: the inside's stacked cards, lines and foot did not fit the
    /// band's height, and its foot was drawn over its line.
    #[test]
    fn a_group_outside_is_a_neighbours_box() {
        let mut level = level();
        let mut group = node(
            "core",
            Band::Below,
            What::Group(vec!["salvo_core".into(), "salvo".into()]),
        );
        group.about = None;
        level.nodes.push(group);
        level.edges.push(edge(2, 5));
        let laid = lay_out(&level, &Said::default(), 900.0);
        let b = &laid.boxes[5];
        assert_eq!(b.look, Look::Outer);
        assert_eq!(b.lines, vec!["salvo_core, salvo".to_string()]);
        assert!(b.foot.is_empty());
        assert_eq!(b.rect.height, OUT_H);
        // Inside, a group keeps its cards, lines and foot.
        level.nodes[5].band = Band::Inside;
        let inside = boxed(&level, 5, &Said::default(), IN_MIN_W);
        assert_eq!(inside.look, Look::Group);
        assert!(!inside.foot.is_empty());
    }

    /// The main path the model wrote numbers its boxes, and its lines
    /// are said over the project's.
    #[test]
    fn the_main_path_numbers_its_boxes() {
        let level = level();
        let said = Said {
            abouts: vec![("ui".into(), "Draws the window.".into())],
            path: vec!["app".into(), "data".into()],
            key: vec!["data".into(), "sqlite".into()],
        };
        let laid = lay_out(&level, &said, 900.0);
        assert_eq!(laid.boxes[0].step, Some(1));
        assert_eq!(laid.boxes[2].step, Some(2));
        // What the level turns on wears its label: a part inside it, not
        // a library under it, whatever a model named.
        let keys: Vec<&str> = laid
            .boxes
            .iter()
            .zip(&level.nodes)
            .filter(|(b, _)| b.key)
            .map(|(_, n)| n.name.as_str())
            .collect();
        assert_eq!(keys, vec!["data"]);
        assert_eq!(laid.boxes[1].step, None);
        assert_eq!(laid.boxes[1].lines, vec!["Draws the window.".to_string()]);
    }

    /// A box with a level of its own is gone into; one without, its code
    /// opened. A press picks a box first, and goes into the one picked —
    /// where there is a way in: a picked box with none has nothing more
    /// for a press to do, and no hand is shown over it.
    #[test]
    fn a_press_picks_a_box_and_goes_into_the_one_picked() {
        let mut level = level();
        level.nodes[1].enter = None;
        level.nodes[3].open = None;
        level.nodes[3].enter = None;
        let laid = Rc::new(lay_out(&level, &Said::default(), 900.0));
        let c = canvas(&level, &laid, 1.0, None, None);
        assert!(matches!(c.enter(0), Some(Message::Arch(ArchMsg::Enter(0)))));
        assert!(matches!(c.enter(1), Some(Message::Arch(ArchMsg::Open(1)))));
        assert!(c.enter(3).is_none(), "the outside opens nothing");
        // Nothing picked: a press picks, whatever the box.
        for n in [0, 1, 3] {
            assert!(
                matches!(c.press(n), Some(Message::Arch(ArchMsg::Point(Some(m)))) if m == n),
                "{n}"
            );
        }
        // Picked: a press goes in.
        let c = canvas(&level, &laid, 1.0, None, Some(0));
        assert!(matches!(c.press(0), Some(Message::Arch(ArchMsg::Enter(0)))));
        assert!(matches!(
            c.press(1),
            Some(Message::Arch(ArchMsg::Point(Some(1))))
        ));
        let c = canvas(&level, &laid, 1.0, None, Some(1));
        assert!(matches!(c.press(1), Some(Message::Arch(ArchMsg::Open(1)))));
        let c = canvas(&level, &laid, 1.0, None, Some(3));
        assert!(c.press(3).is_none());
        // The hand is over what a press does something on.
        use iced::advanced::mouse::{Cursor, Interaction};
        let bounds = frame(Size::new(laid.width, laid.height));
        let mut state = LevelState::default();
        let at = on_box(&state, &laid, 3);
        send(&c, &mut state, bounds, moved(at), at);
        let at = on_box(&state, &laid, 3);
        send(&c, &mut state, bounds, moved(at), at);
        assert_eq!(state.hover, Some(3));
        let cursor = Cursor::Available(Point::new(bounds.x + at.x, bounds.y + at.y));
        assert_ne!(c.interaction(&state, bounds, cursor), Interaction::Pointer);
        let c = canvas(&level, &laid, 1.0, None, None);
        assert_eq!(c.interaction(&state, bounds, cursor), Interaction::Pointer);
    }

    fn canvas<'a>(
        level: &'a Level,
        laid: &Rc<Laid>,
        zoom: f32,
        about: Option<Point>,
        pointed: Option<usize>,
    ) -> LevelCanvas<'a> {
        LevelCanvas {
            level,
            laid: laid.clone(),
            rev: 1,
            zoom,
            about,
            pointed,
        }
    }

    /// The frame, `size`, somewhere on the page.
    fn frame(size: Size) -> Rectangle {
        Rectangle::new(Point::new(40.0, 120.0), size)
    }

    /// `event` given to `c` with the pointer at `at` on the frame: what it
    /// sent, and whether it kept the event from the page.
    fn send(
        c: &LevelCanvas<'_>,
        state: &mut LevelState,
        bounds: Rectangle,
        event: iced::Event,
        at: Point,
    ) -> (Option<Message>, bool) {
        use canvas::Program;
        let cursor =
            iced::advanced::mouse::Cursor::Available(Point::new(bounds.x + at.x, bounds.y + at.y));
        match c.update(state, &event, bounds, cursor) {
            Some(action) => {
                let (message, _, status) = action.into_inner();
                (message, status == iced::event::Status::Captured)
            }
            None => (None, false),
        }
    }

    fn moved(at: Point) -> iced::Event {
        iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: at })
    }

    fn wheel(x: f32, y: f32) -> iced::Event {
        iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
            delta: iced::mouse::ScrollDelta::Pixels { x, y },
        })
    }

    fn press() -> iced::Event {
        iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left))
    }

    fn release() -> iced::Event {
        iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
            iced::mouse::Button::Left,
        ))
    }

    /// The point of the diagram (at zoom 1) under `at` on the frame.
    fn under(state: &LevelState, at: Point) -> Point {
        Point::new(
            (at.x - state.pan.x) / state.zoom,
            (at.y - state.pan.y) / state.zoom,
        )
    }

    /// Box `n`'s middle, on the frame, as the diagram is drawn now.
    fn on_box(state: &LevelState, laid: &Laid, n: usize) -> Point {
        let r = laid.boxes[n].rect;
        Point::new(
            state.pan.x + r.center_x() * state.zoom,
            state.pan.y + r.center_y() * state.zoom,
        )
    }

    fn close(a: Point, b: Point) -> bool {
        (a.x - b.x).abs() < 0.01 && (a.y - b.y).abs() < 0.01
    }

    /// A level wider than its frame opens at its left edge, its bands'
    /// names in view; one narrower, in the middle of it.
    #[test]
    fn a_level_wider_than_its_frame_opens_at_its_left_edge() {
        let level = level();
        let laid = Rc::new(lay_out(&level, &Said::default(), 900.0));
        let at = Point::new(4.0, 4.0);
        let narrow = frame(Size::new((laid.width * 0.6).round(), laid.height));
        let mut state = LevelState::default();
        send(
            &canvas(&level, &laid, 1.0, None, None),
            &mut state,
            narrow,
            moved(at),
            at,
        );
        assert_eq!(state.pan.x, 0.0);
        let wide = frame(Size::new(laid.width + 200.0, laid.height));
        let mut state = LevelState::default();
        send(
            &canvas(&level, &laid, 1.0, None, None),
            &mut state,
            wide,
            moved(at),
            at,
        );
        assert_eq!(state.pan.x, 100.0);
    }

    /// A zoom about the pointer keeps what is under it in place; one from
    /// the buttons, the middle of the frame.
    #[test]
    fn a_zoom_keeps_the_point_it_is_about_in_place() {
        let level = level();
        let laid = Rc::new(lay_out(&level, &Said::default(), 900.0));
        let bounds = frame(Size::new(laid.width, laid.height));
        let mut state = LevelState::default();
        let at = Point::new(300.0, 60.0);
        send(
            &canvas(&level, &laid, 1.0, None, None),
            &mut state,
            bounds,
            moved(at),
            at,
        );
        let before = under(&state, at);
        let c = canvas(&level, &laid, 2.0, Some(at), None);
        send(&c, &mut state, bounds, moved(at), at);
        let after = under(&state, at);
        assert!(close(before, after), "{before:?} moved to {after:?}");
        let middle = Point::new(bounds.width / 2.0, bounds.height / 2.0);
        let before = under(&state, middle);
        let c = canvas(&level, &laid, 2.5, None, None);
        send(&c, &mut state, bounds, moved(at), at);
        let after = under(&state, middle);
        assert!(close(before, after), "{before:?} moved to {after:?}");
    }

    /// The wheel moves a diagram larger than its frame, no further than
    /// its edge; with Ctrl held it zooms, about the pointer.
    #[test]
    fn the_wheel_moves_the_diagram_and_zooms_with_ctrl() {
        let level = level();
        let laid = Rc::new(lay_out(&level, &Said::default(), 900.0));
        let bounds = frame(Size::new(laid.width, (laid.height / 2.0).round()));
        let at = Point::new(4.0, bounds.height / 2.0);
        let c = canvas(&level, &laid, 1.0, None, None);
        let mut state = LevelState::default();
        send(&c, &mut state, bounds, moved(at), at);
        assert_eq!(state.pan.y, 0.0, "it opens on its top");
        send(&c, &mut state, bounds, wheel(0.0, 30.0), at);
        assert_eq!(state.pan.y, 0.0, "no higher than its top");
        let (_, kept) = send(&c, &mut state, bounds, wheel(0.0, -30.0), at);
        assert!(kept, "kept from the page");
        assert_eq!(state.pan.y, -30.0);
        send(&c, &mut state, bounds, wheel(0.0, -100_000.0), at);
        assert_eq!(state.pan.y, bounds.height - laid.height);
        let ctrl = iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(
            iced::keyboard::Modifiers::CTRL,
        ));
        send(&c, &mut state, bounds, ctrl, at);
        match send(&c, &mut state, bounds, wheel(0.0, 50.0), at) {
            (Some(Message::Arch(ArchMsg::ZoomBy { factor, about })), true) => {
                assert!((factor - 1.1).abs() < 1e-4, "{factor}");
                assert_eq!(about, Some(at));
            }
            other => panic!("{other:?}"),
        }
    }

    /// A click at `at`: the press, and what its release sent.
    fn click_at(
        c: &LevelCanvas<'_>,
        state: &mut LevelState,
        bounds: Rectangle,
        at: Point,
    ) -> (Option<Message>, bool) {
        send(c, state, bounds, press(), at);
        send(c, state, bounds, release(), at)
    }

    /// The pointer over a box tells the panel nothing: the box is only
    /// shown to be under it. A click picks it, a second goes in — a double
    /// click's second too, come before the page was built with the box
    /// picked — and a click on nothing lets it go. Dragged, a diagram
    /// larger than its frame follows the pointer, and what it was let go
    /// on is neither picked nor entered.
    #[test]
    fn a_click_picks_a_box_a_second_goes_in_and_a_drag_moves() {
        let level = level();
        let laid = Rc::new(lay_out(&level, &Said::default(), 900.0));
        // Twice its size, it is wider than its frame and opens at its left
        // edge, the box clicked in view.
        let bounds = frame(Size::new((laid.width * 1.5).round(), laid.height));
        let c = canvas(&level, &laid, 2.0, None, None);
        let mut state = LevelState::default();
        let corner = Point::new(1.0, 1.0);
        send(&c, &mut state, bounds, moved(corner), corner);
        let at = on_box(&state, &laid, 0);
        assert!(send(&c, &mut state, bounds, moved(at), at).0.is_none());
        assert_eq!(state.hover, Some(0));
        // A click picks it.
        assert!(matches!(
            click_at(&c, &mut state, bounds, at),
            (Some(Message::Arch(ArchMsg::Point(Some(0)))), true)
        ));
        // A second, the page not built again yet, goes in all the same.
        assert!(matches!(
            click_at(&c, &mut state, bounds, at),
            (Some(Message::Arch(ArchMsg::Enter(0))), true)
        ));
        // The end of a double click whose first click went in: nothing
        // more, in the level it lands in.
        state.entered = Some(std::time::Instant::now() + std::time::Duration::from_secs(60));
        let (sent, kept) = click_at(&c, &mut state, bounds, at);
        assert!(sent.is_none() && kept, "{sent:?}");
        assert!(state.entered.is_none());
        // A click long after one that went in is a click as any other.
        let c = canvas(&level, &laid, 2.0, None, Some(0));
        state.entered = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(1));
        assert!(matches!(
            click_at(&c, &mut state, bounds, at),
            (Some(Message::Arch(ArchMsg::Enter(0))), true)
        ));
        state.entered = None;
        // Picked by the app's word, the box is no longer one only told:
        // let go by the panel, a click picks it again.
        send(&c, &mut state, bounds, moved(at), at);
        assert!(state.told.is_none());
        let c = canvas(&level, &laid, 2.0, None, None);
        assert!(matches!(
            click_at(&c, &mut state, bounds, at),
            (Some(Message::Arch(ArchMsg::Point(Some(0)))), true)
        ));
        // A drag.
        let c = canvas(&level, &laid, 2.0, None, Some(0));
        let pan = state.pan;
        send(&c, &mut state, bounds, press(), at);
        let to = Point::new(at.x - 120.0, at.y);
        let (_, kept) = send(&c, &mut state, bounds, moved(to), to);
        assert!(kept && state.dragging);
        assert_eq!(state.pan, Vector::new(pan.x - 120.0, pan.y));
        assert!(send(&c, &mut state, bounds, release(), to).0.is_none());
        assert!(!state.dragging);
        // A click, where the box is now.
        let at = on_box(&state, &laid, 0);
        send(&c, &mut state, bounds, moved(at), at);
        assert!(matches!(
            click_at(&c, &mut state, bounds, at),
            (Some(Message::Arch(ArchMsg::Enter(0))), true)
        ));
        state.entered = None;
        // A click on nothing.
        let empty = Point::new(bounds.width - 2.0, bounds.height - 2.0);
        assert!(c.hit(state.pan, empty).is_none(), "the corner is empty");
        send(&c, &mut state, bounds, moved(empty), empty);
        send(&c, &mut state, bounds, press(), empty);
        assert!(matches!(
            send(&c, &mut state, bounds, release(), empty),
            (Some(Message::Arch(ArchMsg::Point(None))), _)
        ));
        // A diagram its frame shows whole does not move.
        let c = canvas(&level, &laid, 1.0, None, None);
        let mut state = LevelState::default();
        send(&c, &mut state, bounds, moved(corner), corner);
        let at = on_box(&state, &laid, 0);
        let pan = state.pan;
        send(&c, &mut state, bounds, press(), at);
        let to = Point::new(at.x + 10.0, at.y);
        send(&c, &mut state, bounds, moved(to), to);
        assert_eq!(state.pan, pan);
        assert!(send(&c, &mut state, bounds, release(), to).0.is_none());
    }

    /// A long chain of parts runs on across rows rather than one box a
    /// row down the page; an arrow across a row past a box between is an
    /// arc over it.
    #[test]
    fn a_long_chain_is_packed_and_arcs_over_what_is_between() {
        let mut level = level();
        level.nodes.truncate(3);
        level.edges.clear();
        for k in 3..9 {
            level
                .nodes
                .push(node(&format!("part{k}"), Band::Inside, What::Part));
        }
        for k in 0..8 {
            level.edges.push(edge(k, k + 1));
        }
        level.edges.push(edge(0, 2));
        let laid = lay_out(&level, &Said::default(), 900.0);
        let rows: HashSet<i32> = (0..9).map(|n| laid.boxes[n].rect.y as i32).collect();
        assert!(rows.len() <= MOST_ROWS, "packed into {} rows", rows.len());
        // a → c with b between them in one row: over b, out of the top of
        // each.
        let (a, c) = (laid.boxes[0].rect, laid.boxes[2].rect);
        assert_eq!(a.y, c.y, "one row");
        let arc = laid.wires.iter().find(|w| w.edge == 8).unwrap();
        assert!((arc.start().y - a.y).abs() < 0.01 && (arc.last()[3].y - c.y).abs() < 0.01);
        assert!(arc.path[0][1].y < a.y, "it rises over the row");
        // Unlit, a → c is said already by a → b → c: not drawn.
        assert!(!laid.backbone[8]);
        assert!(laid.backbone[0] && laid.backbone[1]);
    }

    /// Of two parts that use each other, the one that uses more is drawn
    /// over; what the outside enters by is on top.
    #[test]
    fn a_cycle_is_cut_where_it_is_weakest() {
        let mut level = level();
        level.edges = vec![
            Edge {
                imports: 40,
                ..edge(1, 0)
            },
            Edge {
                imports: 2,
                ..edge(0, 1)
            },
            edge(3, 2),
            edge(2, 1),
        ];
        let laid = lay_out(&level, &Said::default(), 900.0);
        let y = |n: usize| laid.boxes[n].rect.y;
        assert!(y(2) < y(1) && y(1) < y(0), "data over ui over app");
        assert!(!laid.backbone[1], "the lesser use is drawn when lit");
    }
}
