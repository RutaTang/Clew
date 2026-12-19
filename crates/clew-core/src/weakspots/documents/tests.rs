//! What a project's documents say of themselves: what is undefined, what is
//! twice, what is long — and, as much, what is none of these.

use super::*;
use crate::weakspots::Reason;

/// The spots of a project of these files, each `rel name: reasons`.
fn spots_of(files: &[(&str, &str)]) -> Vec<String> {
    said(files, true)
}

fn said(files: &[(&str, &str)], whole: bool) -> Vec<String> {
    let files: Vec<(String, String, &'static str)> = files
        .iter()
        .map(|(rel, text)| {
            let lang = highlight::detect(Path::new(rel)).expect("a document's extension");
            (rel.to_string(), text.to_string(), lang)
        })
        .collect();
    let said = |reason: &Reason| match *reason {
        Reason::Risky(risk, n) => format!("{n} {risk:?}"),
        Reason::Marked(n) => format!("{n} notes"),
        Reason::Long(n) => format!("{n} lines"),
        other => format!("{other:?}"),
    };
    document_spots(&files, whole)
        .iter()
        .map(|spot| {
            let reasons: Vec<String> = spot.reasons.iter().map(said).collect();
            format!(
                "{}:{} {:?} {}",
                spot.rel,
                spot.line,
                spot.name,
                reasons.join(", ")
            )
        })
        .collect()
}

const PAPER: &str = "\\documentclass{article}\n\\begin{document}\n\
    \\section{Intro}\\label{sec:intro}\nSee \\ref{sec:end}, \\cite{knuth} and \\cref{sec:end,fig:gone}.\n\
    \\section{End}\\label{sec:end}\nBack to \\ref{sec:intro}; \\citep[p.~3]{lamport, nobody}.\n\
    \\bibliography{refs}\n\\end{document}\n";
const WORKS: &str = "@book{knuth, title={TeX}}\n@book{Lamport, title={LaTeX}}\n";

/// A reference to a label nothing has, and a citation no list has, each in
/// the section it stands in. BibTeX compares a key with no regard to case.
#[test]
fn what_a_paper_refers_to_and_nothing_is() {
    assert_eq!(
        spots_of(&[("main.tex", PAPER), ("refs.bib", WORKS)]),
        [
            "main.tex:4 \"Intro\" 1 UndefinedReference",
            "main.tex:6 \"End\" 1 UndefinedCitation",
        ]
    );
}

/// Nothing is said to be undefined where what would define it is not read:
/// files left out, a list of works kept elsewhere, a file a script writes.
#[test]
fn what_may_be_defined_elsewhere_is_left_alone() {
    assert_eq!(
        said(&[("main.tex", PAPER), ("refs.bib", WORKS)], false),
        [""; 0]
    );
    let only_a_label = ["main.tex:4 \"Intro\" 1 UndefinedReference"];
    assert_eq!(spots_of(&[("main.tex", PAPER)]), only_a_label);
    let empty = [("main.tex", PAPER), ("refs.bib", "% Kept in Zotero.\n")];
    assert_eq!(spots_of(&empty), only_a_label);
    let input = PAPER.replace("See ", "\\input{tables/made} See ");
    assert_eq!(
        spots_of(&[("main.tex", &input), ("refs.bib", WORKS)]),
        ["main.tex:6 \"End\" 1 UndefinedCitation"]
    );
    let run = PAPER.replace("See ", "\\input{\\jobname-numbers} See ");
    assert_eq!(
        spots_of(&[("main.tex", &run), ("refs.bib", WORKS)]),
        ["main.tex:6 \"End\" 1 UndefinedCitation"]
    );
    // A chapter is of the book that takes it in, and so are its works.
    let book = "\\documentclass{book}\n\\begin{document}\n\\input{one}\n\
                \\printbibliography\n\\end{document}\n";
    let one = "\\chapter{One}\nAs \\textcite{someone} says in \\ref{ch:two}.\n";
    assert_eq!(
        spots_of(&[("main.tex", book), ("one.tex", one)]),
        ["one.tex:2 \"One\" 1 UndefinedReference"]
    );
}

/// The labels that a project's own commands, its boxes and its listings
/// make, and the pages a package counts.
#[test]
fn labels_made_by_commands_are_labels() {
    let main = "\\documentclass{article}\n\
        \\newcommand{\\sect}[2]{\\section{#1}\\label{sec:#2}}\n\
        \\newtcbtheorem{box}{Theorem}{}{thm}\n\
        \\begin{document}\n\\sect{Intro}{intro}\n\
        \\begin{box}{Main}{main}\nTrue.\n\\end{box}\n\
        \\begin{lstlisting}[caption=A loop, label=lst:loop]\nfor\n\\end{lstlisting}\n\
        \\ref{sec:intro}, \\ref{thm:main}, \\ref{lst:loop}, \\pageref{LastPage}, \\ref{no}.\n\
        \\end{document}\n";
    let found = spots_of(&[("main.tex", main)]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].ends_with("1 UndefinedReference"), "{found:?}");
}

