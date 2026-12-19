//! What LaTeX and BibTeX files are read as.

use super::read::{Piece, Reading};
use super::*;

/// Where Run's mark stands in the margin, and what a chapter says it is a
/// part of.
#[test]
fn a_document_begins_at_its_class() {
    let begun = "\\begin{document}\n\\end{document}\n";
    let own = "% \\documentclass{old}\n\\RequirePackage{x}\n\\documentclass[11pt]{article}\n";
    assert_eq!(class_line(&format!("{own}{begun}")), Some(3));
    assert_eq!(
        class_line(&format!("\\documentstyle[12pt]{{article}}\n{begun}")),
        Some(1)
    );
    // The settings of one, in a file of their own.
    assert_eq!(class_line(own), None);
    let shown = "\\section{One}\n\\begin{verbatim}\n\\documentclass{article}\n\\end{verbatim}\n";
    assert_eq!(class_line(shown), None);
    assert_eq!(class_line("\\section{One}\n"), None);
    // A book on LaTeX prints one as it is written, and begins with none.
    let printed =
        format!("\\chapter{{Basics}}\n\\begin{{example}}\n{own}{begun}\\end{{example}}\n");
    assert_eq!(class_line(&printed), None);
    assert!(
        !document(&printed)
            .imports
            .iter()
            .any(|i| i.module.starts_with(CLASS))
    );
    let written =
        format!("\\begin{{filecontents*}}{{x.bib}}\n\\end{{filecontents*}}\n{own}{begun}");
    assert_eq!(class_line(&written), Some(5));

    let said = |source| root_said(source);
    assert_eq!(
        said("% !TEX root = ../main.tex\n\\section{One}"),
        Some("../main.tex")
    );
    assert_eq!(said("%!TeX root=main.tex"), Some("main.tex"));
    assert_eq!(
        said("\n%% !TEX  Root  =  my thesis.tex  \n"),
        Some("my thesis.tex")
    );
    assert_eq!(said("% !TEX program = xelatex\n% !TEX root =\n"), None);
    assert_eq!(said("\\section{One}"), None);
}
use crate::passages::{Document, Names};

/// The outline of `source`, one passage a line: its kind, its name and the
/// lines it spans.
fn outline(source: &str) -> Vec<String> {
    let document = document(source);
    document
        .located(source)
        .iter()
        .map(|l| {
            format!(
                "{} {} {}-{}",
                l.symbol.kind, l.symbol.name, l.symbol.line, l.symbol.end_line
            )
        })
        .collect()
}

