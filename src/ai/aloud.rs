//! A formula put into words, for an answer read aloud: `$\frac{a}{b}$` is
//! "A over B", where it was "dollar backslash frac". In the language of the
//! sentence it is in: English, Chinese, Japanese, Korean or French
//! ([`phrases`]); in another, letters and numbers are said, with their
//! indices, and any other formula is mentioned. So is one too long to be
//! followed by ear, and one with a part that has no words: no dollar, no
//! backslash and no command's name is ever said.
//!
//! What is read is what the renderer's parser makes of the TeX ([`pieces`]),
//! so that a formula is said as it is drawn, whatever it is written with.

mod phrases;
mod pieces;

use std::time::Duration;

use phrases::*;
use pieces::*;
use ratex_parser::ParseNode;

use crate::render::{self, Guarded, RENDER_STACK_BYTES};

/// How long one may take to be read. They take a thousandth of it.
const DEADLINE: Duration = Duration::from_millis(400);

/// `tex` in words of `lang`.
pub fn in_words(tex: &str, lang: &str) -> String {
    let (read, read_in) = (tex.to_string(), lang.to_string());
    let said = render::run_guarded(RENDER_STACK_BYTES, DEADLINE, move || {
        Speaker::of(&read_in).formula(&render::nodes(&read)?)
    });
    if let Guarded::Done(Some(words)) = said
        && !words.is_empty()
    {
        return words;
    }
    let known = ON_SCREEN.iter().find(|(code, _)| *code == lang);
    known.unwrap_or(&ON_SCREEN[0]).1.to_string()
}

/// Words, and what may be said right after them.
#[derive(Debug, Clone, Default)]
struct Said {
    words: String,
    holds: Holds,
    ends: Ends,
}

/// How much what is said is one thing: where a sum ends has to be told.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Holds {
    /// A letter, a number, a name; with its index or its power.
    #[default]
    One,
    /// Things written against each other, `2ab`.
    Product,
    /// A sum, a relation, a list.
    Sum,
}

/// What the last words are of.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Ends {
    /// All of it.
    #[default]
    Whole,
    /// A part of it, "the norm of X": what comes next is set apart.
    InPart,
    /// What comes next: "the sum over I of".
    OfNext,
}

impl Said {
    fn one(words: impl Into<String>) -> Said {
        Said {
            words: words.into(),
            ..Said::default()
        }
    }

    fn sum(words: impl Into<String>) -> Said {
        Said {
            words: words.into(),
            holds: Holds::Sum,
            ends: Ends::Whole,
        }
    }

    /// The same words, as one thing.
    fn into_one(self) -> Said {
        Said::one(self.words)
    }
}

/// Says one formula, in one language.
struct Speaker<'l> {
    lang: &'l str,
    /// Where `lang` is in a [`Row`]: `None` where there are words for letters
    /// and numbers alone.
    column: Option<usize>,
    reading: Reading,
}

