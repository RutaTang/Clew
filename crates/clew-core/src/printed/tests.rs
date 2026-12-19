use super::*;

/// A document of `files`, each with its text.
fn source(files: &[(&str, &str)]) -> Source {
    Source::new(files.iter().map(|(path, text)| part(path, text, &[])))
}

fn part(path: &str, text: &str, takes_in: &[(usize, &str)]) -> Part {
    Part {
        path: PathBuf::from(path),
        text: Arc::new(text.to_string()),
        takes_in: takes_in
            .iter()
            .map(|(line, path)| (*line, PathBuf::from(path)))
            .collect(),
    }
}

/// How high a line is laid, and how far a letter goes along it.
const LINE: f32 = 0.02;
const LETTER: f32 = 0.01;

/// The words of `pages`, laid out as they are written here: a line each, from
/// the page's margin on, a word where it stands in its line.
fn laid(pages: &[&str]) -> Vec<(Word, String)> {
    let mut out = Vec::new();
    for (page, text) in pages.iter().enumerate() {
        for (line, text) in text.lines().enumerate() {
            let top = 0.1 + line as f32 * LINE;
            let mut column = 0;
            for word in text.split(' ') {
                let long = word.chars().count();
                if long > 0 {
                    let place = Place {
                        left: 0.1 + column as f32 * LETTER,
                        top,
                        right: 0.1 + (column + long) as f32 * LETTER,
                        bottom: top + LINE * 0.8,
                    };
                    let page = page as u32;
                    out.push((Word { page, place }, word.to_string()));
                }
                column += long + 1;
            }
        }
    }
    out
}

/// What is printed, and a way to ask for its words by what they say.
struct Pages {
    words: Vec<(Word, String)>,
    print: Print,
}

fn pages(pages: &[&str]) -> Pages {
    let words = laid(pages);
    let print = Print::new(words.iter().map(|(word, text)| (*word, text.as_str())));
    Pages { words, print }
}

impl Pages {
    /// The `nth` word that is `text`.
    fn word(&self, text: &str, nth: usize) -> usize {
        let mut those = (0..self.words.len()).filter(|&i| self.words[i].1 == text);
        those.nth(nth).unwrap_or_else(|| panic!("{text} {nth}"))
    }

    /// Where the `nth` word that is `text` is written: the file, the line from
    /// 1, and what stands there.
    fn written(&self, text: &str, nth: usize, source: &Source) -> Option<(String, usize, String)> {
        let at = written(&self.print, self.word(text, nth), source, None)?;
        let file = source.file(&at.file).unwrap();
        let there = &file.line(at.line)[at.column..];
        Some((
            at.file.display().to_string(),
            at.line + 1,
            there.chars().take(12).collect(),
        ))
    }

    /// The word printed of what stands at the `nth` place `file` has `text`.
    fn printed(&self, source: &Source, file: &str, text: &str, nth: usize) -> Option<usize> {
        self.printed_near(source, file, text, nth, 0.0)
    }

    fn printed_near(
        &self,
        source: &Source,
        file: &str,
        text: &str,
        nth: usize,
        near: f32,
    ) -> Option<usize> {
        let file = source.file(Path::new(file)).unwrap();
        let mut those = file.part.text.match_indices(text);
        let at = those.nth(nth).unwrap_or_else(|| panic!("{text} {nth}")).0;
        let (line, column) = file.line_of(at as u32);
        printed(source, (&file.part.path, line, column), &self.print, near)
    }
}

/// The letters a text is read as.
fn read(letters: &Letters) -> String {
    letters.get(0..letters.len()).iter().collect()
}

fn latex_letters(text: &str) -> String {
    let mut letters = Letters::default();
    latex::letters(text, &mut letters);
    read(&letters)
}

fn typst_letters(text: &str) -> String {
    let mut letters = Letters::default();
    typst::letters(text, &mut letters);
    read(&letters)
}