/// Reads every file of the folder `LATEX_DIR` names and prints how many
/// passages of each kind there are, how long each file took, and — with
/// `LATEX_SHOW`, a part of a path — the whole outline of those files.
#[test]
#[ignore = "reads the folder LATEX_DIR names"]
fn sweep() {
    let Ok(dir) = std::env::var("LATEX_DIR") else {
        return;
    };
    let show = std::env::var("LATEX_SHOW").unwrap_or_default();
    let mut kinds: std::collections::BTreeMap<String, usize> = Default::default();
    let mut slowest: Vec<(u128, usize, String)> = Vec::new();
    let mut stack = vec![std::path::PathBuf::from(dir)];
    let (mut files, mut labels, mut references, mut imports) = (0, 0, 0, 0);
    let mut given: std::collections::HashSet<(Names, String)> = Default::default();
    let mut wanted: std::collections::BTreeMap<(Names, String), String> = Default::default();
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let Some(lang) = crate::highlight::detect(&path) else {
                continue;
            };
            let Some(lang) = crate::highlight::Lang::from_key(lang).filter(|l| l.is_document())
            else {
                continue;
            };
            let Ok(source) = std::fs::read_to_string(&path) else {
                continue;
            };
            files += 1;
            let start = std::time::Instant::now();
            let tree = crate::highlight::parse(&source, lang).unwrap();
            let read: Document = crate::passages::read(&source, &tree, lang);
            let located = read.located(&source);
            let calls = read.calls(&source);
            let lines = crate::highlight::highlight_lines(&source, Some(lang.key()));
            let took = start.elapsed().as_micros();
            let drawn: usize = lines.len();
            assert!(
                drawn.abs_diff(source.lines().count()) <= 1,
                "{}: {} lines drawn of {}",
                path.display(),
                drawn,
                source.lines().count()
            );
            slowest.push((took, source.len(), path.display().to_string()));
            labels += read.labels.len();
            references += read.references.len();
            given.extend(read.labels.iter().map(|l| (Names::Label, l.name.clone())));
            for p in read.passages.iter().filter(|p| p.kind == "reference") {
                given.insert((Names::Work, p.name.clone()));
            }
            for r in read.references.iter().filter(|r| r.names != Names::Command) {
                let line = source[..r.at].matches('\n').count() + 1;
                let at = format!("{}:{line}", path.display());
                wanted.entry((r.names, r.name.clone())).or_insert(at);
            }
            imports += read.imports.len();
            for l in &located {
                *kinds.entry(l.symbol.kind.clone()).or_default() += 1;
            }
            if !show.is_empty() && path.display().to_string().contains(&show) {
                println!("== {}", path.display());
                for l in &located {
                    println!(
                        "  {:5}-{:<5} {:11} {}",
                        l.symbol.line, l.symbol.end_line, l.symbol.kind, l.symbol.name
                    );
                }
                for (label, line, name) in read.labelled(&source) {
                    println!("    label {label} -> {name} ({line})");
                }
                for import in &read.imports {
                    println!("    import {} ({})", import.module, import.line);
                }
                for call in &calls {
                    println!(
                        "    {}: {} -> {} {:?}",
                        call.line,
                        call.caller.as_deref().unwrap_or("-"),
                        call.callee,
                        call.qualifier
                    );
                }
            }
        }
    }
    slowest.sort_unstable_by(|a, b| b.cmp(a));
    println!("{files} files, {labels} labels, {references} references, {imports} imports");
    println!("{kinds:#?}");
    let known = |(names, name): &(Names, String)| {
        given.contains(&(*names, name.clone()))
            || (*names == Names::Label && given.contains(&(Names::Work, name.clone())))
    };
    let lost: Vec<_> = wanted.iter().filter(|(of, _)| !known(of)).collect();
    println!(
        "{} names referred to, {} of them given nowhere",
        wanted.len(),
        lost.len()
    );
    for ((names, name), at) in lost.iter().take(60) {
        println!("  lost {names:?} {name} {at}");
    }
    for (took, len, path) in slowest.iter().take(8) {
        println!("{took:8} us {len:8} bytes {path}");
    }
}