impl Speaker<'_> {
    fn of(lang: &str) -> Speaker<'_> {
        Speaker {
            lang,
            column: LANGS.iter().position(|known| *known == lang),
            reading: Reading::default(),
        }
    }

    /// All of a formula: `None` where it is too long, or something in it has
    /// no words.
    fn formula(&self, nodes: &[ParseNode]) -> Option<String> {
        let pieces = self.reading.pieces(nodes)?;
        if self.column.is_none() && !letters_alone(&pieces) {
            return None;
        }
        let said = match pieces.as_slice() {
            // No voice says it as it is written.
            [minus, number] if self.column.is_none() && minus.is_sign(&MINUS) => {
                let number = self.sum(std::slice::from_ref(number))?;
                Said::one([clew_voice::say::minus(self.lang), " ", &number.words].concat())
            }
            [a, bar, b] if matches!(bar.what, What::Bar("\\mid")) => {
                let [a, b] = [a, b].map(|side| self.sum(std::slice::from_ref(side)));
                self.put(&DIVIDES, &[("{a}", &a?), ("{b}", &b?)])
            }
            pieces => self.statement(pieces)?,
        };
        Some(match self.lang {
            "ko" => tidied(&with_particles(&said.words)),
            "zh" | "ja" => unspaced(&tidied(&said.words)),
            _ => tidied(&said.words),
        })
    }

    /// `row` in this language. Where there are words for letters and numbers
    /// alone, nothing is asked for but an index.
    fn text(&self, row: &Row) -> &'static str {
        self.column.map_or("{a} {b}", |column| row[column])
    }

    /// `row` said of `names`: where it ends with one that is a sum, with a
    /// pause after it, for what comes next is none of that.
    fn put(&self, row: &Row, names: &[(&str, &Said)]) -> Said {
        let text = self.text(row);
        let mut words = filled(text, names);
        let last = names
            .iter()
            .find(|(name, _)| text.ends_with(name) && *name != "{f}");
        if last.is_some_and(|(_, said)| said.holds == Holds::Sum) {
            words.push_str(self.text(&PAUSE));
        }
        Said {
            words,
            holds: Holds::One,
            ends: last.map_or(Ends::Whole, |_| Ends::InPart),
        }
    }

    /// `row` before what it is of, which comes next.
    fn before(&self, row: &Row, names: &[(&str, &Said)]) -> Said {
        Said {
            words: filled(self.text(row), names),
            holds: Holds::Sum,
            ends: Ends::OfNext,
        }
    }

    /// What a node holds.
    fn node(&self, node: &ParseNode) -> Option<Said> {
        self.statement(&self.pieces(node)?)
    }

    fn pieces<'a>(&self, node: &'a ParseNode) -> Option<Vec<Piece<'a>>> {
        self.reading.pieces(std::slice::from_ref(node))
    }

    // A row: its parts, what relates them, and what is added up in each.

    /// The parts of a row, at its commas and its wide spaces.
    fn statement(&self, pieces: &[Piece]) -> Option<Said> {
        let mut parts = parted(pieces, |piece| {
            matches!(piece.what, What::Pause) || piece.is_sign(&[",", ";"])
        });
        parts.retain(|part| !part.is_empty());
        if let [only] = parts.as_slice() {
            return self.relations(only);
        }
        let mut words = String::new();
        let mut up_to = false;
        for (at, part) in parts.iter().enumerate() {
            if at > 0 {
                // "Up to N": no pause before what it is up to.
                words.push_str(if up_to { " " } else { self.text(&PAUSE) });
                words.push(' ');
            }
            let dots = matches!(part, [piece] if piece.is_sign(&DOTS));
            up_to = dots && at + 1 < parts.len();
            match (dots, up_to) {
                (false, _) => words.push_str(&self.relations(part)?.words),
                (true, true) => words.push_str(self.text(&UP_TO)),
                (true, false) => words.push_str(self.text(&AND_SO_ON)),
            }
        }
        Some(Said::sum(words))
    }

    /// Things related to each other: `a = b < c`.
    fn relations(&self, pieces: &[Piece]) -> Option<Said> {
        let sides = parted(pieces, Piece::relates);
        if let [only] = sides.as_slice() {
            return self.sum(only);
        }
        // What stands after each side, if anything does.
        let mut signs = Vec::with_capacity(sides.len());
        let mut at = 0;
        for side in &sides {
            at += side.len();
            if let Some(What::Sign(sign)) = pieces.get(at).map(|piece| &piece.what) {
                signs.push(*sign);
            }
            at += 1;
        }
        match (signs.as_slice(), sides.as_slice()) {
            ([":", arrow], [f, a, b]) if ARROWS.contains(arrow) => {
                let [f, a, b] = [self.sum(f)?, self.sum(a)?, self.sum(b)?];
                let said = self.put(&MAP, &[("{f}", &f), ("{a}", &a), ("{b}", &b)]);
                return Some(Said::sum(said.words));
            }
            ([":"], [a, b]) if is_number(a) && is_number(b) => {
                let words = [&self.sum(a)?.words, self.text(&RATIO), &self.sum(b)?.words];
                return Some(Said::sum(words.join(" ")));
            }
            (["\\in" | "∈"], [[some, a @ ..], b]) if !a.is_empty() => {
                let row = match some.what {
                    What::Sign("\\forall" | "∀") => Some(&ALL_IN),
                    What::Sign("\\exists" | "∃") => Some(&ONE_IN),
                    _ => None,
                };
                if let Some(row) = row {
                    let (a, b) = (self.sum(a)?, self.sum(b)?);
                    return Some(Said::sum(self.put(row, &[("{a}", &a), ("{b}", &b)]).words));
                }
            }
            _ => {}
        }
        // What is told of it comes after a colon.
        let told = parted(pieces, |piece| piece.is_sign(&[":"]));
        if told.len() > 1 {
            let parts: Option<Vec<String>> = told
                .into_iter()
                .map(|part| Some(self.relations(part)?.words))
                .collect();
            return Some(Said::sum(parts?.join(&[self.text(&PAUSE), " "].concat())));
        }
        let modulo = pieces
            .windows(2)
            .any(|two| matches!(two[0].what, What::Open(_)) && is_mod(&two[1]));
        let mut last = self.sum(sides[0])?.words;
        let mut words = last.clone();
        for (at, sign) in signs.iter().enumerate() {
            let (left, right) = (sides[at], sides[at + 1]);
            let said = self.sum(right)?.words;
            let row = match *sign {
                "=" if last.is_empty() => &IS,
                "\\sim" | "∼" | "\\approx" | "≈" if last.is_empty() => &ABOUT,
                "\\equiv" | "≡" if modulo => &CONGRUENT,
                arrow if ARROWS.contains(&arrow) => match left.len() == 1 && is_an_end(right) {
                    true => &GOES_TO,
                    false => &TO,
                },
                sign => relation(sign)?,
            };
            let text = self.text(row);
            if text.contains("{b}") {
                let text = match last.is_empty() {
                    true => &text[text.find("{b}")?..],
                    false => text,
                };
                let sides = [("{a}", &Said::one(last)), ("{b}", &Said::one(said.clone()))];
                let so = filled(text, &sides);
                words = match at {
                    0 => so,
                    _ => [&words, self.text(&PAUSE), " ", &so].concat(),
                };
            } else {
                // It stands between them.
                words.push(' ');
                words.push_str(text);
                words.push(' ');
                words.push_str(&said);
            }
            last = said;
        }
        Some(Said::sum(words))
    }

    /// Things added to each other, multiplied, or joined by any other sign.
    fn sum(&self, pieces: &[Piece]) -> Option<Said> {
        let mut words: Vec<String> = Vec::new();
        let mut holds = Holds::One;
        // Nothing is before what begins a sum, or follows a sign.
        let mut ends = Ends::OfNext;
        let mut bracket = false;
        let mut at = 0;
        while let Some(piece) = pieces.get(at) {
            let begins = ends == Ends::OfNext;
            if let Some(word) = self.sign(pieces, at, begins) {
                // One before a single thing leaves it single.
                holds = if begins { holds } else { Holds::Sum };
                words.push(word.to_string());
                ends = Ends::OfNext;
                at += 1;
                continue;
            }
            if let What::Bar(bar) = piece.what
                && closing_bar(pieces, at).is_none()
            {
                at += 1;
                if let Some(place) = piece.sub {
                    let of = Said::one(words.join(" "));
                    let said = self.put(&AT, &[("{a}", &of), ("{b}", &self.node(place)?)]);
                    words = vec![said.words];
                    ends = said.ends;
                    continue;
                }
                let given = matches!(bar, "\\mid" | "|" | "\\vert" | "∣");
                words.push(self.text(if given { &GIVEN } else { &AND }).to_string());
                holds = Holds::Sum;
                ends = Ends::OfNext;
                continue;
            }
            let long = is_long(pieces, at);
            let opens = matches!(piece.what, What::Open(_) | What::Group(_));
            let differential = is_differential(pieces, at);
            let words_alone = matches!(&piece.what, What::Words(name) if function(name).is_none());
            let said = self.item(pieces, &mut at)?;
            if !begins {
                // Written against what is before it, it is multiplied by it.
                let apart = long || (ends == Ends::InPart || bracket) && !words_alone;
                if apart && !differential {
                    words.push(self.text(&TIMES).to_string());
                }
                holds = holds.max(Holds::Product);
            }
            holds = holds.max(said.holds);
            ends = said.ends;
            bracket = opens;
            words.push(said.words);
        }
        Some(Said {
            words: words.join(" "),
            holds,
            ends: if ends == Ends::OfNext {
                Ends::Whole
            } else {
                ends
            },
        })
    }

    /// What the piece at `at` is called if it is a sign between two things,
    /// or before one: `begins`, nothing is before it.
    fn sign(&self, pieces: &[Piece], at: usize, begins: bool) -> Option<&'static str> {
        let piece = &pieces[at];
        if is_mod(piece) {
            return Some(self.text(&MOD));
        }
        let What::Sign(sign) = piece.what else {
            return None;
        };
        let vectors = || {
            let vector = |piece: Option<&Piece>| {
                piece.is_some_and(|piece| {
                    piece.bold
                        || matches!(
                            piece.what,
                            What::Accent("\\vec", _) | What::Sign("\\nabla" | "∇")
                        )
                })
            };
            let before = at.checked_sub(1).and_then(|before| pieces.get(before));
            let nabla = before.is_some_and(|before| before.is_sign(&["\\nabla", "∇"]));
            vector(before) && (nabla || vector(pieces.get(at + 1)))
        };
        let row = match sign {
            _ if DOTS.contains(&sign) => &DOT_DOT_DOT,
            _ if begins && MINUS.contains(&sign) => {
                let all = pieces.get(at + 1).map(|next| &next.what);
                match all {
                    Some(What::Big(_)) => &MINUS_ALL,
                    _ => &MINUS_SIGN,
                }
            }
            "\\pm" | "±" if begins => &EITHER_SIGN,
            "\\cdot" | "⋅" if vectors() => &DOT,
            "\\times" | "×" if vectors() => &CROSS,
            _ => operator(sign)?,
        };
        // Of a sign that is written over or under, only that.
        piece.is_plain().then(|| self.text(row))
    }

    // One thing.

    /// The thing at `at`, with all that is written against it as a part of
    /// it: its index, its power, what it is applied to.
    fn item(&self, pieces: &[Piece], at: &mut usize) -> Option<Said> {
        let piece = &pieces[*at];
        *at += 1;
        let mut said = match &piece.what {
            What::Number(number) => self.number(number, piece, pieces, at)?,
            What::Letter(letter) => match set_function(piece, pieces.get(*at)) {
                Some(name) => {
                    let (name, noun) = function(name)?;
                    self.function(name, noun, piece, pieces, at)?
                }
                None => {
                    let name = Said::one(self.letter(letter)?);
                    let said = match self.label(piece, &pieces[*at..])? {
                        Some(label) => {
                            let plain = Piece {
                                sup: None,
                                ..piece.clone()
                            };
                            let said = self.scripted(name, &plain)?;
                            Said::one([&said.words, " ", &label].concat())
                        }
                        None => self.scripted(name, piece)?,
                    };
                    self.applied(said, piece, pieces, at)?
                }
            },
            What::Words(name) => match function(name) {
                Some((name, noun)) => self.function(name, noun, piece, pieces, at)?,
                None => {
                    let said = self.scripted(Said::one(self.name(name)), piece)?;
                    match name.ends_with(' ') {
                        // Words before a formula, not a function's name.
                        true => Said {
                            ends: Ends::OfNext,
                            ..said
                        },
                        false => self.applied(said, piece, pieces, at)?,
                    }
                }
            },
            What::Big(name) => self.big(name, piece, pieces, at)?,
            What::Fraction(over, under) => {
                let said = self.fraction(over, under)?;
                match piece.is_plain() {
                    true => said,
                    false => {
                        self.scripted(self.put(&GROUP, &[("{a}", &said.into_one())]), piece)?
                    }
                }
            }
            What::Choose(n, k) => {
                let (n, k) = (self.node(n)?, self.node(k)?);
                self.scripted(self.put(&CHOOSE, &[("{a}", &n), ("{b}", &k)]), piece)?
            }
            What::Root(body, index) => {
                let a = ("{a}", &self.node(body)?);
                let said = match index {
                    None => self.put(&ROOT, &[a]),
                    Some(index) => match self.node(index)? {
                        index if index.words == "3" => self.put(&CUBE_ROOT, &[a]),
                        index => self.put(&ROOT_OF, &[a, ("{b}", &index)]),
                    },
                };
                self.scripted(said, piece)?
            }
            What::Accent(label, base) => {
                let base = self.node(base)?;
                let said = match named(&ACCENTS, |(names, _)| names, label) {
                    Some((_, row)) => self.put(row, &[("{a}", &base)]),
                    None => base,
                };
                let said = self.scripted(said, piece)?;
                self.applied(said, piece, pieces, at)?
            }
            What::Group(held) => {
                let said = match self.statement(held)? {
                    said if said.holds == Holds::One => said,
                    said => self.put(&GROUP, &[("{a}", &said.into_one())]),
                };
                self.scripted(said, piece)?
            }
            What::Valued(held) => {
                let of = self.statement(held)?.into_one();
                let place = self.node(piece.sub?)?;
                self.put(&AT, &[("{a}", &of), ("{b}", &place)])
            }
            What::Open(_) | What::Bar(_) => {
                let close = match piece.what {
                    What::Open(_) => closing(pieces, *at - 1)?,
                    _ => closing_bar(pieces, *at - 1)?,
                };
                let held = &pieces[*at..close];
                *at = close + 1;
                self.between(piece, held, &pieces[close])?
            }
            What::Rows(rows, open) => self.scripted(self.rows(rows, open)?, piece)?,
            What::Sign("\\nabla" | "∇") => self.gradient(piece, pieces, at)?,
            What::Sign("\\$" | "$") => {
                let Some(What::Number(number)) = pieces.get(*at).map(|next| &next.what) else {
                    return None;
                };
                *at += 1;
                self.put(&DOLLARS, &[("{a}", &Said::one(number.clone()))])
            }
            What::Sign(sign) => {
                let (_, row) = named(&SYMBOLS, |(names, _)| names, sign)?;
                self.scripted(Said::one(self.text(row)), piece)?
            }
            What::Close(_) | What::Pause | What::Gap => return None,
        };
        while pieces.get(*at).is_some_and(|next| next.is_sign(&["!"])) {
            said = self.put(&FACTORIAL, &[("{a}", &said)]);
            *at += 1;
        }
        Some(said)
    }

    /// What is written over a function's letter says which of them it is, and
    /// is no power: `V^\pi(s)`. The second `None`: there is nothing, or what
    /// is over any letter.
    #[allow(clippy::option_option)]
    fn label(&self, piece: &Piece, next: &[Piece]) -> Option<Option<String>> {
        let (Some(sup), Some(0)) = (piece.sup, next.iter().position(Piece::opens)) else {
            return Some(None);
        };
        let held = closing(next, 0).map_or(&[][..], |close| &next[1..close]);
        Some(match self.pieces(sup)?.as_slice() {
            [only] if only.is_plain() && applies(piece, held) => match only.what {
                What::Letter(letter) if letter != "T" => Some(self.letter(letter)?),
                _ => None,
            },
            _ => None,
        })
    }

    fn number(
        &self,
        number: &str,
        piece: &Piece,
        pieces: &[Piece],
        at: &mut usize,
    ) -> Option<Said> {
        if let Some([sign, under]) = pieces.get(*at..*at + 2)
            && piece.is_plain()
            && sign.is_sign(&["/"])
            && under.is_plain()
            && let What::Number(under) = &under.what
        {
            *at += 2;
            return Some(self.numbers_fraction(number, under));
        }
        // 3e-4.
        if let Some([e, minus, power]) = pieces.get(*at..*at + 3)
            && matches!(e.what, What::Letter("e"))
            && minus.is_sign(&MINUS)
            && [piece, e, power].iter().all(|piece| piece.is_plain())
            && let What::Number(power) = &power.what
        {
            *at += 3;
            let power = [self.text(&MINUS_SIGN), " ", power].concat();
            let (ten, power) = (Said::one("10"), Said::one(power));
            let said = self.put(&POWER, &[("{a}", &ten), ("{b}", &power)]);
            let times = match number {
                "1" => String::new(),
                _ => [number, " ", self.text(&TIMES), " "].concat(),
            };
            return Some(Said::one([times, said.words].concat()));
        }
        let percent = pieces
            .get(*at)
            .is_some_and(|next| next.is_sign(&["\\%", "%"]));
        *at += usize::from(percent);
        let number = [number, if percent { "%" } else { "" }].concat();
        self.scripted(Said::one(number), piece)
    }

    /// `said` with what is written under `piece` and over it.
    fn scripted(&self, said: Said, piece: &Piece) -> Option<Said> {
        let said = match piece.sub {
            Some(sub) => self.with_index(said, sub)?,
            None => said,
        };
        match piece.sup {
            Some(sup) => self.with_power(said, sup, piece),
            None => Some(said),
        }
    }

    /// `said`, and a pause if its last words are of a part of it: what comes
    /// next is of all of it.
    fn set_apart(&self, said: Said) -> Said {
        let pause = match said.ends {
            Ends::InPart => self.text(&PAUSE),
            _ => "",
        };
        Said::one([&said.words, pause].concat())
    }

    fn with_index(&self, said: Said, sub: &ParseNode) -> Option<Said> {
        let mut index = self.pieces(sub)?;
        let said = self.set_apart(said);
        // Words, or initials, are a name's other half.
        let initials = index.len() > 1
            && index.iter().all(|piece| {
                piece.is_plain()
                    && matches!(piece.what, What::Letter(letter)
                        if letter.chars().all(|c| c.is_ascii_uppercase()))
            });
        let word = match index.as_slice() {
            [
                Piece {
                    what: What::Words(word),
                    ..
                },
            ] => Some(self.name(word)),
            [only] => match only.what {
                What::Big(name @ ("\\max" | "\\min")) if only.is_plain() => Some(self.name(name)),
                _ => None,
            },
            _ if initials => Some(self.sum(&index)?.words),
            _ => None,
        };
        if let Some(word) = word {
            return Some(Said::one([&said.words, " ", &word].concat()));
        }
        // Letters are so many indices, with commas between them or none.
        let single = |piece: &Piece| {
            piece.is_sign(&[","])
                || piece.is_plain() && matches!(piece.what, What::Letter(_) | What::Number(_))
        };
        if index.iter().all(single) {
            index.retain(|piece| !piece.is_sign(&[","]));
        }
        let index = self.statement(&index)?;
        let row = match index.holds {
            Holds::Sum => &LONG_SUB,
            _ => &SUB,
        };
        let said = self.put(row, &[("{a}", &said), ("{b}", &index.into_one())]);
        Some(said.into_one())
    }

    fn with_power(&self, said: Said, sup: &ParseNode, piece: &Piece) -> Option<Said> {
        let power = self.pieces(sup)?;
        let said = self.set_apart(said);
        let one = |row: &Row| Some(self.put(row, &[("{a}", &said)]));
        if !power.is_empty() && power.iter().all(|piece| piece.is_sign(&["\\prime", "'"])) {
            return one(PRIMES.get(power.len() - 1)?);
        }
        // Not a power: how many rows and columns what it is has.
        let sign = matches!(power.as_slice(), [only] if matches!(only.what, What::Sign(_)));
        if piece.double && !sign {
            let sides: Option<Vec<String>> = parted(&power, |piece| piece.is_sign(&TIMES_SIGNS))
                .into_iter()
                .map(|side| Some(self.sum(side)?.words))
                .collect();
            let by = [" ", self.text(&BY), " "].concat();
            return Some(Said::one([&said.words, " ", &sides?.join(&by)].concat()));
        }
        match power.as_slice() {
            [only] if only.is_plain() => match &only.what {
                What::Number(number) if number == "2" => return one(&SQUARED),
                What::Number(number) if number == "3" => return one(&CUBED),
                What::Sign("*" | "\\ast" | "\\star" | "∗") => return one(&STAR),
                What::Sign("+") => return one(&PLUS_ABOVE),
                What::Sign("-" | "−") => return one(&MINUS_ABOVE),
                What::Sign("\\dagger" | "†" | "\\ddagger") => return one(&DAGGER),
                What::Sign("\\top" | "\\intercal" | "⊤") => return one(&TRANSPOSE),
                What::Sign("\\circ" | "∘" | "\\degree" | "°") => return one(&DEGREES),
                What::Letter("T") if has_transpose(piece) => return one(&TRANSPOSE),
                What::Words(word) => {
                    return Some(Said::one([&said.words, " ", &self.name(word)].concat()));
                }
                _ => {}
            },
            [minus, number] if minus.is_sign(&MINUS) && has_inverse(piece) => {
                if matches!(&number.what, What::Number(number) if number == "1") {
                    return one(&INVERSE);
                }
            }
            // In brackets it is a number in a list: the sample's, the layer's.
            [
                Piece {
                    what: What::Open(_),
                    ..
                },
                held @ ..,
                _,
            ] if closing(&power, 0) == Some(power.len() - 1) => {
                let number = self.statement(held)?;
                return Some(self.put(&ABOVE, &[("{a}", &said), ("{b}", &number)]));
            }
            _ => {}
        }
        let power = self.statement(&power)?;
        let row = match power.words.split(' ').count() {
            ..=4 => &POWER,
            _ => &LONG_POWER,
        };
        Some(self.put(row, &[("{a}", &said), ("{b}", &power)]))
    }

    // What is applied to what is in the brackets after it.

    /// `said` of what is in the brackets after it, where it is a function of
    /// that: `f(x)`, and not `a(b+c)`.
    fn applied(&self, said: Said, piece: &Piece, pieces: &[Piece], at: &mut usize) -> Option<Said> {
        if !pieces.get(*at).is_some_and(Piece::opens) {
            return Some(said);
        }
        let close = closing(pieces, *at)?;
        let held = &pieces[*at + 1..close];
        if held.first().is_some_and(is_mod) || !applies(piece, held) {
            return Some(said);
        }
        *at = close + 1;
        let said = self.set_apart(said);
        let said = self.put(&OF, &[("{f}", &said), ("{a}", &self.arguments(held)?)]);
        self.scripted(said, &pieces[close])
    }

    /// What is in a function's brackets: what is added up there as one thing,
    /// so that it is told where it ends.
    fn arguments(&self, held: &[Piece]) -> Option<Said> {
        let said = self.statement(held)?;
        let whole = |piece: &Piece| {
            piece.relates() || piece.is_sign(&[",", ";"]) || matches!(piece.what, What::Bar(_))
        };
        let adds = |piece: &Piece| piece.is_sign(&["+", "-", "−", "\\pm", "±"]);
        let sum = said.holds == Holds::Sum
            && parted(held, whole).len() == 1
            && parted(held, adds).len() > 1;
        Some(match sum {
            true => self.put(&GROUP, &[("{a}", &said.into_one())]),
            false => said,
        })
    }

    /// A function with a name: `\sin x`, `\log_2 (n+1)`, `\det A`.
    fn function(
        &self,
        name: &Row,
        noun: bool,
        piece: &Piece,
        pieces: &[Piece],
        at: &mut usize,
    ) -> Option<Said> {
        let f = Said::one(self.text(name));
        let next = pieces.get(*at);
        // What it is of: in the brackets after it, or the one thing there is.
        let mut close = None;
        let of = match next.map(|next| &next.what) {
            Some(What::Open("(" | "[" | "\\lbrack" | "\\{")) => {
                let end = closing(pieces, *at)?;
                let held = &pieces[*at + 1..end];
                (*at, close) = (end + 1, Some(&pieces[end]));
                Some(self.arguments(held)?)
            }
            None | Some(What::Sign(_) | What::Close(_) | What::Bar(_) | What::Words(_)) => None,
            Some(_) if noun => Some(self.item(pieces, at)?),
            Some(_) => None,
        };
        let based = piece
            .sub
            .filter(|_| matches!(&piece.what, What::Words(name) if name == "log"));
        let said = if let Some(base) = based {
            let plain = Piece {
                sub: None,
                ..piece.clone()
            };
            let log = self.before(&LOG_BASE, &[("{b}", &self.node(base)?)]);
            let log = self.scripted(log, &plain)?;
            match of {
                Some(of) => Said {
                    words: [&log.words, " ", &of.words].concat(),
                    holds: Holds::One,
                    ends: Ends::InPart,
                },
                None => Said {
                    ends: Ends::OfNext,
                    ..log.into_one()
                },
            }
        } else if noun {
            match (of, piece.sub) {
                (Some(of), Some(over)) => {
                    let over = self.over(over)?;
                    self.put(&NOUN_OVER, &[("{f}", &f), ("{b}", &over), ("{a}", &of)])
                }
                (Some(of), None) => self.put(&NOUN_OF, &[("{f}", &f), ("{a}", &of)]),
                (None, _) => self.scripted(f, piece)?,
            }
        } else {
            let power = match piece.sup {
                Some(sup) => self.node(sup)?.words,
                None => String::new(),
            };
            let f = match power.as_str() {
                "2" => self.put(&FUNCTION_SQUARED, &[("{a}", &f)]),
                "3" => self.put(&FUNCTION_CUBED, &[("{a}", &f)]),
                _ => self.scripted(f, piece)?,
            };
            match of {
                Some(of) => self.put(&OF, &[("{f}", &f), ("{a}", &of)]),
                None => Said {
                    ends: Ends::OfNext,
                    ..f
                },
            }
        };
        match close {
            Some(close) => self.scripted(said, close),
            None => Some(said),
        }
    }

    /// `\nabla f(x)`, `\nabla_\theta L`.
    fn gradient(&self, piece: &Piece, pieces: &[Piece], at: &mut usize) -> Option<Said> {
        // By itself, or multiplied, it is a sign: `\nabla \cdot F`.
        let of = pieces.get(*at).filter(|next| {
            piece.sup.is_none() && !matches!(next.what, What::Sign(_) | What::Close(_))
        });
        if of.is_none() {
            return self.scripted(Said::one(self.text(&NABLA)), piece);
        }
        let of = self.item(pieces, at)?;
        Some(match piece.sub {
            Some(over) => {
                let over = self.node(over)?;
                self.put(&GRADIENT_OVER, &[("{a}", &of), ("{b}", &over)])
            }
            None => self.put(&GRADIENT, &[("{a}", &of)]),
        })
    }

    /// A sum, an integral, a limit: what it is, and where it runs. What it is
    /// of is said after it, as it is written.
    fn big(&self, name: &str, piece: &Piece, pieces: &[Piece], at: &mut usize) -> Option<Said> {
        let next = pieces.get(*at).map(|next| &next.what);
        if name == "\\lim" {
            let Some(sub) = piece.sub else {
                return Some(self.before(&PLAIN_LIMIT, &[]));
            };
            let sub = self.pieces(sub)?;
            let sides = parted(
                &sub,
                |piece| matches!(piece.what, What::Sign(sign) if ARROWS.contains(&sign)),
            );
            let [a, b] = sides.as_slice() else {
                return None;
            };
            let (a, b) = (self.sum(a)?, self.sum(b)?);
            return Some(self.before(&LIMIT, &[("{a}", &a), ("{b}", &b)]));
        }
        // The larger of two.
        if matches!(name, "\\max" | "\\min")
            && piece.sub.is_none()
            && let Some(What::Open("(" | "[" | "\\{")) = next
        {
            let close = closing(pieces, *at)?;
            let held = self.statement(&pieces[*at + 1..close])?;
            *at = close + 1;
            let row = if name == "\\max" { &LARGEST } else { &SMALLEST };
            return self.scripted(self.put(row, &[("{a}", &held)]), &pieces[close]);
        }
        let (_, row) = named(&BIGS, |(names, _)| names, name)?;
        let f = Said::one(self.text(row));
        let f = ("{f}", &f);
        Some(match (piece.sub, piece.sup) {
            (None, _) => {
                let minus = pieces.get(*at).is_some_and(|next| next.is_sign(&MINUS));
                let of_none = matches!(next, None | Some(What::Close(_) | What::Sign(_)));
                match of_none && !minus {
                    true => Said::one(filled(self.text(&ALONE), &[f])),
                    false => self.before(&BARE, &[f]),
                }
            }
            (Some(over), None) => {
                let over = self.over(over)?;
                self.before(&OVER, &[f, ("{a}", &over)])
            }
            (Some(from), Some(to)) => {
                let from = self.pieces(from)?;
                let to = ("{b}", &self.node(to)?);
                match parted(&from, |piece| piece.is_sign(&["="])).as_slice() {
                    [v, a] => {
                        let (v, a) = (self.sum(v)?, self.sum(a)?);
                        self.before(&LETTER_FROM_TO, &[f, ("{v}", &v), ("{a}", &a), to])
                    }
                    _ => {
                        let from = self.statement(&from)?;
                        self.before(&FROM_TO, &[f, ("{a}", &from), to])
                    }
                }
            }
        })
    }

    /// What a sum runs over: `i`, `i \in S`, `x \sim p`.
    fn over(&self, sub: &ParseNode) -> Option<Said> {
        let pieces = self.pieces(sub)?;
        Some(match self.one_in(&pieces)? {
            Some(said) => said,
            None => self.statement(&pieces)?.into_one(),
        })
    }

    /// `i \in S`, `x \sim p`: not that it is so, but what is. The second
    /// `None`: it is neither.
    #[allow(clippy::option_option)]
    fn one_in(&self, pieces: &[Piece]) -> Option<Option<Said>> {
        for (signs, row) in [(["\\in", "∈"], &OVER_IN), (["\\sim", "∼"], &OVER_FOLLOWING)] {
            if let [a, b] = parted(pieces, |piece| piece.is_sign(&signs)).as_slice()
                && !a.is_empty()
                && !b.is_empty()
            {
                let (a, b) = (self.statement(a)?, self.statement(b)?);
                return Some(Some(self.put(row, &[("{a}", &a), ("{b}", &b)]).into_one()));
            }
        }
        Some(None)
    }

    // What is over something, between brackets, in rows.

    /// One of two numbers: by its name, where it has one.
    fn numbers_fraction(&self, over: &str, under: &str) -> Said {
        let known = NAMED_FRACTIONS
            .iter()
            .find(|(n, d, ..)| (*n, *d) == (over, under));
        match (known, self.lang) {
            (Some((.., english, _)), "en") => Said::one(*english),
            (Some((.., french)), "fr") => Said::one(*french),
            _ => {
                let (a, b) = (Said::one(over), Said::one(under));
                self.put(&FRACTION, &[("{a}", &a), ("{b}", &b)]).into_one()
            }
        }
    }

    fn fraction(&self, over: &ParseNode, under: &ParseNode) -> Option<Said> {
        if is_differentiated(over)
            && let Some(said) = self.derivative(over, under)?
        {
            return Some(said);
        }
        let (over, under) = (self.pieces(over)?, self.pieces(under)?);
        let numbers = is_number(&over) && is_number(&under);
        let (a, b) = (self.statement(&over)?, self.statement(&under)?);
        if numbers {
            return Some(self.numbers_fraction(&a.words, &b.words));
        }
        let row = match a.holds.max(b.holds) {
            Holds::Sum => &LONG_FRACTION,
            _ => &FRACTION,
        };
        let said = self.put(row, &[("{a}", &a.into_one()), ("{b}", &b.into_one())]);
        Some(Said {
            holds: Holds::Product,
            ends: Ends::InPart,
            ..said
        })
    }

    /// `\frac{\partial f}{\partial x}`, `\frac{d}{dx}`. The second `None`: it
    /// is a plain fraction.
    #[allow(clippy::option_option)]
    fn derivative(&self, over: &ParseNode, under: &ParseNode) -> Option<Option<Said>> {
        let (over, under) = (self.pieces(over)?, self.pieces(under)?);
        let Some((first, of)) = over.split_first() else {
            return Some(None);
        };
        // How many times: over the first `d`, and over each letter.
        let times = |piece: &Piece| -> Option<usize> {
            let Some(sup) = piece.sup else {
                return Some(1);
            };
            match self.pieces(sup)?.as_slice() {
                [
                    Piece {
                        what: What::Number(n),
                        ..
                    },
                ] => n.parse().ok(),
                _ => None,
            }
        };
        let partial = !matches!(first.what, What::Letter(_));
        let (mut letters, mut found, mut rest) = (Vec::new(), 0, under.as_slice());
        while let [d, letter, after @ ..] = rest {
            let same = d.is_plain() && is_d(d) && matches!(d.what, What::Letter(_)) != partial;
            let Some(n) = times(letter).filter(|_| same) else {
                return Some(None);
            };
            found += n;
            let plain = Piece {
                sup: None,
                ..letter.clone()
            };
            letters.push(self.item(&[plain], &mut 0)?.words);
            rest = after;
        }
        if !rest.is_empty() || letters.is_empty() || times(first) != Some(found) {
            return Some(None);
        }
        let and = [" ", self.text(&AND), " "].concat();
        let by = ("{b}", &Said::one(letters.join(&and)));
        let row = match (partial, found, of.is_empty()) {
            (false, 1, true) => return Some(Some(self.before(&DERIVATIVE_IN, &[by]))),
            (true, 1, true) => return Some(Some(self.before(&PARTIAL_IN, &[by]))),
            (false, 1, false) => &DERIVATIVE,
            (true, 1, false) => &PARTIAL,
            (false, 2, false) => &SECOND_DERIVATIVE,
            (true, 2, false) => &SECOND_PARTIAL,
            _ => return Some(None),
        };
        let of = self.sum(of)?.into_one();
        Some(Some(self.put(row, &[("{a}", &of), by])))
    }

    /// What is between two brackets, or two bars: `open` the first, `close`
    /// the second, with what is written over that and under it.
    fn between(&self, open: &Piece, held: &[Piece], close: &Piece) -> Option<Said> {
        let (What::Open(opens) | What::Bar(opens)) = open.what else {
            return None;
        };
        // Which of several it is, told under the bracket and over it.
        if let (Some(from), Some(to)) = (close.sub, close.sup) {
            let from = self.pieces(from)?;
            if let [v, b] = parted(&from, |piece| piece.is_sign(&["="])).as_slice() {
                let (v, b, c) = (self.sum(v)?, self.sum(b)?, self.node(to)?);
                let of = self.statement(held)?;
                return Some(self.put(
                    &RUNNING,
                    &[("{a}", &of), ("{v}", &v), ("{b}", &b), ("{c}", &c)],
                ));
            }
        }
        let parts = |signs: &[&str], bars: bool| {
            parted(held, |piece| {
                piece.is_sign(signs) || bars && matches!(piece.what, What::Bar(_))
            })
        };
        let one = |row: &Row| Some(self.put(row, &[("{a}", &self.statement(held)?)]));
        let said = match opens {
            "|" | "\\vert" | "\\lvert" | "∣" => {
                let set = matches!(held, [Piece { what: What::Letter(letter), .. }]
                    if letter.chars().all(|c| c.is_ascii_uppercase()));
                one(if set { &SIZE } else { &ABSOLUTE })?
            }
            "\\|" | "\\Vert" | "\\lVert" | "∥" => {
                let said = match close.sub {
                    Some(which) => {
                        let names = [("{a}", &self.statement(held)?), ("{b}", &self.node(which)?)];
                        self.put(&NORM_OF, &names)
                    }
                    None => one(&NORM)?,
                };
                let close = Piece {
                    sub: None,
                    ..close.clone()
                };
                return self.scripted(said, &close);
            }
            "\\lfloor" | "⌊" => one(&FLOOR)?,
            "\\lceil" | "⌈" => one(&CEILING)?,
            "\\langle" | "⟨" | "<" => match parts(&[","], true).as_slice() {
                [a, b] => self.put(&INNER, &[("{a}", &self.sum(a)?), ("{b}", &self.sum(b)?)]),
                _ => self.statement(held)?,
            },
            "\\{" | "\\lbrace" => match parts(&[":"], true).as_slice() {
                _ if held.is_empty() => Said::one(self.text(&EMPTY_SET)),
                [a, b] if !a.is_empty() => {
                    let a = match self.one_in(a)? {
                        Some(said) => said,
                        None => self.statement(a)?.into_one(),
                    };
                    self.put(&SET_OF, &[("{a}", &a), ("{b}", &self.statement(b)?)])
                }
                _ => one(&SET)?,
            },
            "(" | "[" | "\\lbrack" => {
                let square = opens != "(" || matches!(close.what, What::Close("]" | "\\rbrack"));
                let list = parts(&[",", ";"], false);
                if let ([a, b], true) = (list.as_slice(), square) {
                    self.put(&INTERVAL, &[("{a}", &self.sum(a)?), ("{b}", &self.sum(b)?)])
                } else {
                    let said = self.statement(held)?;
                    let itself = list.len() > 1 || held.first().is_some_and(is_mod);
                    match said.holds {
                        Holds::One => said,
                        _ if itself => said.into_one(),
                        _ => self.put(&GROUP, &[("{a}", &said.into_one())]),
                    }
                }
            }
            _ => return None,
        };
        self.scripted(said, close)
    }

    /// A matrix, a formula's cases, its lines.
    fn rows(&self, rows: &[Vec<ParseNode>], open: &str) -> Option<Said> {
        let mut cells: Vec<Vec<Vec<Piece>>> = Vec::new();
        for row in rows {
            let row: Option<Vec<Vec<Piece>>> = row.iter().map(|cell| self.pieces(cell)).collect();
            cells.push(row?);
        }
        // The last may be a line begun and left empty.
        cells.retain(|row| row.iter().any(|cell| !cell.is_empty()));
        let pause = [self.text(&PAUSE), " "].concat();
        let each = |said: &dyn Fn(&[Vec<Piece>]) -> Option<String>| {
            let said: Option<Vec<String>> = cells.iter().map(|row| said(row)).collect();
            Some(Said::sum(said?.join(&pause)))
        };
        match open {
            "" => each(&|row| Some(self.statement(&row.concat())?.words)),
            "\\{" | "\\lbrace" => each(&|row| self.case(row)),
            _ => {
                let (high, wide) = (cells.len(), cells.iter().map(Vec::len).max()?);
                if high > 3 || wide > 3 || high * wide > 6 {
                    let [a, b] = [high, wide].map(|n| Said::one(n.to_string()));
                    return Some(self.put(&LARGE_MATRIX, &[("{a}", &a), ("{b}", &b)]));
                }
                let said = each(&|row| {
                    let row: Option<Vec<String>> = row
                        .iter()
                        .map(|cell| Some(self.statement(cell)?.words))
                        .collect();
                    Some(row?.join(" "))
                })?;
                let row = if wide == 1 { &COLUMN } else { &MATRIX };
                let said = self.put(row, &[("{a}", &said)]);
                if let "|" | "\\vert" | "\\lvert" = open {
                    let det = Said::one(self.text(function("det")?.0));
                    return Some(self.put(&NOUN_OF, &[("{f}", &det), ("{a}", &said)]));
                }
                Some(said)
            }
        }
    }

    /// One of a formula's cases: what it is, and when.
    fn case(&self, row: &[Vec<Piece>]) -> Option<String> {
        let (value, when) = row.split_first()?;
        let value = self.statement(value)?.into_one();
        let mut when = when.concat();
        // `x \text{ if } x > 0`, in one cell or two.
        let first = match when.first() {
            Some(Piece {
                what: What::Words(word),
                ..
            }) => word.trim().trim_end_matches(['.', ',']).to_string(),
            _ => String::new(),
        };
        match first.as_str() {
            "otherwise" | "else" => {
                return Some(self.put(&OTHERWISE, &[("{a}", &value)]).words);
            }
            "if" | "for" | "when" => {
                when.remove(0);
            }
            "" => {}
            _ => {
                let when = self.statement(&when)?.words;
                return Some([&value.words, " ", &when].concat());
            }
        }
        if when.is_empty() {
            return Some(value.words);
        }
        let when = self.statement(&when)?.into_one();
        Some(self.put(&CASE, &[("{a}", &value), ("{b}", &when)]).words)
    }

    // Names.

    /// A letter's name: Greek, or Latin as the language's voice reads it
    /// right. A small `a` is a word to it and a small `y` a vowel; a capital
    /// is a letter.
    fn letter(&self, letter: &str) -> Option<String> {
        if let Some(at) = GREEK.iter().position(|names| names.contains(&letter)) {
            let names = GREEK_NAMES.iter().find(|(lang, _)| *lang == self.lang);
            let (_, names) = names.unwrap_or(&GREEK_NAMES[0]);
            return names.split(' ').nth(at).map(str::to_string);
        }
        let letter = match letter {
            "\\ell" => "l",
            "\\imath" => "i",
            "\\jmath" => "j",
            _ => letter,
        };
        let c = letter.chars().next()?;
        if !c.is_ascii_alphabetic() {
            return Some(letter.to_string());
        }
        let nth = usize::from(c.to_ascii_lowercase() as u8 - b'a');
        Some(match self.lang {
            "zh" => letter.to_string(),
            "ja" => LETTERS_JA.split(' ').nth(nth)?.to_string(),
            "ko" => LETTERS_KO.split(' ').nth(nth)?.to_string(),
            "fr" if letter.eq_ignore_ascii_case("y") => "i grec".to_string(),
            _ => letter.to_ascii_uppercase(),
        })
    }

    /// What is written in words: what it is in this language if it is one of
    /// [`WORDS`]; letter by letter where it is no word (`KL`).
    fn name(&self, name: &str) -> String {
        let name = name.trim();
        let plain = name.trim_end_matches(['.', ',', ':']);
        if let Some((_, row)) = named(&WORDS, |(names, _)| names, plain) {
            return self.text(row).to_string();
        }
        let initials = name.chars().all(|c| c.is_ascii_uppercase())
            && (name.len() <= 2 || !name.contains(['A', 'E', 'I', 'O', 'U']));
        if initials {
            let letters = name.split("").filter_map(|letter| self.letter(letter));
            return letters.collect::<Vec<_>>().join(" ");
        }
        // `x_train`, `BatchNorm`: at each word, but a name like ReLU is one.
        let mut out = String::with_capacity(name.len() + 4);
        let mut word = 0;
        let mut letters = name.chars().peekable();
        while let Some(c) = letters.next() {
            let ends = c.is_lowercase() && letters.peek().is_some_and(|next| next.is_uppercase());
            out.push(if c == '_' { ' ' } else { c });
            word = if c.is_alphabetic() { word + 1 } else { 0 };
            if ends && word >= 3 {
                out.push(' ');
                word = 0;
            }
        }
        out
    }
}