/// An accent, a ligature, the slanted letters of a formula are drawn in as
/// many ways as there are programs; the letter is one.
#[test]
fn a_text_is_read_as_its_letters_alone() {
    let read_as = |text: &str| {
        let mut letters = Letters::default();
        letters.push_word(text, 0);
        read(&letters)
    };
    assert_eq!(read_as("Éminence"), "eminence");
    assert_eq!(read_as("e\u{301}minence"), "eminence");
    assert_eq!(read_as("e\u{FB03}cient"), "efficient");
    assert_eq!(read_as("𝑥²+𝔼[𝜑]"), "x2eφ");
    assert_eq!(read_as("Straße Ångström Øre"), "strasseangstromore");
    assert_eq!(read_as("re-\u{AD}turn “it”,"), "returnit");
    assert_eq!(read_as("第 1 章"), "第1章");
    // (The places of its words: those of the letters, not of the marks.)
    let mut letters = Letters::default();
    letters.push_text("a — b", 7);
    assert_eq!((letters.from(0), letters.from(1)), (7, 13));
}

#[test]
fn of_a_latex_file_only_what_is_printed_is_read() {
    assert_eq!(
        latex_letters(
            "\\section[Short]{On \\emph{Sets}}\\label{sec:sets} % why\n\
             See \\cite[p.~3]{cantor} and \\cref{sec:maps}, of $\\alpha \\le \\sin x$.\n"
        ),
        "onsetsseeandofαsinx"
    );
    assert_eq!(
        latex_letters(
            "\\begin{figure}\n\\includegraphics[width=3cm]{figures/plan}\n\
             \\caption{The plan}\n\\end{figure}"
        ),
        "theplan"
    );
    assert_eq!(
        latex_letters("\\href{https://example.org}{the page}"),
        "thepage"
    );
    assert_eq!(latex_letters("\\verb|let x| caf\\'e"), "letxcafe");
    // Of a drawing, what its nodes and its axes say, not how it is drawn.
    assert_eq!(
        latex_letters(
            "A \\begin{tikzpicture}[scale=2]\n\
             \\draw[->, thick] (0,0) -- (3,0) node[right] {Time $t$};\n\
             \\begin{axis}[xlabel={Speed}, ybar] \\addplot table; \\end{axis}\n\
             \\end{tikzpicture} and {\\begin{picture}(5,5)\\put(1,1){x}\\end{picture}} B"
        ),
        "atimetspeedandxb"
    );
    let text = "\\chapter*{Sets} Text. \\section{Maps}";
    let shape = latex::letters(text, &mut Letters::default());
    assert_eq!(shape.headings, [0..4, 8..12]);
}

#[test]
fn of_a_typst_file_only_what_is_printed_is_read() {
    assert_eq!(
        typst_letters(
            "#import \"lib.typ\": *\n#set text(size: 11pt)\n= On _Sets_ <sets> // why\n\
             See @cantor and $alpha <= sin x$.\n"
        ),
        "onsetsseeandαsinx"
    );
    assert_eq!(
        typst_letters("#figure(rect(width: 3cm), caption: [The plan]) <plan>"),
        "theplan"
    );
    assert_eq!(
        typst_letters("#link(\"https://a.b\")[the page]"),
        "httpsabthepage"
    );
    let shape = typst::letters("= Sets\nText.\n== Maps\n", &mut Letters::default());
    assert_eq!(shape.headings, [0..4, 8..12]);
}

/// The blocks of a file: what is begun and ended, all a function is given
/// that is more than a line, and each section up to the next.
#[test]
fn the_blocks_of_a_file_are_told() {
    let blocks = |text: &str, shape: Shape| {
        let of = |block: &Range<u32>| text[block.start as usize..block.end as usize].to_string();
        shape.blocks.iter().map(of).collect::<Vec<_>>()
    };
    let text = "\\begin{document}\n\\section{A}\n\\begin{figure}\nx\n\\end{figure}\n\
                \\section{B}\ny\n\\end{document}\n";
    assert_eq!(
        blocks(text, latex::letters(text, &mut Letters::default())),
        [
            "\\begin{figure}\nx\n\\end{figure}",
            "\\section{A}\n\\begin{figure}\nx\n\\end{figure}\n",
            "\\section{B}\ny\n\\end{document}\n"
        ]
    );
    let text = "#let a = 1\n= A\n#figure(\n  rect(),\n  caption: [x],\n)\n= B\ny\n";
    let of = blocks(text, typst::letters(text, &mut Letters::default()));
    let figure = "#figure(\n  rect(),\n  caption: [x],\n)";
    let has = |start: &str, end: &str| {
        of.iter()
            .any(|block| block.starts_with(start) && block.trim_end().ends_with(end))
    };
    assert!(has("(\n  rect()", "\n)"), "{of:?}");
    assert!(has("= A\n", figure), "{of:?}");
    assert!(has("= B\n", "y"), "{of:?}");
    assert!(!has("#let", "y"), "{of:?}");
}

