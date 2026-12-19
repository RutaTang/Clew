use super::*;
use crate::passages::page::{Alone, Entry, Place, Tex};

/// A paper's project, as far as these tests ask of one.
struct Paper;

impl Around for Paper {
    fn label(&self, label: &str) -> Option<Leads> {
        let (words, what) = match label {
            "thm:main" => ("Main bound", kind::THEOREM),
            "sec:setup" => ("Setup", kind::HEADING),
            "fig:arch" => ("arch", kind::FIGURE),
            // (The project has them by one name each, as it has its labels.)
            "knuth84" => ("knuth84", kind::WORK),
            _ => return None,
        };
        Some(Leads {
            words: words.to_string(),
            url: format!("clew:{label}"),
            what: Some(what),
        })
    }

    fn work(&self, key: &str) -> Option<Leads> {
        let (words, line) = match key {
            "bredon" => ("Bredon 1993", 3),
            "knuth84" => ("Knuth 1984", 9),
            _ => return None,
        };
        Some(Leads {
            words: words.to_string(),
            url: format!("clew:refs.bib:{line}"),
            what: None,
        })
    }

    fn entry(&self, key: &str) -> Option<Entry> {
        Some(Entry {
            words: format!("Glen Bredon. *{key}*. 1993."),
            place: Place {
                file: Some("refs.bib".into()),
                line: 3,
            },
        })
    }

    fn file(&self, module: &str, _from: Option<&str>) -> Option<Taken> {
        (module == "include:intro.typ").then(|| Taken::Text {
            text: "= Intro\nTaken in. #image(\"its.png\")".to_string(),
            file: "intro.typ".into(),
        })
    }

    fn picture(&self, name: &str, from: Option<&str>) -> Option<String> {
        let folder = from.map_or(String::new(), |file| format!("{file}/"));
        Some(format!("{folder}{name}"))
    }
}

fn written(tex: &Tex) -> String {
    match tex.inline {
        true => format!("${}$", tex.tex),
        false => format!("$${}$$", tex.tex),
    }
}

/// `source` as a page, its formulas between dollars.
fn paged(source: &str) -> String {
    let commands = Commands::of([source]);
    page(source, &commands, &Paper, Much::All).with(written)
}

#[test]
fn a_paper_is_read_as_one() {
    let source = r##"
#import "lib.typ": paper
#show: paper.with(
  title: [On _norms_],
  authors: ((name: "A. Author", affiliation: "Nowhere"), (name: "B. Author")),
  abstract: [We bound $norm(x)$.],
)
= Setup <sec:setup>
Let $x in RR$ --- a "point" it's. By @thm:main and @bredon[p. 3], so.
See @fig:arch, @sec:none and #link("https://example.org/a_b")[this].

#include "intro.typ"
A note#footnote[Of _it_.].
#bibliography("refs.bib")
"##;
    assert_eq!(
        paged(source),
        r#"<div align="center">

# On *norms*

A. Author, B. Author

</div>

### Abstract

We bound $\|x\|$.

## Setup

Let $x\in \mathbb{R}$ — a “point” it’s. By Theorem [Main bound](<clew:thm:main>) and &#91;[Bredon 1993](<clew:refs.bib:3>), p. 3&#93;, so. See Figure [arch](<clew:fig:arch>), Section none and [this](<https://example.org/a_b>).

## Intro

Taken in. ![](<intro.typ/its.png>)

A note¹.

## References

Glen Bredon. *bredon*. 1993.

***

1. Of *it*."#
    );
}

#[test]
fn a_statement_is_headed_by_its_name() {
    let source = r##"
#let theorem = thmbox("theorem", "Theorem")
#theorem("Main bound")[
  For all $x$,
  $ x^2 >= 0. $
] <thm:main>
#proof[Clear.]
#lemma[Small.]
#definition(title: [Norm])[A size.]
"##;
    assert_eq!(
        paged(source),
        "**Theorem (Main bound).** For all $x$,\n\n$$x^{2}\\ge 0.$$\n\n*Proof.* Clear. □\n\n\
         **Lemma.** Small.\n\n**Definition (Norm).** A size."
    );
    // A function of the project's own that says only by its name what it is.
    let heads = [
        ("thm", "Theorem"),
        ("my-lemma", "Lemma"),
        ("udefinition", "Definition"),
        ("remark2", "Remark"),
        ("propn", "Proposition"),
        ("warning", "Warning"),
    ];
    for (name, word) in heads {
        let source = format!("#{name}[A size.]");
        assert_eq!(paged(&source), format!("**{word}.** A size."), "{name}");
    }
}

#[test]
fn lists_hold_their_items() {
    let source =
        "- One, in two\n  lines\n- Two\n  + a\n  + b\n\n/ Norm: a size\n\n3. c\n4. d\nafter";
    assert_eq!(
        paged(source),
        "- One, in two lines\n- Two\n\n  1. a\n  2. b\n- **Norm** a size\n\n3. c\n4. d\n\nafter"
    );
}