/// Whether `piece` is the `mod` between two things, or before one.
fn is_mod(piece: &Piece) -> bool {
    matches!(&piece.what, What::Words(name) if name == "mod")
}

fn is_number(pieces: &[Piece]) -> bool {
    matches!(pieces, [only] if only.is_plain() && matches!(only.what, What::Number(_)))
}

/// Whether `side` is an end something goes to, and not another place: a
/// number, or no end at all.
fn is_an_end(side: &[Piece]) -> bool {
    side.first().is_some_and(|piece| {
        matches!(piece.what, What::Number(_))
            || piece.is_sign(&["\\infty", "∞", "+", "-", "−", "\\pm"])
    })
}

/// Whether the piece at `at` is set apart from what it is written against,
/// for it is told in a phrase of its own.
fn is_long(pieces: &[Piece], at: usize) -> bool {
    let piece = &pieces[at];
    match &piece.what {
        What::Open(_) => !pieces.get(at + 1).is_some_and(is_mod),
        What::Bar(_)
        | What::Big(_)
        | What::Root(..)
        | What::Fraction(..)
        | What::Choose(..)
        | What::Group(_)
        | What::Valued(_)
        | What::Rows(..)
        | What::Sign("\\nabla" | "∇") => true,
        What::Words(name) => function(name).is_some_and(|(_, noun)| noun),
        What::Letter(_) => set_function(piece, pieces.get(at + 1)).is_some(),
        _ => false,
    }
}

