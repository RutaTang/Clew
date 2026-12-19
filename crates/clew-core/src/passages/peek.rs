//! What a name in a document stands for, shown where the name is: the
//! theorem a `\ref` names, stated; the work a citation cites; a command as it
//! is defined; a formula, set.

use std::ops::Range;

use super::page::{Around, Block, Much, Page, Words, listing, said};
use super::{is_item, kind};
use crate::highlight::Lang;
use crate::latex::Entry;
use crate::outline::Located;

/// The commands a project defines, as the language of its documents has
/// them.
#[derive(Debug, Clone)]
pub enum Made {
    Latex(crate::latex::Commands),
    Typst(crate::typst::Commands),
}

impl Made {
    /// What `sources`, files of `lang`, define; of two of one name, the
    /// later. `None` for a language of no documents.
    pub fn of<'a>(lang: Lang, sources: impl IntoIterator<Item = &'a str>) -> Option<Made> {
        match lang {
            Lang::Latex | Lang::Bibtex => Some(Made::Latex(crate::latex::Commands::of(sources))),
            Lang::Typst => Some(Made::Typst(crate::typst::Commands::of(sources))),
            _ => None,
        }
    }

    /// `source` as a page ([`super::page`]).
    pub fn page(&self, source: &str, around: &dyn Around, much: Much) -> Page {
        match self {
            Made::Latex(commands) => crate::latex::page(source, commands, around, much),
            Made::Typst(commands) => crate::typst::page(source, commands, around, much),
        }
    }

    fn lang(&self) -> Lang {
        match self {
            Made::Latex(_) => Lang::Latex,
            Made::Typst(_) => Lang::Typst,
        }
    }
}

/// How much of a passage a peek at it has, in letters: a statement is whole
/// in it, and a section has begun.
const STATED: usize = 1200;
const BEGUN: usize = 400;

/// How many lines of a definition a peek has.
const DEFINED: usize = 12;

/// What `symbol` of `source` says: a theorem as it is stated, without its
/// proof; a section by its title, and how it begins; a formula alone; a
/// command as it is defined.
pub fn peek(source: &str, symbol: &Located, made: &Made, around: &dyn Around) -> Page {
    let mut page = said_of(source, symbol, made, around);
    page.keep_left();
    if matches!(symbol.symbol.kind.as_str(), kind::HEADING | kind::SLIDE) {
        page.title_in_bold();
    }
    page
}

fn said_of(source: &str, symbol: &Located, made: &Made, around: &dyn Around) -> Page {
    let (start, end) = symbol.declaration;
    let text = source.get(start..end).unwrap_or("");
    match symbol.symbol.kind.as_str() {
        kind::HEADING | kind::SLIDE => made.page(text, around, Much::Letters(BEGUN)),
        kind::WORK => made.page(text, around, Much::Letters(STATED)),
        of if is_item(of) || super::textual(of).is_some() => {
            let stated = match made.lang() {
                Lang::Typst => crate::typst::stated(text),
                _ => crate::latex::stated(text),
            };
            made.page(&text[..stated], around, Much::Letters(STATED))
        }
        _ => {
            let of = std::slice::from_ref(symbol);
            let comments = crate::docs::extract_located(source, made.lang().key(), of);
            let comment = comments.get(&symbol.symbol.line);
            let mut blocks: Vec<Block> = comment.map(Block::other).into_iter().collect();
            blocks.extend(defined(source, start..end, made.lang()));
            let mut page = Page::default();
            page.set(&blocks);
            page
        }
    }
}

/// A definition as it is written: its lines whole, the first few of them.
fn defined(source: &str, at: Range<usize>, lang: Lang) -> Option<Block> {
    let from = source[..at.start].rfind('\n').map_or(0, |n| n + 1);
    let from = match source[from..at.start].trim().is_empty() {
        true => from,
        false => at.start,
    };
    let code = source.get(from..at.end).unwrap_or("");
    let lines: Vec<&str> = code.lines().collect();
    let mut shown = lines[..lines.len().min(DEFINED)].join("\n");
    if lines.len() > DEFINED {
        shown.push_str("\n…");
    }
    listing(&shown, lang.key())
}

