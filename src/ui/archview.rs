//! The overview's architecture diagram: the project's parts as cards —
//! each its name, what it is, what it is for, what it holds and what it is
//! built on — in rows from what runs at the top to what everything rests
//! on at the bottom, arrows from each to what it uses, and what is around
//! the code (tests, examples, docs) in a row at the foot. A card or a part
//! of one opens where it starts. Laid out to the page's width, in a frame
//! as tall as the diagram, up to the page's height: dragged, it moves; the
//! wheel moves it while there is more of it that way, then the page; with
//! Ctrl (⌘) held, the wheel zooms it about the pointer, as the buttons over
//! it and the zoom keys do about its middle.

use std::cell::RefCell;
use std::rc::Rc;

use iced::widget::canvas::{self, Frame, LineDash, Path as Shape, Stroke, Text};
use iced::{Color, Point, Rectangle, Size, Vector};

use super::*;
use crate::architecture::{self, Architecture, Kind, Role, Tier};
use std::collections::{BTreeMap, HashMap, HashSet};

/// The column of the rows' names, and the room after it.
const LABEL_W: f32 = 112.0;
const LABEL_GAP: f32 = 18.0;
/// The least a compact card is wide: the columns the room is cut into.
const COMPACT_MIN_W: f32 = 172.0;
/// A compact card's height: its name, a line of what it is, its foot —
/// or, saying nothing of what it is, its name and foot.
const COMPACT_H: f32 = 74.0;
const COMPACT_SHORT_H: f32 = 56.0;
/// Between cards; between groups side by side; between shelves of groups.
const GAP: f32 = 10.0;
const GROUP_GAP: f32 = 24.0;
const SHELF_GAP: f32 = 16.0;
/// A group's name over its cards.
const CAPTION_H: f32 = 20.0;
/// Between rows, a hairline across the middle.
const TIER_GAP: f32 = 22.0;
/// The least a row is tall: its name.
const TIER_LABEL_H: f32 = 26.0;
/// Over the rows: the legend.
const LEGEND_H: f32 = 26.0;
const PAD: f32 = 12.0;
const RADIUS: f32 = 7.0;
/// Before a card's name: its role's dot.
const DOT_ROOM: f32 = 15.0;
const TITLE: f32 = 14.0;
const LINE: f32 = 12.0;
const SMALL: f32 = 11.0;
const CHIP_H: f32 = 20.0;
const CHIP_GAP: f32 = 6.0;
const ABOUT_LINES: usize = 2;
const CHIP_ROWS: usize = 2;
/// The room between the diagram and its frame.
const INSET: f32 = 14.0;
/// The frame's line.
const BORDER: f32 = 1.0;
/// The least a frame is tall, a diagram that small aside: one zoomed far
/// out is not a sliver.
const MIN_FRAME_H: f32 = 220.0;
/// Over the frame: the section's title and the zoom's buttons, and the
/// room under them.
const HEAD_ROOM: f32 = 44.0;
/// How far a press may move and still be a click.
const CLICK_SLOP: f32 = 4.0;
/// The least and the most the diagram is zoomed to.
pub(crate) const MIN_ZOOM: f32 = 0.1;
pub(crate) const MAX_ZOOM: f32 = 3.0;
/// The zooms the buttons and the keys step through.
const ZOOM_STEPS: [f32; 15] = [
    0.1, 0.25, 0.33, 0.5, 0.67, 0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0,
];

/// The next of [`ZOOM_STEPS`] past `zoom`, in (`up`) or out — one between
/// two steps goes to the nearer of them that way.
pub(crate) fn zoom_step(zoom: f32, up: bool) -> f32 {
    if up {
        ZOOM_STEPS
            .iter()
            .copied()
            .find(|&z| z > zoom * 1.001)
            .unwrap_or(MAX_ZOOM)
    } else {
        ZOOM_STEPS
            .iter()
            .rev()
            .copied()
            .find(|&z| z < zoom * 0.999)
            .unwrap_or(MIN_ZOOM)
    }
}

/// The colour of a role: one of the theme's own — its accent for what
/// runs, else one of the colours its code is written in, tuned to sit
/// together on its background — so each role reads apart from the others
/// in any theme, a light one too. What helps is neutral; what is around
/// the code, dim.
pub(crate) fn role_color(role: Role) -> Color {
    role_color_in(role, theme::tokens(), theme::active())
}

/// [`role_color`] in the theme of syntax colours `t` and palette `p`.
fn role_color_in(role: Role, t: &theme::TokenColors, p: &theme::Palette) -> Color {
    let slot = match role {
        Role::Around => return p.dim,
        Role::Support | Role::Other => return p.fg_muted,
        Role::App => 0,
        Role::Facade => 1,
        Role::Feature => 2,
        Role::Core => 3,
        Role::Macros => 4,
        Role::Data => 5,
    };
    let ink = |c: u32| Color::from_rgb8((c >> 16) as u8, (c >> 8) as u8, c as u8);
    // In this order the roles choose: each its usual colour, else the
    // next of the theme's no role before it took.
    let usual = [
        p.accent,
        ink(t.string),
        ink(t.function),
        ink(t.number),
        ink(t.keyword),
        ink(t.type_),
    ];
    let mut spare: Vec<Color> = [
        Some(t.escape),
        Some(t.string),
        Some(t.property),
        Some(t.parameter),
        t.definition,
        t.module,
        t.attribute,
        t.macro_,
    ]
    .into_iter()
    .flatten()
    .map(ink)
    .collect();
    spare.extend([p.info, p.success, p.warning, p.danger]);
    // A grey (a theme's parameters, its plain text) is no role's colour:
    // it is what the helpers are drawn in. Nor is one a hue near a colour
    // a role has: two roles told apart by their dots alone.
    let grey = |c: &Color| c.r.max(c.g).max(c.b) - c.r.min(c.g).min(c.b) < 0.12;
    let apart = |a: &Color, b: &Color| {
        let d = (hue_of(*a) - hue_of(*b)).abs();
        d.min(360.0 - d) >= 36.0
    };
    let mut taken: Vec<Color> = Vec::new();
    let mut mine = p.fg_muted;
    for (k, own) in usual.iter().enumerate().take(slot + 1) {
        let free = |c: &Color| !grey(c) && taken.iter().all(|t| apart(t, c));
        let colour = if free(own) {
            *own
        } else if let Some(c) = spare
            .iter()
            .chain(&usual[k + 1..])
            .copied()
            .find(|c| free(c))
        {
            c
        } else {
            // A palette of fewer colours than roles: the accent turned
            // round the colour wheel — as bright, as strong — to a hue no
            // role has.
            (1..24)
                .map(|step| hue_turned(p.accent, step as f32 * 15.0))
                .find(|c| free(c))
                .unwrap_or(p.accent)
        };
        taken.push(colour);
        if k == slot {
            mine = colour;
        }
    }
    mine
}

/// `n` files, as the interface says it.
pub(crate) fn files_said(n: usize) -> String {
    if n == 1 {
        tr!("1 file", n = 1).to_string()
    } else {
        tr!("{n} files", n = crate::i18n::number(n as u64)).to_string()
    }
}

/// How a card is drawn: whole — what runs, what apps use, what the rest is
/// built on: what it is for, its parts, what it uses and is built on — or
/// compact, a line of what it is and its size; a folder around the code,
/// dashed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Look {
    Whole,
    Compact,
    Folder,
}

/// One card, placed.
#[derive(Debug, Clone)]
pub(crate) struct Card {
    pub rect: Rectangle,
    pub look: Look,
    pub role: Role,
    pub title: String,
    /// Its language and size, beside its name (a whole card's).
    pub subtitle: String,
    pub about: Vec<String>,
    /// What the tip says of what it is: all of it, where the card cut
    /// `about` or the project said more than its sentence; else nothing.
    pub about_whole: Option<String>,
    /// Each part's chip, where it is on the diagram, and its words: the
    /// part's index, or `None` for the chip that says how many more.
    pub chips: Vec<(Rectangle, String, Option<usize>)>,
    /// Its foot: its size, what it uses that the rows' rules do not say,
    /// what it is built on.
    pub foot: Vec<String>,
}

/// What the diagram says besides its cards.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Mark {
    /// A row's name, at the left.
    Tier { y: f32, name: String },
    /// A group's name, over its cards.
    Caption { at: Point, text: String },
    /// The line between two rows.
    Divider { y: f32 },
}

/// The diagram laid out to a width.
#[derive(Debug, Clone, Default)]
pub(crate) struct Placed {
    /// A card for each component, in the architecture's order.
    pub cards: Vec<Card>,
    pub marks: Vec<Mark>,
    /// The roles drawn, in the legend's order.
    pub legend: Vec<Role>,
    pub height: f32,
    pub width: f32,
}

/// A layout, by what it was laid out for: the architecture's revision, the
/// width, and the hash of what the overview wrote of it.
type PlacedFor = (u64, u32, u64, Rc<Placed>);

/// Groups of components by purpose, as the overview names them: a name and
/// its members' names.
pub(crate) type Groups = [(String, Vec<String>)];

/// What components are for, as the overview says it in its language: a
/// component's name and its line. A card says it over the project's own
/// words, which may be in another.
pub(crate) type Abouts = [(String, String)];

thread_local! {
    /// The last layout, by the architecture's revision, the width and what
    /// the overview wrote of it: a layout measures every word it wraps, and
    /// the view is built at every frame.
    static PLACED: RefCell<Option<PlacedFor>> = const { RefCell::new(None) };
}

/// `arch` laid out `width` wide, its features in `groups`, each card
/// saying what it is for as `abouts` does where it has a line (cached by
/// `rev`).
pub(crate) fn placed(
    arch: &Architecture,
    groups: &Groups,
    abouts: &Abouts,
    rev: u64,
    width: f32,
) -> Rc<Placed> {
    use std::hash::{Hash, Hasher};
    let key = width.round() as u32;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    groups.hash(&mut h);
    abouts.hash(&mut h);
    let said = h.finish();
    if let Some(hit) = PLACED.with(|p| {
        p.borrow()
            .as_ref()
            .filter(|(r, w, g, _)| *r == rev && *w == key && *g == said)
            .map(|(_, _, _, placed)| placed.clone())
    }) {
        return hit;
    }
    let placed = Rc::new(place(arch, groups, abouts, width));
    PLACED.with(|p| *p.borrow_mut() = Some((rev, key, said, placed.clone())));
    placed
}

/// `text` in lines at most `max` wide, at most `lines` of them (the last
/// cut with an ellipsis), and whether any was cut.
fn wrap(text: &str, size: f32, font: iced::Font, max: f32, lines: usize) -> (Vec<String>, bool) {
    let width = |s: &str| super::steady::width_of(s, size, font);
    let mut out: Vec<String> = Vec::new();
    let mut line = String::new();
    // Words, and in a language written without spaces, its characters.
    let mut tokens: Vec<String> = Vec::new();
    for word in text.split(' ') {
        if word.chars().any(|c| c as u32 >= 0x2E80) {
            let mut run = String::new();
            for c in word.chars() {
                run.push(c);
                if c as u32 >= 0x2E80 {
                    tokens.push(std::mem::take(&mut run));
                }
            }
            if !run.is_empty() {
                tokens.push(run);
            }
            if let Some(last) = tokens.last_mut() {
                last.push(' ');
            }
        } else {
            tokens.push(format!("{word} "));
        }
    }
    let mut cut = false;
    for token in tokens {
        let candidate = format!("{line}{token}");
        if width(candidate.trim_end()) <= max || line.is_empty() {
            line = candidate;
            continue;
        }
        out.push(line.trim_end().to_string());
        line = token;
        if out.len() == lines {
            cut = true;
            break;
        }
    }
    if !cut && !line.trim().is_empty() {
        out.push(line.trim_end().to_string());
    }
    if out.len() > lines {
        out.truncate(lines);
        cut = true;
    }
    if cut && let Some(last) = out.last_mut() {
        *last = fit(&format!("{last}…"), size, font, max);
        if !last.ends_with('…') {
            last.push('…');
        }
    }
    for l in &mut out {
        *l = fit(l, size, font, max);
    }
    (out, cut)
}

