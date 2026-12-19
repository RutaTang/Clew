//! What Typst files are read as.

use crate::highlight::{Lang, parse};

/// The outline of `source`, one passage a line: its kind, its name and the
/// lines it spans.
fn outline(source: &str) -> Vec<String> {
    let tree = parse(source, Lang::Typst).unwrap();
    super::document(source, &tree)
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

/// What a title or a caption refers to is said in it: the word of a glossary,
/// what the text calls it, its label. Let go, "By @ast validation" was "By
/// validation", and a caption read "a hierarchy of, from the simplest".
#[test]
fn a_reference_in_a_title_is_said() {
    let said = |markup: &str| super::plain_text(markup);
    assert_eq!(
        said("The @ast, two @fpga[s] and @cpu:pl"),
        "The ast, two fpgas and cpus"
    );
    assert_eq!(
        said("From #gls(\"pic\") to #gloss(\"pic\", long: true, suffix: \"s\"), #acrpl(\"LED\")"),
        "From pic to pics, LEDs"
    );
    assert_eq!(
        said("Solution to @exer-complex-101"),
        "Solution to exer-complex-101"
    );
    assert_eq!(said("By @snake[the snake lemma]."), "By the snake lemma.");
    // A work that is cited is no part of it.
    assert_eq!(
        said("Meshes @capmany_programmable_2016, after @knuth84 @Streicher93a[p. 3]"),
        "Meshes, after"
    );
    // (Labels with numbers that are no works'.)
    assert_eq!(
        said("@fig:2019-plot, @lemma12, @mp3"),
        "fig:2019-plot, lemma12, mp3"
    );
}

#[test]
fn a_paper_is_its_headings_and_statements() {
    let source = r##"#import "lib.typ": template
#let theorem = thmbox("theorem", "Theorem")
#let norm(x) = $norm(#x)$

= On the $L^2$ norm <sec:norm>
#theorem("Euclid")[
  There are infinitely many primes.
] <thm:primes>
#proof[
  By @lem:next.
]
#lemma[
  After each prime comes another.
] <lem:next>
== Consequences
#corollary[Every number has a prime above it.]
#figure(table(columns: 2), caption: [Some _primes_.]) <tab:primes>
$ p_n < 2^(2^n) $ <eq:bound>
= Thanks
"##;
    assert_eq!(
        outline(source),
        [
            "environment theorem 2-2",
            "function norm 3-3",
            "heading On the L² norm 5-18",
            "theorem Euclid 6-11",
            "theorem lem:next 12-14",
            "heading Consequences 15-18",
            "theorem Every number has a prime above it. 16-16",
            "tabular Some primes 17-17",
            "equation eq:bound 18-18",
            "heading Thanks 19-19",
        ]
    );
}

/// A figure that a function of another name makes is told by its caption: a
/// template's own, a package's. Its label was taken for its section's.
#[test]
fn a_figure_by_another_name_is_a_passage() {
    let source = r##"
= Results
#ufigure(kind: image, caption: [The parts. Drawn.])[#image("a.png")] <fig:parts>
#booktab(columns: 2, caption: [Times], [a], [b]) <tab:times>
#codeblock(caption: [A loop], ```c for (;;);```)
#subpar.grid(figure(image("a.png")), caption: [Both], label: <fig:both>)
#example(caption: [Small])[It is.]
"##;
    assert_eq!(
        outline(source),
        [
            "heading Results 2-7",
            "figure The parts. Drawn 3-3",
            "tabular Times 4-4",
            "listing A loop 5-5",
            "figure Both 6-6",
            "sample Small 7-7",
        ]
    );
    let tree = crate::highlight::parse(source, Lang::Typst).unwrap();
    let read = super::document(source, &tree);
    let labels: Vec<&str> = read.labels.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(labels, ["fig:parts", "tab:times", "fig:both"]);
}

/// A book template's parts and chapters are headings, where they are given
/// a title and nothing else.
#[test]
fn a_books_parts_hold_its_chapters() {
    let source = "#part[Foundations]\n#include \"a.typ\"\n= Types\nText.\n\
                  #part(\"Mathematics\")\n#chapter(\"Groups\", l: \"g\")\nText.\n\
                  #part[A][B]\n#part(1)\n";
    assert_eq!(
        outline(source),
        [
            "heading Foundations 1-4",
            "heading Types 3-4",
            "heading Mathematics 5-9",
            "heading Groups 6-9",
        ]
    );
}

/// A chapter's part in a file of its own is a passage called by its first
/// words, and a library's file holds none.
#[test]
fn a_text_with_no_heading_is_called_by_its_first_words() {
    let source = "#import \"lib.typ\": *\n\nDeep networks have changed how we read *images* and speech,\nas @lecun15 shows, and we ask why they generalise so well.\n\n= Next\nMore.\n";
    assert_eq!(
        outline(source),
        [
            "heading Deep networks have changed how we read images… 3-4",
            "heading Next 6-7",
        ]
    );
    assert!(
        outline("#let a = [some words a name of the project stands for here and now]\n")
            .iter()
            .all(|l| !l.starts_with("heading"))
    );
}

/// The tree of the Typst file `DUMP_SRC` names: run by hand, to see how the
/// grammar reads something.
#[test]
#[ignore = "by hand: DUMP_SRC=x.typ"]
fn dump_typst_tree() {
    fn show(node: tree_sitter::Node, source: &str, depth: usize) {
        let text = &source[node.byte_range()];
        let text: String = text.chars().take(50).collect();
        println!("{}{} {text:?}", "  ".repeat(depth), node.kind());
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            show(child, source, depth + 1);
        }
    }
    let Ok(path) = std::env::var("DUMP_SRC") else {
        return;
    };
    let source = std::fs::read_to_string(path).unwrap();
    show(parse(&source, Lang::Typst).unwrap().root_node(), &source, 0);
}

/// A file of functions for documents to load holds no text, for all the
/// words it writes and for all the grammar makes of them.
#[test]
fn a_template_is_no_text() {
    let source = r##"#let template(title: none, body) = {
  set page(header: context {
    if counter(page).get().first() > 1 [ _#title_ and some more words in a line ]
  })
  set text(font: "Libertinus Serif", lang: "en", size: 11pt)
  align(center)[ #text(17pt, weight: "bold")[ The title of this very document, set large ] ]
  body
}

#let note(body) = block(fill: luma(240), inset: 8pt)[ *Note* #body ]
"##;
    let outline = outline(source);
    assert!(
        !outline.iter().any(|line| line.starts_with("heading")),
        "{outline:?}"
    );
    assert!(
        outline
            .iter()
            .any(|line| line.starts_with("function template")),
        "{outline:?}"
    );
}
