//! What the architecture page draws with (`super::archpage`): the zoom's
//! steps, each role's colour, words wrapped and fitted to a width, a
//! diagram kept in its frame, and the curves its arrows are drawn on.

use iced::{Color, Point, Size, Vector};

use super::*;
use crate::architecture::Role;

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

/// `text` in lines at most `max` wide, at most `lines` of them (the last
/// cut with an ellipsis), and whether any was cut.
pub(crate) fn wrap(
    text: &str,
    size: f32,
    font: iced::Font,
    max: f32,
    lines: usize,
) -> (Vec<String>, bool) {
    let width = |s: &str| super::steady::width_of(s, size, font);
    // Words, and in a language written without spaces, its characters:
    // a mark that closes (、。，）) kept with the character before it, one
    // that opens (（「) with the character after it, as such a language
    // breaks its lines.
    let mut tokens: Vec<String> = Vec::new();
    for word in text.split(' ') {
        if word.chars().any(wide) {
            let first = tokens.len();
            let mut run = String::new();
            for c in word.chars() {
                if run.is_empty() && no_line_starts_with(c) && tokens.len() > first {
                    if let Some(last) = tokens.last_mut() {
                        last.push(c);
                    }
                    continue;
                }
                run.push(c);
                if wide(c) && !no_line_ends_with(c) {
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
    let said = |line: &[String]| line.concat().trim_end().to_string();
    let mut laid: Vec<Vec<String>> = Vec::new();
    let mut line: Vec<String> = Vec::new();
    let mut cut = false;
    for token in tokens {
        let candidate = format!("{}{token}", line.concat());
        if width(candidate.trim_end()) <= max || line.is_empty() {
            line.push(token);
            continue;
        }
        laid.push(std::mem::take(&mut line));
        line.push(token);
        if laid.len() == lines {
            cut = true;
            break;
        }
    }
    if !cut && !said(&line).is_empty() {
        laid.push(line);
    }
    // A last line of one character alone takes the one before it down
    // with it, when the two are of one word.
    if !cut && (2..=lines).contains(&laid.len()) {
        let n = laid.len();
        let lone = laid[n - 1].len() == 1 && {
            let mut said = laid[n - 1][0]
                .trim_end()
                .chars()
                .filter(|&c| !no_line_starts_with(c));
            said.next().is_some_and(wide) && said.next().is_none()
        };
        let glued = laid[n - 2].len() > 1
            && laid[n - 2]
                .last()
                .is_some_and(|t| !t.ends_with(' ') && t.chars().any(wide));
        if lone
            && glued
            && let Some(t) = laid[n - 2].pop()
        {
            laid[n - 1].insert(0, t);
        }
    }
    let mut out: Vec<String> = laid.iter().map(|l| said(l)).collect();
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

/// A character of a language written without spaces between its words,
/// or one of its marks.
pub(super) fn wide(c: char) -> bool {
    c as u32 >= 0x2E80
}

/// A mark no line begins with: one that closes what is before it.
fn no_line_starts_with(c: char) -> bool {
    matches!(
        c,
        '、' | '。'
            | '，'
            | '．'
            | '：'
            | '；'
            | '？'
            | '！'
            | '）'
            | '」'
            | '』'
            | '】'
            | '〉'
            | '》'
            | '〕'
            | '］'
            | '｝'
            | '・'
            | 'ー'
            | '…'
            | '々'
            | '”'
            | '’'
            | ','
            | '.'
            | ':'
            | ';'
            | '?'
            | '!'
            | ')'
            | ']'
            | '}'
            | '%'
    )
}

/// A mark no line ends with: one that opens what is after it.
fn no_line_ends_with(c: char) -> bool {
    matches!(
        c,
        '（' | '「'
            | '『'
            | '【'
            | '〈'
            | '《'
            | '〔'
            | '［'
            | '｛'
            | '“'
            | '‘'
            | '('
            | '['
            | '{'
    )
}

/// `text` cut to `max` wide, an ellipsis where it was cut.
pub(crate) fn fit(text: &str, size: f32, font: iced::Font, max: f32) -> String {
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

/// `pan` kept to where the diagram is seen in a frame of `size`: one
/// smaller than the frame across (or down) is centred in it; one larger
/// cannot be moved past its edges, to show nothing.
pub(crate) fn kept(pan: Vector, content: Size, zoom: f32, size: Size) -> Vector {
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

/// The point at `t` along the curve `c`.
pub(crate) fn bezier(c: &[Point; 4], t: f32) -> Point {
    let u = 1.0 - t;
    let (a, b, d, e) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    Point::new(
        a * c[0].x + b * c[1].x + d * c[2].x + e * c[3].x,
        a * c[0].y + b * c[1].y + d * c[2].y + e * c[3].y,
    )
}

/// The point on the curve `c` about `back` from its end, along it: where an
/// arrow's head, `back` long, sits on its line.
pub(crate) fn head_base(c: &[Point; 4], back: f32) -> Point {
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
pub(crate) fn hue_turned(c: Color, degrees: f32) -> Color {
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

/// A section's heading on the overview, as its written sections' are
/// (`## What it does`): the prose's own face at a heading's size.
pub(crate) fn section_heading<'a>(words: &'a str) -> Element<'a, Message> {
    iced::widget::text(words)
        .size(theme::PROSE_SIZE * theme::PROSE_HEADING_SCALE[1])
        .font(crate::fonts::UI)
        .color(theme::fg())
        .into()
}

/// Room over a page's section heading ([`page_section`]): a section stands
/// apart from the one before it.
const PAGE_SECTION_ABOVE: f32 = 18.0;
/// Room under it: less than over it, so it is read with what it heads.
const PAGE_SECTION_BELOW: f32 = 6.0;

/// A section's heading on a page over the code — the Overview's, the
/// Glossary's kinds, Code Statistics' tables, a plugin's page: the
/// overview's [`section_heading`] with its room round it, one look on
/// every page (each drew its own, at four sizes and in two colours).
pub(crate) fn page_section<'a>(words: &'a str) -> Element<'a, Message> {
    iced::widget::container(section_heading(words))
        .padding(iced::Padding {
            top: PAGE_SECTION_ABOVE,
            bottom: PAGE_SECTION_BELOW,
            ..iced::Padding::ZERO
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// Words in a language written without spaces break as it breaks its
    /// lines: no line starts with a mark that closes, none ends with one
    /// that opens, and a last character is not left alone on its line.
    #[test]
    fn chinese_lines_break_where_chinese_breaks_them() {
        crate::fonts::load();
        let (size, font) = (13.0, crate::fonts::UI);
        let w = |s: &str| crate::ui::steady::width_of(s, size, font);

        let text = "按 feature 启用的缓存、压缩、CORS、限流等中间件";
        let (lines, _) = wrap(text, size, font, w("按 feature 启用的缓存、压缩") + 0.5, 3);
        assert!(lines.len() > 1, "{lines:?}");
        for l in &lines[1..] {
            let first = l.chars().next().unwrap();
            assert!(!no_line_starts_with(first), "{lines:?}");
        }
        assert_eq!(lines.concat(), text);

        let text = "按需加载（缓存）的中间件";
        let (lines, _) = wrap(text, size, font, w("按需加载（") + 0.5, 3);
        for l in &lines {
            assert!(!l.ends_with('（'), "{lines:?}");
        }

        let text = "把宏元数据串成 OpenAPI 文档";
        let (lines, cut) = wrap(text, size, font, w("把宏元数据串成 OpenAPI 文") + 0.5, 2);
        assert!(!cut);
        assert_eq!(lines, ["把宏元数据串成 OpenAPI", "文档"]);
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