const PAPER: &str = r"\documentclass{article}
\title{On Counting}
\begin{document}
\maketitle
\tableofcontents
\section{Introduction}
\label{sec:intro}
A set is \emph{countable} when its elements can be put in a row,
as \citet{cantor} has shown; see also \cref{sec:proof}.
% Not yet: what of the empty set?
The even numbers are countable, however many there are of them.

\begin{figure}
  \includegraphics{row}
  \caption{The numbers in a row}
  \label{fig:row}
\end{figure}

\section{The Proof}
\label{sec:proof}
Let $f \colon \mathbb{N} \to S$ be onto. Then every element of $S$
is $f(n)$ for some~$n$, and the least such number names it.
\end{document}
";

/// As a class prints it: a title, the contents, numbers, what a reference
/// and a citation say, a word divided at its line's end, a page's number.
const PRINTED: [&str; 2] = [
    "On Counting\n\
     Contents\n\
     1 Introduction . . . . 1\n\
     2 The Proof . . . . 2\n\
     1 Introduction\n\
     A set is countable when its ele-\n\
     ments can be put in a row, as Can-\n\
     tor (1874) has shown; see also Section 2.\n\
     The even numbers are countable, however\n\
     many there are of them.\n\
     1",
    "ON COUNTING 2\n\
     Figure 1: The numbers in a row\n\
     2 The Proof\n\
     Let 𝑓 : ℕ → 𝑆 be onto. Then every element\n\
     of 𝑆 is 𝑓 (𝑛) for some 𝑛, and the least such\n\
     number names it.",
];

/// A word pressed on a page leads to where it is written, whatever a citation
/// or a number between has made of the lines.
#[test]
fn a_printed_word_is_found_where_it_is_written() {
    let source = source(&[("paper.tex", PAPER)]);
    let paper = pages(&PRINTED);
    let at = |text: &str, nth: usize| {
        let (_, line, there) = paper.written(text, nth, &source).unwrap();
        (line, there)
    };
    assert_eq!(at("countable", 0), (8, "countable} w".into()));
    // Each half of a word that is divided is the word.
    assert_eq!(at("ele-", 0), (8, "elements can".into()));
    assert_eq!(at("ments", 0), (8, "elements can".into()));
    assert_eq!(at("shown;", 0), (9, "shown; see a".into()));
    assert_eq!(at("countable,", 0), (11, "countable, h".into()));
    assert_eq!(at("numbers", 1), (15, "numbers in a".into()));
    assert_eq!(at("onto.", 0), (21, "onto. Then e".into()));
    assert_eq!(at("least", 0), (22, "least such n".into()));
    // What a formula draws is its source's letter.
    assert_eq!(at("𝑛,", 0), (22, "n$, and the ".into()));
}

/// What is printed and not written — the year a citation has, the number a
/// reference leads to — is the nearest word beside it.
#[test]
fn what_the_source_does_not_say_is_beside_what_it_does() {
    let source = source(&[("paper.tex", PAPER)]);
    let paper = pages(&PRINTED);
    let (_, line, there) = paper.written("(1874)", 0, &source).unwrap();
    assert_eq!((line, there.as_str()), (9, "has shown; s"));
    let word = paper.printed(&source, "paper.tex", "cantor", 0).unwrap();
    let text = paper.words[word].1.as_str();
    assert!(["as", "has"].contains(&text), "{text}");
}