/// `dx`, after what is integrated.
fn is_differential(pieces: &[Piece], at: usize) -> bool {
    matches!(pieces[at].what, What::Letter("d"))
        && pieces[at].is_plain()
        && matches!(pieces.get(at + 1), Some(next) if matches!(next.what, What::Letter(_)))
}

/// The function a double-struck letter is the sign of, before `next`:
/// `\mathbb{E}[X]`. `E[X]` is one too.
fn set_function(piece: &Piece, next: Option<&Piece>) -> Option<&'static str> {
    let next = &next?.what;
    let brackets = matches!(next, What::Open("(" | "[" | "\\lbrack" | "\\{"));
    match piece.what {
        What::Letter("E") if piece.double => {
            let of = brackets || matches!(next, What::Letter(_) | What::Accent(..));
            of.then_some("expectation")
        }
        What::Letter("E") if matches!(next, What::Open("[" | "\\lbrack")) => Some("expectation"),
        What::Letter("P") if piece.double && brackets => Some("Pr"),
        What::Letter("V") if piece.double && brackets => Some("Var"),
        _ => None,
    }
}

/// Whether what is in the brackets after `piece`, `held`, is what it is a
/// function of, and not what it is multiplied by.
fn applies(piece: &Piece, held: &[Piece]) -> bool {
    /// The letters functions are called by.
    const USUAL: &str = "f g h F G H J K L O P Q S T U V \\phi \\varphi \\Phi \\psi \\Psi \
                         \\sigma \\pi \\rho \\zeta \\Gamma \\Theta \\Omega φ Φ ψ Ψ σ π ρ ζ Γ Θ Ω";
    let What::Letter(letter) = piece.what else {
        return true;
    };
    let list = held
        .iter()
        .any(|piece| piece.is_sign(&[",", ";"]) || matches!(piece.what, What::Bar(_)));
    // `n(n+1)` is a product.
    let itself = held
        .iter()
        .any(|piece| matches!(piece.what, What::Letter(other) if other == letter));
    list || held.len() == 1 || !itself && USUAL.split_whitespace().any(|usual| usual == letter)
}