#[test]
fn a_table_and_a_figure_are_shown() {
    let source = r##"
#figure(
  table(
    columns: (1fr, auto, 2fr),
    align: (left, center, right),
    table.header[Name][Time][],
    [A], [$t$], table.cell[3],
    table.hline(),
    table.cell(colspan: 2)[B], [4],
  ),
  caption: [What each *took*.],
) <tab:t>
#figure(image("a/arch.png", width: 80%), caption: [The parts.])
#align(center)[*Middle*]
"##;
    assert_eq!(
        paged(source),
        r#"<div align="center">

| Name | Time |  |
| --- | :-: | --: |
| A | $t$ | 3 |
| B |  | 4 |

**Table.** What each **took**.

</div>

<div align="center">

![](<a/arch.png>)

**Figure.** The parts.

</div>

<div align="center">

**Middle**

</div>"#
    );
}

#[test]
fn words_are_set_as_they_are_meant() {
    assert_eq!(
        paged(r"*bold _both_* _it_ `a_b` \#1 a~b... one \ two"),
        "**bold *both*\u{200B}** *it* `a_b` \\#1 a b… one\\\ntwo"
    );
    assert_eq!(paged("```py\nx = 1\n```"), "```py\nx = 1\n```");
    assert_eq!(
        paged("#text(red, weight: \"bold\")[so] #h(1em) #super[2] #emph[e]"),
        "**so** ² *e*"
    );
    assert_eq!(
        paged("#quote(block: true, attribution: [Me])[So.]"),
        "> So.\n>\n> — Me"
    );
    assert_eq!(
        paged("#for x in (1, 2) [#x] #unknown(1)[said] on"),
        "said on"
    );
    assert_eq!(paged("中文\n接着"), "中文接着");
}

#[test]
fn what_the_project_defines_is_in_its_place() {
    let source = r##"
#let who = [A. _Author_]
#let ours(x) = [*#x*!]
#let note(body) = block(fill: red)[*Note.* #body]
#let vv(x) = $bold(#x)$
By #who: #ours[so], $vv(a)$.

#note[Mind it.]
"##;
    assert_eq!(
        paged(source),
        "By A. *Author*: **so**\\!, $\\boldsymbol{a}$.\n\n**Note.** Mind it."
    );
}

#[test]
fn a_table_by_another_name_is_one() {
    let table = "| a | b |\n| --- | --- |\n| 1 | 2 |\n\n**Table.** C";
    let held = format!("<div align=\"center\">\n\n{table}\n\n</div>");
    assert_eq!(
        paged("#tabx(columns: 2, caption: [C], [a], [b], [1], [2])"),
        held
    );
    let ours =
        "#let tab(..args, caption: none) = figure(table(stroke: none, ..args), caption: caption)";
    assert_eq!(
        paged(&format!(
            "{ours}\n#tab(columns: 2, caption: [C], [a], [b], [1], [2])"
        )),
        held
    );
}

#[test]
fn quotes_are_set_as_the_language_sets_them() {
    assert_eq!(
        paged("使用\"第X章\"格式 'a \"b\" c' 5' it's"),
        "使用“第X章”格式 ‘a “b” c’ 5′ it’s"
    );
    assert_eq!(
        paged("#set text(lang: \"de\")\n\"So\" #emoji.star #(1 + 2)"),
        "„So“ ⭐ `1 + 2`"
    );
}

#[test]
fn a_title_is_found_however_it_is_given() {
    let source = "#let conf(title: none, doc) = { doc }\n\
                  #show: doc => conf(title: [On it], authors: (\"A\", \"B\"), doc)\nSo.";
    assert_eq!(
        paged(source),
        "<div align=\"center\">\n\n# On it\n\nA, B\n\n</div>\n\nSo."
    );
    assert_eq!(
        paged("#set document(title: [Deep])\n#title()\nSo."),
        "# Deep\n\nSo."
    );
}

/// A figure that a function of the document's own makes, or a package's, is
/// told by its caption; and what its label says it is, where nothing else
/// does.
#[test]
fn a_figure_by_another_name_is_one() {
    assert_eq!(
        paged("#subfigure(kind: image, caption: [The parts.])[#image(\"a/arch.png\")]"),
        "<div align=\"center\">\n\n![](<a/arch.png>)\n\n**Figure.** The parts.\n\n</div>"
    );
    assert_eq!(
        paged("See @fig-parts and @tab:t."),
        "See Figure parts and Table t."
    );
    // Pictures side by side, in a table: a figure, as it says it is.
    let held = |of: &str| format!("#figure({of}table(columns: 1, [a], [b]), caption: [C])");
    let shown = |word: &str| {
        let table = "| a |\n| --- |\n| b |";
        format!("<div align=\"center\">\n\n{table}\n\n**{word}.** C\n\n</div>")
    };
    assert_eq!(paged(&held("kind: image, ")), shown("Figure"));
    assert_eq!(paged(&held("")), shown("Table"));
}

