//! A formula in a text Clew shows: a markdown file's, an answer's, an
//! explanation's, a notebook's, a doc comment's.
//!
//! iced's markdown reader reads no mathematics, so a formula is handed to
//! it as a word that stands for it and carries it whole ([`Formula::word`]).
//! So it stays where it is written, in its paragraph, its list, its table, in
//! bold and in a link's words; where those are drawn the word is read back
//! ([`Formula::of_word`]) and the formula set in its place (`ui::mathtext`).
//! It was a link once: one in another is none, and beside a Chinese letter
//! the stars of bold round one were stars.
//!
//! What is set there is a [`Typeset`]: the formula's ink, its box, and its
//! picture at each size it is read at ([`Picture`]).

use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;

use iced::widget::svg;
use iced::{Color, Size, Vector};

use crate::incremental::content_hash;
use crate::render::{INK, MathPiece, UNITS_PER_EM};

/// A formula: its TeX, and how it is set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Formula {
    /// What it is kept under once typeset: its TeX's, and how it is set.
    pub key: u64,
    pub tex: String,
    /// In a line of text (`$…$`), not on its own (`$$…$$`).
    pub inline: bool,
}

/// The letters a formula's word is written in, of those kept for private
/// use, which no text has: first the one for how it is set, then one for each
/// byte of its TeX, from [`BYTES`] on, and [`END`].
const IN_LINE: char = '\u{10F100}';
const OWN: char = '\u{10F101}';
const END: char = '\u{10F102}';
const BYTES: u32 = 0x10F000;

impl Formula {
    pub fn new(tex: &str, inline: bool) -> Formula {
        let tex = on_one_line(tex);
        Formula {
            key: content_hash(format!("formula:{inline}:{tex}").as_bytes()),
            tex,
            inline,
        }
    }

    /// As it is written in a text: what is shown of one that is not TeX.
    pub fn written(&self) -> String {
        let marks = if self.inline { "$" } else { "$$" };
        [marks, self.tex.as_str(), marks].concat()
    }

    /// The word it is handed to iced's markdown reader as. Letters alone, so
    /// that nothing in it is read as markdown, a table's `|` or a backtick,
    /// and what is beside it is read as it is beside any word.
    pub fn word(&self) -> String {
        let tex = self.tex.bytes().map(u32::from);
        let begins = if self.inline { IN_LINE } else { OWN };
        std::iter::once(begins)
            .chain(tex.filter_map(|byte| char::from_u32(BYTES + byte)))
            .chain([END])
            .collect()
    }

    /// The formula `word` stands for ([`Formula::word`]): `None` for any
    /// other.
    pub fn of_word(word: &str) -> Option<Formula> {
        let mut letters = word.chars();
        let inline = match letters.next()? {
            IN_LINE => true,
            OWN => false,
            _ => return None,
        };
        if letters.next_back() != Some(END) {
            return None;
        }
        let byte = |letter| u8::try_from(u32::from(letter).checked_sub(BYTES)?).ok();
        let tex: Option<Vec<u8>> = letters.map(byte).collect();
        Some(Formula::new(&String::from_utf8(tex?).ok()?, inline))
    }
}

/// Whether there is a formula in `text`, which is to say its word.
pub fn is_in(text: &str) -> bool {
    text.contains(END)
}

/// The formulas whose words are in `text`.
pub fn all_in(text: &str) -> Vec<Formula> {
    match is_in(text) {
        true => parted(text)
            .into_iter()
            .filter_map(Formula::of_word)
            .collect(),
        false => Vec::new(),
    }
}

/// `text` in pieces: the word of each formula in it, and what is between
/// them.
pub fn parted(text: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut rest = text;
    while let Some(begins) = rest.find([IN_LINE, OWN])
        && let Some(long) = rest[begins..].find(END)
    {
        let (before, word) = rest.split_at(begins);
        let (word, after) = word.split_at(long + END.len_utf8());
        pieces.extend([before, word]);
        rest = after;
    }
    pieces.push(rest);
    pieces.retain(|piece| !piece.is_empty());
    pieces
}

/// `text` with each formula in it as it is written: for words shown where no
/// formula is set, a picture's name.
pub fn as_written(text: &str) -> Cow<'_, str> {
    if !is_in(text) {
        return text.into();
    }
    let pieces = parted(text).into_iter();
    let written = pieces.map(|piece| match Formula::of_word(piece) {
        Some(formula) => Cow::Owned(formula.written()),
        None => Cow::Borrowed(piece),
    });
    written.collect::<String>().into()
}