/// Whether `x^T` is the transpose of what `piece` is, and not a power.
fn has_transpose(piece: &Piece) -> bool {
    !matches!(piece.what, What::Number(_) | What::Letter("e"))
}

/// Whether what `piece` is has an inverse, and not a power below nothing: a
/// matrix, a function.
fn has_inverse(piece: &Piece) -> bool {
    match piece.what {
        What::Letter(letter) => {
            piece.bold
                || matches!(letter, "f" | "g" | "h")
                || letter.starts_with(char::is_uppercase)
        }
        What::Words(_) | What::Close(_) | What::Group(_) => true,
        _ => false,
    }
}

/// The `d` of a derivative, or its `\partial`.
fn is_d(piece: &Piece) -> bool {
    matches!(
        piece.what,
        What::Letter("d") | What::Sign("\\partial" | "∂")
    )
}

/// Whether `over` begins as what is over a derivative does: looked at before
/// it is read, for what is read twice is counted twice.
fn is_differentiated(over: &ParseNode) -> bool {
    match over {
        ParseNode::MathOrd { text, .. } | ParseNode::TextOrd { text, .. } => {
            matches!(text.as_str(), "d" | "\\partial" | "∂")
        }
        ParseNode::OrdGroup { body, .. } | ParseNode::Styling { body, .. } => {
            body.first().is_some_and(is_differentiated)
        }
        ParseNode::SupSub {
            base: Some(base), ..
        } => is_differentiated(base),
        ParseNode::Font { body, .. } => is_differentiated(body),
        _ => false,
    }
}

