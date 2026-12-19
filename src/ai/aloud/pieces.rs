//! A formula in the parts it is read aloud by: what the renderer's parser
//! makes of its TeX, without what only gives it a look (a size, a colour, a
//! space), and with a number's digits made one, and a name's letters.

use std::cell::Cell;

use ratex_parser::ParseNode;
use ratex_parser::parse_node::AtomFamily;

use super::phrases::{BIGS, GREEK, named, relation};

/// The most letters, numbers and signs of a formula that is said. Past that
/// — about ten seconds of them — its beginning is forgotten at its end. It
/// bounds the work too: each is read once.
const MOST: usize = 36;

/// A part of a formula, and what is written over it and under it.
#[derive(Debug, Clone)]
pub(super) struct Piece<'a> {
    pub what: What<'a>,
    pub sub: Option<&'a ParseNode>,
    pub sup: Option<&'a ParseNode>,
    /// In bold, as a vector is.
    pub bold: bool,
    /// Double-struck, as a set of numbers is.
    pub double: bool,
}

#[derive(Debug, Clone)]
pub(super) enum What<'a> {
    Number(String),
    /// A letter, as TeX has it: `x`, `\theta`.
    Letter(&'a str),
    /// A name, or words: `\text{…}`, `\operatorname{…}`.
    Words(String),
    /// Any other sign.
    Sign(&'a str),
    Open(&'a str),
    Close(&'a str),
    /// A bar: what is around it says whether it opens, closes or stands
    /// between ([`closing_bar`]).
    Bar(&'a str),
    /// A sum, an integral, a limit, as [`BIGS`] has it.
    Big(&'a str),
    Fraction(&'a ParseNode, &'a ParseNode),
    Choose(&'a ParseNode, &'a ParseNode),
    Root(&'a ParseNode, Option<&'a ParseNode>),
    Accent(&'a str, &'a ParseNode),
    /// What braces hold that has something over it or under it.
    Group(Vec<Piece<'a>>),
    /// What a bar after it takes the value of: `\left. … \right|_{x=0}`.
    Valued(Vec<Piece<'a>>),
    /// Rows of cells, and the bracket they open with: none, for lines.
    Rows(&'a [Vec<ParseNode>], &'a str),
    /// A wide space, or a line's end: one part of a row is over.
    Pause,
    /// A narrow one, which parts two names.
    Gap,
}

pub(super) const ARROWS: [&str; 5] = [
    "\\to",
    "\\rightarrow",
    "\\longrightarrow",
    "\\xrightarrow",
    "→",
];
pub(super) const MINUS: [&str; 2] = ["-", "−"];
pub(super) const TIMES_SIGNS: [&str; 5] = ["\\times", "×", "\\cdot", "⋅", "·"];
pub(super) const DOTS: [&str; 10] = [
    "\\ldots", "\\dots", "\\cdots", "\\@cdots", "\\dotsb", "\\dotsc", "\\vdots", "\\ddots", "…",
    "⋯",
];

impl<'a> Piece<'a> {
    pub fn of(what: What<'a>) -> Self {
        Piece {
            what,
            sub: None,
            sup: None,
            bold: false,
            double: false,
        }
    }

    /// With nothing over it or under it.
    pub fn is_plain(&self) -> bool {
        self.sub.is_none() && self.sup.is_none()
    }

    pub fn is_sign(&self, signs: &[&str]) -> bool {
        matches!(self.what, What::Sign(sign) if signs.contains(&sign))
    }

    /// Whether it relates what is on its two sides.
    pub fn relates(&self) -> bool {
        matches!(self.what, What::Sign(sign)
            if relation(sign).is_some() || ARROWS.contains(&sign) || sign == ":")
    }

    /// Whether a function's arguments, an index or a list begin with it.
    pub fn opens(&self) -> bool {
        matches!(self.what, What::Open("(" | "[" | "\\lbrack"))
    }
}

/// Reads a formula's nodes into pieces, and counts them.
#[derive(Default)]
pub(super) struct Reading {
    read: Cell<usize>,
}

impl Reading {
    /// The pieces of `nodes`: `None` where there is one that has no words, or
    /// there are too many by now.
    pub fn pieces<'a>(&self, nodes: &'a [ParseNode]) -> Option<Vec<Piece<'a>>> {
        let mut pieces = Vec::with_capacity(nodes.len());
        self.add_all(nodes, &mut pieces)?;
        one_by_one(pieces)
    }

    fn add_all<'a>(&self, nodes: &'a [ParseNode], out: &mut Vec<Piece<'a>>) -> Option<()> {
        nodes.iter().try_for_each(|node| self.add(node, out))
    }

    /// Another piece, if that is not one too many.
    fn put<'a>(&self, what: What<'a>, out: &mut Vec<Piece<'a>>) -> Option<()> {
        self.read.set(self.read.get() + 1);
        out.push(Piece::of(what));
        (self.read.get() <= MOST).then_some(())
    }

    fn add<'a>(&self, node: &'a ParseNode, out: &mut Vec<Piece<'a>>) -> Option<()> {
        match node {
            ParseNode::Atom { family, text, .. } => self.put(
                match (family, text.as_str()) {
                    (_, bar @ ("\\mid" | "\\parallel" | "\\|")) => What::Bar(bar),
                    (AtomFamily::Close, sign @ ("!" | "?")) => What::Sign(sign),
                    (AtomFamily::Open, open) => What::Open(open),
                    (AtomFamily::Close, close) => What::Close(close),
                    (_, sign) => What::Sign(sign),
                },
                out,
            ),
            ParseNode::MathOrd { text, .. } | ParseNode::TextOrd { text, .. } => {
                self.add_letter(text, out)
            }
            ParseNode::SpacingNode { .. } => {
                out.push(Piece::of(What::Gap));
                Some(())
            }
            ParseNode::Kern { dimension, .. } => {
                let wide = dimension.unit == "em" && dimension.number >= 1.0;
                out.push(Piece::of(if wide { What::Pause } else { What::Gap }));
                Some(())
            }
            ParseNode::Cr { .. } => {
                out.push(Piece::of(What::Pause));
                Some(())
            }
            ParseNode::OrdGroup { body, .. } => match body.as_slice() {
                // A thousand's comma, `10{,}000`.
                [ParseNode::Atom { text, .. }] if text == "," => {
                    let number = matches!(out.last(), Some(last)
                        if matches!(last.what, What::Number(_)));
                    if number {
                        return Some(());
                    }
                    self.put(What::Sign(","), out)
                }
                // An indicator's 1, as `render::INDICATOR` writes it.
                [
                    ParseNode::TextOrd { text, .. },
                    ParseNode::Kern { .. },
                    ParseNode::Font { .. },
                ] if text == "1" => self.put(What::Words("indicator".into()), out),
                body => self.add_all(body, out),
            },
            ParseNode::SupSub { base, sup, sub, .. } => {
                self.add_scripted(base.as_deref()?, sup.as_deref(), sub.as_deref(), out)
            }
            ParseNode::GenFrac {
                numer,
                denom,
                has_bar_line,
                left_delim,
                ..
            } => match (has_bar_line, left_delim.as_deref()) {
                (true, _) => self.put(What::Fraction(numer, denom), out),
                (false, Some("(")) => self.put(What::Choose(numer, denom), out),
                _ => None,
            },
            ParseNode::Sqrt { body, index, .. } => {
                self.put(What::Root(body, index.as_deref()), out)
            }
            ParseNode::Accent { label, base, .. } => self.put(What::Accent(label, base), out),
            ParseNode::Overline { body, .. } => self.put(What::Accent("\\overline", body), out),
            ParseNode::Op {
                name: Some(name),
                symbol,
                ..
            } => self.add_operator(name, *symbol, out),
            ParseNode::Op {
                body: Some(body), ..
            } => self.add_all(body, out),
            ParseNode::OperatorName { body, .. } => {
                let name = letters_of(body)?;
                self.put(called(name), out)
            }
            ParseNode::Font { font, body, .. } => self.add_in_font(font, body, out),
            ParseNode::Text { body, .. } => self.put(What::Words(letters_of(body)?), out),
            ParseNode::Verb { body, .. } => self.put(What::Words(body.clone()), out),
            ParseNode::DelimSizing { mclass, delim, .. } => {
                let delim = delim.as_str();
                let what = match (is_bar(delim), mclass.as_str()) {
                    (true, "mopen") => What::Open(delim),
                    (true, "mclose") if bar_opened(out) => What::Close(delim),
                    (true, _) => What::Bar(delim),
                    (false, _) if is_open(delim) => What::Open(delim),
                    (false, _) if delim == "/" => What::Sign("/"),
                    (false, _) => What::Close(delim),
                };
                self.put(what, out)
            }
            ParseNode::LeftRight {
                body, left, right, ..
            } => self.add_bracketed(body, left, right, out),
            ParseNode::Middle { delim, .. } => self.put(What::Bar(delim), out),
            ParseNode::Array { body, .. } => self.put(What::Rows(body, ""), out),
            ParseNode::XArrow { label, .. } if label == "\\xrightarrow" => {
                self.put(What::Sign("\\xrightarrow"), out)
            }
            // Read for what is in them.
            ParseNode::Color { body, .. }
            | ParseNode::Styling { body, .. }
            | ParseNode::Sizing { body, .. }
            | ParseNode::MClass { body, .. }
            | ParseNode::HBox { body, .. }
            | ParseNode::Pmb { body, .. }
            | ParseNode::Href { body, .. }
            | ParseNode::Html { body, .. }
            | ParseNode::HtmlMathMl { mathml: body, .. }
            | ParseNode::MathChoice { text: body, .. } => self.add_all(body, out),
            ParseNode::Underline { body, .. }
            | ParseNode::Enclose { body, .. }
            | ParseNode::Smash { body, .. }
            | ParseNode::RaiseBox { body, .. }
            | ParseNode::VCenter { body, .. }
            | ParseNode::AccentUnder { base: body, .. }
            | ParseNode::HorizBrace { base: body, .. } => self.add(body, out),
            // Not seen either.
            ParseNode::Phantom { .. }
            | ParseNode::VPhantom { .. }
            | ParseNode::Rule { .. }
            | ParseNode::Tag { .. }
            | ParseNode::NoNumber { .. }
            | ParseNode::Internal { .. }
            | ParseNode::ColorToken { .. }
            | ParseNode::Size { .. } => Some(()),
            _ => None,
        }
    }

    fn add_letter<'a>(&self, text: &'a str, out: &mut Vec<Piece<'a>>) -> Option<()> {
        match text {
            digit if is_digit(digit) => {
                // Its digits are one number, its point among them.
                if let Some(last) = out.last_mut()
                    && last.is_plain()
                    && let What::Number(number) = &mut last.what
                {
                    number.push_str(digit);
                    return Some(());
                }
                self.put(What::Number(digit.to_string()), out)
            }
            bar if is_bar(bar) => self.put(What::Bar(bar), out),
            // What a proof ends with.
            "\\square" | "\\Box" | "\\blacksquare" | "\\relax" => Some(()),
            letter if is_letter(letter) => self.put(What::Letter(letter), out),
            sign => self.put(What::Sign(sign), out),
        }
    }

    /// `\sum`, `\max`, `\sin`: what has its limits over it and under it, and
    /// the functions with names of their own.
    fn add_operator<'a>(
        &self,
        name: &'a str,
        symbol: bool,
        out: &mut Vec<Piece<'a>>,
    ) -> Option<()> {
        // `\arg\max` is one.
        if let Some(Piece {
            what: What::Words(before),
            ..
        }) = out.last()
            && before == "arg"
            && let "\\max" | "\\min" = name
        {
            out.pop();
            let both = if name == "\\max" { "argmax" } else { "argmin" };
            return self.put(What::Big(both), out);
        }
        match name {
            "\\lim" => self.put(What::Big(name), out),
            _ if named(&BIGS, |(names, _)| names, name).is_some() => self.put(What::Big(name), out),
            // One with no name to call it by.
            _ if symbol => None,
            _ => self.put(What::Words(name.trim_start_matches('\\').into()), out),
        }
    }

    fn add_in_font<'a>(
        &self,
        font: &str,
        body: &'a ParseNode,
        out: &mut Vec<Piece<'a>>,
    ) -> Option<()> {
        // A name's letters: upright, or in the face of code.
        if let "mathrm" | "mathtt" | "mathsf" | "mathit" = font
            && let Some(name) = letters_of(std::slice::from_ref(body))
            && name.chars().count() > 1
            && !name.chars().all(|c| c.is_ascii_digit() || c == '.')
        {
            return self.put(called(name), out);
        }
        let from = out.len();
        self.add(body, out)?;
        for piece in out.iter_mut().skip(from) {
            piece.bold |= matches!(font, "mathbf" | "boldsymbol" | "bold");
            piece.double |= font == "mathbb";
        }
        Some(())
    }

    fn add_bracketed<'a>(
        &self,
        body: &'a [ParseNode],
        left: &'a str,
        right: &'a str,
        out: &mut Vec<Piece<'a>>,
    ) -> Option<()> {
        if let [ParseNode::Array { body: rows, .. }] = body {
            return self.put(What::Rows(rows, left), out);
        }
        match (left, right) {
            (".", bar) if is_bar(bar) => {
                let held = self.pieces(body)?;
                self.put(What::Valued(held), out)
            }
            // One with its other half not written.
            (".", _) | (_, ".") => self.add_all(body, out),
            _ => {
                self.put(What::Open(left), out)?;
                self.add_all(body, out)?;
                self.put(What::Close(right), out)
            }
        }
    }

    /// What has something over it or under it.
    fn add_scripted<'a>(
        &self,
        base: &'a ParseNode,
        sup: Option<&'a ParseNode>,
        sub: Option<&'a ParseNode>,
        out: &mut Vec<Piece<'a>>,
    ) -> Option<()> {
        match base {
            // A brace's label is told after what it holds.
            ParseNode::HorizBrace { base, .. } => {
                self.add(base, out)?;
                out.push(Piece::of(What::Pause));
                self.add(sup.or(sub)?, out)?;
                out.push(Piece::of(What::Pause));
                return Some(());
            }
            // What is set over a relation is a remark on it.
            ParseNode::Op {
                body: Some(body),
                name: None,
                ..
            } => return self.add_all(body, out),
            _ => {}
        }
        // A number's last digit: the power is of all of it.
        if let ParseNode::TextOrd { text, .. } = base
            && is_digit(text)
            && matches!(out.last(), Some(last)
                if last.is_plain() && matches!(last.what, What::Number(_)))
        {
            self.add(base, out)?;
            let number = out.last_mut()?;
            (number.sub, number.sup) = (sub, sup);
            return Some(());
        }
        // `\arg\max_x` is one piece with the one before.
        let from = match out.last() {
            Some(Piece {
                what: What::Words(name),
                ..
            }) if name == "arg" => out.len() - 1,
            _ => out.len(),
        };
        self.add(base, out)?;
        let mut held = one_by_one(out.split_off(from))?;
        match held.len() {
            // Nothing for it to be over or under: an isotope's number.
            0 => return None,
            1 if held[0].is_plain() => out.append(&mut held),
            _ => out.push(Piece::of(What::Group(held))),
        }
        let piece = out.last_mut()?;
        (piece.sub, piece.sup) = (sub, sup);
        Some(())
    }
}