/// `text` cut to `max` wide, an ellipsis where it was cut.
fn fit(text: &str, size: f32, font: iced::Font, max: f32) -> String {
    if super::steady::width_of(text, size, font) <= max {
        return text.to_string();
    }
    let chars: Vec<char> = text.trim_end_matches('…').chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let candidate: String = chars[..mid].iter().collect::<String>() + "…";
        if super::steady::width_of(&candidate, size, font) <= max {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect::<String>() + "…"
}

/// A component's line beside its name, as it is said: "139 Rust files",
/// "4 packages, 23 files".
fn subtitle(c: &architecture::Component) -> String {
    let files = match c.language.and_then(clew_core::highlight::lang_name) {
        Some(language) if c.files == 1 => tr!("1 {language} file", language = language),
        Some(language) => tr!(
            "{n} {language} files",
            n = crate::i18n::number(c.files as u64),
            language = language
        ),
        None => files_said(c.files),
    };
    if c.members > 1 {
        tr!(
            "{packages}, {files}",
            packages = tr!("{n} packages", n = c.members),
            files = files
        )
    } else {
        files
    }
}

/// A whole card's parts as chips, in rows within `inner` wide, at most
/// [`CHIP_ROWS`] of them, the rest counted on the last: each chip's place
/// from the chips' top left, its words, and its part.
fn chips_of(c: &architecture::Component, inner: f32) -> Vec<(Rectangle, String, Option<usize>)> {
    let code = crate::fonts::CODE;
    let mut chips: Vec<(Rectangle, String, Option<usize>)> = Vec::new();
    let (mut x, mut row) = (0.0f32, 0usize);
    let total_more = c.more_parts;
    for (k, part) in c.parts.iter().enumerate() {
        let folder = part.dir && part.name == part.rel.rsplit('/').next().unwrap_or(&part.rel);
        let label = if folder {
            format!("{}/", part.name)
        } else {
            part.name.clone()
        };
        let label = fit(&label, SMALL, code, inner - 16.0);
        let w = super::steady::width_of(&label, SMALL, code) + 14.0;
        if x > 0.0 && x + w > inner {
            row += 1;
            x = 0.0;
        }
        if row >= CHIP_ROWS {
            // No room: the rest, counted, on the last row.
            let more_left = c.parts.len() - k + total_more;
            let mw = super::steady::width_of(&format!("+{more_left}"), SMALL, code) + 14.0;
            while let Some(last) = chips.last() {
                if last.0.x + last.0.width + CHIP_GAP + mw <= inner {
                    break;
                }
                chips.pop();
            }
            let shown: usize = chips.iter().filter(|c| c.2.is_some()).count();
            let more = format!("+{}", c.parts.len() - shown + total_more);
            let at = chips.last().map_or(0.0, |l| l.0.x + l.0.width + CHIP_GAP);
            chips.push((
                Rectangle::new(
                    Point::new(at, (CHIP_ROWS - 1) as f32 * (CHIP_H + CHIP_GAP)),
                    Size::new(mw, CHIP_H),
                ),
                more,
                None,
            ));
            return chips;
        }
        chips.push((
            Rectangle::new(
                Point::new(x, row as f32 * (CHIP_H + CHIP_GAP)),
                Size::new(w, CHIP_H),
            ),
            label,
            Some(k),
        ));
        x += w + CHIP_GAP;
    }
    if total_more > 0 {
        let more = format!("+{total_more}");
        let mw = super::steady::width_of(&more, SMALL, code) + 14.0;
        let (at, y) = match chips.last() {
            Some(l) if l.0.x + l.0.width + CHIP_GAP + mw <= inner => {
                (l.0.x + l.0.width + CHIP_GAP, l.0.y)
            }
            Some(l) if l.0.y < (CHIP_ROWS - 1) as f32 * (CHIP_H + CHIP_GAP) => {
                (0.0, l.0.y + CHIP_H + CHIP_GAP)
            }
            Some(l) => {
                let y = l.0.y;
                chips.pop();
                let at = chips
                    .last()
                    .filter(|p| p.0.y == y)
                    .map_or(0.0, |p| p.0.x + p.0.width + CHIP_GAP);
                (at, y)
            }
            None => (0.0, 0.0),
        };
        chips.push((
            Rectangle::new(Point::new(at, y), Size::new(mw, CHIP_H)),
            more,
            None,
        ));
    }
    chips
}

/// Names said in a line at most `max` wide: as many as fit, then how many
/// more.
fn names_line(lead: &str, names: &[String], size: f32, max: f32) -> String {
    let ui = crate::fonts::UI;
    let mut shown: Vec<&str> = Vec::new();
    for (k, name) in names.iter().enumerate() {
        let rest = names.len() - k - 1;
        let mut trial: Vec<&str> = shown.clone();
        trial.push(name);
        let line = if rest > 0 {
            format!("{lead} {}, +{rest}", trial.join(", "))
        } else {
            format!("{lead} {}", trial.join(", "))
        };
        if super::steady::width_of(&line, size, ui) > max && !shown.is_empty() {
            break;
        }
        shown.push(name);
    }
    let rest = names.len() - shown.len();
    let line = if rest > 0 {
        format!("{lead} {}, +{rest}", shown.join(", "))
    } else {
        format!("{lead} {}", shown.join(", "))
    };
    fit(&line, size, ui, max)
}

/// A card's height, from what it says.
fn card_height(card: &Card) -> f32 {
    match card.look {
        Look::Whole => {
            let mut h = PAD + 18.0;
            if !card.about.is_empty() {
                h += 4.0 + card.about.len() as f32 * 16.0;
            }
            if let Some(last) = card
                .chips
                .iter()
                .map(|c| c.0.y + c.0.height)
                .reduce(f32::max)
            {
                h += 10.0 + last;
            }
            if !card.foot.is_empty() {
                h += 8.0 + card.foot.len() as f32 * 15.0;
            }
            h + PAD
        }
        Look::Compact | Look::Folder if card.about.is_empty() => COMPACT_SHORT_H,
        Look::Compact | Look::Folder => COMPACT_H,
    }
}

/// Lay `arch` out `width` wide: its rows — what runs or what apps use, the
/// features (in `groups`, by purpose), the foundation, what is around the
/// code — each named at the left, a hairline between them, the features
/// and the foundation in groups. No arrows: the rows' order and names say
/// who uses whom, and a card's own links are under its pointer. A card
/// says what it is for in the overview's words (`abouts`) where they have
/// a line on it, else in the project's.
pub(crate) fn place(arch: &Architecture, groups: &Groups, abouts: &Abouts, width: f32) -> Placed {
    let roles = architecture::roles(arch);
    let comps = &arch.components;
    let n = comps.len();
    // A name as the overview's are matched: its case and `-`/`_` aside.
    let key = |name: &str| name.trim().to_lowercase().replace('_', "-");
    let written: HashMap<String, &str> = abouts
        .iter()
        .map(|(name, about)| (key(name), about.as_str()))
        .collect();
    let width = width.max(LABEL_W + LABEL_GAP + COMPACT_MIN_W + 2.0);
    let x0 = LABEL_W + LABEL_GAP;
    let room = width - x0;
    let cols = (((room + GAP) / (COMPACT_MIN_W + GAP)).floor() as usize).max(1);
    let cw = (room - GAP * (cols as f32 - 1.0)) / cols as f32;
    let whole_span = cols.clamp(1, 2);
    let ww = cw * whole_span as f32 + GAP * (whole_span as f32 - 1.0);
    let in_tier = |t: Tier| -> Vec<usize> { (0..n).filter(|&i| roles[i].tier() == t).collect() };
    let (top, middle, bottom, foot) = (
        in_tier(Tier::Top),
        in_tier(Tier::Middle),
        in_tier(Tier::Bottom),
        in_tier(Tier::Foot),
    );
    let uses = |a: usize, b: usize| arch.links.iter().any(|l| l.from == a && l.to == b);
    // What the rows' order says — the facade uses the features, the
    // features use the core — not said again on each card.
    let features: Vec<usize> = middle
        .iter()
        .copied()
        .filter(|&i| roles[i] == Role::Feature)
        .collect();
    let mut said: HashSet<(usize, usize)> = HashSet::new();
    let most = |k: usize| features.len() >= 3 && k * 5 >= features.len() * 4;
    for &t in &top {
        let used: Vec<usize> = features.iter().copied().filter(|&f| uses(t, f)).collect();
        if most(used.len()) {
            said.extend(used.into_iter().map(|f| (t, f)));
        }
    }
    for &c in bottom.iter().filter(|&&c| roles[c] == Role::Core) {
        let using: Vec<usize> = features.iter().copied().filter(|&f| uses(f, c)).collect();
        if most(using.len()) {
            said.extend(using.into_iter().map(|f| (f, c)));
        }
    }
    // Each card, at the width of its look.
    let mut cards: Vec<Card> = (0..n)
        .map(|i| {
            let c = &comps[i];
            let role = roles[i];
            let look = match role {
                Role::App | Role::Facade | Role::Core => Look::Whole,
                Role::Around => Look::Folder,
                _ => Look::Compact,
            };
            let w = if look == Look::Whole { ww } else { cw };
            let inner = w - 2.0 * PAD;
            let name = if architecture::is_other(c) {
                crate::i18n::lookup(architecture::OTHER).to_string()
            } else {
                c.name.clone()
            };
            let used: Vec<String> = arch
                .links
                .iter()
                .filter(|l| l.from == i && l.to != i && !said.contains(&(i, l.to)))
                .filter(|l| !matches!(roles[l.to], Role::Around | Role::Other))
                .map(|l| comps[l.to].name.clone())
                .collect();
            let mut size = if c.members > 1 {
                tr!("{n} packages", n = c.members).to_string()
            } else {
                files_said(c.files)
            };
            // What it is for: the overview's line, in the language the
            // reader chose, else the project's own sentence. The tip says
            // all of the line the card cut; of the project's words, all it
            // said where its sentence was cut from more.
            let line: Option<&str> = (!architecture::is_other(c))
                .then(|| written.get(&key(&c.name)).copied())
                .flatten();
            let about_said = line.or(c.about.as_deref());
            let whole = |cut: bool| match line {
                Some(l) => cut.then(|| l.to_string()),
                None => c
                    .detail
                    .clone()
                    .or_else(|| c.about.clone())
                    .filter(|_| cut || c.detail.is_some()),
            };
            match look {
                Look::Whole => {
                    let title_w = inner - DOT_ROOM;
                    let subtitle = fit(&subtitle(c), SMALL, crate::fonts::UI, title_w * 0.5);
                    let sub_w = super::steady::width_of(&subtitle, SMALL, crate::fonts::UI);
                    let title = fit(
                        &name,
                        TITLE,
                        crate::fonts::UI_SEMIBOLD,
                        title_w - sub_w - 12.0,
                    );
                    let (about, about_cut) = match about_said {
                        Some(a) => wrap(a, LINE, crate::fonts::UI, inner, ABOUT_LINES),
                        None => (Vec::new(), false),
                    };
                    let mut foot = Vec::new();
                    if !used.is_empty() {
                        foot.push(names_line(tr!("Uses"), &used, SMALL, inner));
                    }
                    if !c.built_on.is_empty() {
                        foot.push(fit(
                            &tr!("Built on {libraries}", libraries = c.built_on.join(", ")),
                            SMALL,
                            crate::fonts::UI,
                            inner,
                        ));
                    }
                    Card {
                        rect: Rectangle::new(Point::ORIGIN, Size::new(w, 0.0)),
                        look,
                        role,
                        title,
                        subtitle,
                        about,
                        about_whole: whole(about_cut),
                        chips: chips_of(c, inner),
                        foot,
                    }
                }
                Look::Compact | Look::Folder => {
                    // What it is, else nothing: its size is said below.
                    let about_text = match (about_said, architecture::is_other(c)) {
                        (_, true) => {
                            let names: Vec<String> =
                                c.parts.iter().map(|p| p.name.clone()).collect();
                            names_line("", &names, LINE, inner).trim().to_string()
                        }
                        (Some(a), _) => a.to_string(),
                        (None, _) => String::new(),
                    };
                    let (about, about_cut) = if about_text.is_empty() {
                        (Vec::new(), false)
                    } else {
                        wrap(&about_text, LINE, crate::fonts::UI, inner, 1)
                    };
                    if !used.is_empty() {
                        // "12 files, uses a, b".
                        size = names_line(&tr!("{files}, uses", files = size), &used, SMALL, inner);
                    }
                    let title_w = inner - if look == Look::Folder { 0.0 } else { DOT_ROOM };
                    Card {
                        rect: Rectangle::new(Point::ORIGIN, Size::new(w, COMPACT_H)),
                        look,
                        role,
                        title: fit(&name, TITLE - 1.0, crate::fonts::UI_SEMIBOLD, title_w),
                        subtitle: String::new(),
                        about,
                        about_whole: whole(about_cut),
                        chips: Vec::new(),
                        foot: vec![size],
                    }
                }
            }
        })
        .collect();
    for card in &mut cards {
        card.rect.height = card_height(card);
    }

    // The blocks of a row: a group's cards under its name.
    struct Block {
        caption: Option<String>,
        items: Vec<usize>,
    }
    let feature_blocks = || -> Vec<Block> {
        let mut blocks: Vec<Block> = Vec::new();
        let mut placed: HashSet<usize> = HashSet::new();
        let by_name = |name: &str| {
            let key = name.trim().to_lowercase().replace('_', "-");
            middle
                .iter()
                .copied()
                .find(|&i| comps[i].name.to_lowercase().replace('_', "-") == key)
        };
        for (name, members) in groups {
            let items: Vec<usize> = members
                .iter()
                .filter_map(|m| by_name(m))
                .filter(|&i| placed.insert(i))
                .collect();
            if !items.is_empty() {
                blocks.push(Block {
                    caption: Some(name.clone()),
                    items,
                });
            }
        }
        // The rest by what they are, where their kind says (UI, API…).
        let mut by_kind: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut rest: Vec<usize> = Vec::new();
        for &i in middle.iter().filter(|i| !placed.contains(i)) {
            match comps[i].kind {
                Some(k)
                    if roles[i] == Role::Feature && !matches!(k, Kind::Library | Kind::Core) =>
                {
                    by_kind
                        .entry(crate::i18n::lookup(k.label()).to_string())
                        .or_default()
                        .push(i)
                }
                _ => rest.push(i),
            }
        }
        // "Other" last.
        rest.sort_by_key(|&i| roles[i] == Role::Other);
        let named = !blocks.is_empty() || !by_kind.is_empty();
        blocks.extend(by_kind.into_iter().map(|(name, items)| Block {
            caption: Some(name),
            items,
        }));
        if !rest.is_empty() {
            blocks.push(Block {
                caption: named.then(|| tr!("More").to_string()),
                items: rest,
            });
        }
        blocks
    };
    let bottom_blocks = || -> Vec<Block> {
        let mut blocks: Vec<Block> = Vec::new();
        for role in [Role::Core, Role::Data, Role::Macros, Role::Support] {
            let items: Vec<usize> = bottom
                .iter()
                .copied()
                .filter(|&i| roles[i] == role)
                .collect();
            if !items.is_empty() {
                blocks.push(Block {
                    caption: Some(crate::i18n::lookup(role.label()).to_string()),
                    items,
                });
            }
        }
        blocks
    };

    let mut marks: Vec<Mark> = Vec::new();
    let legend: Vec<Role> = [
        Role::App,
        Role::Facade,
        Role::Feature,
        Role::Core,
        Role::Data,
        Role::Macros,
        Role::Support,
    ]
    .into_iter()
    .filter(|r| roles.contains(r))
    .collect();
    let mut y = if legend.is_empty() { 0.0 } else { LEGEND_H };
    // A row's blocks, in shelves across the room: a block that does not
    // fit beside the last goes under it.
    let lay = |blocks: Vec<Block>, y: &mut f32, cards: &mut Vec<Card>, marks: &mut Vec<Mark>| {
        let mut x = x0;
        let mut shelf_h = 0.0f32;
        for block in blocks {
            let whole = block.items.iter().all(|&i| cards[i].look == Look::Whole);
            let (item_w, per_row) = if whole {
                (ww, (((room + GAP) / (ww + GAP)).floor() as usize).max(1))
            } else {
                (cw, cols)
            };
            let across = block.items.len().min(per_row).max(1);
            let bw = across as f32 * item_w + (across as f32 - 1.0) * GAP;
            if x > x0 && x + bw > width + 0.5 {
                *y += shelf_h + SHELF_GAP;
                x = x0;
                shelf_h = 0.0;
            }
            let mut top = *y;
            if let Some(caption) = block.caption {
                marks.push(Mark::Caption {
                    at: Point::new(x, top + CAPTION_H / 2.0 - 2.0),
                    text: fit(&caption, SMALL, crate::fonts::UI_SEMIBOLD, bw),
                });
                top += CAPTION_H;
            }
            let mut row_y = top;
            for row in block.items.chunks(across) {
                let row_h = row
                    .iter()
                    .map(|&i| cards[i].rect.height)
                    .fold(0.0, f32::max);
                for (k, &i) in row.iter().enumerate() {
                    let at = Point::new(x + k as f32 * (item_w + GAP), row_y);
                    let card = &mut cards[i];
                    // Its chips, from the card's own place.
                    let chips_top = at.y
                        + PAD
                        + 18.0
                        + if card.about.is_empty() {
                            0.0
                        } else {
                            4.0 + card.about.len() as f32 * 16.0
                        }
                        + 10.0;
                    for chip in &mut card.chips {
                        chip.0.x += at.x + PAD;
                        chip.0.y += chips_top;
                    }
                    card.rect = Rectangle::new(at, Size::new(item_w, row_h));
                }
                row_y += row_h + GAP;
            }
            let bh = row_y - GAP - *y;
            shelf_h = shelf_h.max(bh);
            x += bw + GROUP_GAP;
        }
        *y += shelf_h;
    };
    let mut drawn_any = false;
    let gap_before = |y: &mut f32, marks: &mut Vec<Mark>, drawn_any: bool| {
        if drawn_any {
            *y += TIER_GAP / 2.0;
            marks.push(Mark::Divider { y: *y });
            *y += TIER_GAP / 2.0;
        }
    };
    if !top.is_empty() {
        let all_apps = top.iter().all(|&i| roles[i] == Role::App);
        let all_facades = top.iter().all(|&i| roles[i] == Role::Facade);
        let name = if all_facades {
            tr!("Facade")
        } else if all_apps {
            tr!("Apps")
        } else {
            tr!("Entry points")
        };
        let start = y;
        marks.push(Mark::Tier {
            y: start,
            name: name.to_string(),
        });
        lay(
            vec![Block {
                caption: None,
                items: top.clone(),
            }],
            &mut y,
            &mut cards,
            &mut marks,
        );
        y = y.max(start + TIER_LABEL_H);
        drawn_any = true;
    }
    if !middle.is_empty() {
        gap_before(&mut y, &mut marks, drawn_any);
        let start = y;
        let blocks = feature_blocks();
        marks.push(Mark::Tier {
            y: start,
            name: tr!("Features").to_string(),
        });
        lay(blocks, &mut y, &mut cards, &mut marks);
        y = y.max(start + TIER_LABEL_H);
        drawn_any = true;
    }
    if !bottom.is_empty() {
        gap_before(&mut y, &mut marks, drawn_any);
        let start = y;
        marks.push(Mark::Tier {
            y: start,
            name: tr!("Foundation").to_string(),
        });
        lay(bottom_blocks(), &mut y, &mut cards, &mut marks);
        y = y.max(start + TIER_LABEL_H);
        drawn_any = true;
    }
    if !foot.is_empty() {
        gap_before(&mut y, &mut marks, drawn_any);
        let start = y;
        marks.push(Mark::Tier {
            y: start,
            name: tr!("Miscellaneous").to_string(),
        });
        lay(
            vec![Block {
                caption: None,
                items: foot.clone(),
            }],
            &mut y,
            &mut cards,
            &mut marks,
        );
        y = y.max(start + TIER_LABEL_H);
    }
    Placed {
        cards,
        marks,
        legend,
        height: y + 4.0,
        width,
    }
}

/// What is under the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hit {
    Card(usize),
    /// A card's part: its chip's index on the card.
    Chip(usize, usize),
    /// A link of the card pointed at, its arrow or its label: the card, and
    /// the link's index among the architecture's. The card stays the one
    /// pointed at, its other arrows drawn.
    Link(usize, usize),
}

