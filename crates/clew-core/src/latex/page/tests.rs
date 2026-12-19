use super::*;
use crate::passages::kind;
use crate::passages::page::{Alone, Entry, Leads, Place};

/// A paper's project, as far as these tests ask of one.
struct Paper;

impl Around for Paper {
    fn label(&self, label: &str) -> Option<Leads> {
        let (words, what) = match label {
            "thm:main" => ("Main bound", kind::THEOREM),
            "lem:small" => ("small", kind::THEOREM),
            "sec:setup" => ("Setup", kind::HEADING),
            "fig:arch" => ("arch", kind::FIGURE),
            _ => return None,
        };
        Some(Leads {
            words: words.to_string(),
            url: format!("clew:{label}"),
            what: Some(what),
        })
    }

    fn work(&self, key: &str) -> Option<Leads> {
        (key != "missing").then(|| Leads {
            words: "Bredon 1993".to_string(),
            url: "clew:refs.bib:3".to_string(),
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
        match module {
            "intro" => Some(Taken::Text {
                text: "\\section{Intro}\nTaken in. \\includegraphics{its}".to_string(),
                file: "intro.tex".into(),
            }),
            "big" => Some(Taken::Link(Leads {
                words: "big.tex".to_string(),
                url: "clew:big.tex".to_string(),
                what: None,
            })),
            _ => None,
        }
    }

    fn picture(&self, name: &str, from: Option<&str>) -> Option<String> {
        let folder = from.map_or(String::new(), |file| format!("{file}/"));
        Some(format!("{folder}{name}.png"))
    }
}

fn written(tex: &crate::passages::page::Tex) -> String {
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
    let source = r"
\documentclass{article}
\usepackage{amsmath}
\newcommand{\R}{\mathbb{R}}
\title{On \emph{norms}}
\author{A. Author\thanks{Of nowhere.} \and B. Author}
\begin{document}
\maketitle
\begin{abstract}
We bound $\lVert x \rVert$ in $\R^n$. % a note
\end{abstract}
\section{Setup}\label{sec:setup}
Let $x \in \R$ --- a ``point''. By \cref{thm:main} and
\cite[p.~3]{bredon}, so.

\input{intro}
\end{document}
";
    assert_eq!(
        paged(source),
        r#"<div align="center">

# On *norms*

A. Author¹, B. Author

</div>

### Abstract

We bound $\lVert x \rVert$ in $\mathbb{R}^n$.

## Setup

Let $x \in \mathbb{R}$ — a “point”. By theorem [Main bound](<clew:thm:main>) and &#91;[Bredon 1993](<clew:refs.bib:3>), p. 3&#93;, so.

## Intro

Taken in. ![](<intro.tex/its.png>)

***

1. Of nowhere."#
    );
}

#[test]
fn a_statement_is_headed_by_its_name() {
    let source = r"
\newtheorem{thm}{Theorem}
\begin{thm}[Main bound]\label{thm:main}
For all $x$,
\[ x^2 \ge 0. \label{eq:a} \]
\end{thm}
\begin{proof}
Clear.
\end{proof}
\begin{lemma}
\begin{equation}
a = b \tag{1}
\end{equation}
\end{lemma}
";
    assert_eq!(
        paged(source),
        "**Theorem (Main bound).** For all $x$,\n\n$$x^2 \\ge 0.$$\n\n\
         *Proof.* Clear. □\n\n\
         **Lemma.**\n\n$$\\begin{equation}\na = b \\tag{1}\n\\end{equation}$$"
    );
}

#[test]
fn lists_hold_their_items() {
    let source = r"
\begin{itemize}
  \item One, in two lines
  of it.
  \item[--] Two
  \begin{enumerate}
    \item a
    \item b

    and more
  \end{enumerate}
\end{itemize}
\begin{description}
  \item[Norm] a size
\end{description}
";
    assert_eq!(
        paged(source),
        "- One, in two lines of it.\n- Two\n\n  1. a\n  2. b\n\n     and more\n\n\
         - **Norm** a size"
    );
}

#[test]
fn a_table_has_its_rows_and_its_sides() {
    let source = r"
\begin{table}[t]
  \centering
  \caption{What each \textbf{took}.}\label{tab:t}
  \begin{tabular}{@{}l|cr@{}}
    \toprule
    Name & \multicolumn{2}{c}{Time $t$} \\
    \cmidrule(lr){2-3}
    A & 1 & 2\\[2pt] \hline
    B \& C & & \textit{3} \\
    \bottomrule
  \end{tabular}
\end{table}
";
    assert_eq!(
        paged(source),
        r#"<div align="center">

**Table.** What each **took**.

| Name | Time $t$ |  |
| --- | :-: | --: |
| A | 1 | 2 |
| B &amp; C |  | *3* |

</div>"#
    );
}

#[test]
fn a_column_of_formulas_has_them() {
    let source = r"
\newcolumntype{M}{>{$}c<{$}}
\begin{tabular}{lM*{2}{r}}
  a & x^2 & \multirow{2}{*}{both} & 3 \\
\end{tabular}
";
    assert_eq!(
        paged(source),
        "| a | $x^2$ | both | 3 |\n| --- | :-: | --: | --: |"
    );
}

#[test]
fn what_sets_the_page_is_no_text() {
    assert_eq!(
        paged("\\metroset{block=fill}\\strut{0.9pt}\\foo{0.5\\textwidth}{said} on"),
        "said on"
    );
    assert_eq!(paged(r"\texttt{\char`\\foo} \symbol{35}"), r"`\foo` \#");
    assert_eq!(
        paged(r"\SI{9.8}{\m\per\s\squared}, \si{kg.m.s^{-1}}"),
        "9.8 m/s², kg·m·s⁻¹"
    );
}

#[test]
fn an_example_of_a_document_is_no_document() {
    let source =
        "\\section{A}\n\\begin{demo}\n\\begin{document}\nx\n\\end{document}\n\\end{demo}\nafter";
    let said = paged(source);
    assert!(said.contains("## A") && said.contains("after"), "{said}");
}

#[test]
fn a_figure_shows_its_picture() {
    let source = r"
\begin{figure}
  \includegraphics[width=\linewidth]{figures/arch}
  \caption[Short]{The parts.}
\end{figure}
See \autoref{fig:arch}, \hyperref[sec:setup]{the setup}, \ref{sec:none_such} and
\href{https://example.org/a_b}{this}, \url{https://example.org}.
";
    assert_eq!(
        paged(source),
        r#"<div align="center">

![](<figures/arch.png>)

**Figure.** The parts.

</div>

See Figure [arch](<clew:fig:arch>), [the setup](<clew:sec:setup>), none such and [this](<https://example.org/a_b>), [https://example.org](<https://example.org>)."#
    );
}

#[test]
fn code_is_shown_as_it_is_written() {
    let source = r"
Use \verb|a_b{| or \texttt{x\_y} or \lstinline{f(x)}.
\begin{lstlisting}[language=Python]
  def f(x):
      return x  # $
\end{lstlisting}
\begin{verbatim}
\raw
\end{verbatim}
";
    assert_eq!(
        paged(source),
        "Use `a_b{` or `x_y` or `f(x)`.\n\n```python\ndef f(x):\n    return x  # $\n```\n\n\
         ```\n\\raw\n```"
    );
}

#[test]
fn an_algorithm_is_lines_further_in() {
    let source = r"
\begin{algorithm}
\caption{Descend}
\begin{algorithmic}[1]
\Require $x_0$
\For{$t = 1$ to $T$}
  \If{$a$} \State $x \gets 1$ \Comment{start}
  \Else
    \State \Return $x$
  \EndIf
\EndFor
\end{algorithmic}
\end{algorithm}
";
    let em = '\u{2003}';
    assert_eq!(
        paged(source),
        format!(
            "**Algorithm.** Descend\n\n**Require:** $x_0$\\\n**for** $t = 1$ to $T$ **do**\\\n\
             {em}**if** $a$ **then**\\\n{em}{em}$x \\gets 1$ *▷ start*\\\n{em}**else**\\\n\
             {em}{em}**return** $x$"
        )
    );
    let source = r"
\begin{algorithm}
\caption{Other}
\KwIn{$x$}
\eIf{$a$}{one\;}{two\;}
\ForEach{$i$}{three\;}
\end{algorithm}
";
    assert_eq!(
        paged(source),
        format!(
            "**Algorithm.** Other\n\n**Input:** $x$\\\n**if** $a$ **then**\\\n{em}one\\\n\
             **else**\\\n{em}two\\\n**for each** $i$ **do**\\\n{em}three"
        )
    );
}

#[test]
fn slides_are_pages_of_their_own() {
    let source = r"
\documentclass{beamer}
\begin{document}
\frame{\titlepage}
\begin{frame}<1->{First}
  \begin{itemize}
    \item<1-> a
    \item<2> b $x<y$
  \end{itemize}
  \begin{block}{Note} c \end{block}
\end{frame}
\begin{frame}
  \frametitle{Second} d
\end{frame}
\end{document}
";
    assert_eq!(
        paged(source),
        "### First\n\n- a\n- b $x<y$\n\n**Note**\n\nc\n\n### Second\n\nd"
    );
}

#[test]
fn words_are_set_as_they_are_meant() {
    let text = |source: &str| paged(source);
    assert_eq!(
        text(r"{\bf bold} \textbf{a \textbf{b}} \emph{x}\textbf{y}"),
        "**bold** **a b** *x*\u{200B}**y**"
    );
    assert_eq!(
        text(r#"Erd\H{o}s, G\"odel, \'Etale, \ss, \LaTeX{} 5\%"#),
        "Erdős, Gödel, Étale, ß, LaTeX 5%"
    );
    assert_eq!(text(r"one\\two \\[2pt] three"), "one\\\ntwo\\\nthree");
    assert_eq!(
        text(r"\SI{5}{\kilo\metre\per\second\squared} and $\SI{2}{\percent}$"),
        r"5 km/s² and $2\%$"
    );
    assert_eq!(
        text(r"\unknown{said} \colorbox{red}{it}, \vspace{1em}so"),
        "said it, so"
    );
    assert_eq!(
        text(r"1\textsuperscript{st} a\footnote{b} c"),
        "1ˢᵗ a¹ c\n\n***\n\n1. b"
    );
    assert_eq!(text(r"\paragraph{Why.} Because."), "**Why.** Because.");
    assert_eq!(text(r"a * b \# c_d"), r"a \* b \# c\_d");
}

#[test]
fn a_citation_says_who() {
    assert_eq!(
        paged(r"\citet{a} and \citep[see][p. 2]{a,missing}"),
        "[Bredon 1993](<clew:refs.bib:3>) and &#91;see [Bredon 1993](<clew:refs.bib:3>); missing, p. 2&#93;"
    );
    assert_eq!(
        paged(r"\citeauthor{a} (\citeyear{a})"),
        "[Bredon](<clew:refs.bib:3>) ([1993](<clew:refs.bib:3>))"
    );
    assert_eq!(
        paged(r"x\nocite{b} \cite{a} \bibliography{refs}"),
        "x &#91;[Bredon 1993](<clew:refs.bib:3>)&#93;\n\n## References\n\n\
         Glen Bredon. *b*. 1993.\n\nGlen Bredon. *a*. 1993."
    );
}

#[test]
fn a_document_in_its_own_language_is_headed_in_it() {
    let source = r"
\documentclass{ctexart}
\begin{document}
\begin{abstract} 这里。 \end{abstract}
\begin{proof} 显然。 \end{proof}
见\autoref{fig:arch}。
\end{document}
";
    assert_eq!(
        paged(source),
        "### 摘要\n\n这里。\n\n*证明.* 显然。 □\n\n见图 [arch](<clew:fig:arch>)。"
    );
}

#[test]
fn a_peek_ends_where_it_is_long_enough() {
    let source = "One.\n\nTwo.\n\nThree\\footnote{no}.\n\nFour.";
    let page = page(source, &Commands::default(), &Alone, Much::Letters(8));
    assert_eq!(page.with(written), "One.\n\nTwo.");
}

#[test]
fn what_is_wrong_in_a_file_costs_little() {
    // A brace, a formula and an environment left open.
    let said = paged(
        "\\section{A}\nOne {two $x.\n\nThree.\n\n\\begin{itemize}\\item a\n\n\\section{B}\nb",
    );
    assert!(said.contains("Three."), "{said}");
    assert!(said.contains("## B"), "{said}");
    let deep = format!("{}x{}", "{".repeat(50_000), "}".repeat(50_000));
    paged(&deep);
    paged(&format!("{}x", "\\begin{quote}".repeat(3000)));
}

/// Real folders' files, each written out as a page: `LATEX_DIR`, and
/// `PAGE_SHOW` a part of the path of those to print.
#[test]
fn the_words_between_the_lines_of_a_formula_are_words() {
    assert_eq!(
        paged(
            "\\begin{align*}\n  a &= b \\\\\n \\intertext{and by~\\emph{this}, $x$,}\n c &= d\n\\end{align*}"
        ),
        "$$\\begin{align*}a &= b \\end{align*}$$\n\nand by *this*, $x$,\n\n$$\\begin{align*}c &= d\\end{align*}$$"
    );
    // A space a backslash makes is a sign of the formula.
    assert_eq!(paged(r"$a\ $, \[b\ \]"), "$a\\ $,\n\n$$b\\ $$");
}

#[test]
fn a_derivation_is_its_steps() {
    // `bussproofs`, as an environment, in a paragraph, and in a formula.
    let tree = r"\AxiomC{$A$}\AxiomC{$B$}\RightLabel{$\land$I}\BinaryInfC{$A \land B$}";
    let set = r"\dfrac{A\qquad B}{A \land B}\;{\scriptstyle \text{$\land$I}}";
    assert_eq!(
        paged(&format!("\\begin{{prooftree}}{tree}\\end{{prooftree}}")),
        format!("$${set}$$")
    );
    assert_eq!(
        paged(&format!("As\n\n{tree}\\DisplayProof\n\nshows.")),
        format!("As\n\n$${set}$$\n\nshows.")
    );
    assert_eq!(
        paged(&format!("\\[ {tree}\\DisplayProof = x \\]")),
        format!("$${set} = x$$")
    );
    // Nothing above the first, its line left out, steps between left out.
    assert_eq!(
        paged(r"\begin{prooftree}\AxiomC{}\noLine\UnaryInfC{$A$}\DeduceC{$B$}\end{prooftree}"),
        r"$$\begin{array}{c}\genfrac{}{}{0pt}{0}{}{A}\\ \vdots\\ B\end{array}$$"
    );
    // A sequent's, its arrow's place marked.
    assert_eq!(
        paged(r"\begin{prooftree}\Axiom$A \fCenter\ B$\UnaryInf$\fCenter\ C$\end{prooftree}"),
        r"$$\dfrac{A \;\ B}{\;\ C}$$"
    );
    // `ebproof`'s and `mathpartir`'s.
    assert_eq!(
        paged(r"\begin{prooftree}\hypo{A}\hypo{B}\infer2[$I$]{A, B}\end{prooftree}"),
        r"$$\dfrac{\text{A}\qquad \text{B}}{\text{A, B}}\;{\scriptstyle $I$}$$"
    );
    assert_eq!(
        paged(r"\begin{mathpar}\inferrule[App]{f \\ x}{f\,x} \and \inferrule{ }{y}\end{mathpar}"),
        "$$\\begin{gather*}\\dfrac{f\\qquad x}{f\\,x}\\;\\text{App} \\qquad  \\dfrac{}{y}\\end{gather*}$$"
    );
    // One that is cut short is what it has.
    assert_eq!(
        paged(r"\begin{prooftree}\BinaryInfC{$A$}\end{prooftree}"),
        ""
    );
}

#[test]
fn a_diagram_is_named_by_what_draws_it() {
    assert_eq!(
        paged(r"See $\xymatrix{A \ar[r] & B}$ there."),
        "See *XY-pic* there."
    );
    let drawn = paged(r"\[ \begin{tikzcd} A \arrow[r] & B \end{tikzcd} \]");
    assert!(
        drawn.contains("*TikZ*") && !drawn.contains("arrow"),
        "{drawn}"
    );
    // What only marks a place in a formula, or is drawn over the page.
    let marked = r"\newcommand{\tikzmark}[1]{\tikz[overlay,remember picture] \node (#1) {};}";
    assert_eq!(
        paged(&format!("{marked}$a \\tikzmark{{x}} + b$")),
        "$a  + b$"
    );
    let over = r"Text.\begin{tikzpicture}[overlay]\draw (a) -- (b);\end{tikzpicture}";
    assert_eq!(paged(over), "Text.");
}

#[test]
fn a_command_that_says_nothing_ends_no_paragraph() {
    let made = "\\newcommand{\\hide}[1]{}\n\\newcommand{\\x}{%\n  a\n  \\hide{b}\n  c\n}\n";
    assert_eq!(
        paged(&format!("{made}One\n\\hide{{two}}\nthree, \\x.")),
        "One three, a c ."
    );
    assert_eq!(
        paged(&format!("{made}One\n\n\\hide{{two}}\nthree.")),
        "One\n\nthree."
    );
    // A table in a formula's place.
    let table = paged(r"\[\begin{tabular}{ll} a & $b$ \\ c & d \end{tabular}\]");
    assert!(table.contains("| c | d |"), "{table}");
}

#[test]
#[ignore = "reads a folder named by LATEX_DIR"]
fn pages_of_a_real_folder() {
    let Ok(dir) = std::env::var("LATEX_DIR") else {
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
            } else if path
                .extension()
                .is_some_and(|e| e == "tex" || e == "sty" || e == "cls")
                && let Ok(bytes) = std::fs::read(&path)
            {
                sources.push((path, String::from_utf8_lossy(&bytes).into_owned()));
            }
        }
    }
    sources.sort();
    let commands = Commands::of(sources.iter().map(|(_, source)| source.as_str()));
    let (mut letters, mut formulas, mut worst) = (0, 0, (0, String::new()));
    let begun = std::time::Instant::now();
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
        "{} files, {letters} letters, {formulas} formulas, {} ms, the longest {worst:?}",
        sources.len(),
        begun.elapsed().as_millis()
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
    let source = r"\documentclass{article}
\newcommand{\norm}[1]{\lVert #1
  \rVert}
\title{A Paper}
\begin{document}
\maketitle

% What is left out
% of two lines.
First words,
of two lines with $\norm{x}$ in one
and more.

Second \norm{a
b} words.
\section{One}
\begin{theorem}[Main]
Let $x$ be.
\[ x \]
So.
\end{theorem}
\begin{figure}
  \centering
  \includegraphics{arch}
  \caption{What it does.}
\end{figure}
\paragraph{Lead}

Its words \cite{bredon}.
\begin{itemize}
  \item a
\end{itemize}
\input{intro}
\bibliography{refs}
\end{document}
";
    let page = page(source, &Commands::of([source]), &Paper, Much::All);
    assert_eq!(
        places(&page),
        [
            "# A @6",
            "First words, @10",
            "Second ‖ @14",
            "## One @16",
            "**Theorem (Main).** @17",
            "$$x$$ @19",
            "So. @20",
            "![](<arch.png>) @22",
            "**Figure.** What @25",
            "**Lead.** Its @27",
            "- a @30",
            "## Intro @33",
            "## Intro @intro.tex:1",
            "Taken in. @intro.tex:2",
            "## References @34",
            "Glen Bredon. @refs.bib:3",
        ],
        "{}",
        page.with(written)
    );
}

#[test]
fn a_slide_left_to_itself_keeps_its_lines() {
    let source = r"\documentclass{beamer}
\begin{document}
\begin{frame}<1->{One}
  \begin{block}<2->{Two}
    Words.
  \end{block}
\end{frame}
\begin{frame}{Three}
  More.
\end{frame}
\end{document}
";
    let page = page(source, &Commands::of([source]), &Alone, Much::All);
    assert_eq!(
        places(&page),
        [
            "### One @3",
            "**Two** @4",
            "Words. @5",
            "### Three @8",
            "More. @9"
        ],
        "{}",
        page.with(written)
    );
}

#[test]
fn the_works_a_file_lists_itself_are_places_each() {
    let source = r"\begin{thebibliography}{9}
\bibitem{a} First, of
two lines.

\bibitem{b} Second.
\end{thebibliography}
";
    let page = page(source, &Commands::default(), &Alone, Much::All);
    assert_eq!(
        places(&page),
        ["## References @1", "First, of @2", "Second. @5"],
        "{}",
        page.with(written)
    );
}