/// Whether the dollar between `before` and `after` is a price's, written
/// after its number: `5$, or 6$`, `5$-10$`. It begins no formula.
pub fn is_a_prices(before: &str, after: &str) -> bool {
    let after = after.strip_prefix(['-', '–']).map_or_else(
        || after.starts_with(|c: char| ",.;:!?)/，。；：！？）、".contains(c)),
        |to| to.starts_with(|c: char| c.is_ascii_digit()),
    );
    after && before.ends_with(|c: char| c.is_ascii_digit())
}

/// The environments of LaTeX's that hold mathematics and nothing else: those
/// that are lines of it.
const LINES: [&str; 11] = [
    "equation",
    "align",
    "aligned",
    "alignat",
    "alignedat",
    "flalign",
    "gather",
    "gathered",
    "multline",
    "eqnarray",
    "split",
];
/// And the others.
const ENVIRONMENTS: [&str; 11] = [
    "cases",
    "dcases",
    "array",
    "matrix",
    "pmatrix",
    "bmatrix",
    "Bmatrix",
    "vmatrix",
    "Vmatrix",
    "smallmatrix",
    "CD",
];

/// Whether `text` begins with one of them, `\begin{align}`: a formula on its
/// own though no dollars stand round it, as notebooks and models write one.
pub fn begins_environment(text: &str) -> bool {
    let Some(rest) = text.strip_prefix("\\begin{") else {
        return false;
    };
    let letters = |c: char| c.is_ascii_alphabetic();
    let (name, after) = rest.split_at(rest.find(|c| !letters(c)).unwrap_or(rest.len()));
    (after.starts_with('}') || after.starts_with("*}"))
        && (LINES.contains(&name) || ENVIRONMENTS.contains(&name))
}

/// How long the environment `text` begins with is, to the end of its
/// `\end{align}`: `None` where it begins with none, or none ends it.
pub fn environment(text: &str) -> Option<usize> {
    if !begins_environment(text) {
        return None;
    }
    let begins = &text[..text.find('}')? + 1];
    let ends = begins.replacen("\\begin", "\\end", 1);
    let (mut depth, mut at) = (0, 0);
    while let Some(next) = text[at..].find('\\') {
        at += next;
        if text[at..].starts_with(begins) {
            depth += 1;
            at += begins.len();
        } else if text[at..].starts_with(&ends) {
            depth -= 1;
            at += ends.len();
            if depth == 0 {
                return Some(at);
            }
        } else {
            at += 1;
        }
    }
    None
}

/// What ends the formula on its own that `line` begins, where it is not
/// ended on that line: `$$`, `\]`, `\end{align}`.
pub fn left_open(line: &str) -> Option<String> {
    for (open, close) in [("$$", "$$"), ("\\[", "\\]")] {
        if let Some(tex) = line.strip_prefix(open) {
            return (!tex.contains(close)).then(|| close.to_string());
        }
    }
    if !begins_environment(line) || environment(line).is_some() {
        return None;
    }
    let begins = &line[..line.find('}')? + 1];
    Some(begins.replacen("\\begin", "\\end", 1))
}

/// Whether a formula on its own may begin after `before` in its line: after
/// nothing, or the marks of the list and of the quote it is in.
pub fn may_begin(before: &str) -> bool {
    let marks = |c: char| c.is_whitespace() || c.is_ascii_digit() || "->*+.)".contains(c);
    before.chars().all(marks)
}

/// Whether the dollar after `tex` ends a formula in a line of text, `after`
/// after it. The next price's does not (`$5/$10`), nor the next variable's
/// (`$MAJOR.$MINOR`, `${a}${b}`): a name right after it, and before it a mark
/// that ends no formula, or the bar between two cells of a table.
pub fn may_end(tex: &str, after: &str) -> bool {
    let Some(mark) = tex.chars().next_back() else {
        return false;
    };
    let next = after.chars().next().unwrap_or(' ');
    let name = next.is_ascii_alphabetic() || next == '_';
    let parts = || match mark {
        '|' => tex.matches('|').count() % 2 == 1,
        _ => ".,:;/&@_".contains(mark),
    };
    !(mark.is_whitespace()
        || next.is_ascii_digit()
        || next == '{'
        || name && tex.len() > 1 && parts())
}

/// Longest TeX with spaces just inside its dollars, in bytes
/// ([`plainly_tex`]).
const MAX_PADDED: usize = 400;