/// What is called `name`: a few names are of what has its limits under it.
fn called<'a>(name: String) -> What<'a> {
    match name.as_str() {
        "argmax" => What::Big("argmax"),
        "argmin" => What::Big("argmin"),
        "max" => What::Big("\\max"),
        "min" => What::Big("\\min"),
        _ => What::Words(name),
    }
}

/// `pieces` with the letters of a name made one, and the marks of a sign, and
/// no narrow spaces. `None`: a sign is struck through that has no words so.
fn one_by_one(pieces: Vec<Piece<'_>>) -> Option<Vec<Piece<'_>>> {
    let mut out: Vec<Piece> = Vec::with_capacity(pieces.len());
    for run in pieces.chunk_by(|a, b| a.is_plain() && letter(a).is_some() && letter(b).is_some()) {
        let word: String = run.iter().filter_map(letter).collect();
        match run {
            [.., last] if is_word(&word) => out.push(Piece {
                what: called(word),
                ..last.clone()
            }),
            _ => out.extend(run.iter().cloned()),
        }
    }
    out.retain(|piece| !matches!(piece.what, What::Gap));
    in_thousands(&mut out);
    let mut at = 0;
    while at < out.len() {
        let next = match out.get(at + 1).map(|next| &next.what) {
            Some(What::Sign(sign)) => Some(*sign),
            _ => None,
        };
        // The stroke through a sign is written before it.
        let both = match (&out[at].what, next) {
            (What::Sign("\u{338}"), Some("=")) => Some("≠"),
            (What::Sign("\u{338}"), Some("\\in" | "∈")) => Some("∉"),
            (What::Sign("\u{338}"), _) => return None,
            (What::Sign(":"), Some("=")) => Some(":="),
            _ => None,
        };
        if let Some(both) = both {
            out[at].what = What::Sign(both);
            out.remove(at + 1);
        }
        at += 1;
    }
    Some(out)
}

/// Makes one number of one written with commas at its thousands, `10,000`:
/// not in brackets, nor beside another comma, where they part a list's.
fn in_thousands(pieces: &mut Vec<Piece>) {
    let comma = |piece: Option<&Piece>| piece.is_some_and(|piece| piece.is_sign(&[","]));
    let mut depth = 0;
    let mut at = 0;
    while at < pieces.len() {
        match &pieces[at].what {
            What::Open(_) => depth += 1,
            What::Close(_) => depth -= 1,
            What::Number(first)
                if depth == 0
                    && pieces[at].is_plain()
                    && (1..=3).contains(&first.len())
                    && first.parse::<u16>().is_ok_and(|n| n > 0)
                    && !(at > 0 && comma(pieces.get(at - 1))) =>
            {
                let mut number = first.clone();
                let mut end = at;
                while pieces[end].is_plain()
                    && comma(pieces.get(end + 1))
                    && let Some(What::Number(next)) = pieces.get(end + 2).map(|next| &next.what)
                    && next.split('.').next().is_some_and(|whole| whole.len() == 3)
                {
                    number.push_str(next);
                    end += 2;
                }
                if end > at && !comma(pieces.get(end + 1)) {
                    pieces[end].what = What::Number(number);
                    pieces.drain(at..end);
                }
            }
            _ => {}
        }
        at += 1;
    }
}

/// A plain letter of the alphabet, which may be one of a name.
fn letter(piece: &Piece) -> Option<char> {
    match piece.what {
        What::Letter(letter) if letter.len() == 1 && !piece.bold && !piece.double => {
            letter.chars().next()
        }
        _ => None,
    }
}

/// Whether letters written against each other are a word, as models write one
/// with no command round it (`loss`), and not so many factors: three or more,
/// with a vowel and another letter, and neither the alphabet's own next ones
/// (`abc`) nor indices (`ikj`).
fn is_word(letters: &str) -> bool {
    let vowel = |c: char| "aeiouAEIOU".contains(c);
    letters.len() >= 3
        && letters.chars().skip(1).all(|c| c.is_ascii_lowercase())
        && letters.chars().any(vowel)
        && !letters.chars().all(vowel)
        && !letters.chars().all(|c| "ijkl".contains(c))
        && !letters
            .as_bytes()
            .windows(2)
            .all(|two| two[1] == two[0] + 1)
}

/// The parts of `pieces` at those `at` picks, but for what is in brackets.
pub(super) fn parted<'p, 'a>(
    pieces: &'p [Piece<'a>],
    at: impl Fn(&Piece<'a>) -> bool,
) -> Vec<&'p [Piece<'a>]> {
    let mut parts = Vec::new();
    let (mut from, mut i) = (0, 0);
    while i < pieces.len() {
        let closes = match pieces[i].what {
            What::Open(_) => closing(pieces, i),
            What::Bar(_) => closing_bar(pieces, i),
            _ => None,
        };
        if let Some(close) = closes {
            i = close;
        } else if at(&pieces[i]) {
            parts.push(&pieces[from..i]);
            from = i + 1;
        }
        i += 1;
    }
    parts.push(&pieces[from..]);
    parts
}

