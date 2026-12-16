//! A term's tree set as TeX: names in the faces mathematics gives them,
//! fractions over a bar, powers raised, binders under their operators —
//! in pieces a line may be broken between.
//!
//! Everything written is ASCII TeX the KaTeX fonts hold a glyph for. A
//! character with no such TeX fails the term: a symbol drawn from some
//! font of the machine's, or not drawn at all, would be a formula that
//! says something else.

use std::collections::HashSet;

use super::lex::{lowered, raised, subscript};
use super::parse::{Binder, Bracket, Expr, Extra, Fence, Group, Known, LEAD, MAX, Prefix, infix};
use super::sugar::{DEFINED, bare, namespaced};

/// The first of the characters that mark where a line may be broken: one
/// for each level, the lowest the best place. Private-use, so none is in
/// any TeX written here.
const BREAK: u32 = 0xE000;
/// How many levels there are.
const LEVELS: u32 = 64;
/// How much deeper a break inside brackets is than one outside them.
const NEST: u32 = 8;
/// A piece is not cut further once it is about this many ems wide.
const PIECE_EMS: f32 = 11.0;

/// TeX being written, and whether it stands taller than a line of text
/// (a fraction, an operator with limits): brackets round it grow.
struct Out {
    tex: String,
    tall: bool,
}

impl Out {
    fn flat(tex: impl Into<String>) -> Out {
        Out {
            tex: tex.into(),
            tall: false,
        }
    }
}

/// One piece of a formula: TeX that stands alone, and how far out in the
/// formula the break before it lies — `0` between the sides of its
/// outermost operator, more inside them. A line is best broken where the
/// rank is least: at the `∧` before the `=` on either side of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub tex: String,
    pub rank: u8,
}

/// `tex` with no place to break it: what goes inside a group.
fn solid(tex: &str) -> String {
    tex.chars().filter(|c| !is_break(*c)).collect()
}

fn is_break(c: char) -> bool {
    (BREAK..BREAK + LEVELS).contains(&(c as u32))
}

struct Printer {
    /// The names known to be defined, by their first part: set upright.
    known: HashSet<String>,
    /// How deep inside a raised or lowered group: no fraction bar there.
    script: u32,
    /// How deep inside brackets.
    depth: u32,
}

/// `e` as TeX, cut into pieces. `None` when something in it has no TeX.
/// What is named in `known` is defined, not a variable.
pub(super) fn pieces(e: &Expr, known: HashSet<String>) -> Option<Vec<Piece>> {
    let mut p = Printer {
        known,
        script: 0,
        depth: 0,
    };
    let out = p.term(e)?;
    let tex = out.tex;
    if !tex.chars().all(|c| c.is_ascii() || is_break(c)) {
        return None;
    }
    let mut pieces = Vec::new();
    cut(&tex, false, false, 0, 0, &mut pieces);
    Some(pieces)
}

/// `tex` into `pieces`, broken at its lowest level while it is wide.
/// An empty group stands where a piece was cut from its neighbour (`before`
/// it, `after` it), so the space an operator or a comma keeps on that
/// side is still there.
///
/// Each piece is given the rank of the break before it: `rank` for the
/// parts this cut makes, one more for those cut out of them, and `lead`
/// — the break the whole of `tex` came after — for the first.
fn cut(tex: &str, before: bool, after: bool, lead: u8, rank: u8, pieces: &mut Vec<Piece>) {
    let lowest = tex.chars().filter(|c| is_break(*c)).min();
    match lowest {
        Some(level) if ems(tex) > PIECE_EMS => {
            let parts: Vec<&str> = tex
                .split(level)
                .filter(|part| !solid(part).trim().is_empty())
                .collect();
            let last = parts.len().saturating_sub(1);
            for (i, part) in parts.into_iter().enumerate() {
                let lead = if i == 0 { lead } else { rank };
                let inner = rank.saturating_add(1);
                cut(
                    part,
                    before || i > 0,
                    after || i < last,
                    lead,
                    inner,
                    pieces,
                );
            }
        }
        _ => {
            let mut piece = String::new();
            if before {
                piece.push_str("{}");
            }
            piece.push_str(solid(tex).trim());
            if after {
                piece.push_str("{}");
            }
            pieces.push(Piece {
                tex: piece,
                rank: lead,
            });
        }
    }
}

/// About how wide `tex` sets, in ems: enough to tell a short formula from
/// one that needs breaking. What is raised or lowered counts small, and
/// what is under a fraction's bar as the wider of the two.
fn ems(tex: &str) -> f32 {
    let chars: Vec<char> = tex.chars().collect();
    span(&chars, &mut 0, false)
}

/// The width of `chars` from `*i` to the end of the group it is in.
fn span(chars: &[char], i: &mut usize, group: bool) -> f32 {
    let mut width = 0.0;
    // One thing after `^`, `_` or a command that takes it: a group, a
    // command, or a character.
    fn one(chars: &[char], i: &mut usize) -> f32 {
        while chars.get(*i) == Some(&' ') {
            *i += 1;
        }
        match chars.get(*i) {
            Some('{') => {
                *i += 1;
                span(chars, i, true)
            }
            Some('\\') => {
                let from = *i;
                *i += 1;
                while chars.get(*i).is_some_and(|c| c.is_ascii_alphabetic()) {
                    *i += 1;
                }
                if *i == from + 1 {
                    *i += 1;
                }
                0.6
            }
            Some(_) => {
                *i += 1;
                0.52
            }
            None => 0.0,
        }
    }
    while let Some(&c) = chars.get(*i) {
        *i += 1;
        match c {
            '}' if group => return width,
            '{' => width += span(chars, i, true),
            '^' | '_' => width += 0.7 * one(chars, i),
            '\\' => {
                let from = *i;
                while chars.get(*i).is_some_and(|c| c.is_ascii_alphabetic()) {
                    *i += 1;
                }
                let name: String = chars[from..*i].iter().collect();
                if name.is_empty() {
                    // A spacing command or an escaped character.
                    width += match chars.get(*i) {
                        Some(';' | ' ') => 0.3,
                        Some(',' | '!') => 0.1,
                        _ => 0.5,
                    };
                    *i += 1;
                    continue;
                }
                width += match name.as_str() {
                    "frac" | "binom" => {
                        let (a, b) = (one(chars, i), one(chars, i));
                        a.max(b) + 0.3
                    }
                    "mathrm" | "mathit" | "mathbb" | "mathcal" | "mathfrak" | "mathsf"
                    | "mathbf" | "operatorname" | "text" | "left" | "right" | "sqrt"
                    | "overline" | "limits" | "mathbin" | "mathrel" | "mathord" | "pmod"
                    | "texttt" | "middle" => 0.0,
                    "begin" | "end" => {
                        one(chars, i);
                        0.5
                    }
                    "to" | "le" | "ge" | "ne" | "in" | "notin" | "land" | "lor" | "mapsto"
                    | "leftrightarrow" | "subseteq" | "subset" | "equiv" | "mid" | "cdot"
                    | "times" | "cup" | "cap" | "circ" | "bullet" | "simeq" | "cong" => 1.3,
                    "sum" | "prod" | "int" | "bigcup" | "bigcap" | "lim" | "bigoplus" | "sup"
                    | "inf" => 1.4,
                    _ => 0.6,
                };
            }
            '&' | ' ' => {}
            '=' | '<' | '>' | '+' | '-' => width += 1.3,
            c if is_break(c) => {}
            _ => width += 0.52,
        }
    }
    width
}