/// A line of the contents, a chapter's title at the head of a page: the
/// heading, not what stands around it by chance.
#[test]
fn a_line_of_the_contents_leads_to_its_heading() {
    let source = source(&[("paper.tex", PAPER)]);
    let paper = pages(&PRINTED);
    let at = |text: &str, nth: usize| paper.written(text, nth, &source).unwrap().1;
    assert_eq!(at("Introduction", 0), 6);
    assert_eq!(at("Proof", 0), 19);
    // And where it stands, too.
    assert_eq!(at("Introduction", 1), 6);
    assert_eq!(at("Proof", 1), 19);
}

/// The other way about: the place in the text leads to the page.
#[test]
fn a_place_in_the_source_is_found_on_its_page() {
    let source = source(&[("paper.tex", PAPER)]);
    let paper = pages(&PRINTED);
    let at = |text: &str, nth: usize| paper.printed(&source, "paper.tex", text, nth).unwrap();
    assert_eq!(at("countable", 0), paper.word("countable", 0));
    assert_eq!(at("even numbers", 0), paper.word("even", 0));
    // In the middle of a word that is divided: its half there.
    assert_eq!(at("ments can", 0), paper.word("ments", 0));
    assert_eq!(at("least such", 0), paper.word("least", 0));
    // A heading: where it stands, not its line of the contents.
    let heading = paper.print.words()[at("Introduction", 0)];
    assert_eq!(heading, paper.words[paper.word("Introduction", 1)].0);
    // What is not printed itself is of what it belongs to: a picture of its
    // caption, the end of a figure of what it ends, a label of its section.
    assert_eq!(at("includegraphics", 0), paper.word("The", 2));
    assert_eq!(at("end{figure}", 0), paper.word("row", 0));
}

/// Nothing is found by chance: a page the source has nothing of, code that is
/// printed nowhere, a file of another document.
#[test]
fn what_is_nowhere_is_not_found() {
    let preamble: String = (0..200)
        .map(|i| format!("\\newcommand{{\\widget{i}}}[1]{{\\makebox[{i}pt]{{\\strut #1}}}}\n"))
        .collect();
    let paper_source = PAPER.replace("\\title", &format!("{preamble}\\title"));
    let source = source(&[
        ("paper.tex", &paper_source),
        ("macros.tex", &preamble),
        ("empty.tex", "% Nothing at all.\n"),
    ]);
    let declared = "I declare that the work I hand in has been done by me,\n\
                    that nobody helped me with it unless they are thanked,\n\
                    and that no part of it was used for another degree.";
    let blank = "\n".repeat(30);
    let paper = pages(&[declared, &blank, PRINTED[0], PRINTED[1]]);
    assert_eq!(paper.written("nobody", 0, &source), None);
    assert_eq!(paper.written("degree.", 0, &source), None);
    assert!(paper.written("countable", 0, &source).is_some());
    assert_eq!(paper.printed(&source, "paper.tex", "widget40}", 0), None);
    assert_eq!(paper.printed(&source, "macros.tex", "widget9}", 0), None);
    assert_eq!(paper.printed(&source, "empty.tex", "Nothing", 0), None);
    let elsewhere = (Path::new("other.tex"), 3, 0);
    assert_eq!(printed(&source, elsewhere, &paper.print, 0.0), None);
    // Nor in a document that has no words at all: pages that were scanned.
    let scanned = pages(&["", ""]);
    let place = (Path::new("paper.tex"), 210, 0);
    assert_eq!(printed(&source, place, &scanned.print, 0.0), None);
}