/// A word of a glossary is written with what the text adds to it, a work as
/// it is cited, whichever way it is named.
#[test]
fn a_glossarys_words_and_works_are_not_places() {
    assert_eq!(
        paged("Two @fpga[s], one @pic, @cpu:pl; #gls(\"fpga\"), #glspl(\"pic\")."),
        "Two fpgas, one pic, cpus; fpga, pics."
    );
    assert_eq!(
        paged("See @knuth84 and @knuth84[p. 3]."),
        "See &#91;[Knuth 1984](<clew:refs.bib:9>)&#93; and &#91;[Knuth 1984](<clew:refs.bib:9>), p. 3&#93;."
    );
    assert_eq!(paged("By @snake[Snake Lemma]."), "By Snake Lemma.");
}

#[test]
fn what_draws_is_said_by_its_name() {
    assert_eq!(
        paged("#cetz.canvas({ draw.line((0, 0), (1, 1)) })"),
        "<div align=\"center\">\n\n*CeTZ*\n\n</div>"
    );
}

#[test]
fn a_peek_ends_where_it_is_long_enough() {
    let source = "One.\n\nTwo.\n\nThree#footnote[no].\n\nFour.";
    let page = page(source, &Commands::default(), &Alone, Much::Letters(8));
    assert_eq!(page.with(written), "One.\n\nTwo.");
}

/// Not in the middle of a sentence: it stopped before the first name in the
/// paragraph it was in, with nothing to say that more follows.
#[test]
fn a_peek_ends_with_a_paragraph() {
    let source = "One is @here, and it *goes _on_ and* on.\n\n- Two\n- Three\n\nFour.";
    let page = page(source, &Commands::default(), &Alone, Much::Letters(4));
    assert_eq!(
        page.with(written),
        "One is here, and it **goes *on* and** on."
    );
}

#[test]
fn what_is_wrong_in_a_file_costs_little() {
    let said = paged("= A\nOne [two $x.\n\nThree.\n\n#theorem[so\n\n= B\nb");
    assert!(said.contains("## A"), "{said}");
    paged(&format!("{}x{}", "#[".repeat(3000), "]".repeat(3000)));
    paged("#let f(x) = [#f(x) #f(x)]\n#f[a]");
}

/// Real folders' files, each written out as a page: `TYPST_DIR`, and
/// `PAGE_SHOW` a part of the path of those to print.
#[test]
#[ignore = "reads a folder named by TYPST_DIR"]
fn pages_of_a_real_folder() {
    let Ok(dir) = std::env::var("TYPST_DIR") else {
        return;
    };
    let show = std::env::var("PAGE_SHOW").ok();
    let mut sources = Vec::new();
    let mut folders = vec![std::path::PathBuf::from(dir)];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|e| e == "typ")
                && let Ok(source) = std::fs::read_to_string(&path)
            {
                sources.push((path, source));
            }
        }
    }
    sources.sort();
    let commands = Commands::of(sources.iter().map(|(_, source)| source.as_str()));
    let (mut letters, mut formulas, mut worst) = (0, 0, (0, String::new()));
    for (path, source) in &sources {
        let begun = std::time::Instant::now();
        let page = page(source, &commands, &Alone, Much::All);
        let took = begun.elapsed().as_millis();
        if took > worst.0 {
            worst = (took, path.display().to_string());
        }
        formulas += page.formulas().len();
        let text = page.with(written);
        letters += text.chars().count();
        if let Some(show) = &show
            && path.display().to_string().contains(show.as_str())
        {
            println!("==== {}\n{text}\n", path.display());
        }
    }
    println!(
        "{} files, {letters} letters, {formulas} formulas, the longest {worst:?}",
        sources.len()
    );
}

/// Where each block of the page is written: its first word, its file where
/// that is another, and its line.
fn places(page: &Page) -> Vec<String> {
    let (text, places) = page.laid(written);
    let said = |(at, place): &(usize, Place)| {
        let block = text[*at..].split("\n\n").next().unwrap_or_default();
        let words = block
            .split_whitespace()
            .take(2)
            .collect::<Vec<_>>()
            .join(" ");
        let file = place
            .file
            .as_deref()
            .map_or(String::new(), |file| format!("{file}:"));
        format!("{words} @{file}{}", place.line)
    };
    places.iter().map(said).collect()
}

#[test]
fn each_block_says_where_it_is_written() {
    let source = r#"#import "lib.typ": *
#let note(body) = [*Note.* #body]

First words,
of two lines.

Second.
= One
#theorem(title: "Main")[
  Let $x$ be.

  $ x $
] <thm:x>

#note[
  Of its own.
]
#figure(
  image("arch.png"),
  caption: [What it does.],
)
- a
- b
Then @bredon.
#include "intro.typ"
After it.

#bibliography("refs.bib")
"#;
    let page = page(source, &Commands::of([source]), &Paper, Much::All);
    assert_eq!(
        places(&page),
        [
            "First words, @4",
            "Second. @7",
            "## One @8",
            "**Theorem (Main).** @9",
            "$$x$$ @12",
            "**Note.** Of @15",
            "![](<arch.png>) @18",
            "**Figure.** What @18",
            "- a @22",
            "Then &#91;[Bredon @24",
            "## Intro @25",
            "## Intro @intro.typ:1",
            "Taken in. @intro.typ:2",
            "After it. @26",
            "## References @28",
            "Glen Bredon. @refs.bib:3",
        ],
        "{}",
        page.with(written)
    );
}