/// A Greek letter's command.
fn greek(c: char) -> Option<&'static str> {
    Some(match c {
        'α' => "\\alpha",
        'β' => "\\beta",
        'γ' => "\\gamma",
        'δ' => "\\delta",
        'ε' => "\\varepsilon",
        'ϵ' => "\\epsilon",
        'ζ' => "\\zeta",
        'η' => "\\eta",
        'θ' => "\\theta",
        'ϑ' => "\\vartheta",
        'ι' => "\\iota",
        'κ' => "\\kappa",
        'μ' => "\\mu",
        'ν' => "\\nu",
        'ξ' => "\\xi",
        'π' => "\\pi",
        'ρ' => "\\rho",
        'ϱ' => "\\varrho",
        'σ' => "\\sigma",
        'ς' => "\\varsigma",
        'τ' => "\\tau",
        'υ' => "\\upsilon",
        'φ' => "\\varphi",
        'ϕ' => "\\phi",
        'χ' => "\\chi",
        'ψ' => "\\psi",
        'ω' => "\\omega",
        'Γ' => "\\Gamma",
        'Δ' => "\\Delta",
        'Θ' => "\\Theta",
        'Λ' => "\\Lambda",
        'Ξ' => "\\Xi",
        'Υ' => "\\Upsilon",
        'Φ' => "\\Phi",
        'Ψ' => "\\Psi",
        'Ω' => "\\Omega",
        _ => return None,
    })
}

/// One letter of a name as TeX: its own letter, a Greek letter's command,
/// or the face a mathematical alphabet's letter is in.
fn letter(c: char) -> Option<String> {
    if c.is_ascii_alphanumeric() {
        return Some(c.to_string());
    }
    if let Some(command) = greek(c) {
        return Some(command.to_string());
    }
    // Greek capitals drawn as Latin ones.
    let latin = match c {
        'Α' => Some('A'),
        'Β' => Some('B'),
        'Ε' => Some('E'),
        'Ζ' => Some('Z'),
        'Η' => Some('H'),
        'Ι' => Some('I'),
        'Κ' => Some('K'),
        'Μ' => Some('M'),
        'Ν' => Some('N'),
        'Ο' => Some('O'),
        'Ρ' => Some('P'),
        'Τ' => Some('T'),
        'Χ' => Some('X'),
        'ο' => Some('o'),
        _ => None,
    };
    if let Some(l) = latin {
        return Some(l.to_string());
    }
    let face = |face: &str, l: char| Some(format!("\\{face}{{{l}}}"));
    // The letters Unicode keeps apart from their alphabets.
    match c {
        'ℝ' => return face("mathbb", 'R'),
        'ℕ' => return face("mathbb", 'N'),
        'ℤ' => return face("mathbb", 'Z'),
        'ℚ' => return face("mathbb", 'Q'),
        'ℂ' => return face("mathbb", 'C'),
        'ℍ' => return face("mathbb", 'H'),
        'ℙ' => return face("mathbb", 'P'),
        'ℬ' => return face("mathcal", 'B'),
        'ℰ' => return face("mathcal", 'E'),
        'ℱ' => return face("mathcal", 'F'),
        'ℋ' => return face("mathcal", 'H'),
        'ℐ' => return face("mathcal", 'I'),
        'ℒ' => return face("mathcal", 'L'),
        'ℳ' => return face("mathcal", 'M'),
        'ℛ' => return face("mathcal", 'R'),
        'ℭ' => return face("mathfrak", 'C'),
        'ℌ' => return face("mathfrak", 'H'),
        'ℑ' => return face("mathfrak", 'I'),
        'ℜ' => return face("mathfrak", 'R'),
        'ℨ' => return face("mathfrak", 'Z'),
        'ℓ' => return Some("\\ell".to_string()),
        'ℏ' => return Some("\\hbar".to_string()),
        'ℵ' => return Some("\\aleph".to_string()),
        '℘' => return Some("\\wp".to_string()),
        '𝕜' => return Some("\\Bbbk".to_string()),
        _ => {}
    }
    // The mathematical alphabets: capitals of script (plain and bold) and
    // double-struck, both cases of Fraktur (plain and bold).
    let u = c as u32;
    let nth = |first: u32, base: u8| char::from(base + (u - first) as u8);
    match u {
        0x1d49c..=0x1d4b5 => face("mathcal", nth(0x1d49c, b'A')),
        0x1d4d0..=0x1d4e9 => face("mathcal", nth(0x1d4d0, b'A')),
        0x1d538..=0x1d551 => face("mathbb", nth(0x1d538, b'A')),
        0x1d504..=0x1d51d => face("mathfrak", nth(0x1d504, b'A')),
        0x1d51e..=0x1d537 => face("mathfrak", nth(0x1d51e, b'a')),
        0x1d56c..=0x1d585 => face("mathfrak", nth(0x1d56c, b'A')),
        0x1d586..=0x1d59f => face("mathfrak", nth(0x1d586, b'a')),
        _ => None,
    }
}

/// Small names set upright wherever they stand: functions and constants
/// mathematics writes so, not variables.
const UPRIGHT: &[&str] = &[
    "id",
    "max",
    "min",
    "deriv",
    "dist",
    "gcd",
    "lcm",
    "card",
    "star",
    "conj",
    "exp",
    "log",
    "sin",
    "cos",
    "tan",
    "nhds",
    "sup",
    "inf",
    "sSup",
    "sInf",
    "iSup",
    "iInf",
    "det",
    "rank",
    "ker",
    "range",
    "span",
    "closure",
    "interior",
    "frontier",
    "univ",
    "sorry",
    "true",
    "false",
    "none",
    "some",
    "abs",
    "norm",
    "atTop",
    "atBot",
    "volume",
    "sign",
    "fract",
    "support",
    "image",
    "preimage",
    "diam",
    "trace",
    "default",
    "inferInstance",
];

/// One part of a name — what stands between its dots — as TeX, and
/// whether it ends raised (a prime, the `✝` of a name out of reach).
fn part(name: &str, upright: bool) -> Option<(String, bool)> {
    if let Some(quoted) = name.strip_prefix('«') {
        let quoted = quoted.strip_suffix('»')?;
        let mut tex = String::from("\\text{");
        for c in quoted.chars() {
            match c {
                c if c.is_ascii_alphanumeric() => tex.push(c),
                ' ' => tex.push(' '),
                '_' => tex.push_str("\\_"),
                '.' | '-' | '+' | '\'' => tex.push(c),
                _ => return None,
            }
        }
        tex.push('}');
        return Some((tex, false));
    }
    // A name out of reach: `x✝`, and `x✝¹` for the one before it.
    let (name, dagger) = match name.split_once('✝') {
        Some((name, count)) => {
            let mut digits = String::new();
            for c in count.chars() {
                digits.push_str(raised(c)?);
            }
            (name, Some(digits))
        }
        None => (name, None),
    };
    let primes = name.chars().rev().take_while(|c| *c == '\'').count();
    let name = &name[..name.len() - primes];
    // What is set under the line: lowered characters, `_1`, or the digits
    // after a single letter (`x1`).
    let lowered_from = name
        .char_indices()
        .rev()
        .take_while(|(_, c)| subscript(*c))
        .last()
        .map_or(name.len(), |(i, _)| i);
    let (mut base, mut sub) = (&name[..lowered_from], String::new());
    for c in name[lowered_from..].chars() {
        sub.push_str(lowered(c)?);
    }
    if sub.is_empty() {
        let digits_from = base
            .char_indices()
            .rev()
            .take_while(|(_, c)| c.is_ascii_digit())
            .last()
            .map_or(base.len(), |(i, _)| i);
        let (head, digits) = base.split_at(digits_from);
        if !digits.is_empty() {
            if let Some(head) = head.strip_suffix('_').filter(|h| !h.is_empty()) {
                (base, sub) = (head, digits.to_string());
            } else if head.chars().count() == 1 {
                (base, sub) = (head, digits.to_string());
            }
        }
    }
    if base.is_empty() {
        return None;
    }
    let mut tex = String::new();
    let mut letters = base.chars();
    match (letters.next(), letters.next()) {
        (Some('_'), None) => tex.push_str("\\_"),
        (Some(only), None) => {
            let one = letter(only)?;
            match upright && only.is_ascii_alphabetic() {
                true => tex.push_str(&format!("\\mathrm{{{one}}}")),
                false => tex.push_str(&one),
            }
        }
        _ => {
            // A word: its ASCII runs in one face, each other letter by its
            // own command.
            let roman = upright
                || base.starts_with(|c: char| c.is_ascii_uppercase())
                || UPRIGHT.contains(&base);
            let face = if roman { "\\mathrm{" } else { "\\mathit{" };
            let mut run = String::new();
            let flush = |run: &mut String, tex: &mut String| {
                if !run.is_empty() {
                    tex.push_str(face);
                    tex.push_str(run);
                    tex.push('}');
                    run.clear();
                }
            };
            for c in base.chars() {
                match c {
                    c if c.is_ascii_alphanumeric() => run.push(c),
                    '_' => run.push_str("\\_"),
                    '!' | '?' => run.push(c),
                    '\'' => {
                        flush(&mut run, &mut tex);
                        tex.push_str("{}'");
                    }
                    c if subscript(c) => {
                        flush(&mut run, &mut tex);
                        tex.push_str(&format!("{{}}_{{{}}}", lowered(c)?));
                    }
                    c => {
                        flush(&mut run, &mut tex);
                        tex.push_str(&letter(c)?);
                        // A command's name ends at what is not a letter.
                        tex.push_str("{}");
                    }
                }
            }
            flush(&mut run, &mut tex);
        }
    }
    if !sub.is_empty() {
        let sub = match sub.chars().all(|c| c.is_ascii_alphabetic()) {
            true => format!("\\mathrm{{{sub}}}"),
            false => sub,
        };
        tex.push_str(&format!("_{{{sub}}}"));
    }
    tex.push_str(&"'".repeat(primes));
    if let Some(count) = &dagger {
        tex.push_str(&format!("^{{\\dagger{count}}}"));
    }
    Some((tex, primes > 0 || dagger.is_some()))
}

