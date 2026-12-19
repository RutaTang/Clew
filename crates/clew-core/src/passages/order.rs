//! The order a project's documents are read in, from the first word to the
//! last, through the files they take in — and what is explained of each
//! passage on the way: its own text, and the passages right inside it.
//!
//! A book's parts refer to each other both ways, "by Theorem 2" and "see
//! Chapter 9". Explained after all it refers to, a whole book would be one
//! knot; a passage is explained after what it holds and what stands before
//! it, as a reader comes to it.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use crate::highlight::Lang;
use crate::outline::Located;

/// One of the project's documents' files.
pub struct Part<'a> {
    pub source: &'a str,
    pub symbols: &'a [Located],
    /// The files it takes in, in any order.
    pub takes_in: Vec<TakenIn<'a>>,
}

/// A file taken in by another: `\input{intro}`, `#include "intro.typ"`.
pub struct TakenIn<'a> {
    /// The 1-based line that names it, and what it is named there.
    pub line: usize,
    pub named: &'a str,
    /// Which of the parts it is.
    pub part: usize,
}

/// A passage, by its part and its place among that one's symbols.
pub type At = (usize, usize);

/// What is explained of a passage.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Excerpt {
    /// Its text — of a passage inside it that is explained by itself, only
    /// how that one begins.
    pub text: String,
    /// The passages right inside it that are, in their order: those of its
    /// own file, and of the files it takes in.
    pub holds: Vec<At>,
    /// Where it ends among all passages: what ends before it stands before
    /// it or in it.
    pub ends: usize,
}

/// The file an import takes in as a part of the document's own text, as the
/// import names it; nothing for a package, a bibliography, a program shown.
pub fn taken_in(module: &str, lang: Lang) -> Option<&str> {
    use crate::latex::{BIBLIOGRAPHY, CLASS, PACKAGE, PART_OF, PERHAPS, VERBATIM};
    match lang {
        Lang::Typst => module.strip_prefix(crate::typst::INCLUDE),
        Lang::Latex => module.strip_prefix(PERHAPS).or_else(|| {
            [BIBLIOGRAPHY, CLASS, PACKAGE, PART_OF, VERBATIM]
                .iter()
                .all(|mark| !module.starts_with(mark))
                .then_some(module)
        }),
        _ => None,
    }
}

/// Whether the symbol is a passage explained by itself.
fn is_explained(item: &Located) -> bool {
    super::textual(&item.symbol.kind).is_some()
        && item.body.is_some()
        && item.declaration.1 > item.declaration.0
}

/// What happens at a byte of a file, as it is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Event {
    /// The inner one's end before the outer's.
    End(Reverse<usize>),
    /// The outer one's beginning before the inner's.
    Begin(usize),
    TakeIn(usize),
}

/// A file being read, and what of it is next.
struct Reading {
    part: usize,
    events: Vec<(usize, Event)>,
    next: usize,
}

/// What is explained of each passage of `parts`, a project's documents.
///
/// A file is read where another takes it in, the first time one does; those
/// that none does, each by itself, in the order given.
pub fn excerpts(parts: &[Part]) -> HashMap<At, Excerpt> {
    let mut out: HashMap<At, Excerpt> = HashMap::new();
    let mut read = vec![false; parts.len()];
    let taken: HashSet<usize> = parts
        .iter()
        .enumerate()
        .flat_map(|(i, p)| p.takes_in.iter().map(move |t| (i, t.part)))
        .filter(|(i, part)| i != part)
        .map(|(_, part)| part)
        .collect();
    let first = (0..parts.len()).filter(|i| !taken.contains(i));
    // (Then those that take in each other in a circle.)
    let order: Vec<usize> = first.chain(0..parts.len()).collect();
    let mut ends = 0;
    for start in order {
        if std::mem::replace(&mut read[start], true) {
            continue;
        }
        let mut files = vec![reading(parts, start)];
        let mut open: Vec<At> = Vec::new();
        while let Some(file) = files.last_mut() {
            let part = file.part;
            let Some(&(_, event)) = file.events.get(file.next) else {
                files.pop();
                continue;
            };
            file.next += 1;
            match event {
                Event::Begin(symbol) => {
                    let at = (part, symbol);
                    if let Some(around) = open.last() {
                        out.entry(*around).or_default().holds.push(at);
                    }
                    out.entry(at).or_default();
                    open.push(at);
                }
                Event::End(Reverse(symbol)) => {
                    let at = (part, symbol);
                    if let Some(i) = open.iter().rposition(|o| *o == at) {
                        open.remove(i);
                    }
                    ends += 1;
                    out.entry(at).or_default().ends = ends;
                }
                Event::TakeIn(other) => {
                    if other < parts.len() && !std::mem::replace(&mut read[other], true) {
                        files.push(reading(parts, other));
                    }
                }
            }
        }
    }
    let texts: Vec<(At, String)> = out
        .iter()
        .map(|(&at, excerpt)| (at, text_of(parts, at, &excerpt.holds)))
        .collect();
    for (at, text) in texts {
        out.entry(at).or_default().text = text;
    }
    out
}