/// The same words at two places: the place the rest of the text says, and
/// where that says nothing, the one nearest to where the reader is.
#[test]
fn of_two_places_alike_the_one_around_it_or_near_is_taken() {
    let refrain = "And so the ship sailed on into the dark and silent night.";
    let verses = [
        "The captain looked at the stars above the foremast.",
        "The cook was peeling onions down below.",
        "A gull had followed them since they left the harbour.",
        "Nobody spoke of the island any longer.",
    ];
    let song = format!(
        "{}\n\n{refrain}\n\n{}\n\n{refrain}\n\n{}\n\n{}\n",
        verses[0], verses[1], verses[2], verses[3]
    );
    let source = source(&[("song.typ", &song)]);
    let sheet = pages(&[
        &format!("{}\n{refrain}\n{}", verses[0], verses[1]),
        &format!("{refrain}\n{}\n{}", verses[2], verses[3]),
    ]);
    for nth in 0..2 {
        let (_, line, _) = sheet.written("ship", nth, &source).unwrap();
        assert_eq!(line, 3 + nth * 4);
        let word = sheet.printed(&source, "song.typ", "ship", nth).unwrap();
        assert_eq!(word, sheet.word("ship", nth));
    }
    // Two that nothing tells apart.
    let twice = format!("{refrain}\n{}{refrain}\n", "\n".repeat(80));
    let twice = self::source(&[("song.typ", &twice)]);
    let once = pages(&[refrain]);
    let near = |line: usize| {
        let near = Some((Path::new("song.typ"), line));
        written(&once.print, once.word("ship", 0), &twice, near).map(|at| at.line)
    };
    assert_eq!((near(0), near(80)), (Some(0), Some(81)));
    let once = self::source(&[("song.typ", refrain)]);
    let twice = pages(&[refrain, refrain]);
    let on = |page: f32| {
        let word = twice.printed_near(&once, "song.typ", "ship", 0, page);
        twice.print.words()[word.unwrap()].page
    };
    assert_eq!((on(0.1), on(1.1)), (0, 1));
}

/// The code of a picture is printed on its own slide, to its last line: not
/// on the next, whose title comes right after it.
#[test]
fn the_code_of_a_picture_is_of_its_slide() {
    let slide = |title: &str, says: &str| {
        let code: String = (1..30)
            .map(|i| format!("      \\draw[->, thick] ({i},0) -- (0,{i});\n"))
            .collect();
        format!(
            "\\begin{{frame}}{{{title}}}\n  {says}\n  \\begin{{tikzpicture}}\n{code}  \
             \\end{{tikzpicture}}\n\\end{{frame}}\n"
        )
    };
    let says = [
        (
            "Where it was",
            "The lighthouse stood on the northern cliff.",
        ),
        (
            "What it lit",
            "Its lamp was seen for eleven miles by ships.",
        ),
        (
            "Who kept it",
            "Three families lived there until the winter.",
        ),
    ];
    let text: String = says
        .iter()
        .map(|(title, says)| slide(title, says))
        .collect();
    let source = source(&[("talk.tex", &text)]);
    let slides = says.map(|(title, says)| format!("{title}\n{says}"));
    let talk = pages(&slides.each_ref().map(String::as_str));
    for (page, (title, _)) in says.iter().enumerate() {
        for line in [1, 12, 28, 29] {
            let nth = page * 29 + line - 1;
            let word = talk.printed(&source, "talk.tex", "thick", nth).unwrap();
            let on = talk.print.words()[word].page as usize;
            assert_eq!(on, page, "line {line} of the picture in {title}");
        }
        // And what ends it all is of what it ends.
        let word = talk
            .printed(&source, "talk.tex", "end{frame}", page)
            .unwrap();
        assert_eq!(talk.print.words()[word].page as usize, page);
    }
}

/// A function's code is printed, in the manual of its package, as what the
/// comment above it says; that of one with none, nowhere.
#[test]
fn the_code_of_a_function_is_where_its_comment_is_printed() {
    let body = "  let way = (0, 0)\n".repeat(24);
    let source = source(&[(
        "paths.typ",
        &format!(
            "/// Shorten a path by a distance from its start, or from its end.\n\
             #let shorten(path) = {{\n{body}  way\n}}\n\n\
             #let _hidden(path) = {{\n{body}  way\n}}\n\n\
             /// Turn a path about a point, by an angle to the left.\n\
             #let turn(path) = {{\n{body}  way\n}}\n"
        ),
    )]);
    let manual = pages(&[
        "shorten(path)\nShorten a path by a distance from its\nstart, or from its end.",
        "turn(path)\nTurn a path about a point, by an angle\nto the left.",
    ]);
    let at = |nth: usize| {
        let word = manual.printed(&source, "paths.typ", "way = ", nth)?;
        Some(manual.print.words()[word].page)
    };
    for line in [0, 12, 23] {
        assert_eq!(at(line), Some(0), "line {line} of the first");
        assert_eq!(at(line + 48), Some(1), "line {line} of the last");
    }
    assert_eq!(at(24 + 12), None);
}