/// A name as TeX, and whether it ends raised.
fn name(name: &str) -> Option<(String, bool)> {
    name_as(name, false)
}

/// [`name`], set upright where it is known to be `defined`, whatever it
/// reads as.
fn name_as(name: &str, defined: bool) -> Option<(String, bool)> {
    let name = name.strip_prefix(DEFINED).unwrap_or(name);
    let name = name.strip_prefix('@').unwrap_or(name);
    let name = name.strip_prefix("_root_.").unwrap_or(name);
    let constant = match name {
        "ℝ≥0" | "NNReal" => Some("\\mathbb{R}_{\\ge 0}"),
        "ℝ≥0∞" | "ENNReal" => Some("\\overline{\\mathbb{R}}_{\\ge 0}"),
        "EReal" => Some("\\overline{\\mathbb{R}}"),
        "ℕ+" => Some("\\mathbb{N}^{+}"),
        "Nat" => Some("\\mathbb{N}"),
        "Int" => Some("\\mathbb{Z}"),
        "Rat" => Some("\\mathbb{Q}"),
        "Real" => Some("\\mathbb{R}"),
        "Complex" => Some("\\mathbb{C}"),
        "∅" => Some("\\varnothing"),
        "⊤" => Some("\\top"),
        "⊥" => Some("\\bot"),
        "∞" => Some("\\infty"),
        "∠" => Some("\\angle"),
        "↑" => Some("\\uparrow"),
        "𝟙" | "𝟭" => Some("\\mathbf{1}"),
        "𝟘" => Some("\\mathbf{0}"),
        "Complex.I" => Some("\\mathrm{i}"),
        "Type*" => Some("\\mathrm{Type}{*}"),
        "Sort*" => Some("\\mathrm{Sort}{*}"),
        _ => None,
    };
    if let Some(tex) = constant {
        return Some((tex.to_string(), tex.contains('^')));
    }
    let parts = dotted(name);
    let whole = defined || namespaced(name);
    let mut tex = String::new();
    let mut ends_raised = false;
    for (i, p) in parts.iter().enumerate() {
        if i > 0 {
            tex.push('.');
        }
        let (one, up) = match p.chars().all(|c| c.is_ascii_digit()) {
            // `x.1`.
            true => (p.to_string(), false),
            false => part(p, whole || i > 0)?,
        };
        tex.push_str(&one);
        ends_raised = up;
    }
    Some((tex, ends_raised))
}