/// What a project's own command is given is not always a label's name, and
/// a name a definition takes as it is used is none.
#[test]
fn a_command_of_the_projects_own_is_not_taken_at_its_word() {
    let main = "\\documentclass{article}\n\
        \\newcommand{\\figref}[1]{Figure~\\ref{fig:#1}}\n\
        \\newcommand{\\see}[1]{\\cite{#1}}\n\
        \\begin{document}\n\\section{Intro}\n\\figref{plot} \\see{knuth}\n\
        \\begin{figure}\\caption{A plot}\\label{fig:plot}\\end{figure}\n\
        \\bibliography{refs}\n\\end{document}\n";
    assert_eq!(
        spots_of(&[("main.tex", main), ("refs.bib", WORKS)]),
        [""; 0]
    );
}

/// A label given twice is so in one document: two papers of a folder each
/// have their `sec:intro`, and a file that is in one of two branches has
/// the other's.
#[test]
fn a_label_twice_in_one_document() {
    let paper = |text: &str| {
        format!(
            "\\documentclass{{article}}\n\\begin{{document}}\n\\section{{Intro}}\n{text}\n\
             \\end{{document}}\n"
        )
    };
    let twice = paper("\\label{a} one\n\n\\label{b} two\n\n\\label{a} three");
    let other = paper("\\label{a}");
    assert_eq!(
        spots_of(&[("one/main.tex", &twice), ("two/main.tex", &other)]),
        ["one/main.tex:8 \"Intro\" 1 DuplicateLabel"]
    );
    let branches =
        paper("\\ifdraft \\label{a} \\else \\label{a} \\fi\n\\full{\\label{b}}\\label{b}");
    assert_eq!(spots_of(&[("main.tex", &branches)]), [""; 0]);
    let parts = paper("\\ifdraft\\input{short}\\else\\input{long}\\fi\\input{end}\\label{e}");
    assert_eq!(
        spots_of(&[
            ("main.tex", &parts),
            ("short.tex", "\\section{Short}\\label{s}"),
            ("long.tex", "\\section{Long}\\label{s}"),
            ("end.tex", "\\section{End}\\label{e}"),
        ]),
        ["end.tex:1 \"End\" 1 DuplicateLabel"]
    );
}

/// A list with two works of one key, and a work said to be part of one that
/// is not there.
#[test]
fn a_list_of_works_is_looked_through_too() {
    let works = "@book{a, title={A}}\n@book{A, title={Again}}\n\
        @inproceedings{b, crossref={proc}}\n@proceedings{c}\n@misc{d, xdata={a, c}}\n";
    assert_eq!(
        spots_of(&[("refs.bib", works)]),
        [
            "refs.bib:2 \"A\" 1 DuplicateWork",
            "refs.bib:3 \"b\" 1 UndefinedCitation",
        ]
    );
}

/// The notes of a text: in its comments, by the commands that leave one,
/// and by the project's own made of those.
#[test]
fn notes_left_in_a_text() {
    let main = "\\documentclass{article}\n\\usepackage{todonotes}\n\
        \\newcommand{\\anna}[1]{\\todo[color=green]{#1}}\n\
        \\begin{document}\n\\section{Intro}\nText. % TODO: say more\n\\todo{A figure}\n\
        \\anna{Really?}\n\\section{End}\n100\\% done.\n\\end{document}\n";
    assert_eq!(
        spots_of(&[("main.tex", main)]),
        ["main.tex:6 \"Intro\" 3 notes"]
    );
    let typst = "= Intro\nText. // FIXME: which?\n#todo[A figure]\n= End\nDone.\n";
    assert_eq!(
        spots_of(&[("main.typ", typst)]),
        ["main.typ:2 \"Intro\" 2 notes"]
    );
}