/// Whether `tex` is a formula though there are spaces just inside its
/// dollars, as notebooks and some models write one: letters and signs, and no
/// word but a command's or one in braces. In `$ 5 and $ 10` there are two
/// prices, and in `$ cargo test` a shell.
pub fn plainly_tex(tex: &str) -> bool {
    if tex.len() > MAX_PADDED {
        return false;
    }
    let (mut depth, mut long, mut letters, mut command) = (0usize, 0, false, false);
    for c in tex.chars() {
        if c.is_ascii_alphabetic() {
            (long, letters) = (long + 1, true);
            if long > 2 && depth == 0 && !command {
                return false;
            }
            continue;
        }
        (long, command) = (0, c == '\\');
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    let tex = tex.trim();
    letters && (!tex.contains(' ') || tex.contains(|c| "\\^_{=<>+-*/(|".contains(c)))
}

/// Whether one that `after` follows ends its line, but for the marks of the
/// sentence it is in ([`stops`]).
pub fn ends_line(after: &str) -> bool {
    let line = after.split('\n').next().unwrap_or("").trim_start();
    line[stops(line).1..].trim().is_empty()
}

/// `tex`, a formula on its own, with the marks of a sentence written right
/// against its end, in `after`, set in it, and how long they are there. Left
/// out of it, its comma stood alone on the line under it.
pub fn with_stops(tex: &str, after: &str) -> (String, usize) {
    let (stops, long) = stops(after);
    if stops.is_empty() {
        return (tex.to_string(), 0);
    }
    // Where it is lines, at the last one's end: after them all, a mark
    // stands beside the middle of them.
    let lines = |tex: &str| {
        let tex = tex.trim_end();
        let at = tex.rfind("\\end{")?;
        let name = tex[at..].strip_prefix("\\end{")?.strip_suffix('}')?;
        LINES.contains(&name.trim_end_matches('*')).then_some(at)
    };
    let mut end = tex.len();
    while let Some(inner) = lines(&tex[..end]) {
        end = inner;
    }
    let (mut last, mut rest) = tex.split_at(end);
    // What ends a line begins another, with nothing on it.
    if !rest.is_empty()
        && let Some(line) = last.trim_end().strip_suffix("\\\\")
    {
        (last, rest) = (line, &tex[line.len() + 2..]);
    }
    ([last, &stops, rest].concat(), long)
}

/// The marks of a sentence `after` begins with, as they are set in a
/// formula, and how long they are there.
fn stops(after: &str) -> (String, usize) {
    let (mut set, mut long) = (String::new(), 0);
    for c in after.chars() {
        set.push(match c {
            ',' | '，' | '、' => ',',
            '.' | '。' | '．' => '.',
            ';' | '；' => ';',
            ':' | '：' => ':',
            _ => break,
        });
        long += c.len_utf8();
    }
    (set, long)
}

/// `tex` on one line: kept under one key however its lines were broken,
/// and shown on one where it cannot be read. A comment, `%` to the end of
/// its line, is left out: on one line it would take the rest with it.
fn on_one_line(tex: &str) -> String {
    let mut words = Vec::new();
    for line in tex.lines() {
        let bytes = line.as_bytes();
        let escaped = |at: usize| {
            let before = bytes[..at].iter().rev();
            before.take_while(|&&b| b == b'\\').count() % 2 == 1
        };
        let comment = (0..bytes.len()).find(|&at| bytes[at] == b'%' && !escaped(at));
        words.extend(line[..comment.unwrap_or(line.len())].split_whitespace());
    }
    let mut out = words.join(" ");
    // A space a backslash makes is a sign.
    if out.bytes().rev().take_while(|b| *b == b'\\').count() % 2 == 1 {
        out.push(' ');
    }
    out
}

/// Room round a formula in its picture, in ems, for what a glyph draws
/// outside its own box: an italic's overhang, an accent.
pub const MARGIN_EM: f32 = 0.2;

/// A formula, typeset: its ink, and its box in ems. Its copies share their
/// pictures.
#[derive(Debug, Clone)]
pub struct Typeset {
    /// How wide it is, how far it reaches above its baseline, how far
    /// below.
    pub width: f32,
    pub height: f32,
    pub depth: f32,
    /// Its number, on its baseline ([`MathPiece::number`]).
    pub number: Option<Rc<Typeset>>,
    ink: Rc<str>,
    /// Whether some of it is in a colour of its own: its TeX asks for one,
    /// or a glyph of it is a picture (an emoji).
    colours: bool,
    /// Its pictures so far, each under what it is set as: in a text, in a
    /// heading, muted in a quote — a handful.
    pictures: Rc<RefCell<Vec<(Look, Picture)>>>,
}

/// What a formula's picture is made for: the size of its em (its bits), and
/// the colour of the words round it where that is drawn into it.
type Look = (u32, Option<[u8; 4]>);

/// A formula's picture at one size.
///
/// Its box is whole pixels, and so is the way from its corner to where the
/// formula begins on its baseline: on a line's own baseline it stands on it
/// to the pixel, its flat feet as sharp as the letters' beside it. At a
/// part of a pixel it stood a little under the line, and soft.
#[derive(Debug, Clone)]
pub struct Picture {
    pub handle: svg::Handle,
    pub size: Size,
    /// From its top left corner to where the formula begins, on its
    /// baseline.
    pub origin: Vector,
    /// The colour it is drawn in, all of it: `None` for one with colours of
    /// its own, which is drawn as it is.
    pub color: Option<Color>,
}

impl From<MathPiece> for Typeset {
    fn from(piece: MathPiece) -> Self {
        let rest = || piece.ink.split(INK);
        Typeset {
            width: piece.width,
            height: piece.height,
            depth: piece.depth,
            number: piece.number.map(|number| Rc::new(Typeset::from(*number))),
            colours: rest().any(|ink| ink.contains("rgba(") || ink.contains("<image")),
            ink: piece.ink.into(),
            pictures: Rc::default(),
        }
    }
}

impl Typeset {
    /// Its picture with one em `em` pixels, among words in `color`.
    pub fn picture(&self, em: f32, color: Color) -> Picture {
        let look = (em.to_bits(), self.colours.then(|| color.into_rgba8()));
        let mut pictures = self.pictures.borrow_mut();
        let picture = match pictures.iter().find(|(made, _)| *made == look) {
            Some((_, picture)) => picture.clone(),
            None => {
                let picture = self.draw(em, color);
                pictures.push((look, picture.clone()));
                picture
            }
        };
        Picture {
            color: (!self.colours).then_some(color),
            ..picture
        }
    }

    /// Its picture's box with one em `em` pixels, and where in it the
    /// formula begins ([`Picture`]).
    pub fn frame(&self, em: f32) -> (Size, Vector) {
        let whole = |ems: f32| ((ems + MARGIN_EM) * em).ceil().max(1.0);
        let origin = Vector::new(whole(0.0), whole(self.height));
        let size = Size::new(origin.x + whole(self.width), origin.y + whole(self.depth));
        (size, origin)
    }

    fn draw(&self, em: f32, color: Color) -> Picture {
        let (size, origin) = self.frame(em);
        // The ink is set from the top of the formula's own box, so many
        // units to an em.
        let scale = em / UNITS_PER_EM;
        let top = origin.y - self.height * em;
        let ink = match self.colours {
            true => {
                let [r, g, b, _] = color.into_rgba8();
                let words = format!("rgba({r},{g},{b},{})", color.a);
                Cow::Owned(self.ink.replace(INK, &words))
            }
            false => Cow::Borrowed(&*self.ink),
        };
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" \
             width=\"{w}\" height=\"{h}\"><g transform=\"translate({x} {top}) \
             scale({scale})\">{ink}</g></svg>",
            w = size.width,
            h = size.height,
            x = origin.x,
        );
        Picture {
            handle: svg::Handle::from_memory(svg.into_bytes()),
            size,
            origin,
            color: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The word that stands for a formula carries it whole, whatever is in
    /// it, what markdown would read — a table's bar, a backtick, brackets, a
    /// star — and letters of any language: a word to markdown, with nothing
    /// in it but letters. No other word is a formula, nor a piece of one.
    #[test]
    fn a_formulas_word_carries_it_whole() {
        for tex in [
            "a | b",
            "a`b",
            "f[g](h) *x* _y_ <z>",
            "\\text{面积} = \\pi r^2",
            "x",
        ] {
            for inline in [true, false] {
                let formula = Formula::new(tex, inline);
                let word = formula.word();
                let private = |c: char| ('\u{100000}'..='\u{10FFFD}').contains(&c);
                assert!(word.chars().all(private), "{word:?}");
                assert_eq!(Formula::of_word(&word), Some(formula));
                let half = word.trim_end_matches(END);
                for other in ["", "x", half, &format!("{word}."), &format!("{half}x{END}")] {
                    assert_eq!(Formula::of_word(other), None, "{other:?}");
                }
            }
        }
    }

    /// The formulas among words are told from them, side by side and at either
    /// end; a word that was cut is none, and is left where it is.
    #[test]
    fn words_are_parted_from_the_formulas_in_them() {
        let [x, y] = ["x", "y"].map(|tex| Formula::new(tex, true).word());
        let text = format!("{x}{y}, 其中 {x}");
        assert_eq!(parted(&text), [&*x, &y, ", 其中 ", &x]);
        assert_eq!(as_written(&text), "$x$$y$, 其中 $x$");
        assert!(is_in(&text) && !is_in("x"));
        assert_eq!(parted("x"), ["x"]);
        assert!(parted("").is_empty());
        let cut = x.trim_end_matches(END);
        assert_eq!(parted(cut), [cut]);
    }

    /// However its lines are broken a formula is the same one, and a
    /// comment in it ends with its own line: on one line it took the rest
    /// of the formula with it. A percent sign that is written is kept.
    #[test]
    fn a_formula_is_one_line_without_its_comments() {
        let broken = Formula::new("x % what goes in\n  + y", false);
        assert_eq!(broken.tex, "x + y");
        assert_eq!(broken, Formula::new(" x +\ny ", false));
        assert_eq!(
            Formula::new("50\\% of\\\\% all\nx", true).tex,
            "50\\% of\\\\ x"
        );
        assert_eq!(broken.written(), "$$x + y$$");
        assert_eq!(Formula::new("x", true).written(), "$x$");
    }

    /// A dollar ends a formula in a line unless it is the next price's or the
    /// next variable's. With spaces just inside them two are a formula's only
    /// if what is between them can be nothing else.
    #[test]
    fn a_dollar_may_be_a_prices_or_a_variables() {
        for (tex, after, ends) in [
            ("x", " and", true),
            ("ij", "th", true),
            ("x", ".", true),
            ("e^-", "beam", true),
            ("/", "s", true),
            ("f(", "x", true),
            ("x ", "", false),
            ("5/", "10", false),
            ("MAJOR.", "MINOR", false),
            ("HOME/", "USER", false),
            ("REPO:", "TAG", false),
            ("HOME|", "PATH", false),
            ("|x|", "s", true),
            ("{a}", "{b}", false),
            ("", "x$", false),
        ] {
            assert_eq!(may_end(tex, after), ends, "{tex:?}, {after:?}");
        }
        for (before, after, price) in [
            ("5", ", or 6$", true),
            ("价格5", "。", true),
            ("5", "-10$", true),
            ("2", "-\\epsilon$", false),
            ("2", "\\pi$", false),
            ("x", ", y$", false),
            ("5", "", false),
        ] {
            assert_eq!(is_a_prices(before, after), price, "{before:?}, {after:?}");
        }
        for tex in [
            " x ",
            " \\theta ",
            " z^{[1](i)} ",
            " a = b ",
            " \\text{for all} x ",
        ] {
            assert!(plainly_tex(tex), "{tex:?}");
        }
        for words in [
            " 5 and ",
            " 5 - ",
            " cargo test ",
            " a to b ",
            " ",
            " 其中 ",
            " FOO=1 ./x ",
        ] {
            assert!(!plainly_tex(words), "{words:?}");
        }
    }

    /// An environment is as long as its own end, one like it inside it
    /// passed over, whatever it is named; one that holds words is none, nor
    /// is one that nothing ends.
    #[test]
    fn an_environment_ends_at_its_own_end() {
        for whole in [
            "\\begin{align}a\\end{align}",
            "\\begin{gather*}\na \\\\\nb\n\\end{gather*}",
            "\\begin{cases} 1 \\begin{cases} 2 \\end{cases} \\end{cases}",
            "\\begin{CD} A @>>> B \\end{CD}",
        ] {
            let then = format!("{whole} then \\end{{align}}");
            assert_eq!(environment(&then), Some(whole.len()), "{whole}");
            assert_eq!(left_open(whole), None, "{whole}");
        }
        for none in [
            "\\begin{itemize}\\item a\\end{itemize}",
            "\\begin{align}a\\end{align*}",
            "\\begin{aligna}a\\end{aligna}",
            "\\begin{align",
            "x \\begin{align}a\\end{align}",
        ] {
            assert_eq!(environment(none), None, "{none}");
        }
        assert_eq!(left_open("$$"), Some("$$".into()));
        assert_eq!(left_open("$$x$$"), None);
        assert_eq!(left_open("\\[ x"), Some("\\]".into()));
        assert_eq!(left_open("\\begin{align*} a"), Some("\\end{align*}".into()));
        assert_eq!(left_open("So \\begin{align}"), None);
    }

    /// The comma after a formula on its own is set in it, a Chinese one as a
    /// comma; at the end of its last line, where it is lines, though that
    /// line be ended as the others are. What is no mark of a sentence's is
    /// left where it is.
    #[test]
    fn a_formula_takes_the_marks_after_it() {
        for (tex, after, set, long) in [
            ("a", ", and", "a,", 1),
            ("a", "。\n", "a.", 3),
            ("a", " and, so", "a", 0),
            ("a", "), so", "a", 0),
            (
                "\\begin{pmatrix}a\\end{pmatrix}",
                ".",
                "\\begin{pmatrix}a\\end{pmatrix}.",
                1,
            ),
            // Its comment has ended with its line.
            (
                "\\begin{align*}\na \\\\\nb % so\n\\end{align*}",
                ".",
                "\\begin{align*}\na \\\\\nb % so\n.\\end{align*}",
                1,
            ),
            (
                "x \\begin{aligned} a \\\\ b \\\\ \\end{aligned} ",
                ";",
                "x \\begin{aligned} a \\\\ b ; \\end{aligned} ",
                1,
            ),
            (
                "\\begin{equation}\\begin{split}a\\end{split}\\end{equation}",
                ":",
                "\\begin{equation}\\begin{split}a:\\end{split}\\end{equation}",
                1,
            ),
        ] {
            assert_eq!(with_stops(tex, after), (set.to_string(), long), "{tex:?}");
        }
        for (after, ends) in [
            ("", true),
            (" . \nx", true),
            ("，\n", true),
            (" x", false),
            (", x", false),
        ] {
            assert_eq!(ends_line(after), ends, "{after:?}");
        }
    }

    /// A picture's box and its baseline are whole pixels at every size, and
    /// the formula's own box lies in it, a margin round it. One size has one
    /// picture, however often it is asked for and through whichever copy.
    #[test]
    fn a_picture_is_set_on_whole_pixels() {
        let typeset = Typeset::from(MathPiece {
            ink: "<path d=\"M0 0 L40 40\"/>".into(),
            width: 1.31,
            height: 0.683,
            depth: 0.137,
            number: None,
        });
        for em in [12.65, 14.95, 18.4, 36.8] {
            let picture = typeset.picture(em, Color::BLACK);
            for whole in [
                picture.size.width,
                picture.size.height,
                picture.origin.x,
                picture.origin.y,
            ] {
                assert_eq!(whole, whole.round(), "at {em}: {picture:?}");
            }
            let margin = MARGIN_EM * em;
            assert!(picture.origin.x >= margin);
            assert!(picture.origin.y >= typeset.height * em + margin);
            assert!(picture.size.width >= picture.origin.x + typeset.width * em + margin);
            assert!(picture.size.height >= picture.origin.y + typeset.depth * em + margin);
        }
        let again = typeset.clone().picture(18.4, Color::WHITE);
        assert_eq!(
            again.handle,
            typeset.picture(18.4, Color::BLACK).handle,
            "one picture, in whatever colour the words are"
        );
        assert_eq!(again.color, Some(Color::WHITE));
        assert_ne!(again.handle, typeset.picture(36.8, Color::WHITE).handle);
        assert_eq!(typeset.pictures.borrow().len(), 4);
    }

    /// What a formula's TeX gives a colour stays in it, and the rest of it is
    /// in the words' own, drawn into the picture: one a theme.
    #[test]
    fn a_formula_keeps_the_colours_it_asks_for() {
        let red = "rgba(255,0,0,1)";
        let typeset = Typeset::from(MathPiece {
            ink: format!("<path fill=\"{INK}\"/><path fill=\"{red}\"/>"),
            width: 1.0,
            height: 1.0,
            depth: 0.0,
            number: None,
        });
        let light = typeset.picture(18.4, Color::WHITE);
        assert_eq!(light.color, None, "drawn as it is");
        let iced::advanced::svg::Data::Bytes(svg) = light.handle.data() else {
            panic!("an SVG in memory");
        };
        let svg = String::from_utf8_lossy(svg);
        assert!(
            svg.contains(red) && svg.contains("rgba(255,255,255,1)"),
            "{svg}"
        );
        assert!(!svg.contains(INK), "{svg}");
        assert_ne!(light.handle, typeset.picture(18.4, Color::BLACK).handle);
    }
}
