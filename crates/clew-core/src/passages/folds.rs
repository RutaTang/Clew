//! What folds in a document. A program's blocks are indented, and fold by
//! that; a text's are not: a section folds under its heading, and what a
//! `\begin` opens up to its `\end`, which stays in view as a closing brace
//! does.

use std::collections::BTreeMap;

use super::{Lines, Passage, kind, read, textual};
use crate::highlight::{self, Lang};
use crate::latex::read::Reading;

/// What folds in a file, by its lines from 0: each the line that stays, and
/// the last one it hides.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Folds {
    /// In order; of those one line heads, the longest.
    pub all: Vec<(usize, usize)>,
    /// What a reader who skims passes over: the text of a section that holds
    /// nothing else, a proof, an example, a slide. What is left are the
    /// headings and what is stated.
    pub bodies: Vec<(usize, usize)>,
}

/// What folds in `source`, a file of `lang`; nothing in one of code.
pub fn folds(source: &str, lang: Lang) -> Folds {
    if !lang.is_document() {
        return Folds::default();
    }
    let Some(tree) = highlight::parse(source, lang) else {
        return Folds::default();
    };
    let document = read(source, &tree, lang);
    let lines = Lines::of(source);
    let mut all: BTreeMap<usize, usize> = BTreeMap::new();
    let mut bodies = Vec::new();
    // The lines of `start..end`; `closed` by what its last line begins with.
    let span = |start: usize, end: usize, closed: bool| {
        let text = source.get(start..end)?;
        let end = start + text.trim_end().len();
        let last = text.trim_end().rsplit('\n').next().unwrap_or("");
        let closes = ["\\end", "}", "]", ")", "\\fi"]
            .iter()
            .any(|close| last.trim_start().starts_with(close));
        let (first, last) = (lines.at(start) - 1, lines.last(start, end) - 1);
        let last = last - usize::from(closed && closes && last > first);
        (last > first).then_some((first, last))
    };
    let mut add = |fold: Option<(usize, usize)>| {
        if let Some((first, last)) = fold {
            let known = all.entry(first).or_default();
            *known = last.max(*known);
        }
        fold
    };

    if lang == Lang::Latex {
        let reading = Reading::new(source);
        for environment in &reading.environments {
            // (All of a paper is in `document`: nothing to pin over it.)
            if environment.closed && reading.name(environment) != "document" {
                let tokens = environment.begin..environment.after;
                let bytes = reading.span(&tokens);
                add(span(bytes.start, bytes.end, true));
            }
        }
    }
    for (i, passage) in document.passages.iter().enumerate() {
        let &Passage { start, end, .. } = passage;
        match passage.kind {
            kind::HEADING => {
                // (A text with no heading has no line to stay for it.)
                if passage.head == start {
                    continue;
                }
                let begins = source[start..].starts_with("\\begin");
                let fold = add(span(start, end, begins));
                let holds = document.passages[i + 1..]
                    .iter()
                    .take_while(|other| other.start < end)
                    .any(|other| textual(other.kind).is_some());
                if !holds {
                    bodies.extend(fold);
                }
            }
            kind::THEOREM => {
                // Its statement, and its proof after it.
                let text = &source[start..end];
                let stated = match lang {
                    Lang::Typst => crate::typst::stated(text),
                    _ => crate::latex::stated(text),
                };
                let (statement, rest) = text.split_at(stated);
                add(span(start, start + statement.len(), true));
                // (A label after it is on its last line.)
                let rest = rest.split_once('\n').map_or("", |(_, rest)| rest);
                let proof = end - rest.trim_start().len();
                bodies.extend(add(span(proof, end, true)));
            }
            kind::EXAMPLE
            | kind::REMARK
            | kind::EXERCISE
            | kind::PROOF
            | kind::ALGORITHM
            | kind::SLIDE
            | "function" => {
                // (A slide may be all that is under a heading.)
                let headed = source[start..].starts_with('=');
                bodies.extend(add(span(start, end, !headed)));
            }
            _ => {
                add(span(start, end, true));
            }
        }
    }
    bodies.sort_unstable();
    bodies.dedup();
    Folds {
        all: all.into_iter().collect(),
        bodies,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The folds of `source` as the line each stays at, and the last it
    /// hides, in words of their own; then those Skim folds.
    fn of(source: &str, lang: Lang) -> (Vec<String>, Vec<String>) {
        let lines: Vec<&str> = source.lines().collect();
        let said = |folds: Vec<(usize, usize)>| {
            let one = |(first, last): (usize, usize)| format!("{} … {}", lines[first], lines[last]);
            folds.into_iter().map(one).collect()
        };
        let found = folds(source, lang);
        (said(found.all), said(found.bodies))
    }

    #[test]
    fn a_latex_files_sections_environments_and_commands_fold() {
        let source = "\\documentclass{article}\n\
            \\newcommand{\\norm}[1]{%\n  \\lVert #1 \\rVert\n}\n\
            \\begin{document}\nBefore any.\n\nMore.\n\
            \\section{One}\nText.\n\n\\begin{itemize}\n\\item a\n\\end{itemize}\n\n\
            \\section{Two}\nIt holds:\n\
            \\begin{theorem}[Main]\nTrue.\n\\end{theorem}\n\
            \\begin{proof}\nAs said.\nAll.\n\\end{proof}\n\
            \\begin{definition}\nA thing.\nOf two lines.\n\\end{definition}\n\
            \\end{document}\n";
        let (all, bodies) = of(source, Lang::Latex);
        assert_eq!(
            all,
            [
                "\\newcommand{\\norm}[1]{% …   \\lVert #1 \\rVert",
                "\\section{One} … \\end{itemize}",
                "\\begin{itemize} … \\item a",
                "\\section{Two} … \\end{definition}",
                "\\begin{theorem}[Main] … True.",
                "\\begin{proof} … All.",
                "\\begin{definition} … Of two lines.",
            ]
        );
        assert_eq!(
            bodies,
            [
                "\\newcommand{\\norm}[1]{% …   \\lVert #1 \\rVert",
                "\\section{One} … \\end{itemize}",
                "\\begin{proof} … All.",
            ]
        );
    }

    #[test]
    fn a_typst_files_headings_and_blocks_fold() {
        let source = "#let f(x) = {\n  x\n}\n\
            = One\nText.\n\nMore.\n\n\
            = Two\n== Inner\nText.\n\
            #theorem[\nTrue.\n] <main>\n\
            #proof[\nAs said.\n]\n\
            #example[One line.]\n";
        let (all, bodies) = of(source, Lang::Typst);
        assert_eq!(
            all,
            [
                "#let f(x) = { …   x",
                "= One … More.",
                "= Two … #example[One line.]",
                "== Inner … #example[One line.]",
                "#theorem[ … True.",
                "#proof[ … As said.",
            ]
        );
        assert_eq!(
            bodies,
            ["#let f(x) = { …   x", "= One … More.", "#proof[ … As said."]
        );
    }

    #[test]
    fn a_list_of_works_folds_by_its_works() {
        let source =
            "@book{a,\ntitle = {A},\nyear = 1984,\n}\n@misc{b}\n@book{c,\n  title = {C}}\n";
        let (all, bodies) = of(source, Lang::Bibtex);
        assert_eq!(
            all,
            ["@book{a, … year = 1984,", "@book{c, …   title = {C}}"]
        );
        assert_eq!(bodies, [""; 0]);
    }

    /// A program's folds are its indented blocks, which are not looked for
    /// here.
    #[test]
    fn code_has_none_here() {
        assert_eq!(
            folds("fn main() {\n    1;\n}\n", Lang::Rust),
            Folds::default()
        );
    }
}
