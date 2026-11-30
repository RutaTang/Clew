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
use std::collections::{BTreeMap, HashSet};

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
/// Between rows: with a rule said between them, and without.
const RULE_H: f32 = 34.0;
const TIER_GAP: f32 = 22.0;
/// The least a row is tall: its name and what it is.
const TIER_LABEL_H: f32 = 52.0;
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
    /// Whether `about` was cut: the tip says it whole.
    pub about_cut: bool,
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
    /// A row's name and what it is, at the left.
    Tier {
        y: f32,
        name: String,
        note: Vec<String>,
    },
    /// A group's name, over its cards.
    Caption { at: Point, text: String },
    /// What the cards of a row all have to do with the next — said once in
    /// place of an arrow from each.
    Rule { y: f32, text: String },
    /// The line over what is around the code.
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
/// width, and the groups' hash.
type PlacedFor = (u64, u32, u64, Rc<Placed>);

/// Groups of components by purpose, as the overview names them: a name and
/// its members' names.
pub(crate) type Groups = [(String, Vec<String>)];

thread_local! {
    /// The last layout, by the architecture's revision, the width and the
    /// groups: a layout measures every word it wraps, and the view is built
    /// at every frame.
    static PLACED: RefCell<Option<PlacedFor>> = const { RefCell::new(None) };
}