/// What is set up at the head of a file is printed nowhere: not where its
/// first words are, some screens on.
#[test]
fn the_head_of_a_file_is_printed_nowhere() {
    let says = "The harbour froze over twice in that year, and nobody came.";
    let typst = format!(
        "#import \"lib.typ\": *\n{}\n{says}\n",
        "#set text(size: 11pt)\n".repeat(30)
    );
    let latex = format!(
        "\\documentclass{{article}}\n{}\\begin{{document}}\n{says}\n\\end{{document}}\n",
        "\\usepackage{xcolor}\n".repeat(30)
    );
    let source = source(&[("year.typ", &typst), ("year.tex", &latex)]);
    let year = pages(&[says]);
    let at = |file: &str, text: &str, nth: usize| year.printed(&source, file, text, nth);
    assert_eq!(at("year.typ", "import", 0), None);
    assert_eq!(at("year.typ", "size", 12), None);
    assert_eq!(at("year.tex", "documentclass", 0), None);
    assert_eq!(at("year.tex", "xcolor", 12), None);
    // What stands right over them is as good as they are.
    assert_eq!(at("year.typ", "size", 29), Some(year.word("The", 0)));
    assert_eq!(
        at("year.tex", "begin{document}", 0),
        Some(year.word("The", 0))
    );
    assert_eq!(
        at("year.tex", "end{document}", 0),
        Some(year.word("came.", 0))
    );
}

/// A line that takes in a file is printed as that file; the code of a picture
/// in a file of its own as the caption under it.
#[test]
fn a_file_that_is_taken_in_is_found_by_the_line_that_does() {
    let picture = "\\begin{tikzpicture}\n\
                   \\draw[->, thick] (0,0) -- (3,0);\n\
                   \\draw[->, thick] (0,0) -- (0,3);\n\
                   \\end{tikzpicture}\n";
    let source = Source::new([
        part(
            "main.tex",
            "\\begin{document}\n\\input{parts/one}\n\\include{parts/two}\n\\end{document}\n",
            &[(1, "parts/one.tex"), (2, "parts/two.tex")],
        ),
        part(
            "parts/one.tex",
            "The first part of the book is about how bread was baked.\n",
            &[],
        ),
        part(
            "parts/two.tex",
            "% Later.\nThe second part has the recipes, sorted by their flour.\n\
             \\begin{figure}\n\\input{axes}\n\\caption{Rye against wheat}\n\\end{figure}\n",
            &[(3, "axes.tex")],
        ),
        part("axes.tex", picture, &[]),
    ]);
    let book = pages(&[
        "The first part of the book is about how\nbread was baked.",
        "The second part has the recipes, sorted by\ntheir flour.\nFigure 1: Rye against wheat",
    ]);
    let at = |file: &str, text: &str| book.printed(&source, file, text, 0);
    assert_eq!(
        at("main.tex", "input{parts/one}"),
        Some(book.word("The", 0))
    );
    assert_eq!(at("main.tex", "parts/two"), Some(book.word("The", 1)));
    assert_eq!(at("axes.tex", "thick"), Some(book.word("Rye", 0)));
    let (file, line, _) = book.written("recipes,", 0, &source).unwrap();
    assert_eq!((file.as_str(), line), ("parts/two.tex", 2));
}