/// The files a document takes in, through a command it makes for it too,
/// each at the line it is asked for.
#[test]
fn files_are_taken_in_by_a_files_own_command() {
    let source = r"\documentclass{book}
\newcommand{\chap}[1]{\cleardoublepage\input{chapters/#1}}
\newcommand{\note}[1]{\textit{#1}}
\begin{document}
\input{preface}
\chap{intro}
Some words, \note{words}.
\chap{proofs} \include{end}
\end{document}
";
    let imports = super::outline::document(source).imports;
    let read: Vec<(&str, usize)> = imports
        .iter()
        .map(|i| (i.module.as_str(), i.line))
        .collect();
    let files = [
        ("class:book", 1),
        ("preface", 5),
        ("chapters/intro", 6),
        ("chapters/proofs", 8),
        ("end", 8),
    ];
    let mut read = read;
    read.sort_by_key(|(module, line)| (*line, *module));
    assert_eq!(read, files);
}

#[test]
fn a_paper_is_its_sections_and_statements() {
    let source = r"\documentclass{article}
\newtheorem{thm}{Theorem}
\newcommand{\norm}[1]{\lVert #1 \rVert}
\begin{document}
\section{On the $L^2$ norm}\label{sec:norm}
Text.
\begin{thm}[Euclid]\label{thm:primes}
There are infinitely many primes.
\end{thm}
\begin{proof}
By \cref{lem:next}.
\end{proof}
\begin{lemma}\label{lem:next}
After each prime comes another.
\end{lemma}
\subsection{Consequences}
\begin{corollary}
Every number has a prime above it.
\end{corollary}
\section*{Acknowledgements}
Thanks.
\end{document}
";
    assert_eq!(
        outline(source),
        [
            "environment thm 2-2",
            "macro \\norm 3-3",
            "heading On the L² norm 5-19",
            "theorem Euclid 7-12",
            "theorem lem:next 13-15",
            "heading Consequences 16-19",
            "theorem Every number has a prime above it. 17-19",
            "heading Acknowledgements 20-21",
        ]
    );
    let read = document(source);
    let calls: Vec<(String, String)> = read
        .calls(source)
        .into_iter()
        .filter(|c| c.qualifier.is_none())
        .map(|c| (c.caller.unwrap(), c.callee))
        .collect();
    assert_eq!(calls, [("Euclid".to_string(), "lem:next".to_string())]);
    assert!(read.references.iter().all(|r| r.names != Names::Work));
}

#[test]
fn a_bracket_in_a_comment_and_a_dollar_alone_change_nothing() {
    let source = "It costs \\$5, % a $ and a {\nand $x$.\n\nA stray $ here.\n\n\\section{Next}\n";
    let reading = Reading::new(source);
    assert_eq!(reading.formulas.len(), 1);
    assert!(reading.tokens.iter().any(|t| t.piece == Piece::Comment));
    assert_eq!(outline(source), ["heading Next 6-6"]);
}

/// A section's text in a file of its own is a passage called by its first
/// words: what it refers to is then somebody's.
#[test]
fn a_text_with_no_section_is_called_by_its_first_words() {
    let source = r"% !TEX root = main.tex
\label{sec:intro}
Deep networks have changed how we read \emph{images} and speech, as
\cite{lecun15} shows, and we ask why they generalise so well at all.

\begin{theorem}\label{thm:one}
All is well.
\end{theorem}
";
    assert_eq!(
        outline(source),
        [
            "heading Deep networks have changed how we read images… 2-8",
            "theorem thm:one 6-8",
        ]
    );
    let calls = document(source).calls(source);
    assert!(calls.iter().any(|c| c.callee == "lecun15"), "{calls:?}");
    // A file of settings, a picture and a main file's opening hold none.
    for source in [
        r"\newcommand{\a}{some words that a command of the project stands for here and now}",
        r"\tikzstyle{start} = [rectangle, rounded corners, minimum width of three, text centered, draw]",
        r"\documentclass{article} \title{A long title for a paper about many things in one line}",
        "\\documentclass{a}\\begin{document}\\maketitle\\input{intro}\\end{document}",
    ] {
        assert!(
            !outline(source).iter().any(|l| l.starts_with("heading")),
            "{source}"
        );
    }
}

/// A list of works: each by its key, with what is said of it — the names a
/// `@string` gives put in, one whose brace was left out ending where the
/// next begins.
#[test]
fn a_list_of_works_is_read_by_its_keys() {
    let source = r#"@string{ann = "Ann. of Math."}
@comment{ @article{not, title = {A comment}} }
@Article{knuth84,
  author  = {Knuth, Donald E. and Ada Lovelace and others},
  title   = "The {\TeX} book, and {$n$} others",
  journal = ann,
  year    = 1984,
  doi     = {10.1000/182},
}
@book(euclid,
  title = {Elements}, date = {1956-01-31})
@misc{open, title = {No end
@misc{last, title = {The last}, url = {https://example.com/a_b}}
"#;
    let works: Vec<_> = entries(source)
        .into_iter()
        .map(|e| {
            (
                e.key,
                e.title,
                e.authors.join(" | "),
                e.venue,
                e.year,
                e.line,
            )
        })
        .collect();
    let work = |key: &str, title: &str, authors: &str, venue: &str, year: &str, line: usize| {
        let of = [key, title, authors, venue, year].map(str::to_string);
        let [key, title, authors, venue, year] = of;
        (key, title, authors, venue, year, line)
    };
    assert_eq!(
        works,
        [
            work(
                "knuth84",
                "The TeX book, and n others",
                "Donald E. Knuth | Ada Lovelace | others",
                "Ann. of Math.",
                "1984",
                3
            ),
            work("euclid", "Elements", "", "", "1956", 10),
            work("open", "No end", "", "", "", 12),
            work("last", "The last", "", "", "", 13),
        ]
    );
    let read = bibliography(source);
    let names: Vec<_> = read
        .passages
        .iter()
        .map(|p| (p.kind, p.name.as_str()))
        .collect();
    let work = crate::passages::kind::WORK;
    assert_eq!(
        names,
        [
            (work, "knuth84"),
            (work, "euclid"),
            (work, "open"),
            (work, "last")
        ]
    );
}

/// A project's own command for a section makes one, by the argument that
/// reads as its title; `\part`s hold their chapters.
#[test]
fn a_projects_own_sections_are_sections() {
    let source = r"\newcommand{\olchapter}[3]{\chapter{#3}\label{#1:#2}}
\olpart{fol}{First-order Logic}
\olchapter{fol}{com}{Completeness}
\olsection{Introduction}
Words.
\olsection{Outline}
Words.
\olpart{mod}{Model Theory}
";
    assert_eq!(
        outline(source),
        [
            "macro \\olchapter 1-1",
            "heading First-order Logic 2-7",
            "heading Completeness 3-7",
            "heading Introduction 4-5",
            "heading Outline 6-7",
            "heading Model Theory 8-8",
        ]
    );
}

/// A statement's title and label, where its options give them.
#[test]
fn a_statements_options_name_it() {
    let source = r"\begin{theorem}[name={A bound, for $n$}, label=thm:bound]
All is small.
\end{theorem}
\begin{tcolorbox}[colback=red, title={Definition: A norm}]
Words.
\end{tcolorbox}
By \ref{thm:bound}.
";
    let passages = outline(source);
    assert_eq!(passages[0], "theorem A bound, for n 1-3", "{passages:?}");
    let labels: Vec<_> = document(source)
        .labels
        .into_iter()
        .map(|l| l.name)
        .collect();
    assert_eq!(labels, ["thm:bound"]);
}

/// What stands after the document's end is no part of it, and an end that
/// is printed is none.
#[test]
fn a_document_ends_at_its_own_end() {
    let source = r"\documentclass{article}
\begin{document}
\section{One}
\begin{verbatim}
\end{document}
\section{Printed}
\end{verbatim}
\section{Two}
\end{document}
\section{After}
";
    assert_eq!(outline(source), ["heading One 3-7", "heading Two 8-8"]);
}

/// Each part of a file in its colour: commands by what they do, a formula,
/// the words in it, what is put aside, and a listing in its own language's.
#[test]
fn a_file_is_shaded_by_what_its_parts_are() {
    use crate::highlight::style_id;
    let source = r"% A note
\section{On \emph{norms}}
We write $x + \text{if odd}$, as \cite{knuth84}.
\newcommand{\norm}[1]{|#1|}
\begin{lstlisting}[language=Python]
def area(r): return r
\end{lstlisting}
\iffalse
put aside
\fi
";
    let shades = shade::shade(source);
    let style = |text: &str| {
        let at = source
            .find(text)
            .unwrap_or_else(|| panic!("{text} is not there"));
        let styles = &shades.styles[at..at + text.len()];
        assert!(styles.iter().all(|s| *s == styles[0]), "{text}: {styles:?}");
        styles[0]
    };
    let named = |name: &str| style_id(name).unwrap_or_else(|| panic!("no style {name}"));
    assert_eq!(style("% A note"), named("comment"));
    assert_eq!(style("put aside"), named("comment"));
    assert_eq!(style("We write "), shade::PLAIN);
    assert_eq!(style("x + "), named("constant"));
    assert_eq!(style("if odd"), shade::PLAIN);
    assert_eq!(style("\\norm"), named("function.definition"));
    assert_ne!(style("knuth84"), shade::PLAIN);
    let (code, lang) = &shades.code[0];
    assert_eq!(*lang, crate::highlight::Lang::Python);
    assert!(
        source[code.clone()].contains("def area"),
        "{}",
        &source[code.clone()]
    );
}

/// Works cited beside a title are no part of it, whichever command cites them;
/// one that is a part of the sentence is told as far as its key tells it.
#[test]
fn a_title_says_the_works_that_are_a_part_of_it() {
    let said = |text: &str| super::plain_text(text);
    assert_eq!(
        said(r"Meshes \smartcite[see][p. 3]{a,b} of light"),
        "Meshes of light"
    );
    assert_eq!(said(r"In \citeyear{Cantor1878}, Cantor"), "In 1878, Cantor");
    assert_eq!(
        said(r"\citeauthor*{zermelo_sets_1908}'s axiom, after \textcite{Cantor1878}"),
        "Zermelo's axiom, after Cantor 1878"
    );
    assert_eq!(
        said(r"By \citet[p. 3]{HoTT} and \cref{thm:main}"),
        "By HoTT and thm:main"
    );
}