/// Where what opens at `at` closes.
pub(super) fn closing(pieces: &[Piece], at: usize) -> Option<usize> {
    let mut depth = 0;
    for (i, piece) in pieces.iter().enumerate().skip(at) {
        match piece.what {
            What::Open(_) => depth += 1,
            What::Close(_) => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// Where the other bar is of the two that the one at `at` is the first of.
/// `None`: it stands alone, between two things.
pub(super) fn closing_bar(pieces: &[Piece], at: usize) -> Option<usize> {
    let What::Bar(bar) = pieces[at].what else {
        return None;
    };
    if bar == "\\mid" || !pieces[at].is_plain() {
        return None;
    }
    let mut depth = 0;
    for (i, piece) in pieces.iter().enumerate().skip(at + 1) {
        match piece.what {
            What::Open(_) => depth += 1,
            What::Close(_) if depth == 0 => return None,
            What::Close(_) => depth -= 1,
            What::Bar(other) if depth == 0 && other == bar => return (i > at + 1).then_some(i),
            _ => {}
        }
    }
    None
}

/// Whether a bar that opens is written in `pieces` and none that closes it.
fn bar_opened(pieces: &[Piece]) -> bool {
    let last = pieces.iter().rev().find_map(|piece| match piece.what {
        What::Open(bar) if is_bar(bar) => Some(true),
        What::Close(bar) if is_bar(bar) => Some(false),
        _ => None,
    });
    last.unwrap_or(false)
}

/// The letters of a name, or of words, as they are read: `None` where there
/// is more in it than letters.
pub(super) fn letters_of(nodes: &[ParseNode]) -> Option<String> {
    let mut out = String::new();
    for node in nodes {
        match node {
            ParseNode::MathOrd { text, .. }
            | ParseNode::TextOrd { text, .. }
            | ParseNode::Atom { text, .. }
            | ParseNode::SpacingNode { text, .. } => match text.as_str() {
                "\\ " | "~" | "\\nobreakspace" | "\\space" => out.push(' '),
                // `\_`, `\%`.
                escaped if escaped.len() == 2 && escaped.starts_with('\\') => {
                    out.push_str(&escaped[1..]);
                }
                command if command.starts_with('\\') => return None,
                text => out.push_str(text),
            },
            ParseNode::Kern { .. } => {}
            ParseNode::OrdGroup { body, .. }
            | ParseNode::Text { body, .. }
            | ParseNode::Styling { body, .. }
            | ParseNode::MClass { body, .. } => out.push_str(&letters_of(body)?),
            ParseNode::Font { body, .. } => {
                out.push_str(&letters_of(std::slice::from_ref(body))?);
            }
            _ => return None,
        }
    }
    Some(out)
}

pub(super) fn is_digit(text: &str) -> bool {
    text.len() == 1 && text.bytes().all(|b| b.is_ascii_digit() || b == b'.')
}

pub(super) fn is_letter(text: &str) -> bool {
    let mut letters = text.chars();
    let one = matches!((letters.next(), letters.next()), (Some(c), None) if c.is_alphabetic());
    one || ["\\ell", "\\imath", "\\jmath"].contains(&text)
        || GREEK.iter().any(|names| names.contains(&text))
}

fn is_open(delim: &str) -> bool {
    [
        "(", "[", "\\{", "\\lbrace", "\\langle", "\\lfloor", "\\lceil", "\\lvert", "\\lVert",
        "\\lbrack", "⟨", "⌊", "⌈",
    ]
    .contains(&delim)
}

fn is_bar(delim: &str) -> bool {
    ["|", "\\|", "\\vert", "\\Vert", "∣", "∥"].contains(&delim)
}