/// The term `name`, as its text says what it is: the sentence, its name
/// standing out in it — or before it, where it is not in it.
pub fn term(name: &str, sentence: &str) -> String {
    let small = sentence.to_lowercase();
    let at = small
        .find(&name.to_lowercase())
        .filter(|_| small.len() == sentence.len());
    let named = at.and_then(|at| {
        let after = sentence.get(at + name.len()..)?;
        Some((&sentence[..at], sentence.get(at..at + name.len())?, after))
    });
    let mut out = Words::default();
    let (before, name, after) = named.unwrap_or(("", name, ""));
    out.say(before);
    out.styled("**", &said(name));
    if named.is_none() {
        out.say(": ");
        out.say(sentence);
    }
    out.say(after);
    out.text
}

/// A work of a bibliography, as one who reads its citation is told it: its
/// title, who wrote it, where and when, and the way to it.
pub fn work(entry: &Entry) -> String {
    let mut title = Words::default();
    title.styled("**", &said(&entry.title));
    let mut lines = Vec::from_iter(Block::words(&title.text));
    lines.extend(Block::words(&said(&listed(&entry.authors))));
    let place = [&entry.venue, &entry.year];
    let place: Vec<&str> = place
        .into_iter()
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .collect();
    lines.extend(Block::words(&said(&place.join(", "))));
    if let Some(way) = way_to(entry) {
        let mut link = Words::default();
        link.link(&said(&way), &way);
        lines.extend(Block::words(&link.text));
    }
    let lines: Vec<String> = lines.into_iter().map(|line| line.text).collect();
    lines.join("\\\n")
}

/// A work in a list of those a document cites, in a paragraph: who wrote it,
/// its title, where and when.
pub fn listed_work(entry: &Entry) -> String {
    let mut line = Words::default();
    let part = |line: &mut Words, said: &str| {
        let said = said.trim();
        if !said.is_empty() {
            line.space();
            line.put(said);
            if !said.ends_with(['.', '?', '!', '…', '。']) {
                line.put(".");
            }
        }
    };
    part(&mut line, &said(&listed(&entry.authors)));
    let mut title = Words::default();
    match way_to(entry) {
        Some(way) => title.link(&said(&entry.title), &way),
        None => title.put(&said(&entry.title)),
    }
    part(&mut line, &title.text);
    let mut venue = Words::default();
    venue.styled("*", &said(&entry.venue));
    let place = [venue.text, said(&entry.year)];
    let place: Vec<&str> = place
        .iter()
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .collect();
    part(&mut line, &place.join(", "));
    line.text
}

/// Where a work is read: its own address, or its DOI's.
fn way_to(entry: &Entry) -> Option<String> {
    let doi = entry.doi.trim();
    let url = entry.url.trim();
    if !doi.is_empty() {
        return Some(match doi.starts_with("http") {
            true => doi.to_string(),
            false => format!("https://doi.org/{}", doi.trim_start_matches("doi:").trim()),
        });
    }
    url.starts_with("http").then(|| url.to_string())
}