impl Hit {
    fn card(self) -> usize {
        match self {
            Hit::Card(i) | Hit::Chip(i, _) | Hit::Link(i, _) => i,
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct ArchState {
    hover: Option<Hit>,
    /// The card whose links are drawn: the last pointed at, kept while the
    /// pointer crosses the room between cards to one of its links; another
    /// card pointed at takes its place, and it goes when the pointer leaves
    /// the diagram or a click lands on nothing.
    focus: Option<usize>,
    /// Where the pointer is on the frame, for the tip.
    pointer: Option<Point>,
    rev: u64,
    /// Whether `zoom`, `pan` and `size` are the diagram's as last drawn:
    /// at first it shows its top, centred across.
    ready: bool,
    /// The zoom the diagram was last drawn at.
    zoom: f32,
    /// Where the diagram's corner is on the frame.
    pan: Vector,
    /// The frame's size, as last drawn.
    size: Size,
    press: Option<Press>,
    /// The diagram is being dragged: the press moved past a click.
    dragging: bool,
    modifiers: iced::keyboard::Modifiers,
}

/// A press on the diagram: where, on what, and how far it has moved since.
#[derive(Debug, Clone, Copy)]
struct Press {
    at: Point,
    hit: Option<Hit>,
    last: Point,
    travel: f32,
}

/// The canvas: the architecture, as [`place`] lays it out, at `zoom`.
pub(crate) struct ArchCanvas<'a> {
    pub arch: &'a Architecture,
    pub placed: Rc<Placed>,
    pub rev: u64,
    pub zoom: f32,
    /// The point on the frame the last zoom was about, kept where it was:
    /// the pointer's; `None`, the frame's middle (the buttons, the keys).
    pub about: Option<Point>,
}

/// The diagram's size at zoom 1: as laid out, and the room round it.
fn content_size(placed: &Placed) -> Size {
    Size::new(placed.width + 2.0 * INSET, placed.height + 2.0 * INSET)
}

/// `pan` kept to where the diagram is seen in a frame of `size`: one
/// smaller than the frame across (or down) is centred in it; one larger
/// cannot be moved past its edges, to show nothing.
fn kept(pan: Vector, content: Size, zoom: f32, size: Size) -> Vector {
    let axis = |at: f32, content: f32, room: f32| {
        if content <= room {
            (room - content) / 2.0
        } else {
            at.clamp(room - content, 0.0)
        }
    };
    Vector::new(
        axis(pan.x, content.width * zoom, size.width),
        axis(pan.y, content.height * zoom, size.height),
    )
}

impl ArchCanvas<'_> {
    fn content(&self) -> Size {
        content_size(&self.placed)
    }

    /// Whether there is more of the diagram than its frame shows.
    fn movable(&self, size: Size) -> bool {
        let c = self.content();
        c.width * self.zoom > size.width + 0.5 || c.height * self.zoom > size.height + 0.5
    }

    /// Where the diagram's corner is drawn in a frame of `size`: where the
    /// state has it — zoomed since, about the point asked, else the
    /// frame's middle — kept to where the diagram is seen.
    fn pan(&self, state: &ArchState, size: Size) -> Vector {
        let zoom = self.zoom;
        let content = self.content();
        let pan = if !state.ready {
            Vector::new((size.width - content.width * zoom) / 2.0, 0.0)
        } else if state.zoom != zoom && state.zoom > 0.0 {
            let middle = |s: Size| Point::new(s.width / 2.0, s.height / 2.0);
            let (from, to) = match self.about {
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

    /// What is under `at` on the frame, the diagram's corner at `pan`, the
    /// card `focus` pointed at till now: its own arrows before the cards
    /// they cross, so the pointer can follow one away from the card.
    fn hit_at(&self, pan: Vector, at: Point, focus: Option<usize>) -> Option<Hit> {
        let at = Point::new(
            (at.x - pan.x) / self.zoom - INSET,
            (at.y - pan.y) / self.zoom - INSET,
        );
        let ways = focus.map(|h| (h, ways_of(self.arch, &self.placed, h)));
        // A label first: it is drawn over the cards.
        if let Some((h, ways)) = &ways
            && let Some(w) = ways
                .iter()
                .find(|w| w.label.as_ref().is_some_and(|(r, _)| r.contains(at)))
        {
            return Some(Hit::Link(*h, w.link));
        }
        if let Some(hit) = self.hit(at) {
            return Some(hit);
        }
        // A line where it is seen: between the cards.
        let (h, ways) = ways?;
        way_at(&ways, at).map(|k| Hit::Link(h, k))
    }

    fn hit(&self, at: Point) -> Option<Hit> {
        for (i, card) in self.placed.cards.iter().enumerate() {
            if !card.rect.contains(at) {
                continue;
            }
            for (k, (chip, _, part)) in card.chips.iter().enumerate() {
                if part.is_some() && chip.contains(at) {
                    return Some(Hit::Chip(i, k));
                }
            }
            return Some(Hit::Card(i));
        }
        None
    }

    /// Where a click on `hit` goes: the part's file, or the one in its
    /// folder it starts from; the card's entry.
    fn target(&self, hit: Hit) -> Option<String> {
        let c = self.arch.components.get(hit.card())?;
        match hit {
            Hit::Chip(i, k) => {
                let part = self.placed.cards[i].chips.get(k)?.2?;
                c.parts.get(part).map(|p| p.open.clone())
            }
            Hit::Link(..) => None,
            Hit::Card(_) => c
                .entry
                .clone()
                .or_else(|| c.parts.first().map(|p| p.open.clone())),
        }
    }
}

/// `hit` is what the pointer is on: a card's own hit takes the links drawn
/// to it; nothing leaves them as they were.
fn point_at(state: &mut ArchState, hit: Option<Hit>) {
    if let Some(hit) = hit {
        state.focus = Some(hit.card());
    }
    state.hover = hit;
}

impl canvas::Program<Message> for ArchCanvas<'_> {
    type State = ArchState;

    fn update(
        &self,
        state: &mut ArchState,
        event: &iced::Event,
        bounds: Rectangle,
        cursor: iced::advanced::mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        use iced::mouse;
        use iced::widget::canvas::Action;
        if state.rev != self.rev {
            // The architecture read anew: what was under the pointer may
            // be another card; where the diagram was moved to is kept.
            state.rev = self.rev;
            state.hover = None;
            state.focus = None;
            state.press = None;
            state.dragging = false;
        }
        // The card whose links are drawn, which the pointer may be on.
        let focus = state.focus;
        // The zoom asked for, and the frame's size, taken up.
        let size = bounds.size();
        let pan = self.pan(state, size);
        let zoomed = state.ready && state.zoom != self.zoom;
        let moved = !state.ready || zoomed || pan != state.pan || state.size != size;
        state.pan = pan;
        state.zoom = self.zoom;
        state.size = size;
        state.ready = true;
        if zoomed && !state.dragging {
            point_at(
                state,
                state.pointer.and_then(|at| self.hit_at(pan, at, focus)),
            );
        }
        let action = match event {
            iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(m)) => {
                state.modifiers = *m;
                None
            }
            iced::Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let at = cursor.position_in(bounds)?;
                if state.modifiers.command() || state.modifiers.control() {
                    // Zoomed about the pointer, as a map is.
                    let steps = match delta {
                        mouse::ScrollDelta::Lines { y, .. } => *y,
                        mouse::ScrollDelta::Pixels { y, .. } => *y / 50.0,
                    };
                    let factor = 1.1f32.powf(steps.clamp(-3.0, 3.0));
                    return Some(
                        Action::publish(Message::Overview(OverviewMsg::ArchZoomBy {
                            factor,
                            about: Some(at),
                        }))
                        .and_capture(),
                    );
                }
                // The wheel moves the diagram while there is more of it
                // that way, then the page, as a scrolled box in a page does.
                let shift = state.modifiers.shift();
                let step = match *delta {
                    mouse::ScrollDelta::Lines { x, y } => {
                        // macOS turns a wheel held with Shift itself.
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
                let next = kept(state.pan + step, self.content(), self.zoom, size);
                let by = next - state.pan;
                if by.x.abs() < 0.01 && by.y.abs() < 0.01 {
                    return None;
                }
                state.pan = next;
                point_at(state, self.hit_at(next, at, focus));
                Some(Action::request_redraw().and_capture())
            }
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let at = cursor.position_in(bounds)?;
                state.press = Some(Press {
                    at,
                    hit: self.hit_at(state.pan, at, focus),
                    last: at,
                    travel: 0.0,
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
                    // Past a click: the diagram follows the pointer, from
                    // where it was pressed.
                    let by = if state.dragging { step } else { now - press.at };
                    state.dragging = true;
                    state.hover = None;
                    state.focus = None;
                    state.pan = kept(state.pan + by, self.content(), self.zoom, size);
                    return Some(Action::request_redraw().and_capture());
                }
                let hover = at.and_then(|at| self.hit_at(state.pan, at, focus));
                let mut changed =
                    hover != state.hover || hover.is_some_and(|h| Some(h.card()) != state.focus);
                point_at(state, hover);
                // Off the diagram (onto the page round it): its links go.
                if at.is_none() && state.focus.take().is_some() {
                    changed = true;
                }
                (changed || hover.is_some()).then(Action::request_redraw)
            }
            iced::Event::Mouse(mouse::Event::CursorLeft) => {
                state.pointer = None;
                let was = state.hover.take().is_some() | state.focus.take().is_some();
                was.then(Action::request_redraw)
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let press = state.press.take()?;
                if state.dragging {
                    state.dragging = false;
                    point_at(
                        state,
                        state
                            .pointer
                            .and_then(|at| self.hit_at(state.pan, at, focus)),
                    );
                    return Some(Action::request_redraw().and_capture());
                }
                if press.travel >= CLICK_SLOP {
                    return None;
                }
                // A click on nothing lets the links drawn go.
                let Some(hit) = press.hit else {
                    return state.focus.take().map(|_| Action::request_redraw());
                };
                // A click opens what it was pressed and let go on.
                let over = cursor
                    .position_in(bounds)
                    .and_then(|at| self.hit_at(state.pan, at, focus));
                if over != Some(hit) {
                    return None;
                }
                let rel = self.target(hit)?;
                Some(
                    Action::publish(Message::Editor(EditorMsg::OpenRel { rel, line: None }))
                        .and_capture(),
                )
            }
            _ => None,
        };
        match action {
            Some(a) => Some(a),
            None => moved.then(Action::request_redraw),
        }
    }

    fn draw(
        &self,
        state: &ArchState,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: iced::advanced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let size = bounds.size();
        let pan = self.pan(state, size);
        let placed = &self.placed;
        let lit = state.focus;
        // The card's links, while it is pointed at and the diagram is not
        // being dragged: their lines under the cards — through a faded card
        // faintly, behind a lit one — their heads and words over them.
        let ways = match (lit, state.dragging) {
            (Some(h), false) => ways_of(self.arch, placed, h),
            _ => Vec::new(),
        };
        let on = match state.hover {
            Some(Hit::Link(_, k)) => Some(k),
            _ => None,
        };
        let placing = |frame: &mut Frame| {
            frame.translate(pan);
            frame.scale(self.zoom);
            frame.translate(Vector::new(INSET, INSET));
        };
        let mut under = Frame::new(renderer, size);
        under.with_save(|frame| {
            placing(frame);
            draw_way_lines(frame, &ways, on);
        });
        let mut frame = Frame::new(renderer, size);
        frame.with_save(|frame| {
            frame.translate(pan);
            frame.scale(self.zoom);
            frame.translate(Vector::new(INSET, INSET));
            draw_marks(frame, placed);
            for (i, card) in placed.cards.iter().enumerate() {
                let near = lit.is_some_and(|l| {
                    l == i
                        || self
                            .arch
                            .links
                            .iter()
                            .any(|k| (k.from == l && k.to == i) || (k.to == l && k.from == i))
                });
                let dim = lit.is_some() && !near;
                let chip_hover = match state.hover {
                    Some(Hit::Chip(h, k)) if h == i => Some(k),
                    _ => None,
                };
                draw_card(frame, card, lit == Some(i), dim, chip_hover);
            }
        });
        let mut links = Frame::new(renderer, size);
        links.with_save(|frame| {
            placing(frame);
            draw_way_marks(frame, &ways, on);
        });
        // The tip by the pointer, at its own size whatever the zoom, in a
        // layer over the diagram's (`Layered`): it covers the words under
        // it, and leaves those beside it be.
        let mut over = Frame::new(renderer, size);
        if !state.dragging
            && let (Some(hit), Some(at)) = (state.hover, state.pointer)
            && let Some((at, lines)) = tip(self.arch, placed, hit, at, size)
        {
            draw_tip(&mut over, at, &lines);
        }
        vec![
            under.into_geometry(),
            frame.into_geometry(),
            links.into_geometry(),
            over.into_geometry(),
        ]
    }

    fn mouse_interaction(
        &self,
        state: &ArchState,
        bounds: Rectangle,
        cursor: iced::advanced::mouse::Cursor,
    ) -> iced::advanced::mouse::Interaction {
        use iced::advanced::mouse::Interaction;
        if state.dragging {
            return Interaction::Grabbing;
        }
        match state.hover {
            Some(hit) if self.target(hit).is_some() => Interaction::Pointer,
            _ if cursor.is_over(bounds) && self.movable(bounds.size()) => Interaction::Grab,
            _ => Interaction::default(),
        }
    }
}

fn text(frame: &mut Frame, content: String, at: Point, size: f32, font: iced::Font, color: Color) {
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

/// Where a mark's words are: a group's name, a row's — none for the
/// hairline between rows.
fn words_of(mark: &Mark) -> Option<Rectangle> {
    match mark {
        Mark::Caption { at, text } => Some(Rectangle::new(
            Point::new(at.x - 3.0, at.y - 8.0),
            Size::new(
                super::steady::width_of(text, SMALL, crate::fonts::UI_SEMIBOLD) + 9.0,
                16.0,
            ),
        )),
        Mark::Tier { y, name } => Some(Rectangle::new(
            Point::new(-3.0, *y),
            Size::new(
                super::steady::width_of(name, LINE + 0.5, crate::fonts::UI_SEMIBOLD) + 6.0,
                18.0,
            ),
        )),
        Mark::Divider { .. } => None,
    }
}

/// What the diagram says besides its cards: each row's name and what it
/// is, each group's name, the hairline between rows. Each name on the
/// page's own ground, over the links' lines under it: a line ran through
/// "State" as through no words at all.
fn draw_marks(frame: &mut Frame, placed: &Placed) {
    let hairline = |frame: &mut Frame, from: Point, to: Point| {
        frame.stroke(
            &Shape::line(from, to),
            Stroke::default()
                .with_width(1.0)
                .with_color(theme::with_alpha(theme::border(), 0.7)),
        );
    };
    for mark in &placed.marks {
        if let Some(r) = words_of(mark) {
            frame.fill(
                &Shape::rounded_rectangle(r.position(), r.size(), 4.0.into()),
                theme::bg(),
            );
        }
        match mark {
            Mark::Tier { y, name } => {
                text(
                    frame,
                    fit(name, LINE + 0.5, crate::fonts::UI_SEMIBOLD, LABEL_W),
                    Point::new(0.0, y + 8.0),
                    LINE + 0.5,
                    crate::fonts::UI_SEMIBOLD,
                    theme::fg(),
                );
            }
            Mark::Caption { at, text: words } => {
                text(
                    frame,
                    words.clone(),
                    *at,
                    SMALL,
                    crate::fonts::UI_SEMIBOLD,
                    theme::fg_muted(),
                );
            }
            Mark::Divider { y } => {
                hairline(frame, Point::new(0.0, *y), Point::new(placed.width, *y));
            }
        }
    }
    draw_legend(frame, placed);
}

/// The roles drawn, each its dot and its name, at the top right.
fn draw_legend(frame: &mut Frame, placed: &Placed) {
    if placed.legend.is_empty() {
        return;
    }
    let ui = crate::fonts::UI;
    let words: Vec<String> = placed
        .legend
        .iter()
        .map(|r| crate::i18n::lookup(r.label()).to_string())
        .collect();
    let widths: Vec<f32> = words
        .iter()
        .map(|w| super::steady::width_of(w, SMALL, ui))
        .collect();
    let total: f32 = widths.iter().map(|w| w + 14.0).sum::<f32>()
        + 14.0 * (widths.len().saturating_sub(1)) as f32;
    let mut x = (placed.width - total).max(0.0);
    let y = 8.0;
    for ((role, word), w) in placed.legend.iter().zip(words).zip(widths) {
        frame.fill(
            &Shape::circle(Point::new(x + 4.0, y), 4.0),
            role_color(*role),
        );
        text(
            frame,
            word,
            Point::new(x + 14.0, y),
            SMALL,
            ui,
            theme::dim(),
        );
        x += w + 14.0 + 14.0;
    }
}

/// A card: its role's dot and its name, what it is for, its parts (a whole
/// card's), and its foot — dimmed while another is pointed at and it is
/// not that one's neighbour; ringed while it is pointed at.
/// A side of a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

impl Side {
    /// The way out of the card through it.
    fn out(self) -> Vector {
        match self {
            Side::Top => Vector::new(0.0, -1.0),
            Side::Bottom => Vector::new(0.0, 1.0),
            Side::Left => Vector::new(-1.0, 0.0),
            Side::Right => Vector::new(1.0, 0.0),
        }
    }

    fn opposite(self) -> Side {
        match self {
            Side::Top => Side::Bottom,
            Side::Bottom => Side::Top,
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }

    /// It runs across, a top or a bottom.
    fn across(self) -> bool {
        matches!(self, Side::Top | Side::Bottom)
    }
}

/// The side of `a` that faces `b`: below it, above it, else beside it.
fn facing(a: Rectangle, b: Rectangle) -> Side {
    if b.y >= a.y + a.height - 1.0 {
        Side::Bottom
    } else if b.y + b.height <= a.y + 1.0 {
        Side::Top
    } else if b.center_x() >= a.center_x() {
        Side::Right
    } else {
        Side::Left
    }
}

/// Where along `side` of `r` arrows meet it: short of its corners.
fn span(r: Rectangle, side: Side) -> (f32, f32) {
    if side.across() {
        (r.x + 14.0, r.x + r.width - 14.0)
    } else {
        (r.y + 10.0, r.y + r.height - 10.0)
    }
}

/// `r`'s middle along `side`.
fn middle_along(r: Rectangle, side: Side) -> f32 {
    if side.across() {
        r.center_x()
    } else {
        r.center_y()
    }
}

/// The point on `side` of `r` at `along`.
fn on_side(r: Rectangle, side: Side, along: f32) -> Point {
    match side {
        Side::Top => Point::new(along, r.y),
        Side::Bottom => Point::new(along, r.y + r.height),
        Side::Left => Point::new(r.x, along),
        Side::Right => Point::new(r.x + r.width, along),
    }
}

/// The point at `t` along the curve `c`.
fn bezier(c: &[Point; 4], t: f32) -> Point {
    let u = 1.0 - t;
    let (a, b, d, e) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    Point::new(
        a * c[0].x + b * c[1].x + d * c[2].x + e * c[3].x,
        a * c[0].y + b * c[1].y + d * c[2].y + e * c[3].y,
    )
}

/// The point on the curve `c` about `back` from its end, along it: where an
/// arrow's head, `back` long, sits on its line.
fn head_base(c: &[Point; 4], back: f32) -> Point {
    const STEPS: usize = 64;
    let tip = c[3];
    let mut gone = 0.0;
    let mut last = tip;
    for k in 1..=STEPS {
        let at = bezier(c, 1.0 - k as f32 / STEPS as f32);
        gone += (at.x - last.x).hypot(at.y - last.y);
        if gone >= back {
            return at;
        }
        last = at;
    }
    c[0]
}

/// How far `at` is from the curve `c`.
fn off_curve(c: &[Point; 4], at: Point) -> f32 {
    const STEPS: usize = 28;
    let mut best = f32::MAX;
    let mut last = c[0];
    for k in 1..=STEPS {
        let next = bezier(c, k as f32 / STEPS as f32);
        let (dx, dy) = (next.x - last.x, next.y - last.y);
        let len2 = dx * dx + dy * dy;
        let t = if len2 > 0.0 {
            (((at.x - last.x) * dx + (at.y - last.y) * dy) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let near = Point::new(last.x + t * dx, last.y + t * dy);
        best = best.min((at.x - near.x).hypot(at.y - near.y));
        last = next;
    }
    best
}

/// `r` grown by `by` all round.
fn grown(r: Rectangle, by: f32) -> Rectangle {
    Rectangle::new(
        Point::new(r.x - by, r.y - by),
        Size::new(r.width + 2.0 * by, r.height + 2.0 * by),
    )
}

/// The words on a link's arrow: what the part that uses does with the
/// other, in a word or a name.
fn way_words(l: &architecture::Link, from: Role) -> String {
    match l.calls.first() {
        Some(name) if l.called > 1 => tr!("calls {name}, …", name = name),
        Some(name) => tr!("calls {name}", name = name),
        None if l.dev_only => tr!("uses in tests").to_string(),
        None if from == Role::Facade && l.imports > 0 => tr!("re-exports").to_string(),
        None if l.imports > 0 => tr!("imports").to_string(),
        None => tr!("depends on").to_string(),
    }
}

/// The size of the words on an arrow.
const WAY_SIZE: f32 = 10.5;
/// How far from a card's edge its arrows begin and end.
const WAY_GAP: f32 = 2.0;
/// More links than this on a card, and only those that name what they
/// call carry words.
const BUSY: usize = 6;

/// A link of the card pointed at, as drawn.
#[derive(Debug, Clone)]
struct Way {
    /// The link's index among the architecture's.
    link: usize,
    /// It leaves the card pointed at: the card uses the other.
    out: bool,
    /// Only tests and examples use the other: drawn dashed.
    tests: bool,
    /// The arrow, from the part that uses to the part used.
    curve: [Point; 4],
    /// Its words and where they sit on it, where they have room.
    label: Option<(Rectangle, String)>,
}

/// The links of card `h`: an arrow to each part it uses and from each that
/// uses it, out of the side of the card that faces the other, those through
/// one side spread along it in the order of where they go; each with its
/// words in the room between the cards, the nearest the card pointed at
/// they fit clear of every card and of each other.
fn ways_of(arch: &Architecture, placed: &Placed, h: usize) -> Vec<Way> {
    let cards = &placed.cards;
    let Some(home) = cards.get(h).map(|c| c.rect) else {
        return Vec::new();
    };
    struct End {
        link: usize,
        other: usize,
        out: bool,
        /// The side of the card pointed at it leaves by, and of the other.
        side: Side,
        there: Side,
    }
    let ends: Vec<End> = arch
        .links
        .iter()
        .enumerate()
        .filter_map(|(k, l)| {
            let (other, out) = match (l.from == h, l.to == h) {
                (true, false) => (l.to, true),
                (false, true) => (l.from, false),
                _ => return None,
            };
            let o = cards.get(other)?;
            let side = facing(home, o.rect);
            // Side by side, too near for a line between: an arc over both.
            let near = match side {
                Side::Right => o.rect.x - (home.x + home.width) < 40.0,
                Side::Left => home.x - (o.rect.x + o.rect.width) < 40.0,
                _ => false,
            };
            let (side, there) = if near {
                (Side::Top, Side::Top)
            } else {
                (side, side.opposite())
            };
            Some(End {
                link: k,
                other,
                out,
                side,
                there,
            })
        })
        .collect();
    let mut along = vec![0.0f32; ends.len()];
    for side in [Side::Top, Side::Bottom, Side::Left, Side::Right] {
        let mut on: Vec<usize> = (0..ends.len()).filter(|&e| ends[e].side == side).collect();
        on.sort_by(|&a, &b| {
            let at = |e: usize| middle_along(cards[ends[e].other].rect, side);
            at(a).total_cmp(&at(b)).then(ends[b].out.cmp(&ends[a].out))
        });
        let (lo, hi) = span(home, side);
        let n = on.len();
        for (k, &e) in on.iter().enumerate() {
            along[e] = if n == 1 {
                middle_along(cards[ends[e].other].rect, side).clamp(lo, hi)
            } else {
                lo + (hi - lo) * (k as f32 + 0.5) / n as f32
            };
        }
    }
    // What the diagram says besides its cards — a group's name, a row's —
    // which no label covers.
    let words_on: Vec<Rectangle> = placed.marks.iter().filter_map(words_of).collect();
    let mut labels: Vec<Rectangle> = Vec::new();
    let mut ways: Vec<Way> = Vec::with_capacity(ends.len());
    for (e, end) in ends.iter().enumerate() {
        let o = cards[end.other].rect;
        let side = end.there;
        let (lo, hi) = span(o, side);
        // Straight across where the two face each other; else into the
        // other's middle — two links between the same two side by side.
        let there = if end.side != end.there && (lo..=hi).contains(&along[e]) {
            along[e]
        } else {
            let both = ends.iter().filter(|x| x.other == end.other).count() > 1;
            middle_along(o, side)
                + if both && end.out {
                    -8.0
                } else if both {
                    8.0
                } else {
                    0.0
                }
        };
        let here = on_side(home, end.side, along[e]) + end.side.out() * WAY_GAP;
        let there = on_side(o, side, there) + side.out() * WAY_GAP;
        let (a, na, b, nb) = if end.out {
            (here, end.side.out(), there, side.out())
        } else {
            (there, side.out(), here, end.side.out())
        };
        let bend = if end.side == end.there {
            // An arc over two neighbours: low, under the row above, and
            // high enough that it comes down into the card it points at
            // rather than along its edge.
            ((b.x - a.x).abs() * 0.2).clamp(24.0, 34.0)
        } else {
            // Half the way across, along the way the two face each other:
            // an S that never runs past either end. Half the whole length
            // took a link between two rows 40 px apart and 400 across 120
            // down past the one it left, and back up over the other.
            let across = if na.x == 0.0 {
                (b.y - a.y).abs()
            } else {
                (b.x - a.x).abs()
            };
            (across * 0.5).clamp(12.0, 120.0)
        };
        let curve = [a, a + na * bend, b + nb * bend, b];
        let l = &arch.links[end.link];
        ways.push(Way {
            link: end.link,
            out: end.out,
            tests: l.dev_only && l.calls.is_empty(),
            curve,
            label: None,
        });
    }
    // The heads, which no label covers: one over the end of its line hid
    // which way the line came in.
    let heads: Vec<Rectangle> = ways
        .iter()
        .map(|w| grown(Rectangle::new(w.curve[3], Size::ZERO), 11.0))
        .collect();
    // Each way was made from its end, in order.
    for (way, end) in ways.iter_mut().zip(&ends) {
        let curve = way.curve;
        let l = &arch.links[end.link];
        let from = cards.get(l.from).map_or(Role::Other, |c| c.role);
        let words = fit(&way_words(l, from), WAY_SIZE, crate::fonts::UI, 200.0);
        // Among many links, words only where they name what is called: a
        // "depends on" on each of a dozen arrows says nothing the arrows
        // do not.
        let worded = !l.calls.is_empty() || ends.len() <= BUSY;
        let size = Size::new(
            super::steady::width_of(&words, WAY_SIZE, crate::fonts::UI) + 14.0,
            17.0,
        );
        // In the room between the cards, the nearest the card pointed at
        // there is: the pointer reaches it from the card over no other.
        let mut label = None;
        'placing: for step in (1..24).filter(|_| worded) {
            let near = step as f32 / 24.0;
            let t = if end.out { near } else { 1.0 - near };
            let at = bezier(&curve, t);
            // On the line, else just beside it — right, then left.
            for left in [at.x - size.width / 2.0, at.x + 5.0, at.x - 5.0 - size.width] {
                let r = Rectangle::new(Point::new(left, at.y - size.height / 2.0), size);
                let room = grown(r, 2.0);
                let clear = |q: &Rectangle| room.intersection(q).is_none();
                if r.x >= 0.0
                    && r.x + r.width <= placed.width
                    && cards.iter().all(|c| clear(&c.rect))
                    && words_on.iter().all(clear)
                    && heads.iter().all(clear)
                    && labels.iter().all(clear)
                {
                    labels.push(r);
                    label = Some((r, words));
                    break 'placing;
                }
            }
        }
        way.label = label;
    }
    ways
}

/// The link under `at`: its label, else the arrow nearest, if near.
fn way_at(ways: &[Way], at: Point) -> Option<usize> {
    if let Some(w) = ways
        .iter()
        .find(|w| w.label.as_ref().is_some_and(|(r, _)| r.contains(at)))
    {
        return Some(w.link);
    }
    ways.iter()
        .map(|w| (off_curve(&w.curve, at), w.link))
        .filter(|(d, _)| *d <= 5.0)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, k)| k)
}

/// The colour of a way: the accent where the card pointed at uses the
/// other, quieter where the other uses it; faded beside the one pointed
/// at (`on`).
fn way_colour(w: &Way, on: Option<usize>) -> Color {
    let ink = if w.out {
        theme::accent()
    } else {
        theme::fg_muted()
    };
    theme::with_alpha(
        ink,
        if on.is_some_and(|k| k != w.link) {
            0.5
        } else {
            1.0
        },
    )
}

/// The lines of the card's links, under the cards: each on a halo of the
/// page's colour, clear where two cross; the one pointed at stronger, the
/// rest still there.
fn draw_way_lines(frame: &mut Frame, ways: &[Way], on: Option<usize>) {
    use iced::widget::canvas::LineCap;
    let line = |c: &[Point; 4]| {
        Shape::new(|p| {
            p.move_to(c[0]);
            p.bezier_curve_to(c[1], c[2], c[3]);
        })
    };
    for w in ways {
        frame.stroke(
            &line(&w.curve),
            Stroke::default()
                .with_width(5.0)
                .with_line_cap(LineCap::Round)
                .with_color(theme::with_alpha(theme::bg(), 0.7)),
        );
    }
    for w in ways {
        let hot = on == Some(w.link);
        let colour = way_colour(w, on);
        let mut pen = Stroke::default()
            .with_width(if hot { 2.2 } else { 1.4 })
            .with_line_cap(LineCap::Round)
            .with_color(colour);
        if w.tests {
            pen.line_dash = LineDash {
                segments: &[4.0, 4.0],
                offset: 0,
            };
        }
        frame.stroke(&line(&w.curve), pen);
        frame.fill(&Shape::circle(w.curve[0], 2.2), colour);
    }
}

/// The heads and words of the card's links, over the cards: each head along
/// the way its line comes in; each label on its line, the one pointed at
/// in the text's own colour.
fn draw_way_marks(frame: &mut Frame, ways: &[Way], on: Option<usize>) {
    for w in ways {
        let hot = on == Some(w.link);
        let colour = way_colour(w, on);
        let long = if hot { 8.5 } else { 7.0 };
        // Along the line as it is seen coming in — the last of it the head
        // covers — not along its very end: a curve that turns down in its
        // last few pixels had a head pointing down at the end of a line
        // coming in from the side.
        let tip = w.curve[3];
        let from = head_base(&w.curve, long * 1.4);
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
    for w in ways {
        let Some((r, words)) = &w.label else {
            continue;
        };
        let hot = on == Some(w.link);
        let colour = way_colour(w, None);
        let body = Shape::rounded_rectangle(r.position(), r.size(), (r.height / 2.0).into());
        frame.fill(&body, theme::bg_panel());
        frame.stroke(
            &body,
            Stroke::default()
                .with_width(1.0)
                .with_color(theme::with_alpha(colour, if hot { 0.9 } else { 0.35 })),
        );
        text(
            frame,
            words.clone(),
            Point::new(r.x + 7.0, r.center_y()),
            WAY_SIZE,
            crate::fonts::UI,
            if hot { theme::fg() } else { colour },
        );
    }
}

fn draw_card(frame: &mut Frame, card: &Card, lit: bool, dim: bool, chip_hover: Option<usize>) {
    let fade = if dim { 0.4 } else { 1.0 };
    let a = |col: Color| theme::with_alpha(col, col.a * fade);
    let r = card.rect;
    let body = Shape::rounded_rectangle(r.position(), r.size(), RADIUS.into());
    let folder = card.look == Look::Folder;
    // Its ground whole even when faded: a link's line passes behind it.
    if !folder {
        frame.fill(&body, theme::bg_panel());
    }
    let tint = role_color(card.role);
    let (border, width) = if lit {
        (theme::accent(), 1.6)
    } else {
        (theme::border(), 1.0)
    };
    let mut pen = Stroke::default().with_width(width).with_color(a(border));
    if folder && !lit {
        pen.line_dash = LineDash {
            segments: &[4.0, 3.0],
            offset: 0,
        };
    }
    frame.stroke(&body, pen);
    let x = r.x + PAD;
    let title_y = r.y + PAD + 8.0;
    let name_x = if folder {
        x
    } else {
        frame.fill(&Shape::circle(Point::new(x + 4.0, title_y), 4.0), a(tint));
        x + DOT_ROOM
    };
    let whole = card.look == Look::Whole;
    text(
        frame,
        card.title.clone(),
        Point::new(name_x, title_y),
        if whole { TITLE } else { TITLE - 1.0 },
        crate::fonts::UI_SEMIBOLD,
        a(theme::fg()),
    );
    if whole && !card.subtitle.is_empty() {
        let w = super::steady::width_of(&card.subtitle, SMALL, crate::fonts::UI);
        text(
            frame,
            card.subtitle.clone(),
            Point::new(r.x + r.width - PAD - w, title_y),
            SMALL,
            crate::fonts::UI,
            a(theme::dim()),
        );
    }
    let mut y = title_y + if whole { 22.0 } else { 19.0 };
    for line in &card.about {
        text(
            frame,
            line.clone(),
            Point::new(x, y),
            LINE,
            crate::fonts::UI,
            a(theme::fg_muted()),
        );
        y += 16.0;
    }
    for (k, (at, label, part)) in card.chips.iter().enumerate() {
        let hover = chip_hover == Some(k);
        let shape = Shape::rounded_rectangle(at.position(), at.size(), 5.0.into());
        let fill = if hover {
            theme::with_alpha(theme::accent(), 0.18)
        } else {
            theme::with_alpha(theme::fg(), 0.06)
        };
        frame.fill(&shape, a(fill));
        let ink = match (part, hover) {
            (_, true) => theme::accent(),
            (None, _) => theme::dim(),
            _ => theme::fg_muted(),
        };
        text(
            frame,
            label.clone(),
            Point::new(at.x + 7.0, at.center_y()),
            SMALL,
            crate::fonts::CODE,
            a(ink),
        );
    }
    let lines = card.foot.len();
    for (k, line) in card.foot.iter().enumerate() {
        let from_bottom = (lines - 1 - k) as f32 * 15.0;
        text(
            frame,
            line.clone(),
            Point::new(x, r.y + r.height - PAD - 6.0 - from_bottom),
            SMALL,
            crate::fonts::UI,
            a(theme::dim()),
        );
    }
}

/// Where `c` is round the colour wheel, in degrees.
fn hue_of(c: Color) -> f32 {
    let (max, min) = (c.r.max(c.g).max(c.b), c.r.min(c.g).min(c.b));
    let d = max - min;
    if d < 1e-4 {
        return 0.0;
    }
    if max == c.r {
        ((c.g - c.b) / d).rem_euclid(6.0) * 60.0
    } else if max == c.g {
        ((c.b - c.r) / d + 2.0) * 60.0
    } else {
        ((c.r - c.g) / d + 4.0) * 60.0
    }
}

/// `c` turned `degrees` round the colour wheel, as light and as strong.
fn hue_turned(c: Color, degrees: f32) -> Color {
    let (max, min) = (c.r.max(c.g).max(c.b), c.r.min(c.g).min(c.b));
    let l = (max + min) / 2.0;
    let d = max - min;
    if d < 1e-4 {
        return c;
    }
    let sat = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = (hue_of(c) + degrees).rem_euclid(360.0) / 60.0;
    let chroma = (1.0 - (2.0 * l - 1.0).abs()) * sat;
    let x = chroma * (1.0 - (h.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let m = l - chroma / 2.0;
    Color::from_rgb(r + m, g + m, b + m)
}

/// The tip by the pointer: a card's place, its whole description, what it
/// uses and what uses it; a part's path and size. No words on how to use
/// the diagram: a pointer over a card shows that it opens.
fn tip(
    arch: &Architecture,
    placed: &Placed,
    hit: Hit,
    at: Point,
    room: Size,
) -> Option<(Rectangle, Vec<(String, bool)>)> {
    let i = hit.card();
    let c = &arch.components[i];
    let card = &placed.cards[i];
    let names = |ids: Vec<usize>| -> String {
        ids.iter()
            .map(|&j| arch.components[j].name.clone())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut lines: Vec<(String, bool)> = Vec::new();
    match hit {
        Hit::Chip(_, k) => {
            let part = card
                .chips
                .get(k)
                .and_then(|ch| ch.2)
                .and_then(|p| c.parts.get(p))?;
            lines.push((part.rel.clone(), true));
            if part.dir {
                lines.push((files_said(part.files), false));
            }
        }
        Hit::Link(_, k) => {
            let l = arch.links.get(k)?;
            let name = |i: usize| arch.components.get(i).map_or("", |c| c.name.as_str());
            lines.push((format!("{} → {}", name(l.from), name(l.to)), true));
            if !l.calls.is_empty() {
                let names = l.calls.join(", ");
                let more = l.called.saturating_sub(l.calls.len());
                let said = if more > 0 {
                    trn!(
                        "Calls {names} and 1 more",
                        "Calls {names} and {n} more",
                        more,
                        names = names
                    )
                } else {
                    tr!("Calls {names}", names = names)
                };
                let (wrapped, _) = wrap(&said, LINE, crate::fonts::UI, TIP_W, TIP_LINES);
                lines.extend(wrapped.into_iter().map(|l| (l, false)));
            }
            if l.imports > 0 {
                lines.push((
                    trn!(
                        "Imports it in 1 place",
                        "Imports it in {n} places",
                        l.imports
                    )
                    .to_string(),
                    false,
                ));
            }
            if l.dev_only {
                lines.push((tr!("Only its tests and examples use it").to_string(), false));
            } else if l.calls.is_empty() && l.imports == 0 {
                lines.push((tr!("Listed as a dependency").to_string(), false));
            } else if l.calls.is_empty()
                && placed
                    .cards
                    .get(l.from)
                    .is_some_and(|c| c.role == Role::Facade)
            {
                lines.push((tr!("Re-exports it").to_string(), false));
            }
        }
        Hit::Card(_) => {
            lines.push((
                if c.rel.is_empty() {
                    c.name.clone()
                } else {
                    c.rel.clone()
                },
                true,
            ));
            // All of what the card says in part: its description whole,
            // every part it uses and is used by, what it is built on —
            // the tip said again what the card cut, cut again.
            if let Some(about) = &card.about_whole {
                let (wrapped, _) = wrap(about, LINE, crate::fonts::UI, TIP_W, TIP_LINES);
                lines.extend(wrapped.into_iter().map(|l| (l, false)));
            }
            let uses: Vec<usize> = arch
                .links
                .iter()
                .filter(|l| l.from == i)
                .map(|l| l.to)
                .collect();
            let used_by: Vec<usize> = arch
                .links
                .iter()
                .filter(|l| l.to == i)
                .map(|l| l.from)
                .collect();
            let mut said = |words: String| {
                let (wrapped, _) = wrap(&words, LINE, crate::fonts::UI, TIP_W, TIP_LINES);
                lines.extend(wrapped.into_iter().map(|l| (l, false)));
            };
            if !uses.is_empty() {
                said(tr!("Uses {names}", names = names(uses)).to_string());
            }
            if !used_by.is_empty() {
                said(tr!("Used by {names}", names = names(used_by)).to_string());
            }
            if !c.built_on.is_empty() {
                said(tr!("Built on {libraries}", libraries = c.built_on.join(", ")).to_string());
            }
        }
    }
    let shown: Vec<(String, bool)> = lines
        .into_iter()
        .map(|(l, head)| {
            let font = if head {
                crate::fonts::UI_SEMIBOLD
            } else {
                crate::fonts::UI
            };
            (fit(&l, LINE, font, TIP_W + 20.0), head)
        })
        .collect();
    let w = shown
        .iter()
        .map(|(l, head)| {
            let font = if *head {
                crate::fonts::UI_SEMIBOLD
            } else {
                crate::fonts::UI
            };
            super::steady::width_of(l, LINE, font)
        })
        .fold(0.0, f32::max)
        + 20.0;
    let h = shown.len() as f32 * 17.0 + 12.0;
    let mut x = at.x + 14.0;
    if x + w > room.width {
        x = (at.x - w - 10.0).max(0.0);
    }
    let mut y = at.y + 18.0;
    if y + h > room.height {
        y = (at.y - h - 8.0).max(0.0);
    }
    Some((Rectangle::new(Point::new(x, y), Size::new(w, h)), shown))
}

/// How wide a tip's lines run, and the most lines one of its texts takes.
const TIP_W: f32 = 420.0;
const TIP_LINES: usize = 24;

fn draw_tip(frame: &mut Frame, at: Rectangle, shown: &[(String, bool)]) {
    let (x, y) = (at.x, at.y);
    let shape = Shape::rounded_rectangle(at.position(), at.size(), 6.0.into());
    frame.fill(&shape, theme::raised());
    frame.stroke(
        &shape,
        Stroke::default()
            .with_width(1.0)
            .with_color(theme::border()),
    );
    for (k, (line, head)) in shown.iter().enumerate() {
        let (font, color) = if *head {
            (crate::fonts::UI_SEMIBOLD, theme::fg())
        } else {
            (crate::fonts::UI, theme::fg_muted())
        };
        text(
            frame,
            line.clone(),
            Point::new(x + 10.0, y + 6.0 + 17.0 * (k as f32 + 0.5)),
            LINE,
            font,
            color,
        );
    }
}

/// The zoom that shows all of a diagram of `content` size in a frame at
/// most `room` big — at most its own size: it was laid out to be read at it.
fn fit_zoom(content: Size, room: Size) -> f32 {
    (room.width / content.width.max(1.0))
        .min(room.height / content.height.max(1.0))
        .clamp(MIN_ZOOM, 1.0)
}

/// The frame's height, inside its line, for a diagram of `content` size at
/// `zoom`: as tall as the diagram, at most `most`, and not much less than
/// it is at its own size.
fn frame_height(content: Size, zoom: f32, most: f32) -> f32 {
    let floor = content.height.min(MIN_FRAME_H);
    (content.height * zoom).max(floor).min(most.max(floor))
}

/// A section's heading on the overview, as its written sections' are
/// (`## What it does`): the prose's own face at a heading's size.
pub(crate) fn section_heading<'a>(words: &'a str) -> Element<'a, Message> {
    iced::widget::text(words)
        .size(theme::PROSE_SIZE * theme::PROSE_HEADING_SCALE[1])
        .font(crate::fonts::UI)
        .color(theme::fg())
        .into()
}

/// The overview's architecture: its title, with how to read it behind an ⓘ
/// beside it and the zoom's buttons at its end, and the diagram in a frame
/// `width` wide, at most as tall as a page `height` tall shows — or
/// nothing, with no source to draw.
pub(crate) fn architecture_section(
    app: &App,
    width: f32,
    height: f32,
) -> Option<Element<'_, Message>> {
    let arch = app.proj.overview.architecture.as_ref()?;
    if arch.components.is_empty() {
        return None;
    }
    let rev = app.proj.overview.arch_rev;
    let inner = (width - 2.0 * BORDER).max(0.0);
    // The features by purpose, as the overview names them.
    let groups: Vec<(String, Vec<String>)> = app
        .proj
        .overview
        .content
        .as_ref()
        .map(|o| {
            o.groups
                .iter()
                .map(|g| (g.name.clone(), g.members.clone()))
                .collect()
        })
        .unwrap_or_default();
    // What each is for, as the overview says it in its language.
    let abouts: Vec<(String, String)> = app
        .proj
        .overview
        .content
        .as_ref()
        .map(|o| {
            o.abouts
                .iter()
                .map(|a| (a.name.clone(), a.about.clone()))
                .collect()
        })
        .unwrap_or_default();
    let placed = placed(arch, &groups, &abouts, rev, (inner - 2.0 * INSET).max(0.0));
    let content = content_size(&placed);
    let zoom = app.proj.overview.arch_zoom.zoom;
    let most = (height - HEAD_ROOM - 2.0 * BORDER).max(MIN_FRAME_H);
    let frame_h = frame_height(content, zoom, most);
    let fit = fit_zoom(content, Size::new(inner, most));
    let to = |z: f32| {
        Message::Overview(OverviewMsg::ArchZoom {
            zoom: z,
            about: None,
        })
    };
    let keys = |action| Some(app.keymap.chord(action).caps());
    // Each a quiet icon named by its tip, as the map's controls are; one
    // that would do nothing is drawn faint, and does nothing.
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
    // As wide at every zoom: the buttons beside it stay where they are.
    let actual = super::chrome_tip(
        button(
            iced::widget::text(percent)
                .size(ts::SMALL)
                .color(theme::fg_muted())
                .width(Fill)
                .height(Fill)
                .align_x(iced::Center)
                .align_y(iced::Center),
        )
        .style(theme::icon_button(false))
        .padding([0, 2])
        .width(48)
        .height(24)
        .on_press_maybe(
            (!near(zoom, 1.0)).then(|| super::heard::said(tr!("Actual size"), to(1.0))),
        ),
        tr!("Actual size"),
        keys(crate::keymap::Action::ZoomReset),
    );
    let controls = iced::widget::row![
        icon(
            Glyph::Minus,
            tr!("Zoom out"),
            (zoom > MIN_ZOOM * 1.001).then(|| to(zoom_step(zoom, false))),
            keys(crate::keymap::Action::ZoomOut),
        ),
        actual,
        icon(
            Glyph::Plus,
            tr!("Zoom in"),
            (zoom < MAX_ZOOM * 0.999).then(|| to(zoom_step(zoom, true))),
            keys(crate::keymap::Action::ZoomIn),
        ),
        icon(
            Glyph::Recenter,
            tr!("Fit to view"),
            (!near(zoom, fit)).then(|| to(fit)),
            None,
        ),
    ]
    .spacing(2)
    .align_y(iced::Center);
    let about = app.proj.overview.arch_zoom.about;
    let diagram = super::layered::Layered::new(ArchCanvas {
        arch,
        placed,
        rev,
        zoom,
        about,
    })
    .width(Fill)
    .height(iced::Length::Fixed(frame_h));
    // The diagram's frame: where it is cut, when there is more of it than
    // the page shows, reads as a window onto it.
    let framed =
        container(diagram)
            .padding(BORDER)
            .width(Fill)
            .style(|_| iced::widget::container::Style {
                border: iced::Border {
                    color: theme::with_alpha(theme::border(), 0.8),
                    width: BORDER,
                    radius: RADIUS.into(),
                },
                ..Default::default()
            });
    Some(
        iced::widget::column![
            iced::widget::row![
                section_heading(tr!("Architecture")),
                iced::widget::Space::new().width(Fill),
                controls,
            ]
            .spacing(6)
            .align_y(iced::Center),
            framed,
        ]
        .spacing(8)
        .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::mouse::Cursor;
    use iced::mouse::{Button, Event as Mouse, ScrollDelta};
    use iced::widget::canvas::Program;

    /// `app` over `core` — and, `tall`, eight more under them — each
    /// opening its own main file; laid out 800 wide.
    fn fixture(tall: bool) -> (Architecture, Rc<Placed>) {
        crate::fonts::load();
        let component = |name: &str| architecture::Component {
            name: name.into(),
            rel: name.into(),
            kind: None,
            language: Some("rust"),
            files: 3,
            about: None,
            detail: None,
            parts: Vec::new(),
            more_parts: 0,
            entry: Some(format!("{name}/main.rs")),
            built_on: Vec::new(),
            members: 1,
        };
        let mut components = vec![component("app"), component("core")];
        let mut links = vec![architecture::Link {
            from: 0,
            to: 1,
            imports: 2,
            calls: vec!["Router::new".into(), "Depot::get".into()],
            called: 5,
            ..Default::default()
        }];
        if tall {
            for k in 0..8 {
                components.push(component(&format!("lib{k}")));
                links.push(architecture::Link {
                    from: components.len() - 2,
                    to: components.len() - 1,
                    imports: 1,
                    ..Default::default()
                });
            }
        }
        let arch = Architecture {
            components,
            links,
            basis: architecture::Basis::Packages,
        };
        let placed = Rc::new(place(&arch, &[], &[], 800.0 - 2.0 * INSET));
        (arch, placed)
    }

    fn canvas(
        arch: &Architecture,
        placed: &Rc<Placed>,
        zoom: f32,
        about: Option<Point>,
    ) -> ArchCanvas<'static> {
        // A test's diagram lives as long as the test: leaked, it is `'static`.
        let arch: &'static Architecture = Box::leak(Box::new(arch.clone()));
        ArchCanvas {
            arch,
            placed: placed.clone(),
            rev: 1,
            zoom,
            about,
        }
    }

    /// The frame: 800 by `h`, somewhere on the page.
    fn frame(h: f32) -> Rectangle {
        Rectangle::new(Point::new(40.0, 120.0), Size::new(800.0, h))
    }

    /// `event` given to `c` with the pointer at `at` on the frame: what it
    /// sent, and whether it kept the event from the page.
    fn send(
        c: &ArchCanvas<'_>,
        state: &mut ArchState,
        bounds: Rectangle,
        event: iced::Event,
        at: Point,
    ) -> (Option<Message>, bool) {
        let cursor = Cursor::Available(Point::new(bounds.x + at.x, bounds.y + at.y));
        match c.update(state, &event, bounds, cursor) {
            Some(action) => {
                let (message, _, status) = action.into_inner();
                (message, status == iced::event::Status::Captured)
            }
            None => (None, false),
        }
    }

    fn moved(at: Point) -> iced::Event {
        iced::Event::Mouse(Mouse::CursorMoved { position: at })
    }

    fn wheel(x: f32, y: f32) -> iced::Event {
        iced::Event::Mouse(Mouse::WheelScrolled {
            delta: ScrollDelta::Pixels { x, y },
        })
    }

    /// The point of the diagram (at zoom 1, inside its room) under `at`.
    fn under(state: &ArchState, at: Point) -> Point {
        Point::new(
            (at.x - state.pan.x) / state.zoom,
            (at.y - state.pan.y) / state.zoom,
        )
    }

    /// The zoom's steps: in and out to the next, from between two to the
    /// nearer that way, and no further than its bounds.
    #[test]
    fn the_zoom_steps_in_and_out_within_its_bounds() {
        assert_eq!(zoom_step(1.0, true), 1.1);
        assert_eq!(zoom_step(1.0, false), 0.9);
        assert_eq!(zoom_step(1.3, true), 1.5);
        assert_eq!(zoom_step(1.3, false), 1.25);
        assert_eq!(zoom_step(MAX_ZOOM, true), MAX_ZOOM);
        assert_eq!(zoom_step(MIN_ZOOM, false), MIN_ZOOM);
    }

    /// The frame is as tall as the diagram, up to the page's height, and
    /// zoomed far out is not a sliver; the fit shows all of it, never
    /// larger than its own size.
    #[test]
    fn the_frame_hugs_the_diagram_up_to_the_page() {
        let content = Size::new(800.0, 600.0);
        assert_eq!(frame_height(content, 1.0, 1000.0), 600.0);
        assert_eq!(frame_height(content, 2.0, 1000.0), 1000.0);
        assert_eq!(frame_height(content, 0.1, 1000.0), MIN_FRAME_H);
        let small = Size::new(800.0, 150.0);
        assert_eq!(
            frame_height(small, 0.5, 1000.0),
            150.0,
            "no taller than it is"
        );
        assert_eq!(fit_zoom(content, Size::new(800.0, 300.0)), 0.5);
        assert_eq!(fit_zoom(content, Size::new(1600.0, 1200.0)), 1.0);
    }

    /// Smaller than its frame, the diagram is in its middle; larger, it
    /// moves no further than its edges.
    #[test]
    fn the_diagram_is_kept_in_its_frame() {
        let content = Size::new(400.0, 300.0);
        let room = Size::new(800.0, 300.0);
        assert_eq!(
            kept(Vector::new(-500.0, 90.0), content, 1.0, room),
            Vector::new(200.0, 0.0)
        );
        assert_eq!(
            kept(Vector::new(-900.0, 90.0), content, 3.0, room),
            Vector::new(-400.0, 0.0)
        );
        assert_eq!(
            kept(Vector::new(-100.0, -200.0), content, 3.0, room),
            Vector::new(-100.0, -200.0)
        );
    }

    /// Zoomed about the pointer, the point of the diagram under it stays
    /// under it; zoomed from the buttons, the one in the frame's middle
    /// stays there.
    #[test]
    fn a_zoom_keeps_the_point_it_is_about_in_place() {
        let (arch, placed) = fixture(false);
        let content = content_size(&placed);
        let bounds = frame(content.height);
        let mut state = ArchState::default();
        let at = Point::new(300.0, 60.0);
        send(
            &canvas(&arch, &placed, 1.0, None),
            &mut state,
            bounds,
            moved(at),
            at,
        );
        let before = under(&state, at);
        // At 2, a page no taller: more of the diagram than the frame
        // shows, down as across.
        let c = canvas(&arch, &placed, 2.0, Some(at));
        send(&c, &mut state, bounds, moved(at), at);
        let after = under(&state, at);
        assert!(
            (before.x - after.x).abs() < 0.01 && (before.y - after.y).abs() < 0.01,
            "{before:?} moved to {after:?}"
        );
        // From the buttons: the middle stays the middle.
        let middle = Point::new(bounds.width / 2.0, bounds.height / 2.0);
        let before = under(&state, middle);
        let c = canvas(&arch, &placed, 2.5, None);
        send(&c, &mut state, bounds, moved(at), at);
        let after = under(&state, middle);
        assert!(
            (before.x - after.x).abs() < 0.01 && (before.y - after.y).abs() < 0.01,
            "{before:?} moved to {after:?}"
        );
    }

    /// The wheel moves a diagram larger than its frame — and is kept from
    /// the page while it does — until its edge, where the page has it; one
    /// the frame shows whole leaves the wheel to the page. With Ctrl held
    /// the wheel zooms, about the pointer.
    #[test]
    fn the_wheel_moves_the_diagram_then_the_page_and_zooms_with_ctrl() {
        let (arch, placed) = fixture(true);
        let content = content_size(&placed);
        // A frame half as tall as the diagram.
        let bounds = frame((content.height / 2.0).round());
        let at = Point::new(300.0, bounds.height / 2.0);
        let c = canvas(&arch, &placed, 1.0, None);
        let mut state = ArchState::default();
        send(&c, &mut state, bounds, moved(at), at);
        assert_eq!(state.pan.y, 0.0, "it opens on its top");
        // Up, at its top: the page's.
        assert!(matches!(
            send(&c, &mut state, bounds, wheel(0.0, 30.0), at),
            (None, false)
        ));
        // Down: the diagram's, step by step, until its bottom.
        assert!(matches!(
            send(&c, &mut state, bounds, wheel(0.0, -30.0), at),
            (None, true)
        ));
        assert_eq!(state.pan.y, -30.0);
        let (_, kept) = send(&c, &mut state, bounds, wheel(0.0, -100_000.0), at);
        assert!(kept);
        assert_eq!(state.pan.y, bounds.height - content.height);
        assert!(matches!(
            send(&c, &mut state, bounds, wheel(0.0, -30.0), at),
            (None, false)
        ));
        // A diagram its frame shows whole: the page's.
        let (arch, placed) = fixture(false);
        let c = canvas(&arch, &placed, 1.0, None);
        let bounds = frame(content_size(&placed).height);
        let mut state = ArchState::default();
        assert!(matches!(
            send(&c, &mut state, bounds, wheel(0.0, -30.0), at),
            (None, false)
        ));
        // Ctrl held: a zoom about the pointer, kept from the page.
        let ctrl = iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(
            iced::keyboard::Modifiers::CTRL,
        ));
        send(&c, &mut state, bounds, ctrl, at);
        match send(&c, &mut state, bounds, wheel(0.0, 50.0), at) {
            (Some(Message::Overview(OverviewMsg::ArchZoomBy { factor, about })), true) => {
                assert!((factor - 1.1).abs() < 1e-4, "{factor}");
                assert_eq!(about, Some(at));
            }
            other => panic!("{other:?}"),
        }
    }

    /// Dragged, a diagram larger than its frame follows the pointer, and
    /// what it was let go on is not opened; a click opens it.
    #[test]
    fn a_drag_moves_the_diagram_and_a_click_opens_a_card() {
        let (arch, placed) = fixture(false);
        let content = content_size(&placed);
        let bounds = frame(content.height * 2.0);
        let c = canvas(&arch, &placed, 2.0, None);
        let mut state = ArchState::default();
        let press = iced::Event::Mouse(Mouse::ButtonPressed(Button::Left));
        let release = iced::Event::Mouse(Mouse::ButtonReleased(Button::Left));
        // The top card's middle, on the frame.
        let card = placed.cards[0].rect;
        let start = Point::new(0.0, 0.0);
        send(&c, &mut state, bounds, moved(start), start);
        let on_card = |state: &ArchState| {
            Point::new(
                state.pan.x + (INSET + card.center_x()) * state.zoom,
                state.pan.y + (INSET + card.center_y()) * state.zoom,
            )
        };
        let at = on_card(&state);
        let pan = state.pan;
        send(&c, &mut state, bounds, moved(at), at);
        send(&c, &mut state, bounds, press.clone(), at);
        let to = Point::new(at.x + 120.0, at.y);
        let (_, kept) = send(&c, &mut state, bounds, moved(to), to);
        assert!(kept && state.dragging);
        assert_eq!(state.pan, Vector::new(pan.x + 120.0, pan.y));
        assert!(
            send(&c, &mut state, bounds, release.clone(), to)
                .0
                .is_none()
        );
        assert!(!state.dragging);
        // A click, where the card is now.
        let at = on_card(&state);
        send(&c, &mut state, bounds, moved(at), at);
        send(&c, &mut state, bounds, press.clone(), at);
        match send(&c, &mut state, bounds, release.clone(), at) {
            (Some(Message::Editor(EditorMsg::OpenRel { rel, .. })), true) => {
                assert_eq!(rel, "app/main.rs");
            }
            other => panic!("{other:?}"),
        }
        // A diagram its frame shows whole does not move; nor does a press
        // moved past a click open what it is let go on.
        let c = canvas(&arch, &placed, 1.0, None);
        let bounds = frame(content.height);
        let mut state = ArchState::default();
        send(&c, &mut state, bounds, moved(start), start);
        let at = on_card(&state);
        let pan = state.pan;
        send(&c, &mut state, bounds, press, at);
        let to = Point::new(at.x + 10.0, at.y);
        send(&c, &mut state, bounds, moved(to), to);
        assert_eq!(state.pan, pan);
        assert!(send(&c, &mut state, bounds, release, to).0.is_none());
    }

    /// A card pointed at draws its links: an arrow to what it uses, out of
    /// the side facing it, with what it calls on it; pointing at the words
    /// keeps the card's links drawn and tells the whole link; the room
    /// between the cards keeps them; leaving the diagram lets them go.
    #[test]
    fn a_cards_links_are_arrows_that_say_what_they_call() {
        let (arch, placed) = fixture(false);
        let content = content_size(&placed);
        let bounds = frame(content.height);
        let c = canvas(&arch, &placed, 1.0, None);
        let mut state = ArchState::default();
        let ways = ways_of(&arch, &placed, 0);
        assert_eq!(ways.len(), 1);
        let way = &ways[0];
        assert!(way.out && !way.tests);
        // Side by side, too near for a line between: an arc over both,
        // from app's top to core's.
        let (app, core) = (placed.cards[0].rect, placed.cards[1].rect);
        let [a, a1, b1, b] = way.curve;
        assert!(
            (app.x..app.x + app.width).contains(&a.x)
                && (core.x..core.x + core.width).contains(&b.x)
                && a.y < app.y
                && b.y < core.y
                && a1.y < a.y
                && b1.y < b.y,
            "{:?}",
            way.curve
        );
        let (label, words) = way.label.clone().expect("words on the arrow");
        assert_eq!(words, "calls Router::new, …");
        for card in &placed.cards {
            assert!(label.intersection(&card.rect).is_none(), "clear of cards");
        }
        let on_frame = |state: &ArchState, p: Point| {
            Point::new(
                state.pan.x + (INSET + p.x) * state.zoom,
                state.pan.y + (INSET + p.y) * state.zoom,
            )
        };
        let start = Point::new(0.0, 0.0);
        send(&c, &mut state, bounds, moved(start), start);
        let at = on_frame(&state, app.center());
        send(&c, &mut state, bounds, moved(at), at);
        assert_eq!((state.hover, state.focus), (Some(Hit::Card(0)), Some(0)));
        // On its words: the link, the card's still.
        let at = on_frame(&state, label.center());
        send(&c, &mut state, bounds, moved(at), at);
        assert_eq!((state.hover, state.focus), (Some(Hit::Link(0, 0)), Some(0)));
        let (_, lines) = tip(&arch, &placed, Hit::Link(0, 0), at, bounds.size()).unwrap();
        let said: Vec<&str> = lines.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(said[0], "app → core");
        assert!(
            said.contains(&"Calls Router::new, Depot::get and 3 more"),
            "{said:?}"
        );
        assert!(said.contains(&"Imports it in 2 places"), "{said:?}");
        // The room beside the cards: nothing under the pointer, the links
        // still drawn.
        let aside = on_frame(&state, Point::new(4.0, core.y + core.height / 2.0));
        send(&c, &mut state, bounds, moved(aside), aside);
        assert_eq!((state.hover, state.focus), (None, Some(0)));
        send(
            &c,
            &mut state,
            bounds,
            iced::Event::Mouse(Mouse::CursorLeft),
            aside,
        );
        assert_eq!(state.focus, None);
        // Off the frame, onto the page round it: they go too.
        let at = on_frame(&state, app.center());
        send(&c, &mut state, bounds, moved(at), at);
        assert_eq!(state.focus, Some(0));
        let off = Point::new(-30.0, -30.0);
        send(&c, &mut state, bounds, moved(off), off);
        assert_eq!((state.hover, state.focus), (None, None));
    }

    /// A link only tests use is drawn dashed, and says so in a word.
    #[test]
    fn a_link_only_tests_use_is_dashed() {
        let (mut arch, _) = fixture(false);
        arch.links[0].calls.clear();
        arch.links[0].called = 0;
        arch.links[0].dev_only = true;
        let placed = Rc::new(place(&arch, &[], &[], 800.0 - 2.0 * INSET));
        let ways = ways_of(&arch, &placed, 1);
        assert_eq!(ways.len(), 1);
        assert!(!ways[0].out && ways[0].tests, "core is used, in tests");
        assert_eq!(
            ways[0].label.as_ref().map(|(_, w)| w.as_str()),
            Some("uses in tests")
        );
    }

    /// A card says what it is for in the overview's words, in the language
    /// the reader chose, over the project's own (a manifest's English, a
    /// summary written in another): on the card, and in its tip, which says
    /// all of the line where the card cut it and nothing of the project's.
    /// Without the overview's words, the project's are said as before.
    #[test]
    fn a_card_says_the_overviews_line_over_the_projects_words() {
        let (mut arch, _) = fixture(false);
        for c in &mut arch.components {
            c.about = Some("The project's own sentence.".into());
            c.detail = Some("The project's own sentence. And all it said after.".into());
        }
        let long = "核心层".repeat(40);
        // Matched by name as the overview's groups are: case aside.
        let abouts = [
            ("APP".to_string(), "整个应用的入口。".to_string()),
            ("core".to_string(), long.clone()),
        ];
        let placed = place(&arch, &[], &abouts, 800.0 - 2.0 * INSET);
        let (app, core) = (&placed.cards[0], &placed.cards[1]);
        assert_eq!(app.about, vec!["整个应用的入口。".to_string()]);
        assert_eq!(app.about_whole, None, "said whole on the card");
        assert!(
            core.about.last().is_some_and(|l| l.ends_with('…')),
            "{:?}",
            core.about
        );
        assert!(core.about[0].starts_with("核心层"), "{:?}", core.about);
        assert_eq!(core.about_whole.as_deref(), Some(long.as_str()));
        let room = Size::new(800.0, 600.0);
        let said = |placed: &Placed, i: usize| -> Vec<String> {
            let (_, lines) =
                tip(&arch, placed, Hit::Card(i), Point::new(10.0, 10.0), room).unwrap();
            lines.into_iter().map(|(l, _)| l).collect()
        };
        let lines = said(&placed, 1);
        assert!(lines[1].starts_with("核心层"), "{lines:?}");
        assert!(
            !lines.iter().any(|l| l.contains("own sentence")),
            "{lines:?}"
        );
        assert!(
            !said(&placed, 0).iter().any(|l| l.contains("own sentence")),
            "nothing of the project's beside the line"
        );
        // No line from the overview: the project's sentence, all it said
        // in the tip.
        let placed = place(&arch, &[], &[], 800.0 - 2.0 * INSET);
        assert_eq!(
            placed.cards[1].about,
            vec!["The project's own sentence.".to_string()]
        );
        assert_eq!(
            placed.cards[1].about_whole.as_deref(),
            Some("The project's own sentence. And all it said after.")
        );
        let lines = said(&placed, 1);
        assert!(
            lines[1].starts_with("The project's own sentence."),
            "{lines:?}"
        );
    }

    /// Turned round the wheel, a colour keeps its lightness and strength.
    #[test]
    fn a_hue_turns_and_keeps_its_strength() {
        let red = Color::from_rgb(0.8, 0.2, 0.2);
        let turned = hue_turned(red, 120.0);
        assert!(
            (turned.g - 0.8).abs() < 1e-3 && (turned.r - 0.2).abs() < 1e-3,
            "{turned:?}"
        );
        assert_eq!(
            hue_turned(Color::from_rgb(0.5, 0.5, 0.5), 90.0),
            Color::from_rgb(0.5, 0.5, 0.5)
        );
    }

    /// In every theme, the roles are told apart by colour — what runs,
    /// what apps use, the features, the core, the macros and the data each
    /// its own hue, from the theme's palette — none of them the grey the
    /// helpers are drawn in.
    #[test]
    fn each_role_has_a_colour_of_its_own_in_every_theme() {
        let roles = [
            Role::App,
            Role::Facade,
            Role::Feature,
            Role::Core,
            Role::Macros,
            Role::Data,
        ];
        for def in theme::THEMES {
            let p = &def.palette;
            let colors: Vec<Color> = roles
                .iter()
                .map(|r| role_color_in(*r, &def.tokens, p))
                .collect();
            let mut unique: Vec<Color> = Vec::new();
            for c in &colors {
                if !unique.contains(c) {
                    unique.push(*c);
                }
            }
            assert_eq!(unique.len(), roles.len(), "{}: {colors:?}", def.id);
            for c in &colors {
                let chroma = c.r.max(c.g).max(c.b) - c.r.min(c.g).min(c.b);
                assert!(chroma >= 0.12 || *c == p.accent, "{}: {c:?}", def.id);
            }
            for (i, a) in colors.iter().enumerate() {
                for (j, b) in colors.iter().enumerate().skip(i + 1) {
                    let d = (hue_of(*a) - hue_of(*b)).abs();
                    assert!(
                        d.min(360.0 - d) >= 36.0,
                        "{}: {:?} and {:?} are near in hue",
                        def.id,
                        roles[i],
                        roles[j]
                    );
                }
            }
        }
    }
}
