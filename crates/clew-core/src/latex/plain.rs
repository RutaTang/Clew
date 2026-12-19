//! LaTeX read out as plain text: a section's title, a theorem's name, a
//! caption, for an outline that draws letters and nothing else.

use std::ops::Range;

use super::outline::{cites, is_label, listed};
use super::read::{Defines, Group, Piece, Reading};

mod formula;

pub(crate) use formula::spaced;

/// The tokens `range` as plain text, in one line: `The $L^2$ norm of
/// \emph{f}` as `The L² norm of f`.
pub fn plain(reading: &Reading, range: Range<usize>) -> String {
    let mut out = String::new();
    write(reading, range, &mut out, 0);
    crate::passages::tidy(&out)
}

/// The signs TeX writes with letters of the keyboard: quotes and dashes.
pub(super) fn typed(text: &str) -> String {
    text.replace('~', " ")
        .replace("---", "—")
        .replace("--", "–")
        .replace("``", "“")
        .replace("''", "”")
}

/// The commands whose argument is no part of the text they stand in, and
/// how many arguments that is.
pub(super) fn unsaid(name: &str) -> Option<usize> {
    Some(match name {
        "label" | "index" | "footnote" | "footnotemark" | "thanks" | "vspace" | "hspace"
        | "color" | "fontsize" | "selectfont" | "pagestyle" | "thispagestyle" | "marginpar"
        | "todo" | "linebreak" | "pagebreak" | "phantom" | "hphantom" | "vphantom"
        | "phantomsection" | "input" | "include" | "includegraphics" | "addcontentsline"
        | "markboth" | "markright" | "sindex" | "symbolindex" | "indexdef" | "begin" | "end"
        | "vspace*" | "hspace*" | "refstepcounter" | "stepcounter" | "newcounter" | "tag"
        | "tag*" => 1,
        "setcounter" | "addtocounter" | "setlength" | "addtolength" | "raisebox" | "rule"
        | "indexsee" => 2,
        name if is_label(name) || cites(name) => 1,
        _ => return None,
    })
}

fn write(reading: &Reading, range: Range<usize>, out: &mut String, depth: usize) {
    let mut at = range.start;
    while at < range.end {
        let token = reading.tokens[at];
        let text = &reading.source[token.start..token.end];
        let mut next = at + 1;
        match token.piece {
            Piece::Comment | Piece::Open | Piece::Close | Piece::Parameter => {}
            Piece::Blank | Piece::Align => out.push(' '),
            Piece::Math => {
                let formulas = &reading.formulas;
                if let Ok(i) = formulas.binary_search_by_key(&at, |f| f.open) {
                    let close = formulas[i].close.min(range.end);
                    formula::write(reading, at + 1..close, out, depth);
                    next = close + 1;
                }
            }
            Piece::BracketOpen => out.push('['),
            Piece::BracketClose => out.push(']'),
            Piece::Raw => out.push_str(text.trim_matches(['|', '!', '+', '"'])),
            Piece::Text => out.push_str(&typed(text)),
            Piece::Command => {
                next = formula::set_apart(reading, at, range.end, out, depth)
                    .unwrap_or_else(|| command(reading, at, range.end, out, depth));
            }
        }
        at = next.max(at + 1);
    }
}

/// What is read of a command in a command in a command …: past this, the
/// rest is left out.
const DEEPEST: usize = 12;

/// The command at `at`, written out; the token after it and what it took.
fn command(reading: &Reading, at: usize, end: usize, out: &mut String, depth: usize) -> usize {
    if depth > DEEPEST {
        return at + 1;
    }
    if let Some((said, after)) = cited(reading, at, end) {
        out.push_str(&said);
        return after;
    }
    if let Some(after) = skipped(reading, at, end) {
        return after;
    }
    if let Some((sign, after)) = by_number(reading, at, end) {
        out.push_str(&sign);
        return after;
    }
    if let Some(text) = said_by(reading, at, end) {
        write(reading, text.open + 1..text.close, out, depth + 1);
        return text.close + 1;
    }
    let name = reading.command(at);
    // An accent over a letter: `\'e`, `\"{o}`, `\c{c}`.
    if matches!(
        name,
        "'" | "`" | "^" | "\"" | "~" | "=" | "." | "c" | "v" | "u" | "H" | "k" | "r"
    ) {
        let Some((letter, after)) = accented(reading, at, end, name) else {
            return at + 1;
        };
        out.push_str(&letter);
        return after;
    }
    if let Some(sign) = super::symbols::sign(name) {
        out.push_str(sign);
        return after_name(reading, at);
    }
    if let Some(own) = own(reading, at).filter(|_| depth < DEEPEST) {
        write(reading, own, out, depth + 4);
        return after_name(reading, at);
    }
    // Any other says nothing of itself: its arguments are text
    // (`\emph{x}`), or it changes how text looks (`\bfseries`).
    let mut arguments = reading.arguments(at);
    let mut after = at + 1;
    while arguments.option().is_some() {
        after = arguments.at;
    }
    after
}