/// A long proof is a spot where it begins, and a long section is none.
#[test]
fn a_long_proof_stands_out() {
    let lines = "One step more.\n".repeat(70);
    let main = format!(
        "\\documentclass{{article}}\n\\begin{{document}}\n\\section{{Intro}}\n{lines}\
         \\begin{{theorem}}[Main]\nTrue.\n\\end{{theorem}}\n\\begin{{proof}}\n{lines}\\end{{proof}}\n\
         \\end{{document}}\n"
    );
    let found = spots_of(&[("main.tex", &main)]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("main.tex:74 \"Main\" 7"), "{found:?}");
}

/// A Typst function is measured as any language's is: how long it is, how
/// deep it nests, the ways through it, and what stops the compiler.
#[test]
fn a_typst_function_is_code() {
    let branches = "    if a and b { 1 } else if c { 2 } else { 3 }\n".repeat(5);
    let file = format!(
        "#let f(x) = {{\n  for a in x {{\n{branches}    while b {{ if c {{ if d {{ panic(\"no\") }} }} }}\n  }}\n}}\n\
         #let calm(x) = {{\n  if x {{ 1 }}\n}}\n"
    );
    assert_eq!(
        spots_of(&[("lib.typ", &file)]),
        ["lib.typ:1 \"f\" Deep(4), Branchy(19), 1 Panic"]
    );
}

/// A publisher's class beside a paper is not the paper's author's to mend,
/// nor is what tests a package; a project that is a package is.
#[test]
fn a_class_brought_along_is_its_authors() {
    let class = "\\ProvidesClass{house}\n% TODO: hyphenation\n";
    let paper =
        "\\documentclass{house}\n\\begin{document}\n\\section{Intro} % TODO\n\\end{document}\n";
    let chapter = "\\section{One}\nText.\n";
    assert_eq!(
        spots_of(&[
            ("house.cls", class),
            ("main.tex", paper),
            ("one.tex", chapter)
        ]),
        ["main.tex:3 \"Intro\" 1 notes"]
    );
    assert_eq!(
        spots_of(&[("house.cls", class), ("tests/a.tex", paper)]).len(),
        0
    );
    assert_eq!(spots_of(&[("house.cls", class)]).len(), 1);
}

/// The spots of the folder `WEAK_DIR` names, for a look: those of each
/// document with what they say, and how long they took.
#[test]
#[ignore = "needs WEAK_DIR"]
fn spots_of_a_real_folder() {
    let Some(root) = std::env::var_os("WEAK_DIR").map(PathBuf::from) else {
        eprintln!("skipped: WEAK_DIR is not set");
        return;
    };
    let root = root.canonicalize().expect("a folder");
    let mut left = vec![root.clone()];
    let mut files = Vec::new();
    while let Some(folder) = left.pop() {
        for entry in std::fs::read_dir(folder).expect("readable").flatten() {
            let path = entry.path();
            let hidden = entry.file_name().to_string_lossy().starts_with('.');
            if path.is_dir() && !hidden {
                left.push(path);
            } else if let Some(lang) = highlight::detect(&path)
                && Lang::from_key(lang).is_some_and(|lang| lang.is_document())
            {
                let rel = crate::rel_string(path.strip_prefix(&root).expect("inside"));
                let text = std::fs::read(&path).expect("readable");
                files.push((rel, String::from_utf8_lossy(&text).into_owned(), lang));
            }
        }
    }
    files.sort();
    let begun = std::time::Instant::now();
    let spots = document_spots(&files, true);
    let took = begun.elapsed();
    let spots = super::super::rank(spots, |_| None, usize::MAX);
    for spot in &spots {
        let texts = files.iter().find(|(rel, ..)| *rel == spot.rel);
        let line = texts.and_then(|(_, text, _)| text.lines().nth(spot.line - 1));
        let line: String = line.unwrap_or_default().trim().chars().take(110).collect();
        println!(
            "{:3} {}:{} [{}] {:?} {:?}\n      {line}",
            spot.score, spot.rel, spot.line, spot.kind, spot.name, spot.reasons
        );
    }
    println!("{} spots in {} files, {took:?}", spots.len(), files.len());
}