/// `arch` laid out `width` wide, its features in `groups` (cached by
/// `rev`).
pub(crate) fn placed(arch: &Architecture, groups: &Groups, rev: u64, width: f32) -> Rc<Placed> {
    use std::hash::{Hash, Hasher};
    let key = width.round() as u32;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    groups.hash(&mut h);
    let said = h.finish();
    if let Some(hit) = PLACED.with(|p| {
        p.borrow()
            .as_ref()
            .filter(|(r, w, g, _)| *r == rev && *w == key && *g == said)
            .map(|(_, _, _, placed)| placed.clone())
    }) {
        return hit;
    }
    let placed = Rc::new(place(arch, groups, width));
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
/// code — each named at the left, the features and the foundation in
/// groups, and what a whole row has to do with the next said once between
/// them, in place of an arrow from each card.
pub(crate) fn place(arch: &Architecture, groups: &Groups, width: f32) -> Placed {
    let roles = architecture::roles(arch);
    let comps = &arch.components;
    let n = comps.len();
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
    // What a row's cards have to do with the next, said once: the facade
    // uses every feature; every feature uses the core.
    let features: Vec<usize> = middle
        .iter()
        .copied()
        .filter(|&i| roles[i] == Role::Feature)
        .collect();
    let mut said: HashSet<(usize, usize)> = HashSet::new();
    let most = |of: usize| of >= 3;
    let enough = |k: usize, of: usize| k * 5 >= of * 4;
    let mut over_features: Vec<String> = Vec::new();
    for &t in &top {
        let used: Vec<usize> = features.iter().copied().filter(|&f| uses(t, f)).collect();
        if most(features.len()) && enough(used.len(), features.len()) {
            over_features.push(if used.len() == features.len() {
                tr!("{name} uses every feature", name = comps[t].name)
            } else {
                tr!(
                    "{name} uses {count} of the {all} features",
                    name = comps[t].name,
                    count = used.len(),
                    all = features.len()
                )
            });
            said.extend(used.into_iter().map(|f| (t, f)));
        }
    }
    let mut under_features: Vec<String> = Vec::new();
    for &c in bottom.iter().filter(|&&c| roles[c] == Role::Core) {
        let using: Vec<usize> = features.iter().copied().filter(|&f| uses(f, c)).collect();
        if most(features.len()) && enough(using.len(), features.len()) {
            under_features.push(if using.len() == features.len() {
                tr!("every feature uses {name}", name = comps[c].name)
            } else {
                tr!(
                    "{count} of the {all} features use {name}",
                    count = using.len(),
                    all = features.len(),
                    name = comps[c].name
                )
            });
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
                    let (about, about_cut) = match &c.about {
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
                        about_cut,
                        chips: chips_of(c, inner),
                        foot,
                    }
                }
                Look::Compact | Look::Folder => {
                    // What it is, else nothing: its size is said below.
                    let about_text = match (&c.about, architecture::is_other(c)) {
                        (_, true) => {
                            let names: Vec<String> =
                                c.parts.iter().map(|p| p.name.clone()).collect();
                            names_line("", &names, LINE, inner).trim().to_string()
                        }
                        (Some(a), _) => a.clone(),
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
                        about_cut,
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
    let tier_label = |name: String, note: String| -> Vec<String> {
        let (lines, _) = wrap(&note, SMALL, crate::fonts::UI, LABEL_W, 3);
        let _ = name;
        lines
    };
    let mut drawn_any = false;
    let gap_before = |rule: Option<String>, y: &mut f32, marks: &mut Vec<Mark>, drawn_any: bool| {
        if !drawn_any {
            return;
        }
        match rule {
            Some(text) => {
                marks.push(Mark::Rule {
                    y: *y + RULE_H / 2.0,
                    text,
                });
                *y += RULE_H;
            }
            None => *y += TIER_GAP,
        }
    };
    if !top.is_empty() {
        let all_apps = top.iter().all(|&i| roles[i] == Role::App);
        let all_facades = top.iter().all(|&i| roles[i] == Role::Facade);
        let (name, note) = if all_facades {
            (
                tr!("Facade").to_string(),
                tr!("what apps depend on").to_string(),
            )
        } else if all_apps {
            (tr!("Apps").to_string(), tr!("what runs").to_string())
        } else {
            (
                tr!("Entry").to_string(),
                tr!("what runs, and what apps depend on").to_string(),
            )
        };
        let start = y;
        marks.push(Mark::Tier {
            y: start,
            note: tier_label(name.clone(), note),
            name,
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
        let rule = (!over_features.is_empty()).then(|| over_features.join("; "));
        gap_before(rule, &mut y, &mut marks, drawn_any);
        let start = y;
        let blocks = feature_blocks();
        let named = blocks.iter().any(|b| b.caption.is_some());
        let count = middle.len();
        let note = if named {
            trn!("1 part, by purpose", "{n} parts, by purpose", count).to_string()
        } else {
            trn!("1 part", "{n} parts", count).to_string()
        };
        let name = tr!("Features").to_string();
        marks.push(Mark::Tier {
            y: start,
            note: tier_label(name.clone(), note),
            name,
        });
        lay(blocks, &mut y, &mut cards, &mut marks);
        y = y.max(start + TIER_LABEL_H);
        drawn_any = true;
    }
    if !bottom.is_empty() {
        let rule = (!under_features.is_empty()).then(|| under_features.join("; "));
        gap_before(rule, &mut y, &mut marks, drawn_any);
        let start = y;
        let name = tr!("Foundation").to_string();
        marks.push(Mark::Tier {
            y: start,
            note: tier_label(name.clone(), tr!("what the rest is built on").to_string()),
            name,
        });
        lay(bottom_blocks(), &mut y, &mut cards, &mut marks);
        y = y.max(start + TIER_LABEL_H);
        drawn_any = true;
    }
    if !foot.is_empty() {
        if drawn_any {
            y += TIER_GAP / 2.0;
            marks.push(Mark::Divider { y });
            y += TIER_GAP / 2.0;
        }
        let start = y;
        marks.push(Mark::Tier {
            y: start,
            name: tr!("Around the code").to_string(),
            note: Vec::new(),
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
        y = y.max(start + TIER_LABEL_H / 2.0);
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
}

impl Hit {
    fn card(self) -> usize {
        match self {
            Hit::Card(i) | Hit::Chip(i, _) => i,
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct ArchState {
    hover: Option<Hit>,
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

    /// What is under `at` on the frame, the diagram's corner at `pan`.
    fn hit_at(&self, pan: Vector, at: Point) -> Option<Hit> {
        self.hit(Point::new(
            (at.x - pan.x) / self.zoom - INSET,
            (at.y - pan.y) / self.zoom - INSET,
        ))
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
            Hit::Card(_) => c
                .entry
                .clone()
                .or_else(|| c.parts.first().map(|p| p.open.clone())),
        }
    }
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
            state.press = None;
            state.dragging = false;
        }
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
            state.hover = state.pointer.and_then(|at| self.hit_at(pan, at));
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
                state.hover = self.hit_at(next, at);
                Some(Action::request_redraw().and_capture())
            }
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let at = cursor.position_in(bounds)?;
                state.press = Some(Press {
                    at,
                    hit: self.hit_at(state.pan, at),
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
                    state.pan = kept(state.pan + by, self.content(), self.zoom, size);
                    return Some(Action::request_redraw().and_capture());
                }
                let hover = at.and_then(|at| self.hit_at(state.pan, at));
                let changed = hover != state.hover;
                state.hover = hover;
                (changed || hover.is_some()).then(Action::request_redraw)
            }
            iced::Event::Mouse(mouse::Event::CursorLeft) => {
                state.pointer = None;
                state.hover.take().is_some().then(Action::request_redraw)
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let press = state.press.take()?;
                if state.dragging {
                    state.dragging = false;
                    state.hover = state.pointer.and_then(|at| self.hit_at(state.pan, at));
                    return Some(Action::request_redraw().and_capture());
                }
                if press.travel >= CLICK_SLOP {
                    return None;
                }
                // A click opens what it was pressed and let go on.
                let hit = press.hit?;
                let over = cursor
                    .position_in(bounds)
                    .and_then(|at| self.hit_at(state.pan, at));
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
        let lit = state.hover.map(Hit::card);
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
        vec![frame.into_geometry(), over.into_geometry()]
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

/// What the diagram says besides its cards: each row's name and what it
/// is, each group's name, the rules between rows, the line over what is
/// around the code.
fn draw_marks(frame: &mut Frame, placed: &Placed) {
    let x0 = LABEL_W + LABEL_GAP;
    let hairline = |frame: &mut Frame, from: Point, to: Point| {
        frame.stroke(
            &Shape::line(from, to),
            Stroke::default()
                .with_width(1.0)
                .with_color(theme::with_alpha(theme::border(), 0.7)),
        );
    };
    for mark in &placed.marks {
        match mark {
            Mark::Tier { y, name, note } => {
                text(
                    frame,
                    fit(name, LINE + 0.5, crate::fonts::UI_SEMIBOLD, LABEL_W),
                    Point::new(0.0, y + 8.0),
                    LINE + 0.5,
                    crate::fonts::UI_SEMIBOLD,
                    theme::fg(),
                );
                for (k, line) in note.iter().enumerate() {
                    text(
                        frame,
                        line.clone(),
                        Point::new(0.0, y + 26.0 + k as f32 * 15.0),
                        SMALL,
                        crate::fonts::UI,
                        theme::dim(),
                    );
                }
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
            Mark::Rule { y, text: words } => {
                let arrow = "↓";
                text(
                    frame,
                    arrow.to_string(),
                    Point::new(x0, *y),
                    SMALL,
                    crate::fonts::UI,
                    theme::dim(),
                );
                let at = x0 + 16.0;
                let shown = fit(words, SMALL, crate::fonts::UI, placed.width - at - 40.0);
                let w = super::steady::width_of(&shown, SMALL, crate::fonts::UI);
                text(
                    frame,
                    shown,
                    Point::new(at, *y),
                    SMALL,
                    crate::fonts::UI,
                    theme::fg_muted(),
                );
                if at + w + 12.0 < placed.width {
                    hairline(
                        frame,
                        Point::new(at + w + 12.0, *y),
                        Point::new(placed.width, *y),
                    );
                }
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
fn draw_card(frame: &mut Frame, card: &Card, lit: bool, dim: bool, chip_hover: Option<usize>) {
    let fade = if dim { 0.4 } else { 1.0 };
    let a = |col: Color| theme::with_alpha(col, col.a * fade);
    let r = card.rect;
    let body = Shape::rounded_rectangle(r.position(), r.size(), RADIUS.into());
    let folder = card.look == Look::Folder;
    if !folder {
        frame.fill(&body, a(theme::bg_panel()));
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

/// The tip by the pointer: a card's whole description, what it uses and
/// what uses it, and where a click goes; a part's path and size — where it
/// goes, and its lines.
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
            lines.push((
                tr!("Click to open {file}", file = base_name(&part.open)).to_string(),
                false,
            ));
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
            if card.about_cut
                && let Some(about) = &c.about
            {
                let (wrapped, _) = wrap(about, LINE, crate::fonts::UI, 380.0, 6);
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
            if !uses.is_empty() {
                lines.push((tr!("Uses {names}", names = names(uses)).to_string(), false));
            }
            if !used_by.is_empty() {
                lines.push((
                    tr!("Used by {names}", names = names(used_by)).to_string(),
                    false,
                ));
            }
            if let Some(entry) = c
                .entry
                .as_ref()
                .or_else(|| c.parts.first().map(|p| &p.open))
            {
                lines.push((
                    tr!("Click to open {file}", file = base_name(entry)).to_string(),
                    false,
                ));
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
            (fit(&l, LINE, font, 400.0), head)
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

fn base_name(rel: &str) -> &str {
    rel.rsplit_once('/').map_or(rel, |(_, name)| name)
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
    let placed = placed(arch, &groups, rev, (inner - 2.0 * INSET).max(0.0));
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
            tr!("Fit the diagram"),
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
        }];
        if tall {
            for k in 0..8 {
                components.push(component(&format!("lib{k}")));
                links.push(architecture::Link {
                    from: components.len() - 2,
                    to: components.len() - 1,
                    imports: 1,
                });
            }
        }
        let arch = Architecture {
            components,
            links,
            basis: architecture::Basis::Packages,
        };
        let placed = Rc::new(place(&arch, &[], 800.0 - 2.0 * INSET));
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