/// The token after the command at `at` and its arguments, where they are no
/// part of the text ([`unsaid`]).
fn skipped(reading: &Reading, at: usize, end: usize) -> Option<usize> {
    let count = unsaid(reading.command(at))?;
    let mut after = at + 1;
    let mut arguments = reading.arguments(at);
    while arguments.option().is_some() {}
    for _ in 0..count {
        match arguments.group() {
            Some(group) if group.close < end => after = group.close + 1,
            _ => break,
        }
    }
    Some(after)
}

/// A citation that is a part of its sentence, as far as the keys of its works
/// tell them: "In `\citeyear{Cantor1878}`, Cantor" as "In 1878, Cantor"; and the
/// token after it. `None` for one that stands beside the text, in brackets.
fn cited(reading: &Reading, at: usize, end: usize) -> Option<(String, usize)> {
    let name = reading.command(at).to_ascii_lowercase();
    let told = ["textcite", "citealt", "citealp", "citeauthor"];
    let told = told.iter().any(|begun| name.starts_with(begun))
        || matches!(name.as_str(), "citet" | "citeyear" | "citedate");
    if !told {
        return None;
    }
    let mut arguments = reading.arguments(at);
    arguments.star();
    while arguments.option().is_some() {}
    let keys = arguments.short().filter(|keys| keys.close < end)?;
    let works = listed(reading, keys)
        .into_iter()
        .map(|key| &reading.source[key]);
    let works: Vec<String> = works.map(|key| part_of_work(&name, by_key(key))).collect();
    Some((works.join(", "), keys.close + 1))
}

/// A work as `Cantor 1878`, where its `key` is made of the two: `Cantor1878`,
/// `cantor_sets_1878`. Any other key as it is.
fn by_key(key: &str) -> String {
    let long = key.find(|c: char| !c.is_alphabetic()).unwrap_or(0);
    let mut numbers = key.split(|c: char| !c.is_ascii_digit());
    let year =
        numbers.find(|n| n.len() == 4 && matches!(&n[..2], "16" | "17" | "18" | "19" | "20"));
    let (author, Some(year)) = (&key[..long], year) else {
        return key.to_string();
    };
    let mut letters = author.chars();
    match letters.next() {
        Some(first) => format!("{}{} {year}", first.to_uppercase(), letters.as_str()),
        None => key.to_string(),
    }
}

/// What a citation shows of `Bredon 1993`: all of it, or the one of the two
/// it asks for.
pub(super) fn part_of_work(command: &str, work: String) -> String {
    let Some((author, year)) = work.rsplit_once(' ') else {
        return work;
    };
    if !year.starts_with(|c: char| c.is_ascii_digit()) {
        return work;
    }
    match command {
        "citeauthor" | "citeauthors" => author.to_string(),
        "citeyear" | "citeyearpar" | "citedate" => year.to_string(),
        _ => work,
    }
}

/// The argument of the command at `at` that says what it is, where that is
/// one of two: `\href{address}{text}`'s second.
fn said_by(reading: &Reading, at: usize, end: usize) -> Option<Group> {
    let (second, alone) = match reading.command(at) {
        // Its second argument is the first as plain text.
        "texorpdfstring" => (true, false),
        "href" | "textcolor" | "colorbox" | "foreignlanguage" | "hyperref" | "hypertarget"
        | "hyperlink" | "stackrel" | "overset" | "underset" => (true, true),
        _ => (false, false),
    };
    if !second {
        return None;
    }
    let mut arguments = reading.arguments(at);
    let mut argument = || arguments.group().filter(|g| g.close < end);
    let first = argument();
    let second = first.and_then(|_| argument());
    second.or(first.filter(|_| alone))
}