/// Names in a row: `A`, `A and B`, `A, B and C`.
fn listed(names: &[String]) -> String {
    /// More than these are a collaboration.
    const MOST: usize = 12;
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first, ..] if names.len() > MOST => format!("{first} et al."),
        [before @ .., last] => format!("{} and {last}", before.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::passages::page::{Alone, Tex};

    fn written(tex: &Tex) -> String {
        match tex.inline {
            true => format!("${}$", tex.tex),
            false => format!("$${}$$", tex.tex),
        }
    }

    /// What the passage `name` of `source` says to a peek.
    fn peeked(source: &str, lang: Lang, name: &str) -> String {
        let symbols = crate::outline::extract_located(source, lang.key());
        let symbol = symbols
            .iter()
            .find(|s| s.symbol.name == name)
            .unwrap_or_else(|| panic!("{name} of {symbols:?}"));
        let made = Made::of(lang, [source]).expect("a document");
        peek(source, symbol, &made, &Alone).with(written)
    }

    #[test]
    fn a_theorem_is_stated_and_its_proof_left_out() {
        let tex = "\\newcommand{\\norm}[1]{\\|#1\\|}\n\\section{Bounds \\& $n$}\\label{sec:b}\nWe bound.\n\n\\begin{theorem}[Main]\\label{thm:main}\nThen $\\norm{x} \\le 1$.\n\\end{theorem}\n\\begin{proof}\nBy hand.\n\\end{proof}\n\\begin{equation}\\label{eq:a}\na = b\n\\end{equation}\n";
        assert_eq!(
            peeked(tex, Lang::Latex, "Main"),
            "**Theorem (Main).** Then $\\|x\\| \\le 1$."
        );
        assert_eq!(
            peeked(tex, Lang::Latex, "eq:a"),
            "$$\\begin{equation}\na = b\n\\end{equation}$$"
        );
        let bounds = peeked(tex, Lang::Latex, "Bounds & n");
        assert!(
            bounds.starts_with("**Bounds &amp; $n$**\n\nWe bound."),
            "{bounds}"
        );
        assert_eq!(
            peeked(tex, Lang::Latex, "\\norm"),
            "```latex\n\\newcommand{\\norm}[1]{\\|#1\\|}\n```"
        );
    }

    #[test]
    fn a_work_of_a_list_leads_to_where_it_is_read() {
        let of = |source: &str| listed_work(&crate::latex::entries(source)[0]);
        assert_eq!(
            of(
                "@article{a, title={A {Bound}?}, author={Knuth, Donald E. and Ada Lovelace}, \
                journal={Ann. Math.}, year=1974, doi={10.1/x}}"
            ),
            "Donald E. Knuth and Ada Lovelace. [A Bound?](<https://doi.org/10.1/x>). \
             *Ann. Math.\u{200B}*, 1974."
        );
        assert_eq!(of("@misc{b, title={Only a title}}"), "Only a title.");
    }

    #[test]
    fn a_definition_is_shown_with_the_comment_above_it() {
        let typst = "/// The length of `x`,\n/// as a number.\n///\n/// - x (content): a vector\n/// - p (int): which norm\n#let norm(x, p) = $||#x||_#p$\n";
        assert_eq!(
            peeked(typst, Lang::Typst, "norm"),
            "The length of `x`, as a number.\n\n**Parameters**\n\n- `x` (content): a vector\n\
             - `p` (int): which norm\n\n```typst\n#let norm(x, p) = $||#x||_#p$\n```"
        );
        let tex = "% A vector, in bold.\n\\newcommand{\\vect}[1]{\\mathbf{#1}}\n";
        assert_eq!(
            peeked(tex, Lang::Latex, "\\vect"),
            "A vector, in bold.\n\n```latex\n\\newcommand{\\vect}[1]{\\mathbf{#1}}\n```"
        );
    }

    #[test]
    fn a_typst_theorem_is_stated_and_its_proof_left_out() {
        let typst = "#let norm(x) = $||#x||$\n= Bounds <sec:b>\nWe bound.\n\n#theorem(\"Main\")[\n  Then $x <= 1$.\n] <thm:main>\n#proof[By hand.]\n\n$ a = b $ <eq:a>\n";
        let main = peeked(typst, Lang::Typst, "Main");
        assert!(main.starts_with("**Theorem (Main).**"), "{main}");
        assert!(!main.contains("By hand"), "{main}");
        assert_eq!(peeked(typst, Lang::Typst, "eq:a"), "$$a=b$$");
        assert_eq!(
            peeked(typst, Lang::Typst, "norm"),
            "```typst\n#let norm(x) = $||#x||$\n```"
        );
        let bounds = peeked(typst, Lang::Typst, "Bounds");
        assert!(bounds.starts_with("**Bounds**\n\nWe bound."), "{bounds}");
    }

    #[test]
    fn a_work_is_told_with_the_way_to_it() {
        let entry = crate::latex::entries(
            "@article{knuth84, author={Donald E. Knuth and Leslie Lamport}, title={Literate Programming}, journal={The Computer Journal}, year=1984, doi={10.1093/comjnl/27.2.97}}",
        );
        assert_eq!(
            work(&entry[0]),
            "**Literate Programming**\\\nDonald E. Knuth and Leslie Lamport\\\nThe Computer Journal, 1984\\\n[https://doi.org/10.1093/comjnl/27.2.97](<https://doi.org/10.1093/comjnl/27.2.97>)"
        );
        let entry = crate::latex::entries("@misc{a, title={Only a Title}}");
        assert_eq!(work(&entry[0]), "**Only a Title**");
    }
}