/// What is read after a file's last words is in the file that takes it in: a
/// section's number there, which no file has, is by its title, not in the
/// file those words are in, nor in the one that is listed after it.
#[test]
fn a_number_after_a_file_that_is_taken_in_is_by_its_title() {
    let source = Source::new([
        part(
            "main.tex",
            "\\section{Introduction}\n\
             We show that every set of reals is either countable or not.\n\
             \\input{proofs}\n\
             \\section{Notes}\n\
             Nothing more is said here.\n",
            &[(2, "proofs.tex")],
        ),
        part(
            "proofs.tex",
            "\\section{Proofs}\n\
             The interval is compact, as each of its covers has a finite part.\n\
             Finite sets are compact as well, and the empty one is of all sizes.\n",
            &[],
        ),
        part(
            "commands.sty",
            "\\ProvidesPackage{commands}\n\\newcommand{\\reals}{\\mathbb{R}}\n",
            &[],
        ),
    ]);
    let paper = pages(&[
        "1 Introduction\nWe show that every set of reals is either\ncountable or not.\n\
         2 Proofs\nThe interval is compact, as each of its covers\nhas a finite part. Finite \
         sets are compact as\nwell, and the empty one is of all sizes.",
        "3 Notes\nNothing more is said here.",
    ]);
    for (number, line, title) in [
        ("1", 1, "Introduction"),
        ("2", 1, "Proofs}"),
        ("3", 4, "Notes}"),
    ] {
        let file = if number == "2" {
            "proofs.tex"
        } else {
            "main.tex"
        };
        let found = paper.written(number, 0, &source);
        assert_eq!(found, Some((file.into(), line, title.into())), "{number}");
    }
}

/// An ideogram is a word itself, and as good as one.
#[test]
fn chinese_is_found_letter_by_letter() {
    let source = source(&[(
        "thesis.tex",
        "\\chapter{绪论}\n本文研究了图像分割的方法，并与\\cite{li}的结果作了比较。\n\n\
         实验表明，该方法在三个数据集上都更为准确。\n",
    )]);
    let spaced = |text: &str| -> String {
        let mut out = String::new();
        for letter in text.chars() {
            out.push(letter);
            if letter != '\n' {
                out.push(' ');
            }
        }
        out
    };
    let thesis = pages(&[&spaced(
        "第一章绪论\n本文研究了图像分割的方法，并与\n[1]的结果作了比较。\n实验表明，该方法在三个数据集\n上都更为准确。",
    )]);
    assert_eq!(
        thesis.written("割", 0, &source).unwrap().2,
        "割的方法，并与\\cite"
    );
    assert_eq!(
        thesis.written("准", 0, &source).unwrap(),
        ("thesis.tex".into(), 4, "准确。".into())
    );
    assert_eq!(
        thesis.printed(&source, "thesis.tex", "数据集", 0),
        Some(thesis.word("数", 0))
    );
}

/// Where a page is pressed: a word, the nearest one between two lines or past
/// a line's end; nothing in the margins.
#[test]
fn a_point_of_a_page_is_the_word_there() {
    let page = pages(&["one two three\nfour\n\nfive six", "seven"]);
    let at = |page_at: u32, x: f32, y: f32| {
        let word = page.print.word_at(page_at, x, y)?;
        Some(page.words[word].1.as_str())
    };
    let line = |n: f32| 0.1 + n * LINE + 0.008;
    assert_eq!(at(0, 0.15, line(0.0)), Some("two"));
    // Between two words, the nearer one.
    assert_eq!(at(0, 0.1 + 3.2 * LETTER, line(0.0)), Some("one"));
    // Past the end of a short line: that line's, not the one above it.
    assert_eq!(at(0, 0.2, line(1.0)), Some("four"));
    assert_eq!(at(0, 0.11, line(2.8)), Some("five"));
    assert_eq!(at(1, 0.11, line(0.0)), Some("seven"));
    for (x, y) in [
        (0.02, line(0.0)),
        (0.9, line(0.0)),
        (0.15, 0.02),
        (0.15, 0.9),
    ] {
        assert_eq!(at(0, x, y), None, "{x} {y}");
    }
    assert_eq!(at(2, 0.15, line(0.0)), None);
}

/// The line a word is on ends at the column's edge, though the next column
/// has a line at the same height.
#[test]
fn a_line_is_one_columns() {
    let mut words = laid(&["one two three\nfour five"]);
    let right = laid(&["six seven\neight"]);
    words.extend(right.into_iter().map(|(mut word, text)| {
        word.place.left += 0.4;
        word.place.right += 0.4;
        (word, text)
    }));
    let print = Print::new(words.iter().map(|(word, text)| (*word, text.as_str())));
    let sides = |word: usize| {
        let line = print.line_of(word);
        (line.left, line.right)
    };
    let of = |from: usize, to: usize| (words[from].0.place.left, words[to].0.place.right);
    assert_eq!(sides(1), of(0, 2));
    assert_eq!(sides(4), of(3, 4));
    assert_eq!(sides(5), of(5, 6));
    assert_eq!(sides(7), of(7, 7));
}