/// What the file itself says the command at `at` stands for, where that
/// takes no argument and is short.
fn own(reading: &Reading, at: usize) -> Option<Range<usize>> {
    let own = reading
        .definitions
        .iter()
        .rev()
        .take(MOST_LOOKED_AT)
        .find(|d| {
            d.defines == Defines::Command
                && d.arguments == 0
                && !d.nested
                && &reading.source[d.name.clone()] == reading.text(at)
        })?;
    (own.body.len() < 40 && !own.body.is_empty()).then(|| own.body.clone())
}

/// The sign `\char` or `\symbol` names by its number, with what is written
/// right after it, and the token after: ``\char`\\ `` is a backslash.
pub(super) fn by_number(reading: &Reading, at: usize, end: usize) -> Option<(String, usize)> {
    if !matches!(reading.command(at), "char" | "symbol") || at + 1 >= end {
        return None;
    }
    let numbered = |text: &str| -> Option<(char, usize)> {
        let (digits, radix, mark) = match text.as_bytes().first()? {
            b'"' => (&text[1..], 16, 1),
            b'\'' => (&text[1..], 8, 1),
            _ => (text, 10, 0),
        };
        let long = digits.chars().take_while(|c| c.is_digit(radix)).count();
        let sign = u32::from_str_radix(&digits[..long], radix).ok()?;
        Some((char::from_u32(sign)?, mark + long))
    };
    if let Some(group) = reading.arguments(at).short() {
        let (sign, _) = numbered(reading.inside(group).trim())?;
        return Some((sign.to_string(), group.close + 1));
    }
    let token = reading
        .tokens
        .get(at + 1)
        .filter(|t| t.piece == Piece::Text)?;
    let text = &reading.source[token.start..token.end];
    let Some(named) = text.strip_prefix('`') else {
        let (sign, long) = numbered(text)?;
        return Some((format!("{sign}{}", typed(&text[long..])), at + 2));
    };
    match named.chars().next() {
        Some(_) => Some((typed(named), at + 2)),
        // (``\char`\\ ``, its space the end of the number.)
        None => Some((reading.command(at + 2).to_string(), at + 3)),
    }
}

/// How many of a file's last definitions are looked through for a command a
/// title uses.
const MOST_LOOKED_AT: usize = 400;

/// The token after a command that is a sign: past an empty `{}` that only
/// ends its name.
pub(super) fn after_name(reading: &Reading, at: usize) -> usize {
    match reading.pair(at + 1) {
        Some(close) if close == at + 2 => at + 3,
        _ => at + 1,
    }
}

/// The letter under the accent command at `at`, as one letter with it, and
/// the token after.
pub(super) fn accented(
    reading: &Reading,
    at: usize,
    end: usize,
    accent: &str,
) -> Option<(String, usize)> {
    let next = reading.tokens.get(at + 1).filter(|_| at + 1 < end)?;
    let (base, rest, after) = match next.piece {
        Piece::Open => {
            let close = reading.pair(at + 1).filter(|&c| c < end)?;
            let text = &reading.source[next.end..reading.tokens[close].start];
            (text.trim_start_matches('\\').to_string(), "", close + 1)
        }
        Piece::Text => {
            let text = reading.source[next.start..next.end].trim_start();
            let letter = text.chars().next()?;
            (letter.to_string(), &text[letter.len_utf8()..], at + 2)
        }
        // `\'\i`
        Piece::Command => (reading.command(at + 1).to_string(), "", at + 2),
        _ => return None,
    };
    let mark = match accent {
        "'" => '\u{301}',
        "`" => '\u{300}',
        "^" => '\u{302}',
        "\"" => '\u{308}',
        "~" => '\u{303}',
        "=" => '\u{304}',
        "." => '\u{307}',
        "c" => '\u{327}',
        "v" => '\u{30C}',
        "u" => '\u{306}',
        "H" => '\u{30B}',
        "k" => '\u{328}',
        _ => '\u{30A}',
    };
    let mut chars = base.chars();
    let first = chars.next()?;
    let mut out = match super::symbols::composed(first, mark) {
        Some(one) => one.to_string(),
        None => format!("{first}{mark}"),
    };
    out.push_str(chars.as_str());
    out.push_str(&typed(rest));
    Some((out, after))
}