/// Whether `pieces` are what can be said where there are no words for more: a
/// few letters and numbers, each with an index of two at most; a share in
/// percent; a number below nothing.
fn letters_alone(pieces: &[Piece]) -> bool {
    let index = |node: &ParseNode| {
        let body = match node {
            ParseNode::OrdGroup { body, .. } => body.as_slice(),
            one => std::slice::from_ref(one),
        };
        let single = |node: &ParseNode| {
            matches!(node, ParseNode::MathOrd { text, .. } | ParseNode::TextOrd { text, .. }
                if is_digit(text) || is_letter(text))
        };
        body.len() <= 2 && body.iter().all(single)
    };
    let pieces = match pieces {
        [minus, number] if minus.is_sign(&MINUS) && is_number(std::slice::from_ref(number)) => {
            return true;
        }
        [number, percent] if percent.is_sign(&["\\%", "%"]) => std::slice::from_ref(number),
        pieces => pieces,
    };
    pieces.len() <= 3
        && pieces.iter().all(|piece| {
            matches!(piece.what, What::Letter(_) | What::Number(_))
                && piece.sup.is_none()
                && piece.sub.is_none_or(index)
        })
}

// The words as they are said.

/// `text` with each name in it what it stands for.
fn filled(text: &str, names: &[(&str, &Said)]) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut rest = text;
    while let Some(at) = rest.find('{') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let name = names.iter().find(|(name, _)| rest.starts_with(name));
        let (words, long) = name.map_or(("{", 1), |(name, said)| (&said.words, name.len()));
        out.push_str(words);
        rest = &rest[long..];
    }
    out.push_str(rest);
    out
}