/// The words of a PDF as a list of them has them: the page, the sides in
/// points, the text, a line each.
fn listed(list: &str) -> Vec<(Word, String)> {
    list.lines()
        .filter_map(|line| {
            let mut parts = line.split('\t');
            let page = parts.next()?.parse().ok()?;
            let mut number = || parts.next()?.parse::<f32>().ok();
            let (x, y, w, h) = (number()?, number()?, number()?, number()?);
            let place = Place {
                left: x / 1000.0,
                top: y / 1000.0,
                right: (x + w) / 1000.0,
                bottom: (y + h) / 1000.0,
            };
            Some((Word { page, place }, parts.next()?.to_string()))
        })
        .collect()
}

/// Looks up words of a real PDF in its sources, and places of those in it,
/// for a script to hold against what SyncTeX says of them:
/// `PRINTED_WORDS` is a list of the PDF's words, `PRINTED_SOURCES` one of the
/// files it is written in, `PRINTED_ASKED` one of what to look up — `word
/// <n>` or `line <file> <line> <column>`, tabs between — and `PRINTED_SAID`
/// where the answers go, a line each.
#[test]
#[ignore = "reads real documents: see its description"]
fn real_documents_are_looked_up_in() {
    let read = |name: &str| std::fs::read_to_string(std::env::var(name).expect(name)).unwrap();
    let begun = std::time::Instant::now();
    let words = listed(&read("PRINTED_WORDS"));
    let print = Print::new(words.iter().map(|(word, text)| (*word, text.as_str())));
    let printed_in = begun.elapsed();
    let begun = std::time::Instant::now();
    let source = Source::new(read("PRINTED_SOURCES").lines().filter_map(|path| {
        let text = String::from_utf8_lossy(&std::fs::read(path).ok()?).into_owned();
        Some(Part {
            path: PathBuf::from(path),
            text: Arc::new(text),
            takes_in: Vec::new(),
        })
    }));
    println!(
        "{} words, {} letters ready in {printed_in:?}; {} letters of source in {:?}",
        print.words.len(),
        print.letters.len(),
        source.letters.len(),
        begun.elapsed()
    );
    let mut said = String::new();
    let begun = std::time::Instant::now();
    let asked = read("PRINTED_ASKED");
    let mut slowest = std::time::Duration::ZERO;
    for line in asked.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        let once = std::time::Instant::now();
        match parts[..] {
            ["word", n] => {
                let word = n.parse().unwrap();
                let alike = looked_up(&print, word, &source, None).map_or(0.0, |f| f.alike);
                match written(&print, word, &source, None) {
                    Some(at) => said.push_str(&format!(
                        "{}\t{}\t{}\t{alike:.3}\n",
                        at.file.display(),
                        at.line + 1,
                        at.column
                    )),
                    None => said.push_str("-\n"),
                }
            }
            ["line", file, line, column] => {
                let at = (
                    Path::new(file),
                    line.parse::<usize>().unwrap() - 1,
                    column.parse().unwrap(),
                );
                match looked_for(&source, at, &print, 0.0) {
                    Some(found) => said.push_str(&format!(
                        "{}\t{:.3}\t{:.3}\n",
                        print.word_of(found.at),
                        found.alike,
                        source.apart(source.file(at.0).unwrap(), (at.1, at.2), found.of)
                    )),
                    None => said.push_str("-\n"),
                }
            }
            _ => panic!("{line}"),
        }
        slowest = slowest.max(once.elapsed());
    }
    let count = asked.lines().count().max(1) as u32;
    println!(
        "{count} looked up, {:?} each, {slowest:?} at most",
        begun.elapsed() / count
    );
    std::fs::write(std::env::var("PRINTED_SAID").expect("PRINTED_SAID"), said).unwrap();
}