/// What happens in a file as it is read.
fn reading(parts: &[Part], part: usize) -> Reading {
    let Part {
        source,
        symbols,
        takes_in,
    } = &parts[part];
    let mut events: Vec<(usize, Event)> = Vec::new();
    for (i, item) in symbols.iter().enumerate() {
        if is_explained(item) {
            events.push((item.declaration.0, Event::Begin(i)));
            events.push((item.declaration.1, Event::End(Reverse(i))));
        }
    }
    if !takes_in.is_empty() {
        let mut starts = vec![0];
        starts.extend(source.match_indices('\n').map(|(at, _)| at + 1));
        for taken in takes_in {
            let Some(&start) = starts.get(taken.line.saturating_sub(1)) else {
                continue;
            };
            let line = source[start..].lines().next().unwrap_or("");
            // (The name itself, so that what its line also holds is before
            // it or after it.)
            let at = start + line.find(taken.named).unwrap_or(line.len());
            events.push((at, Event::TakeIn(taken.part)));
        }
    }
    events.sort_unstable();
    Reading {
        part,
        events,
        next: 0,
    }
}

/// The text of the passage `at`: of each passage of its file it `holds`,
/// only how that begins.
fn text_of(parts: &[Part], (part, symbol): At, holds: &[At]) -> String {
    let Part {
        source, symbols, ..
    } = &parts[part];
    let (start, end) = symbols[symbol].declaration;
    let mut out = String::new();
    let mut at = start;
    for &(_, held) in holds.iter().filter(|(p, _)| *p == part) {
        let (from, to) = symbols[held].declaration;
        if from < at || from > end {
            continue;
        }
        let head = symbols[held].signature_end.clamp(from, to);
        out.push_str(source.get(at..from).unwrap_or(""));
        out.push_str(source.get(from..head).unwrap_or("").trim_end());
        // (`#theorem("Euclid")[` is closed again.)
        out.push_str(if out.ends_with('[') { "…]" } else { " …" });
        at = to.min(end);
    }
    out.push_str(source.get(at..end).unwrap_or(""));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outline;

    /// The excerpts of `files`, each file's name and text, by the names of
    /// the passages: the text, what each holds, and the order they end in.
    fn read(lang: &str, files: &[(&str, &str)]) -> Vec<(String, String, Vec<String>)> {
        let lang = Lang::from_key(lang).unwrap();
        let analyses: Vec<outline::Analysis> = files
            .iter()
            .map(|(_, source)| outline::analyze(source, lang.key()).unwrap())
            .collect();
        let parts: Vec<Part> = files
            .iter()
            .zip(&analyses)
            .map(|((_, source), analysis)| Part {
                source,
                symbols: &analysis.symbols,
                takes_in: analysis
                    .imports
                    .iter()
                    .filter_map(|raw| {
                        let named = taken_in(&raw.module, lang)?;
                        let part = files.iter().position(|(name, _)| {
                            name.rsplit_once('.').is_some_and(|(stem, _)| stem == named)
                                || *name == named
                        })?;
                        Some(TakenIn {
                            line: raw.line,
                            named,
                            part,
                        })
                    })
                    .collect(),
            })
            .collect();
        let name = |(part, symbol): At| analyses[part].symbols[symbol].symbol.name.clone();
        let excerpts = excerpts(&parts);
        let mut out: Vec<(usize, At)> = excerpts.iter().map(|(at, e)| (e.ends, *at)).collect();
        out.sort_unstable();
        out.into_iter()
            .map(|(_, at)| {
                let excerpt = &excerpts[&at];
                let holds = excerpt.holds.iter().map(|&h| name(h)).collect();
                (name(at), excerpt.text.clone(), holds)
            })
            .collect()
    }

    /// A section's text has its theorems' headings alone, and goes on in the
    /// file it takes in.
    #[test]
    fn a_section_is_read_through_the_files_it_takes_in() {
        let main = r"\documentclass{article}
\begin{document}
\section{Introduction}
\input{intro}
\section{Results}
\begin{theorem}[Main]\label{thm:main}
All is well.
\end{theorem}
So it is.
\end{document}
";
        let intro = "\\subsection{Motivation}\nWhy we do this, see \\cref{thm:main}.\n";
        let got = read("latex", &[("intro.tex", intro), ("main.tex", main)]);
        let names: Vec<&str> = got.iter().map(|(name, ..)| name.as_str()).collect();
        assert_eq!(names, ["Motivation", "Introduction", "Main", "Results"]);
        assert_eq!(got[1].2, ["Motivation"], "held across files");
        assert_eq!(got[1].1, "\\section{Introduction}\n\\input{intro}");
        assert_eq!(got[3].2, ["Main"]);
        assert_eq!(
            got[3].1,
            "\\section{Results}\n\\begin{theorem}[Main] …\nSo it is."
        );
        assert!(got[2].1.contains("All is well."), "its own text is whole");
    }

    /// Two files that take in each other are each read once.
    #[test]
    fn a_circle_of_files_is_read_once() {
        let a = "= One\n#include \"b.typ\"\n";
        let b = "= Two\n#include \"a.typ\"\n";
        let got = read("typst", &[("a.typ", a), ("b.typ", b)]);
        let names: Vec<&str> = got.iter().map(|(name, ..)| name.as_str()).collect();
        assert_eq!(names, ["Two", "One"]);
    }

    /// A Typst theorem in a section is its call, closed again.
    #[test]
    fn a_call_cut_short_is_closed() {
        let source = "= Primes\n#theorem(\"Euclid\")[There are many.]\nAfter.\n";
        let got = read("typst", &[("a.typ", source)]);
        assert_eq!(got[1].1, "= Primes\n#theorem(\"Euclid\")[…]\nAfter.");
        assert_eq!(got[1].2, ["Euclid"]);
    }
}