const PAUSES: [char; 3] = [',', '，', '、'];

/// `words` with one space where there were several, none before a pause, one
/// pause where there were two, and none at either end.
fn tidied(words: &str) -> String {
    let mut out = String::with_capacity(words.len());
    let mut space = false;
    for c in words.chars() {
        match c {
            c if c.is_whitespace() => space = true,
            c if PAUSES.contains(&c) => {
                if !out.is_empty() && !out.ends_with(PAUSES) {
                    out.push(c);
                }
            }
            c => {
                if space && !out.is_empty() {
                    out.push(' ');
                }
                space = false;
                out.push(c);
            }
        }
    }
    out.trim_end_matches(PAUSES).to_string()
}

/// `words` with no space beside a letter that is written without one.
fn unspaced(words: &str) -> String {
    let wide = |c: Option<char>| c.is_some_and(|c| !c.is_ascii());
    let mut out = String::with_capacity(words.len());
    let mut letters = words.chars().peekable();
    while let Some(c) = letters.next() {
        let (before, after) = (out.chars().next_back(), letters.peek().copied());
        let pause = before.is_some_and(|before| PAUSES.contains(&before));
        if !(c == ' ' && (pause || wide(before) && wide(after))) {
            out.push(c);
        }
    }
    out
}

/// `words` in Korean with each of their particles as it is said after what it
/// follows: `(은/는)` is `은` after a consonant, and `(일)` is the end of a
/// verb after one.
fn with_particles(words: &str) -> String {
    let mut out = String::with_capacity(words.len());
    let mut rest = words;
    while let Some((before, (particle, after))) = rest
        .split_once('(')
        .and_then(|(before, rest)| Some((before, rest.split_once(')')?)))
    {
        out.push_str(before);
        rest = after;
        out.truncate(out.trim_end_matches([' ', ',']).len());
        if let Some((closed, open)) = particle.split_once('/') {
            out.push_str(match last_sound(&out) {
                Sound::None => "",
                // `으로` is `로` after an ㄹ too.
                Sound::L if open == "로" => open,
                Sound::L | Sound::Consonant => closed,
                Sound::Vowel => open,
            });
            continue;
        }
        let verb = VERBS_KO.iter().find(|(verb, ..)| out.ends_with(verb));
        let Some((verb, when, so)) = verb else {
            out.push_str(particle);
            continue;
        };
        out.truncate(out.len() - verb.len());
        out.push_str(match particle {
            "인" => so,
            _ => when,
        });
        if particle == "의" {
            out.push_str(" 때의");
        }
    }
    out.push_str(rest);
    out
}

enum Sound {
    None,
    Vowel,
    Consonant,
    L,
}

/// What `words` end with as they are said in Korean.
fn last_sound(words: &str) -> Sound {
    match words.chars().next_back() {
        None => Sound::None,
        Some(last @ '가'..='힣') => match (u32::from(last) - u32::from('가')) % 28 {
            0 => Sound::Vowel,
            8 => Sound::L,
            _ => Sound::Consonant,
        },
        Some('1' | '7' | '8' | 'l' | 'r' | 'L' | 'R') => Sound::L,
        Some('0' | '3' | '6' | 'm' | 'n' | 'M' | 'N') => Sound::Consonant,
        Some(_) => Sound::Vowel,
    }
}

#[cfg(test)]
mod tests;