/// A name's parts: cut at its dots, but not inside `«…»`.
fn dotted(name: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut from, mut quoted) = (0, false);
    for (i, c) in name.char_indices() {
        match c {
            '«' => quoted = true,
            '»' => quoted = false,
            '.' if !quoted => {
                parts.push(&name[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&name[from..]);
    parts
}

/// The names of a hypothesis (`x y`, `h₁`) as TeX.
pub(super) fn label(names: &[String]) -> Option<String> {
    let mut tex = Vec::new();
    for n in names {
        tex.push(name(n)?.0);
    }
    let tex = tex.join("\\ ");
    tex.is_ascii().then_some(tex)
}

/// An infix operator as TeX.
fn operator(sym: &str) -> Option<&'static str> {
    Some(match sym {
        "↔" | "<->" => "\\leftrightarrow",
        "→" | "->" => "\\to",
        "⟶" => "\\longrightarrow",
        "≅" => "\\cong",
        "≌" | "≃" => "\\simeq",
        "⥤" => "\\Rightarrow",
        "⊣" => "\\dashv",
        "∨" | "\\/" => "\\lor",
        "∧" | "/\\" => "\\land",
        "&&" => "\\mathbin{\\&\\&}",
        "||" => "\\mathbin{\\|}",
        "×" | "×ˢ" | "×'" => "\\times",
        "⇨" => "\\Rightarrow",
        "⊕" => "\\oplus",
        "⧸" => "\\mathbin{/}",
        "=" => "=",
        "≠" | "!=" => "\\ne",
        "==" => "\\mathrel{==}",
        "<" => "<",
        ">" => ">",
        "≤" | "<=" => "\\le",
        "≥" | ">=" => "\\ge",
        "∈" => "\\in",
        "∉" => "\\notin",
        "⊆" => "\\subseteq",
        "⊂" => "\\subset",
        "⊇" => "\\supseteq",
        "⊃" => "\\supset",
        "≈" => "\\approx",
        "≡" => "\\equiv",
        "∣" => "\\mid",
        "⋖" => "\\lessdot",
        "⩿" => "\\mathrel{\\underline{\\lessdot}}",
        "≺" => "\\prec",
        "≼" => "\\preceq",
        "≪" => "\\ll",
        "⟂" => "\\perp",
        "∥" => "\\parallel",
        "~" => "\\sim",
        "↪" => "\\hookrightarrow",
        "::" => "\\mathbin{::}",
        "++" => "\\mathbin{+\\!\\!+}",
        "+" => "+",
        "-" => "-",
        "∪" => "\\cup",
        "∩" => "\\cap",
        "\\" => "\\setminus",
        "%" => "\\bmod",
        "⊔" => "\\sqcup",
        "⊓" => "\\sqcap",
        "•" => "\\bullet",
        "∘" => "\\circ",
        "on" => "\\mathbin{\\mathrm{on}}",
        "∆" => "\\mathbin{\\triangle}",
        "⊗" => "\\otimes",
        "≫" => "\\gg",
        "⋙" => "\\ggg",
        "◁" => "\\triangleleft",
        "▷" => "\\triangleright",
        "≪≫" => "\\mathbin{\\ll\\gg}",
        "⊨" => "\\models",
        "⤳" => "\\rightsquigarrow",
        "≮" => "\\nless",
        "≰" => "\\nleq",
        "≯" => "\\ngtr",
        "≱" => "\\ngeq",
        "∤" => "\\nmid",
        "⊈" => "\\nsubseteq",
        _ => return None,
    })
}

/// Where a line may be broken before an operator of `prec`, or `None`
/// for one that holds its sides together.
fn level(prec: u32) -> Option<u32> {
    Some(match prec {
        0..=20 => 0,
        21..=29 => 1,
        30 => 2,
        31..=49 => 3,
        50..=64 => 4,
        65..=69 => 5,
        _ => return None,
    })
}

/// Whether `e` is drawn as one thing no operator can come between: a
/// name, a number, something fenced. Brackets round it say nothing.
fn atom(e: &Expr) -> bool {
    match e {
        Expr::Ident(_)
        | Expr::Num(_)
        | Expr::Str(_)
        | Expr::Dots
        | Expr::Hole
        | Expr::Cdot
        | Expr::Paren(_)
        | Expr::Tuple(_)
        | Expr::Anon(_)
        | Expr::List(..)
        | Expr::Set(_)
        | Expr::SetOf { .. }
        | Expr::Fence(..)
        | Expr::Proj(..)
        | Expr::Index(..)
        | Expr::NhdsWithin(..)
        | Expr::Pre(Prefix::Sqrt, _) => true,
        // `(f a)(x)` begins with brackets of its own: among arguments
        // it would read as two of them.
        Expr::App(head, _) => called(head) && !matches!(**head, Expr::Paren(_)),
        Expr::Known(k) => matches!(
            k,
            Known::Interval { .. }
                | Known::Call(..)
                | Known::Binom(..)
                | Known::Image { .. }
                | Known::Typed(..)
                | Known::Padic(..)
                | Known::Deriv(_, Some(_))
        ),
        _ => false,
    }
}

/// Whether what `head` is applied to is written in brackets after it —
/// `f(x, y)` — as a function with a variable's name is, and one in
/// brackets itself. A constant's arguments follow it, as Lean has them.
fn called(head: &Expr) -> bool {
    match head {
        Expr::Ident(n) => {
            let n = n.strip_prefix('@').unwrap_or(n);
            let root = n.split('.').next().unwrap_or(n);
            let letters = root
                .chars()
                .take_while(|c| *c != '✝')
                .filter(|c| !subscript(*c) && *c != '\'' && !c.is_ascii_digit() && *c != '_')
                .count();
            // A function named by one letter, or something asked of a
            // variable (`xs.map`).
            !namespaced(n) && (letters == 1 || n.contains('.'))
        }
        Expr::Paren(_) | Expr::Proj(..) | Expr::Iter(..) | Expr::Index(..) => true,
        Expr::List("![", _) => true,
        Expr::Sup(..) | Expr::Sub(..) => true,
        Expr::Known(Known::Deriv(_, None)) => true,
        _ => false,
    }
}

/// How tightly the top of `e` binds, as it is drawn.
fn prec(e: &Expr) -> u32 {
    match e {
        Expr::App(head, _) if !called(head) => LEAD,
        Expr::Bin(op, ..) => infix(op).map_or(MAX, |op| op.prec),
        Expr::Deco(op, ..) => op.prec,
        Expr::Mod(..) => 50,
        Expr::Pre(Prefix::Neg, _) => 75,
        Expr::Pre(Prefix::SUnion | Prefix::SInter, _) => 110,
        Expr::Bind { binder, .. } => match binder {
            Binder::Sum | Binder::Prod | Binder::TSum | Binder::TProd => 67,
            Binder::Integral
            | Binder::LIntegral
            | Binder::Union
            | Binder::Inter
            | Binder::Sup
            | Binder::Inf
            | Binder::DirectSum => 60,
            _ => 0,
        },
        Expr::If { .. } => 0,
        Expr::Known(Known::Func(_, arg)) if simple(arg) => LEAD,
        Expr::Known(Known::LogBase(..)) => LEAD,
        Expr::Known(Known::Lim { .. }) => 67,
        _ => MAX,
    }
}

/// Whether `e` is a name or a number: what a function's name can stand
/// before with no brackets (`sin x`).
fn simple(e: &Expr) -> bool {
    matches!(e, Expr::Ident(_) | Expr::Num(_))
}

/// Whether `e` ends in something raised: raising it again needs brackets.
fn ends_raised(e: &Expr) -> bool {
    match e {
        Expr::Ident(n) => name(n).is_some_and(|(_, up)| up),
        Expr::Sup(..) | Expr::Iter(..) => true,
        Expr::Bin("^", ..) => true,
        Expr::Known(Known::Exp(_)) | Expr::Known(Known::Deriv(_, None)) => true,
        _ => false,
    }
}

/// Whether `e` begins with a numeral or a sign: a number before it needs
/// a dot to be a product.
fn starts_numeric(e: &Expr) -> bool {
    match e {
        Expr::Num(_) | Expr::Pre(Prefix::Neg, _) | Expr::Dots | Expr::Hole | Expr::Cdot => true,
        Expr::Bin(_, lhs, _) | Expr::Deco(_, _, lhs, _) | Expr::Mod(lhs, ..) => starts_numeric(lhs),
        Expr::Sup(a, _) | Expr::Sub(a, _) | Expr::Fact(a) | Expr::Proj(a, _) => starts_numeric(a),
        Expr::App(head, _) => starts_numeric(head),
        _ => false,
    }
}

/// Whether brackets Lean needed round `e` say nothing where mathematics
/// is read, `e` being a whole side of the operator `sym`: a sum or other
/// arithmetic on one side of a relation (`(∑ i, f i) = n` — Lean brackets
/// it for the sum's body not to run on through the `=`), and a relation
/// or arithmetic on one side of `∧`, `∨`, `→`, `↔`. Every other bracket
/// stays as it was written: nothing is read by Lean's precedences that
/// mathematics does not share.
fn needless(sym: &str, e: &Expr) -> bool {
    let arithmetic = match e {
        Expr::Bin(op, ..) => infix(op).is_some_and(|op| op.prec >= 65),
        // The big operators: `∑`, `∏`, `∫`, `⋃`.
        Expr::Bind { .. } => prec(e) >= 60,
        Expr::App(..)
        | Expr::Pre(Prefix::Neg, _)
        | Expr::Fact(_)
        | Expr::Sup(..)
        | Expr::Sub(..)
        | Expr::Known(_) => true,
        _ => false,
    };
    let relation = match e {
        Expr::Bin(op, ..) => infix(op).is_some_and(|op| op.prec == 50),
        Expr::Deco(op, ..) => op.prec == 50,
        Expr::Mod(..) | Expr::Pre(Prefix::Not, _) => true,
        _ => false,
    };
    let relates = infix(sym).is_some_and(|op| op.prec == 50);
    let connects = matches!(sym, "∧" | "/\\" | "∨" | "\\/" | "→" | "->" | "↔" | "<->");
    (relates && arithmetic) || (connects && (relation || arithmetic))
}

impl Printer {
    /// The mark of a break at `level` here, or nothing inside a group.
    fn mark(&self, level: u32) -> String {
        match self.script {
            0 => char::from_u32(BREAK + (level + NEST * self.depth).min(LEVELS - 1))
                .map(String::from)
                .unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// `e` raised or lowered: small, with nothing to break.
    fn script(&mut self, e: &Expr) -> Option<String> {
        self.script += 1;
        let out = self.term(bare(e));
        self.script -= 1;
        Some(solid(&out?.tex))
    }

    /// `e` inside brackets of its own: deeper, for where lines break.
    fn inner(&mut self, e: &Expr) -> Option<Out> {
        self.depth += 1;
        let out = self.term(e);
        self.depth -= 1;
        out
    }

    /// `inside` in round brackets, grown to it when it is tall.
    fn round(&self, inside: Out) -> Out {
        match inside.tall {
            true => Out {
                tex: format!("\\left({}\\right)", solid(&inside.tex)),
                tall: true,
            },
            false => Out::flat(format!("({})", inside.tex)),
        }
    }

    /// `e` where an operator needs its side to bind at `min` or tighter:
    /// bracketed when it does not. What runs on to the end of the term (a
    /// quantifier, a function) needs none as the last thing in it.
    fn operand(&mut self, e: &Expr, min: u32, last: bool) -> Option<Out> {
        let runs_on = matches!(e, Expr::Bind { .. } | Expr::If { .. }) && last;
        if prec(e) >= min || runs_on {
            return self.term(e);
        }
        let inside = self.inner(e)?;
        Some(self.round(inside))
    }

    /// Terms with commas between them.
    fn list(&mut self, items: &[Expr]) -> Option<Out> {
        let mut tex = String::new();
        let mut tall = false;
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                tex.push_str(", ");
                tex.push_str(&self.mark(6));
            }
            let out = self.term(bare(item))?;
            tall |= out.tall;
            tex.push_str(&out.tex);
        }
        Some(Out { tex, tall })
    }

    /// `items` between `open` and `close`, grown to them when tall.
    fn fenced(&mut self, open: &str, close: &str, items: &[Expr]) -> Option<Out> {
        self.depth += 1;
        let inside = self.list(items);
        self.depth -= 1;
        let inside = inside?;
        // The doubled bracket does not stretch: two that do, set close.
        let (tall_open, tall_close) = match open {
            "\\llbracket" => ("[\\!\\!\\left[", "]\\!\\!\\right]"),
            _ => (open, close),
        };
        Some(match inside.tall {
            true => Out {
                tex: format!(
                    "\\left{tall_open} {} \\right{tall_close}",
                    solid(&inside.tex)
                ),
                tall: true,
            },
            false => Out::flat(format!("{open} {} {close}", inside.tex)),
        })
    }

    /// Whether `name` is known to be a definition's.
    fn defined(&self, name: &str) -> bool {
        let name = name.strip_prefix(DEFINED).unwrap_or(name);
        let name = name.strip_prefix('@').unwrap_or(name);
        self.known.contains(name.split('.').next().unwrap_or(name))
    }

    fn term(&mut self, e: &Expr) -> Option<Out> {
        Some(match e {
            Expr::Ident(n) => Out::flat(name_as(n, self.defined(n))?.0),
            Expr::Num(n) => Out::flat(n.clone()),
            Expr::Str(s) => {
                let mut tex = String::from("\\texttt{");
                for c in s.chars() {
                    match c {
                        c if c.is_ascii_alphanumeric() => tex.push(c),
                        ' ' => tex.push_str("\\ "),
                        '"' => tex.push_str("\\char`\\\""),
                        '\'' | '.' | ',' | ':' | '-' | '+' | '!' | '?' | '/' => tex.push(c),
                        '_' => tex.push_str("\\_"),
                        _ => return None,
                    }
                }
                tex.push('}');
                Out::flat(tex)
            }
            Expr::Dots => Out::flat("\\cdots"),
            Expr::Hole => Out::flat("\\_"),
            Expr::Cdot => Out::flat("\\cdot"),
            Expr::App(head, args) => self.application(head, args)?,
            Expr::Bin("/", num, den) => self.fraction(num, den)?,
            Expr::Bin("^", base, exp) => {
                let base = self.base(base)?;
                let exp = self.script(exp)?;
                Out {
                    tex: format!("{}^{{{exp}}}", base.tex),
                    tall: base.tall,
                }
            }
            Expr::Bin("*", lhs, rhs) => {
                let op = infix("*")?;
                let a = self.side(lhs, op.prec, false)?;
                let b = self.side(rhs, op.prec + 1, true)?;
                // A number before a letter is their product.
                let joined = matches!(**lhs, Expr::Num(_)) && !starts_numeric(rhs);
                Out {
                    tex: match joined {
                        true => format!("{}{}", a.tex, b.tex),
                        false => format!("{} \\cdot {}", a.tex, b.tex),
                    },
                    tall: a.tall || b.tall,
                }
            }
            Expr::Bin(sym, lhs, rhs) => {
                let op = infix(sym)?;
                let (left, right) = match op.right {
                    true => (op.prec + 1, op.prec),
                    false => (op.prec, op.prec + 1),
                };
                // Brackets that say nothing here are dropped.
                let plain = |e: &'_ Expr| match e {
                    Expr::Paren(inner) if needless(sym, bare(inner)) => Some(bare(inner).clone()),
                    _ => None,
                };
                let (bare_lhs, bare_rhs) = (plain(lhs), plain(rhs));
                let a = self.side(bare_lhs.as_ref().unwrap_or(lhs), left, false)?;
                let b = self.side(bare_rhs.as_ref().unwrap_or(rhs), right, true)?;
                let mark = level(op.prec).map(|l| self.mark(l)).unwrap_or_default();
                Out {
                    tex: format!("{}{mark} {} {}", a.tex, operator(sym)?, b.tex),
                    tall: a.tall || b.tall,
                }
            }
            Expr::Deco(op, arg, lhs, rhs) => {
                let (left, right) = match op.right {
                    true => (op.prec + 1, op.prec),
                    false => (op.prec, op.prec + 1),
                };
                let a = self.side(lhs, left, false)?;
                let b = self.side(rhs, right, true)?;
                let mut tex = op.base.to_string();
                if !op.sup.is_empty() {
                    tex.push_str(&format!("^{{{}}}", op.sup));
                }
                let arg = match arg {
                    Some(arg) => Some(self.script(arg)?),
                    None => None,
                };
                let sub = match (op.sub.is_empty(), arg) {
                    (true, None) => String::new(),
                    (true, Some(arg)) => arg,
                    (false, None) => op.sub.clone(),
                    (false, Some(arg)) => format!("{}[{arg}]", op.sub),
                };
                if !sub.is_empty() {
                    tex.push_str(&format!("_{{{sub}}}"));
                }
                // What joins two things into a third is spaced as `+`
                // is; what says something of the two, as `=` is.
                let joins = matches!(
                    op.base,
                    "\\otimes"
                        | "\\circ"
                        | "+"
                        | "-"
                        | "\\rtimes"
                        | "*"
                        | "\\cdot"
                        | "::"
                        | "\\ll\\gg"
                );
                let class = if joins { "mathbin" } else { "mathrel" };
                let mark = level(op.prec).map(|l| self.mark(l)).unwrap_or_default();
                Out {
                    tex: format!("{}{mark} \\{class}{{{tex}}} {}", a.tex, b.tex),
                    tall: a.tall || b.tall,
                }
            }
            Expr::Mod(lhs, rhs, _, n) => {
                let a = self.operand(lhs, 51, false)?;
                let b = self.operand(rhs, 51, false)?;
                let n = self.script(n)?;
                let mark = self.mark(4);
                Out {
                    tex: format!("{}{mark} \\equiv {} \\pmod{{{n}}}", a.tex, b.tex),
                    tall: a.tall || b.tall,
                }
            }
            Expr::Pre(Prefix::Not, a) => {
                let a = self.operand(a, 40, true)?;
                Out {
                    tex: format!("\\neg {}", a.tex),
                    tall: a.tall,
                }
            }
            Expr::Pre(Prefix::BNot, a) => {
                let a = self.operand(a, 40, true)?;
                Out {
                    tex: format!("\\mathord{{!}}{}", a.tex),
                    tall: a.tall,
                }
            }
            Expr::Pre(Prefix::Neg, a) => {
                let a = self.side(a, 75, true)?;
                Out {
                    tex: format!("-{}", a.tex),
                    tall: a.tall,
                }
            }
            Expr::Pre(Prefix::Coe, a) => self.term(a)?,
            Expr::Pre(Prefix::Sqrt, a) => {
                let inside = self.script_sized(a)?;
                Out {
                    tex: format!("\\sqrt{{{}}}", inside.tex),
                    tall: inside.tall,
                }
            }
            Expr::Pre(Prefix::Card, a) => {
                let a = self.operand(a, MAX, false)?;
                Out {
                    tex: format!("\\#{}", a.tex),
                    tall: a.tall,
                }
            }
            Expr::Pre(op @ (Prefix::SUnion | Prefix::SInter), a) => {
                let a = self.operand(a, MAX, false)?;
                let big = match op {
                    Prefix::SUnion => "\\bigcup",
                    _ => "\\bigcap",
                };
                Out {
                    tex: format!("{big} {}", a.tex),
                    tall: true,
                }
            }
            Expr::Fact(a) => {
                let a = self.operand(a, MAX, false)?;
                Out {
                    tex: format!("{}!", a.tex),
                    tall: a.tall,
                }
            }
            Expr::Sup(a, marks) => {
                let base = self.base(a)?;
                Out {
                    tex: format!("{}^{{{marks}}}", base.tex),
                    tall: base.tall,
                }
            }
            Expr::Sub(a, marks) => {
                let base = self.operand(a, MAX, false)?;
                Out {
                    tex: format!("{}_{{{marks}}}", base.tex),
                    tall: base.tall,
                }
            }
            Expr::Proj(a, field) => {
                let base = self.operand(a, MAX, false)?;
                let field = match field.chars().all(|c| c.is_ascii_digit()) {
                    true => field.clone(),
                    false => part(field, true)?.0,
                };
                Out {
                    tex: format!("{}.{field}", base.tex),
                    tall: base.tall,
                }
            }
            // Brackets round what needs none say nothing.
            Expr::Paren(a) if atom(bare(a)) => self.term(bare(a))?,
            Expr::Paren(a) => {
                let inside = self.inner(bare(a))?;
                self.round(inside)
            }
            Expr::Ascribe(a, _) => self.term(&Expr::Paren(a.clone()))?,
            Expr::Tuple(items) => self.fenced("(", ")", items)?,
            Expr::Anon(items) => self.fenced("\\langle", "\\rangle", items)?,
            Expr::List("!![", rows) => {
                // A matrix: nothing in it breaks.
                let mut lines = Vec::new();
                for row in rows {
                    let Expr::Tuple(entries) = row else {
                        return None;
                    };
                    let mut cells = Vec::new();
                    for entry in entries {
                        cells.push(solid(&self.term(entry)?.tex));
                    }
                    lines.push(cells.join(" & "));
                }
                Out {
                    tex: format!(
                        "\\begin{{pmatrix}} {} \\end{{pmatrix}}",
                        lines.join(" \\\\ ")
                    ),
                    tall: true,
                }
            }
            Expr::List("![", items) => self.fenced("(", ")", items)?,
            Expr::List(_, items) => self.fenced("[", "]", items)?,
            Expr::Set(items) if items.is_empty() => Out::flat("\\{\\}"),
            Expr::Set(items) => self.fenced("\\{", "\\}", items)?,
            Expr::SetOf { group, extra, pred } => {
                self.depth += 1;
                let bound = self.bound(std::slice::from_ref(&**group), extra, false);
                let pred = self.term(pred);
                self.depth -= 1;
                let (bound, pred) = (bound?, pred?);
                match pred.tall {
                    true => Out {
                        tex: format!(
                            "\\left\\{{ {bound} \\;\\middle|\\; {} \\right\\}}",
                            solid(&pred.tex)
                        ),
                        tall: true,
                    },
                    false => Out::flat(format!(
                        "\\{{ {bound} \\mid {}{} \\}}",
                        self.mark(6 + NEST),
                        pred.tex
                    )),
                }
            }
            Expr::Fence(fence, items) => {
                let (open, close) = match fence {
                    Fence::Abs => ("\\lvert", "\\rvert"),
                    Fence::Norm => ("\\lVert", "\\rVert"),
                    Fence::Floor => ("\\lfloor", "\\rfloor"),
                    Fence::Ceil => ("\\lceil", "\\rceil"),
                    Fence::Quot => ("\\llbracket", "\\rrbracket"),
                    Fence::Lie => ("[", "]"),
                    Fence::Inner => ("\\langle", "\\rangle"),
                };
                self.fenced(open, close, items)?
            }
            Expr::Index(a, open, items) => {
                let a = self.operand(a, MAX, false)?;
                let inside = match *open {
                    "[" => self.fenced("[", "]", items)?,
                    _ => self.fenced("\\llbracket", "\\rrbracket", items)?,
                };
                Out {
                    tex: format!("{}{}", a.tex, inside.tex),
                    tall: a.tall || inside.tall,
                }
            }
            Expr::Bind {
                binder,
                groups,
                extra,
                body,
                measure,
            } => self.binder(*binder, groups, extra, body, measure.as_deref())?,
            Expr::If {
                name: label,
                cond,
                then,
                els,
            } => {
                let cond = solid(&self.term(cond)?.tex);
                let then = solid(&self.term(then)?.tex);
                let els = solid(&self.term(els)?.tex);
                let label = match label {
                    Some(h) => format!("{} : ", name(h)?.0),
                    None => String::new(),
                };
                Out {
                    tex: format!(
                        "\\begin{{cases}} {then} & \\text{{if }} {label}{cond} \\\\ {els} & \\text{{else}} \\end{{cases}}"
                    ),
                    tall: true,
                }
            }
            Expr::Iter(f, n) => {
                let f = self.base(f)?;
                let n = self.script(n)?;
                Out {
                    tex: format!("{}^{{[{n}]}}", f.tex),
                    tall: f.tall,
                }
            }
            Expr::NhdsWithin(within, at) => {
                let within = match within {
                    Ok(set) => self.script(set)?,
                    Err(rel) => operator(rel)?.to_string(),
                };
                let at = self.inner(bare(at))?;
                Out {
                    tex: format!("\\mathcal{{N}}_{{{within}}}({})", at.tex),
                    tall: at.tall,
                }
            }
            Expr::Known(known) => self.known(known)?,
        })
    }

    /// One side of an operator. A fraction needs no brackets to be told
    /// from what is round it: its bar does that.
    fn side(&mut self, e: &Expr, min: u32, last: bool) -> Option<Out> {
        match e {
            Expr::Paren(inner) if self.script == 0 && matches!(bare(inner), Expr::Bin("/", ..)) => {
                self.term(bare(inner))
            }
            e => self.operand(e, min, last),
        }
    }

    /// `e` inside a group that is set at full size (under a root): solid,
    /// its own brackets dropped.
    fn script_sized(&mut self, e: &Expr) -> Option<Out> {
        let out = self.term(bare(e))?;
        Some(Out {
            tex: solid(&out.tex),
            tall: out.tall,
        })
    }

    /// What is raised: bracketed when it is not one thing, or ends raised
    /// already.
    fn base(&mut self, e: &Expr) -> Option<Out> {
        if prec(e) < MAX || ends_raised(e) || matches!(e, Expr::Bin("/", ..)) {
            let inside = self.inner(e)?;
            return Some(self.round(inside));
        }
        // Brackets Lean needed round something raised already.
        match e {
            Expr::Paren(inner) if ends_raised(bare(inner)) => {
                let inside = self.inner(bare(inner))?;
                Some(self.round(inside))
            }
            e => self.term(e),
        }
    }

    /// `num / den`: over a bar at full size, with a stroke when small.
    fn fraction(&mut self, num: &Expr, den: &Expr) -> Option<Out> {
        if self.script > 0 {
            let a = self.operand(num, 70, false)?;
            let b = self.operand(den, 71, true)?;
            return Some(Out::flat(format!("{} / {}", a.tex, b.tex)));
        }
        let a = self.term(bare(num))?;
        let b = self.term(bare(den))?;
        Some(Out {
            tex: format!("\\frac{{{}}}{{{}}}", solid(&a.tex), solid(&b.tex)),
            tall: true,
        })
    }

    /// `head` applied to `args`.
    fn application(&mut self, head: &Expr, args: &[Expr]) -> Option<Out> {
        // `⟪x, y⟫_𝕜`, as the reader hands it on.
        if let (Expr::Ident(n), [fence, over]) = (head, args)
            && n == "⟪⟫_"
        {
            let fence = self.term(fence)?;
            let over = self.script(over)?;
            return Some(Out {
                tex: format!("{}_{{{over}}}", fence.tex),
                tall: fence.tall,
            });
        }
        if called(head) {
            let f = match head {
                Expr::Paren(inner) if !atom(bare(inner)) => {
                    let inside = self.inner(bare(inner))?;
                    self.round(inside)
                }
                head => self.term(head)?,
            };
            self.depth += 1;
            let inside = self.list(args);
            self.depth -= 1;
            let inside = self.round(inside?);
            return Some(Out {
                tex: format!("{}{}", f.tex, inside.tex),
                tall: f.tall || inside.tall,
            });
        }
        let mut out = self.operand(head, MAX, false)?;
        for arg in args {
            let arg = self.operand(arg, MAX, false)?;
            out.tex.push_str("\\ ");
            out.tex.push_str(&arg.tex);
            out.tall |= arg.tall;
        }
        Some(out)
    }

    /// What a binder binds, as TeX: its names, their types, what they are
    /// held to. `always` keeps the brackets of a lone group.
    fn bound(&mut self, groups: &[Group], extra: &Extra, always: bool) -> Option<String> {
        let mut tex = Vec::new();
        for g in groups {
            let mut names = Vec::new();
            for n in &g.names {
                names.push(solid(&self.term(n)?.tex));
            }
            let mut one = names.join("\\ ");
            if let Some(ty) = &g.ty {
                let ty = solid(&self.term(ty)?.tex);
                one = match one.is_empty() {
                    true => ty,
                    false => format!("{one} : {ty}"),
                };
            }
            let lone = groups.len() == 1 && !always;
            tex.push(match g.bracket {
                Bracket::None => one,
                Bracket::Paren if lone => one,
                Bracket::Paren => format!("({one})"),
                Bracket::Brace => format!("\\{{{one}\\}}"),
                Bracket::Inst => format!("[{one}]"),
                Bracket::Strict => format!("\\{{\\!\\{{{one}\\}}\\!\\}}"),
            });
        }
        let mut tex = tex.join("\\ ");
        match extra {
            Extra::None => {}
            Extra::Pred(rel, to) => {
                let to = solid(&self.operand(to, 51, false)?.tex);
                tex.push_str(&format!(" {} {to}", operator(rel)?));
            }
            Extra::In(over) => {
                let over = solid(&self.operand(over, 51, false)?.tex);
                tex.push_str(&format!(" \\in {over}"));
            }
            Extra::Range(a, b) => {
                let a = solid(&self.term(a)?.tex);
                let b = solid(&self.term(b)?.tex);
                tex.push_str(&format!(" \\in {a}..{b}"));
            }
        }
        Some(tex)
    }

    /// The one name a binder binds, when it binds one.
    fn single<'a>(&self, groups: &'a [Group]) -> Option<&'a Expr> {
        match groups {
            [group] => match group.names.as_slice() {
                [name @ Expr::Ident(_)] => Some(name),
                _ => None,
            },
            _ => None,
        }
    }

    fn binder(
        &mut self,
        binder: Binder,
        groups: &[Group],
        extra: &Extra,
        body: &Expr,
        measure: Option<&Expr>,
    ) -> Option<Out> {
        let quantifier = |p: &mut Self, symbol: &str, groups: &[Group], extra: &Extra| {
            let bound = p.bound(groups, extra, false)?;
            let mark = p.mark(0);
            let body = p.term(body)?;
            Some(Out {
                tex: format!("{symbol} {bound},\\;{mark}{}", body.tex),
                tall: body.tall,
            })
        };
        match binder {
            Binder::Forall => quantifier(self, "\\forall", groups, extra),
            Binder::Exists => quantifier(self, "\\exists", groups, extra),
            Binder::NotExists => quantifier(self, "\\nexists", groups, extra),
            Binder::ExistsUnique => quantifier(self, "\\exists!", groups, extra),
            Binder::Sigma => quantifier(self, "\\Sigma", groups, extra),
            Binder::Pi => quantifier(self, "\\Pi", groups, extra),
            Binder::Eventually => quantifier(self, "\\forall^{\\mathrm{f}}", groups, extra),
            Binder::Frequently => quantifier(self, "\\exists^{\\mathrm{f}}", groups, extra),
            Binder::AlmostAll => {
                let bound = self.bound(groups, extra, false)?;
                let measure = match measure {
                    Some(m) => format!("\\ \\partial {}", solid(&self.operand(m, MAX, false)?.tex)),
                    None => String::new(),
                };
                let mark = self.mark(0);
                let body = self.term(body)?;
                Some(Out {
                    tex: format!(
                        "\\forall^{{\\mathrm{{m}}}} {bound}{measure},\\;{mark}{}",
                        body.tex
                    ),
                    tall: body.tall,
                })
            }
            Binder::Fun => {
                // Several names are one point of a product.
                let several = groups.iter().map(|g| g.names.len().max(1)).sum::<usize>() > 1;
                let bound = match several && groups.iter().all(|g| g.ty.is_none()) {
                    true => {
                        let mut names = Vec::new();
                        for n in groups.iter().flat_map(|g| &g.names) {
                            names.push(solid(&self.term(n)?.tex));
                        }
                        format!("({})", names.join(", "))
                    }
                    false => self.bound(groups, extra, several)?,
                };
                let body = self.term(body)?;
                Some(Out {
                    tex: format!("{bound} \\mapsto {}", body.tex),
                    tall: body.tall,
                })
            }
            Binder::Sum => self.over("\\sum", groups, extra, body, 67),
            Binder::Prod => self.over("\\prod", groups, extra, body, 67),
            Binder::TSum => self.over("\\sum", groups, extra, body, 67),
            Binder::TProd => self.over("\\prod", groups, extra, body, 67),
            Binder::Union => self.over("\\bigcup", groups, extra, body, 60),
            Binder::Inter => self.over("\\bigcap", groups, extra, body, 60),
            // The supremum and infimum of a family, as they are read.
            Binder::Sup => self.over("\\sup", groups, extra, body, 60),
            Binder::Inf => self.over("\\inf", groups, extra, body, 60),
            Binder::DirectSum => self.over("\\bigoplus", groups, extra, body, 60),
            Binder::Integral | Binder::LIntegral => {
                let var = solid(&self.term(self.single(groups)?)?.tex);
                let mut tex = String::from("\\int");
                if binder == Binder::LIntegral {
                    tex.push_str("^{-}");
                }
                match extra {
                    Extra::None => {}
                    Extra::Range(a, b) => {
                        if binder == Binder::LIntegral {
                            return None;
                        }
                        let (a, b) = (self.script(a)?, self.script(b)?);
                        tex.push_str(&format!("_{{{a}}}^{{{b}}}"));
                    }
                    Extra::In(over) => tex.push_str(&format!("_{{{}}}", self.script(over)?)),
                    Extra::Pred(..) => return None,
                }
                let body = self.operand(body, 60, false)?;
                let by = match measure {
                    Some(m) => {
                        let m = solid(&self.operand(m, MAX, false)?.tex);
                        format!("\\,\\mathrm{{d}}{m}({var})")
                    }
                    None => format!("\\,\\mathrm{{d}}{var}"),
                };
                Some(Out {
                    tex: format!("{tex} {}{by}", solid(&body.tex)),
                    tall: true,
                })
            }
        }
    }

    /// An operator taken over a family: what it ranges over under it —
    /// and above it, for a run of whole numbers — and its body after.
    fn over(
        &mut self,
        symbol: &str,
        groups: &[Group],
        extra: &Extra,
        body: &Expr,
        min: u32,
    ) -> Option<Out> {
        let range = match extra {
            Extra::Pred("∈", over) | Extra::In(over) => Some(bare(over)),
            _ => None,
        };
        let var = self.single(groups);
        let limits = match (var, range) {
            // `Finset.range (n + 1)` runs from 0 to n; `Finset.range n`
            // over what is below n.
            (Some(var), Some(Expr::App(head, args)))
                if args.len() == 1
                    && matches!(&**head, Expr::Ident(n) if n == "Finset.range" || n == "range") =>
            {
                let var = self.script(var)?;
                Some(match bare(&args[0]) {
                    Expr::Bin("+", n, one) if matches!(&**one, Expr::Num(d) if d == "1") => {
                        format!("_{{{var} = 0}}^{{{}}}", self.script(n)?)
                    }
                    n => {
                        self.script += 1;
                        let n = self.operand(n, 51, false);
                        self.script -= 1;
                        format!("_{{{var} < {}}}", solid(&n?.tex))
                    }
                })
            }
            (
                Some(var),
                Some(Expr::Known(Known::Interval {
                    open_left,
                    open_right,
                    from,
                    to,
                })),
            ) => {
                let var = self.script(var)?;
                let end = |p: &mut Self, e: &Option<Box<Expr>>| match e {
                    Some(e) => {
                        p.script += 1;
                        let out = p.operand(e, 51, false);
                        p.script -= 1;
                        Some(Some(solid(&out?.tex)))
                    }
                    None => Some(None),
                };
                let (from, to) = (end(self, from)?, end(self, to)?);
                let below = |open: bool| if open { "<" } else { "\\le" };
                Some(match (from, to) {
                    (Some(a), Some(b)) if !open_left && !open_right => {
                        format!("_{{{var} = {a}}}^{{{b}}}")
                    }
                    (Some(a), Some(b)) => format!(
                        "_{{{a} {} {var} {} {b}}}",
                        below(*open_left),
                        below(*open_right)
                    ),
                    (Some(a), None) => {
                        format!("_{{{var} {} {a}}}", if *open_left { ">" } else { "\\ge" })
                    }
                    (None, Some(b)) => format!("_{{{var} {} {b}}}", below(*open_right)),
                    (None, None) => return None,
                })
            }
            _ => None,
        };
        let limits = match limits {
            Some(limits) => limits,
            None => {
                self.script += 1;
                let bound = self.bound(groups, extra, false);
                self.script -= 1;
                format!("_{{{}}}", bound?)
            }
        };
        let body = self.operand(body, min, true)?;
        Some(Out {
            tex: format!("{symbol}{limits} {}", body.tex),
            tall: true,
        })
    }

    fn known(&mut self, known: &Known) -> Option<Out> {
        Some(match known {
            Known::Interval {
                open_left,
                open_right,
                from,
                to,
            } => {
                self.depth += 1;
                let from = match from {
                    Some(a) => self.term(bare(a)),
                    None => Some(Out::flat("-\\infty")),
                };
                let to = match to {
                    Some(b) => self.term(bare(b)),
                    None => Some(Out::flat("\\infty")),
                };
                self.depth -= 1;
                let (from, to) = (from?, to?);
                let (open, close) = (
                    if *open_left { "(" } else { "[" },
                    if *open_right { ")" } else { "]" },
                );
                match from.tall || to.tall {
                    true => Out {
                        tex: format!(
                            "\\left{open} {}, {} \\right{close}",
                            solid(&from.tex),
                            solid(&to.tex)
                        ),
                        tall: true,
                    },
                    false => Out::flat(format!("{open}{}, {}{close}", from.tex, to.tex)),
                }
            }
            Known::Func(function, arg) => match simple(arg) {
                true => Out::flat(format!("{function} {}", self.term(arg)?.tex)),
                false => {
                    let inside = self.inner(bare(arg))?;
                    let inside = self.round(inside);
                    Out {
                        tex: format!("{function}{}", inside.tex),
                        tall: inside.tall,
                    }
                }
            },
            Known::Call(function, args) => {
                self.depth += 1;
                let inside = self.list(args);
                self.depth -= 1;
                let inside = self.round(inside?);
                Out {
                    tex: format!("{function}{}", inside.tex),
                    tall: inside.tall,
                }
            }
            Known::Binom(n, k) => {
                let n = solid(&self.term(bare(n))?.tex);
                let k = solid(&self.term(bare(k))?.tex);
                Out {
                    tex: format!("\\binom{{{n}}}{{{k}}}"),
                    tall: true,
                }
            }
            // A short exponent is raised on e; a long or tall one is
            // exp's argument.
            Known::Exp(arg) => {
                let raised = self.script(arg)?;
                let plain = self.term(bare(arg))?;
                match !plain.tall && ems(&raised) <= 6.0 {
                    true => Out::flat(format!("\\mathrm{{e}}^{{{raised}}}")),
                    false => {
                        let inside = self.round(plain);
                        Out {
                            tex: format!("\\exp{}", solid(&inside.tex)),
                            tall: inside.tall,
                        }
                    }
                }
            }
            Known::LogBase(base, arg) => {
                let base = self.script(base)?;
                match simple(arg) {
                    true => Out::flat(format!("\\log_{{{base}}} {}", self.term(arg)?.tex)),
                    false => {
                        let inside = self.inner(bare(arg))?;
                        let inside = self.round(inside);
                        Out {
                            tex: format!("\\log_{{{base}}}{}", inside.tex),
                            tall: inside.tall,
                        }
                    }
                }
            }
            Known::Deriv(f, at) => {
                let f = self.term(f)?;
                match at {
                    None => Out::flat(format!("{}'", f.tex)),
                    Some(x) => {
                        let inside = self.inner(bare(x))?;
                        let inside = self.round(inside);
                        Out {
                            tex: format!("{}'{}", f.tex, inside.tex),
                            tall: inside.tall,
                        }
                    }
                }
            }
            Known::Lim {
                var,
                to,
                side,
                body,
            } => {
                let var = self.script(var)?;
                self.script += 1;
                let to = self.operand(to, MAX, false);
                self.script -= 1;
                let mut to = solid(&to?.tex);
                if let Some(side) = side {
                    to.push_str(&format!("^{{{side}}}"));
                }
                let body = self.operand(body, 67, false)?;
                Out {
                    tex: format!("\\lim_{{{var} \\to {to}}} {}", body.tex),
                    tall: true,
                }
            }
            Known::Image { pre, f, s } => {
                let f = match pre {
                    true => {
                        let f = self.base(f)?;
                        Out {
                            tex: format!("{}^{{-1}}", f.tex),
                            tall: f.tall,
                        }
                    }
                    false => self.operand(f, MAX, false)?,
                };
                self.depth += 1;
                let s = self.term(bare(s));
                self.depth -= 1;
                let s = s?;
                match s.tall {
                    true => Out {
                        tex: format!("{}\\left[ {} \\right]", f.tex, solid(&s.tex)),
                        tall: true,
                    },
                    false => Out {
                        tex: format!("{}[{}]", f.tex, s.tex),
                        tall: f.tall,
                    },
                }
            }
            Known::Padic(of, p) => Out::flat(format!("{of}_{{{}}}", self.script(p)?)),
            Known::Typed(names, ty) => {
                // `(x y : α)` is read as `x` applied to `y`: its names.
                let names = match &**names {
                    Expr::App(head, rest) => {
                        let mut all = vec![solid(&self.term(head)?.tex)];
                        for n in rest {
                            all.push(solid(&self.term(n)?.tex));
                        }
                        all.join("\\ ")
                    }
                    one => solid(&self.term(one)?.tex),
                };
                let ty = self.inner(ty)?;
                Out {
                    tex: format!("({names} : {})", ty.tex),
                    tall: ty.tall,
                }
            }
        })
    }
}
