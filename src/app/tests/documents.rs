//! LaTeX and Typst projects in the app: what the views made for code — the
//! Call Graph, the margin, the Calls view — say of a document, whose
//! sections and theorems refer to each other where functions call.

use super::*;

/// A paper of two files, its own style and its bibliography.
pub(super) const PAPER: &[(&str, &str)] = &[
    (
        "main.tex",
        r"\documentclass{article}
\usepackage{norms}

\begin{document}

\section{Introduction}\label{sec:intro}
We prove \cref{thm:main} after \cite{knuth84}.

\section{Proofs}
\input{proofs}

\bibliography{refs}
\end{document}
",
    ),
    (
        "proofs.tex",
        r"\begin{definition}[Norm]\label{def:norm}
A \emph{norm} is a map \(\norm{\cdot} \colon V \to \mathbb{R}\).
\end{definition}

\begin{theorem}[Triangle]\label{thm:main}
For a norm as in \cref{def:norm},
\begin{equation}\label{eq:tri}
  \norm{x + y} \le \norm{x} + \norm{y}.
\end{equation}
\end{theorem}

\begin{corollary}\label{cor:zero}
By \eqref{eq:tri} and \cref{def:norm}, \(\norm{0} = 0\).
\end{corollary}
",
    ),
    (
        "norms.sty",
        r"\ProvidesPackage{norms}
\newtheorem{theorem}{Theorem}
\newtheorem{corollary}{Corollary}
\newtheorem{definition}{Definition}
\newcommand{\norm}[1]{%
  \left\lVert #1 \right\rVert
}
",
    ),
    (
        "refs.bib",
        "@book{knuth84,\n  author = {Donald E. Knuth},\n  title = {The {\\TeX}book},\n  year = {1984},\n}\n",
    ),
];

/// Which passage refers to which, in a call graph.
fn references(app: &App) -> Vec<String> {
    let graph = &app.proj.project_calls.graph;
    let mut out: Vec<String> = (0..graph.node_count())
        .flat_map(|id| {
            let from = &graph.node(id).name;
            let to = graph.callees_of(id);
            to.iter()
                .map(move |&to| format!("{from} -> {}", graph.node(to).name))
        })
        .collect();
    out.sort();
    out
}

/// The Calls view of a document is read off the call graph, with no server
/// asked: what refers to the passage the caret is in — a formula and a cited
/// work too — with the line that does, and what it refers to; it follows the
/// caret, and what is written.
#[test]
fn the_calls_view_of_a_document_is_read_off_the_call_graph() {
    let (mut app, root) = calls_project("documents-calls", PAPER, true);
    // (The margin draws from the graph too, and would have it built.)
    app.show_right_panel = false;
    open_synchronously(&mut app, "proofs.tex", None);
    dismiss_overlays(&mut app);
    app.show_left_sidebar = true;
    app.sidebar = SidebarTab::Calls;
    app.status.clear();
    let caret = |app: &mut App, line: usize| {
        app.proj.panes[0].as_mut().unwrap().caret = Some((line, 0));
        let moved = app.update(Message::Noop);
        settle_graphs(app, moved);
        if let Some(token) = app.proj.call_due {
            let rested = app.update(Message::Calls(CallsMsg::Rested {
                stamp: app.stamp(),
                token,
            }));
            settle_graphs(app, rested);
            // What landed meanwhile, seen by the view.
            let _ = app.update(Message::Noop);
        }
    };
    // The rows under the root: each with the line its row goes to.
    let rows = |app: &App| -> Vec<(String, usize, bool)> {
        let tree = app.proj.call_graph.as_ref().expect("a tree");
        tree.visible()
            .into_iter()
            .map(|id| tree.node(id))
            .filter(|n| n.depth > 0)
            .map(|n| {
                let line = match (tree.direction, n.item.site) {
                    (callgraph::Direction::Incoming, Some((line, _))) => line,
                    _ => n.item.line,
                };
                (n.item.name.clone(), line + 1, n.opens())
            })
            .collect()
    };
    let shown = |app: &App| app.proj.call_graph.as_ref().unwrap().root_name.clone();

    // In the definition: the theorem and the corollary refer to it, and the
    // theorem's own row opens on what refers to that.
    caret(&mut app, 1);
    assert_eq!(shown(&app), "Norm", "{}", app.status);
    assert_eq!(
        rows(&app),
        [
            ("Triangle".to_string(), 6, true),
            ("cor:zero".to_string(), 13, false),
        ]
    );
    let tree = app.proj.call_graph.as_ref().unwrap();
    let (token, triangle) = (tree.token, tree.visible()[1]);
    let expand = Message::Calls(CallsMsg::ExpandNode {
        token,
        id: triangle,
    });
    let _ = app.update(expand.clone());
    assert_eq!(rows(&app)[1], ("Introduction".to_string(), 7, false));
    // Folded again, it keeps its arrow.
    let _ = app.update(expand);
    assert_eq!(rows(&app).len(), 2);
    assert!(rows(&app)[0].2);

    // The other way: what it refers to, of which there is nothing.
    let _ = app.update(Message::Calls(CallsMsg::Direction));
    assert!(rows(&app).is_empty());
    assert_eq!(app.call_dir, callgraph::Direction::Outgoing);
    // In the theorem: its definition. (The formula's lines are the formula's.)
    caret(&mut app, 5);
    assert_eq!(shown(&app), "Triangle");
    assert_eq!(rows(&app), [("Norm".to_string(), 1, false)]);
    let _ = app.update(Message::Calls(CallsMsg::Direction));
    caret(&mut app, 7);
    assert_eq!(shown(&app), "eq:tri");
    assert_eq!(rows(&app), [("cor:zero".to_string(), 13, false)]);

    // A reference more, written elsewhere: the tree has it once the graph
    // does, with nothing pressed.
    let main = PAPER[0].1.replace(
        "We prove \\cref{thm:main}",
        "We prove \\cref{thm:main} and \\cref{eq:tri}",
    );
    let written = rewritten(&app, &root, "main.tex", &main);
    let written = app.update(written);
    settle_graphs(&mut app, written);
    let _ = app.update(Message::Noop);
    assert_eq!(shown(&app), "eq:tri");
    assert_eq!(
        rows(&app),
        [
            ("Introduction".to_string(), 7, false),
            ("cor:zero".to_string(), 13, false),
        ]
    );
    assert!(app.status.is_empty(), "{}", app.status);

    // A cited work: where it is cited.
    open_synchronously(&mut app, "refs.bib", None);
    caret(&mut app, 2);
    assert_eq!(shown(&app), "knuth84");
    assert_eq!(rows(&app), [("Introduction".to_string(), 7, false)]);
}

/// A paper beside a project's code stays in the Call Graph when a language
/// server checks the code's calls: its references are read by Clew, and no
/// server need be asked about them. They went with the first check, and an
/// edit of the paper handed the whole check back for want of a LaTeX server.
#[tokio::test]
async fn a_paper_beside_checked_code_keeps_its_passages() {
    let mut files: Vec<(&str, &str)> = vec![
        ("src/lib.rs", "mod a;\n"),
        ("src/a.rs", "pub fn helper() {}\npub fn run() {}\n"),
    ];
    let paper: Vec<(String, &str)> = PAPER
        .iter()
        .map(|(rel, text)| (format!("paper/{rel}"), *text))
        .collect();
    files.extend(paper.iter().map(|(rel, text)| (rel.as_str(), *text)));
    let (mut app, root) = calls_project("documents-checked", &files, true);
    let opened = open_calls_unchecked(&mut app);
    settle_graphs(&mut app, opened);
    let by_name = references(&app);
    assert!(
        by_name.contains(&"Triangle -> Norm".to_string())
            && by_name.contains(&"Introduction -> knuth84".to_string()),
        "{by_name:?}"
    );

    refine_ready(&mut app, &root).await;
    let refine = app.update(Message::Graph(GraphMsg::RefineProjectCalls));
    settle_graphs(&mut app, refine);
    assert!(app.proj.project_calls.precise, "{}", app.status);
    assert_eq!(checked_for(&app), ["rust"]);
    assert_eq!(references(&app), by_name, "the references went");
    assert!(
        app.precise_summary().is_none(),
        "{:?}",
        app.precise_summary()
    );

    // The paper written on: followed, and the check stays.
    let proofs = PAPER[1]
        .1
        .replace("By \\eqref{eq:tri} and \\cref{def:norm}", "Clearly");
    let written = rewritten(&app, &root, "paper/proofs.tex", &proofs);
    let written = app.update(written);
    settle_graphs(&mut app, written);
    assert!(app.proj.project_calls.precise, "{}", app.status);
    let mut left = by_name.clone();
    left.retain(|r| !r.starts_with("cor:zero"));
    assert!(left.len() < by_name.len());
    assert_eq!(references(&app), left);
}

/// A note of two files in Typst, with what it loads and cites.
pub(super) const NOTE: &[(&str, &str)] = &[
    (
        "main.typ",
        r#"#import "lib.typ": norm, theorem
#include "proofs.typ"

= Introduction <intro>
By @main and @knuth84, $norm(x) >= 0$.

#figure(image("figures/ball.svg"), caption: [The ball]) <ball>

#bibliography("refs.bib")
"#,
    ),
    (
        "proofs.typ",
        r#"#import "lib.typ": norm, theorem

#theorem(title: "Triangle")[
  $ norm(x + y) <= norm(x) + norm(y) $ <tri>
] <main>

See @ball, @tri and @intro.
"#,
    ),
    (
        "lib.typ",
        r#"/// The length of a vector.
#let norm(x) = $lr(|| #x ||)$
#let theorem(title: none, body) = block[*Theorem* (#title). #body]
"#,
    ),
    ("refs.bib", PAPER[3].1),
    ("figures/ball.svg", "<svg/>\n"),
];

/// `file` in the first pane.
fn open_in(app: &mut App, file: &str) {
    let shown = app.proj.panes[0].as_ref().map(|v| v.rel.to_string());
    if shown.as_deref() != Some(file) {
        open_synchronously(app, file, None);
    }
}

/// Where `needle` is in the file of the first pane, and `into` bytes further.
fn place_of(app: &App, needle: &str, into: usize) -> (usize, usize) {
    let v = app.proj.panes[0].as_ref().unwrap();
    let at = v.source.find(needle).unwrap_or_else(|| panic!("{needle}")) + into;
    let line = v.source[..at].matches('\n').count();
    (line, at - v.source[..at].rfind('\n').map_or(0, |n| n + 1))
}

/// What the peek says with the pointer on `needle`, `into` bytes into it,
/// its formulas in dollars; and its one-liner.
fn peek_at(app: &mut App, needle: &str, into: usize) -> (Option<String>, Option<String>) {
    let (line, col) = place_of(app, needle, into);
    app.proj.hover = None;
    app.proj.hover_gen += 1;
    let hover_gen = app.proj.hover_gen;
    let asked = app.on_hover_dwell(hover_gen, 0, line, col, 0.0, 0.0);
    let mut said = None;
    for message in run_task(asked) {
        if let Message::Hover(HoverMsg::InDocument { text, .. }) = &message {
            said = text.as_deref().map(formulas_in_dollars);
        }
        let _ = app.update(message);
    }
    let shown = app.proj.hover.as_ref().unwrap();
    assert_eq!(shown.prepared.is_empty(), said.is_none(), "{said:?}");
    (said, shown.summary.clone())
}

/// `text` with its formulas as they are written.
fn formulas_in_dollars(text: &str) -> String {
    crate::formula::parted(text)
        .into_iter()
        .map(|part| match crate::formula::Formula::of_word(part) {
            Some(formula) if formula.inline => format!("${}$", formula.tex),
            Some(formula) => format!("$${}$$", formula.tex),
            None => part.to_string(),
        })
        .collect()
}

/// What the Call Graph says of itself is what most of it is: a paper with a
/// script beside it has passages that refer to each other, and the script's
/// functions, not "functions" with "call edges"; and a program with a note in
/// it is spoken of as a program.
#[test]
fn a_call_graph_speaks_of_what_it_is_mostly_of() {
    let script = (
        "plot.py",
        "def axis():\n    pass\n\n\ndef plot():\n    axis()\n",
    );
    let said = |tag: &str, files: &[(&str, &str)]| {
        let (mut app, _) = calls_project(tag, files, true);
        app.graph_mode = true;
        let opened = app.update(Message::Graph(GraphMsg::OpenOverlay(Overlay::ProjectCalls)));
        settle_graphs(&mut app, opened);
        let drawn = crate::ui::calls_drawn(&app).expect("a map of it");
        let _ = app.update(Message::Graph(GraphMsg::OverlayViewToggle));
        let mut list =
            iced_test::simulator(crate::ui::project_graph_modal(&app, Overlay::ProjectCalls));
        let heads = ["MOST USED", "MOST CALLED (UNIQUE NAMES)"].map(|h| list.find(h).is_ok());
        drop(list);
        let listed = crate::ui::listed(&app, Overlay::ProjectCalls).expect("a list of it");
        ([drawn.functions, drawn.calls], listed, heads)
    };
    let mut files = PAPER.to_vec();
    files.push(script);
    let (drawn, listed, heads) = said("documents-beside-a-script", &files);
    assert_eq!(drawn, ["6 passages, 2 functions", "6 references"]);
    // (With the section nothing refers to, and the command, a definition of
    // the text's.)
    assert_eq!(listed, ["8 passages, 2 functions", "6 references"]);
    assert_eq!(heads, [true, false]);
    let note = "\\section{One}\\label{one}\nSee \\ref{two}.\n\\section{Two}\\label{two}\n";
    let code = "def a():\n    b()\n    c()\n\n\ndef b():\n    c()\n\n\ndef c():\n    pass\n";
    let (drawn, listed, heads) = said("documents-a-note", &[("a.py", code), ("note.tex", note)]);
    assert_eq!(drawn, ["3 functions, 2 passages", "4 call edges"]);
    assert_eq!(listed, ["3 functions, 2 passages", "4 call edges"]);
    assert_eq!(heads, [false, true]);
}

/// The pointer on a reference shows what it stands for: the theorem as it is
/// stated, its formulas with it, the work as it is cited, the command as it
/// is defined — with no server running, and from whichever file. On a
/// formula, the formula. And the peek stays while the pointer is on it.
#[test]
fn a_peek_in_a_latex_document_says_what_a_name_stands_for() {
    let (mut app, _) = calls_project("documents-peek", PAPER, true);
    open_synchronously(&mut app, "main.tex", None);
    let (theorem, _) = peek_at(&mut app, "thm:main", 2);
    assert_eq!(
        theorem.as_deref(),
        Some(
            "**Theorem (Triangle).** For a norm as in definition [Norm](<clew:proofs.tex:1>),\n\n\
             $$\\begin{equation} \\left\\lVert x + y \\right\\rVert \\le \
             \\left\\lVert x \\right\\rVert + \\left\\lVert y \\right\\rVert . \\end{equation}$$"
        )
    );
    let (work, _) = peek_at(&mut app, "knuth84", 0);
    assert_eq!(
        work.as_deref(),
        Some("**The TeXbook**\\\nDonald E. Knuth\\\n1984")
    );
    // On the command itself too: there is one reference in it.
    let (line, col) = place_of(&app, "\\cref{thm:main}", 1);
    let v = app.proj.panes[0].as_ref().unwrap();
    assert!(v.byte_at(line, crate::viewer::Col(col)).is_some());

    open_synchronously(&mut app, "proofs.tex", None);
    // The whole formula is one peek, but for the project's own command in it.
    let (formula, _) = peek_at(&mut app, "{0} = 0", 4);
    assert_eq!(
        formula.as_deref(),
        Some("$\\left\\lVert 0 \\right\\rVert = 0$")
    );
    let stays = |app: &App, needle: &str, into: usize| {
        let (line, col) = place_of(app, needle, into);
        app.on_peeked(0, app.proj.hover.as_ref().unwrap(), line, col)
    };
    assert!(stays(&app, "= 0\\)", 0));
    assert!(!stays(&app, "\\norm{0}", 1), "the command says its own");
    let (command, _) = peek_at(&mut app, "\\norm{0}", 2);
    assert_eq!(
        command.as_deref(),
        Some("```latex\n\\newcommand{\\norm}[1]{%\n  \\left\\lVert #1 \\right\\rVert\n}\n```")
    );
    // A formula of several lines, from the one the pointer is on.
    let (display, _) = peek_at(&mut app, "\\le \\norm{x}", 1);
    assert!(display.unwrap().contains("\\left\\lVert x + y"));
    assert!(stays(&app, "x + y}", 0));
    // Where a thing is named itself, and over the text: nothing.
    assert_eq!(peek_at(&mut app, "def:norm}\nA", 2), (None, None));
    assert_eq!(peek_at(&mut app, "For a norm as", 6), (None, None));
}

/// A word the project defines says what it is where the text uses it: by its
/// definition as it is set, or by the sentence that says so. Where it is
/// defined it says nothing, nor in a name that is something else.
#[test]
fn a_term_is_looked_up_where_the_text_uses_it() {
    let mut paper = PAPER.to_vec();
    paper[1].1 = r"\begin{definition}[Norm]\label{def:norm}
Of $x$, its length.
\end{definition}
A space is \define{full} if every sequence
in it that could have a limit has one.

Two norms, and fuller spaces, are \emph{full} by \label{full} them.
";
    let (mut app, root) = calls_project("documents-peek-term", &paper, true);
    let files = app.proj.project.as_ref().unwrap().files.clone();
    let _ = app.apply_docs(super::screen_tour::api_docs(&root, &files));
    open_synchronously(&mut app, "proofs.tex", None);
    let (norms, _) = peek_at(&mut app, "norms, and", 2);
    assert_eq!(
        norms.as_deref(),
        Some("**Definition (Norm).** Of $x$, its length.")
    );
    let (full, _) = peek_at(&mut app, "full} by", 1);
    assert_eq!(
        full.as_deref(),
        Some(
            "A space is **full** if every sequence in it that could have a limit has one \
             (proofs.tex:4)"
        )
    );
    // (The peek stays while the pointer is on the word.)
    let (line, col) = place_of(&app, "full} by", 3);
    assert!(app.on_peeked(0, app.proj.hover.as_ref().unwrap(), line, col));
    for (needle, into) in [
        ("full} if", 1),
        ("fuller", 1),
        ("full} them", 1),
        ("Norm]", 1),
    ] {
        assert_eq!(peek_at(&mut app, needle, into), (None, None), "{needle}");
    }
}

#[test]
fn a_peek_in_a_typst_document_says_what_a_name_stands_for() {
    let (mut app, _) = calls_project("documents-peek-typst", NOTE, true);
    open_synchronously(&mut app, "main.typ", None);
    let (theorem, _) = peek_at(&mut app, "@main", 2);
    assert_eq!(
        theorem.as_deref(),
        Some("**Theorem (Triangle).**\n\n$$\\|x+y\\|\\le \\|x\\|+\\|y\\|$$")
    );
    let (work, _) = peek_at(&mut app, "@knuth84", 2);
    assert!(work.unwrap().starts_with("**The TeXbook**"));
    // A formula's own function says its definition, with its comment; the
    // rest of the formula the formula.
    let (function, _) = peek_at(&mut app, "norm(x) >=", 1);
    assert_eq!(
        function.as_deref(),
        Some("The length of a vector.\n\n```typst\n#let norm(x) = $lr(|| #x ||)$\n```")
    );
    let (formula, _) = peek_at(&mut app, ">= 0", 0);
    assert_eq!(formula.as_deref(), Some("$\\|x\\|\\ge 0$"));
    open_synchronously(&mut app, "proofs.typ", None);
    let (figure, _) = peek_at(&mut app, "@ball", 1);
    assert_eq!(figure.as_deref(), Some("**Figure.** The ball"));
}

/// What a passage or a command is for, where it has been explained, stands
/// above what it says.
#[test]
fn a_peek_of_an_explained_passage_begins_with_its_explanation() {
    let (mut app, root) = calls_project("documents-peek-explained", PAPER, true);
    let node = |file: &str, name: &str| explain::Node::Function {
        file: root.join(file),
        name: name.to_string(),
        ordinal: 0,
    };
    for (file, name, said) in [
        ("proofs.tex", "Triangle", "Bounds the norm of a sum."),
        ("norms.sty", "\\norm", "Sets a norm."),
        ("main.tex", "Introduction", "Says what is proved."),
    ] {
        let explained = explain::Cached {
            calls: Vec::new(),
            summary: said.into(),
            prompt_hash: 1,
            detail: None,
            basis: None,
            language: None,
        };
        app.proj.explain.cache.insert(node(file, name), explained);
    }
    open_synchronously(&mut app, "main.tex", None);
    let (_, summary) = peek_at(&mut app, "thm:main", 2);
    assert_eq!(summary.as_deref(), Some("Bounds the norm of a sum."));
    // A word of the text that is also a section's title is a word.
    let (said, summary) = peek_at(&mut app, "We prove", 1);
    assert_eq!((said, summary), (None, None));
    open_synchronously(&mut app, "proofs.tex", None);
    let (_, summary) = peek_at(&mut app, "\\norm{0}", 2);
    assert_eq!(summary.as_deref(), Some("Sets a norm."));
}

/// Go to Definition follows a document's references with no server: to the
/// passage a label is on, the work a key cites, the command, the file a line
/// takes in, the picture it shows.
#[test]
fn go_to_definition_follows_a_documents_references() {
    let files: Vec<(&str, &str)> = PAPER
        .iter()
        .copied()
        .chain([
            (
                "figures.tex",
                "\\begin{figure}\n\\includegraphics{figures/ball}\n\\caption{The ball}\n\\end{figure}\n",
            ),
            ("figures/ball.pdf", "%PDF-1.4\n"),
        ])
        .collect();
    let (mut app, root) = calls_project("documents-definition", &files, true);
    let mut goes = |file: &str, needle: &str, into: usize| {
        open_in(&mut app, file);
        let (line, col) = place_of(&app, needle, into);
        let (to, line) = app.way_in_document(0, line, col)?;
        let rel = to.strip_prefix(&root).unwrap();
        Some((rel.to_str().unwrap().to_string(), line))
    };
    let at = |file: &str, line| Some((file.to_string(), line));
    assert_eq!(goes("main.tex", "thm:main", 3), at("proofs.tex", Some(5)));
    assert_eq!(goes("main.tex", "knuth84", 3), at("refs.bib", Some(1)));
    assert_eq!(goes("main.tex", "{proofs}", 2), at("proofs.tex", None));
    assert_eq!(goes("main.tex", "{norms}", 2), at("norms.sty", None));
    assert_eq!(goes("main.tex", "{refs}", 2), at("refs.bib", None));
    assert_eq!(goes("proofs.tex", "\\norm{0}", 2), at("norms.sty", Some(5)));
    assert_eq!(
        goes("figures.tex", "figures/ball", 2),
        at("figures/ball.pdf", None)
    );
    assert_eq!(goes("main.tex", "{article}", 2), None);
    assert_eq!(goes("main.tex", "We prove", 1), None);

    let (mut app, root) = calls_project("documents-definition-typst", NOTE, true);
    let mut goes = |file: &str, needle: &str, into: usize| {
        open_in(&mut app, file);
        let (line, col) = place_of(&app, needle, into);
        let (to, line) = app.way_in_document(0, line, col)?;
        let rel = to.strip_prefix(&root).unwrap();
        Some((rel.to_str().unwrap().to_string(), line))
    };
    assert_eq!(goes("main.typ", "@main", 2), at("proofs.typ", Some(3)));
    assert_eq!(goes("main.typ", "@knuth84", 2), at("refs.bib", Some(1)));
    assert_eq!(goes("main.typ", "norm(x)", 2), at("lib.typ", Some(2)));
    assert_eq!(goes("main.typ", "\"lib.typ\"", 2), at("lib.typ", None));
    assert_eq!(
        goes("main.typ", "\"proofs.typ\"", 2),
        at("proofs.typ", None)
    );
    assert_eq!(
        goes("main.typ", "figures/ball.svg", 2),
        at("figures/ball.svg", None)
    );
    assert_eq!(goes("proofs.typ", "@intro", 2), at("main.typ", Some(4)));
}

/// Find References of a label, a work or the passage a line begins lists
/// where each is referred to, with no server.
#[test]
fn find_references_lists_where_a_passage_is_referred_to() {
    let (mut app, _) = calls_project("documents-references", PAPER, true);
    let listed = |app: &mut App, file: &str, needle: &str, into: usize| {
        open_in(app, file);
        let (line, col) = place_of(app, needle, into);
        let asked = app.uses_in_document(0, line, col)?;
        app.proj.search.hits.clear();
        settle(app, asked);
        let hits = app.proj.search.hits.iter();
        Some(
            hits.map(|h| (h.rel.to_string(), h.line, h.preview.trim().to_string()))
                .collect::<Vec<_>>(),
        )
    };
    let at = |file: &str, line, text: &str| (file.to_string(), line, text.to_string());
    let norm = [
        at("proofs.tex", 6, "…orm as in \\cref{def:norm},"),
        at(
            "proofs.tex",
            13,
            "…:tri} and \\cref{def:norm}, \\(\\norm{0} = 0\\).",
        ),
    ];
    // By the label, by a reference, and by the line that begins it.
    for (needle, into) in [("{def:norm}\nA", 2), ("\\cref{def:norm}", 7), ("[Norm]", 2)] {
        assert_eq!(
            listed(&mut app, "proofs.tex", needle, into).as_deref(),
            Some(&norm[..]),
            "{needle}"
        );
    }
    assert_eq!(
        app.proj.search.listing.as_deref(),
        Some("References to “Norm”")
    );
    let cited = [at("main.tex", 7, "…in} after \\cite{knuth84}.")];
    assert_eq!(
        listed(&mut app, "main.tex", "knuth84", 2).as_deref(),
        Some(&cited[..])
    );
    assert_eq!(
        listed(&mut app, "refs.bib", "knuth84", 2).as_deref(),
        Some(&cited[..])
    );
    // A command's, and from where it is defined: in each formula written
    // with it.
    let lines = |hits: Option<Vec<(String, usize, String)>>| -> Vec<(String, usize)> {
        let hits = hits.unwrap().into_iter();
        hits.map(|(file, line, _)| (file, line)).collect()
    };
    let used = [2, 8, 8, 8, 13].map(|line| ("proofs.tex".to_string(), line));
    let by_use = listed(&mut app, "proofs.tex", "\\norm{0}", 2);
    assert_eq!(lines(by_use), used);
    let by_definition = listed(&mut app, "norms.sty", "\\newcommand", 2);
    assert_eq!(lines(by_definition), used);
    // Over the text there is nothing to list.
    assert_eq!(listed(&mut app, "main.tex", "We prove", 1), None);
}

/// The menu's rows in a document, with no server: each that has an answer
/// where it was opened can be pressed, and the rest are faded.
#[test]
fn the_menu_in_a_document_offers_what_has_an_answer() {
    let (mut app, root) = calls_project("documents-menu", PAPER, true);
    let menu = |app: &mut App, file: &str, needle: &str, into: usize| {
        open_in(app, file);
        let (line, col) = place_of(app, needle, into);
        let _ = app.on_context_menu_opened(0, line, col, 0.0, 0.0);
        let here = app.proj.context_menu.as_ref().unwrap().document.unwrap();
        (here.definition, here.references, here.calls, here.docs)
    };
    let reference = (true, true, true, false);
    assert_eq!(menu(&mut app, "main.tex", "thm:main", 2), reference);
    let word = (false, false, true, false);
    assert_eq!(menu(&mut app, "main.tex", "We prove", 1), word);
    let file = (true, false, true, false);
    assert_eq!(menu(&mut app, "main.tex", "{proofs}", 2), file);
    let work = (false, true, true, false);
    assert_eq!(menu(&mut app, "refs.bib", "knuth84", 1), work);
    let command = (true, true, true, true);
    assert_eq!(menu(&mut app, "proofs.tex", "\\norm{0}", 2), command);
    // No document: what its server answers.
    std::fs::write(root.join("notes.py"), "def f():\n    pass\n").unwrap();
    open_in(&mut app, "notes.py");
    let _ = app.on_context_menu_opened(0, 0, 5, 0.0, 0.0);
    assert!(app.proj.context_menu.as_ref().unwrap().document.is_none());
}

/// Call Hierarchy at a reference is of what it names, as at a call it is of
/// the function called; and at a passage's own beginning, of the passage.
#[test]
fn the_call_hierarchy_at_a_reference_is_of_what_it_names() {
    let (mut app, _) = calls_project("documents-hierarchy", PAPER, true);
    app.show_right_panel = false;
    let mut root_at = |file: &str, needle: &str, into: usize| {
        open_in(&mut app, file);
        let (line, col) = place_of(&app, needle, into);
        let _ = app.on_context_menu_opened(0, line, col, 0.0, 0.0);
        let asked = app.update(Message::Calls(CallsMsg::FromMenu));
        settle_graphs(&mut app, asked);
        let _ = app.update(Message::Noop);
        let tree = app.proj.call_graph.as_ref()?;
        Some(tree.root_name.clone())
    };
    // (The graph is built for the first of them.)
    let _ = root_at("main.tex", "thm:main", 2);
    let name = |name: &str| Some(name.to_string());
    assert_eq!(root_at("main.tex", "thm:main", 2), name("Triangle"));
    assert_eq!(root_at("main.tex", "knuth84", 2), name("knuth84"));
    assert_eq!(root_at("main.tex", "We prove", 2), name("Introduction"));
    assert_eq!(root_at("proofs.tex", "{theorem}[", 2), name("Triangle"));
    assert_eq!(
        root_at("proofs.tex", "\\cref{def:norm},\n", 8),
        name("Norm")
    );
}

/// What the peeks say all over a real project of documents, and how long
/// they hold up the window (PEEK_DIR; PEEK_SHOW, a part of a file's name:
/// what each says in it).
#[test]
#[ignore = "a sweep of a real folder's peeks (PEEK_DIR)"]
fn peeks_of_a_real_folder() {
    use clew_core::highlight::Lang;
    let Ok(dir) = std::env::var("PEEK_DIR") else {
        return;
    };
    let show = std::env::var("PEEK_SHOW").unwrap_or_default();
    let root = PathBuf::from(dir).canonicalize().unwrap();
    let mut app = blank_app();
    scan_synchronously(&mut app, root.clone());
    let files = app.proj.project.as_ref().unwrap().files.clone();
    let indexed = app.update(Message::Watch(WatchMsg::SymbolIndexDone {
        stamp: app.stamp(),
        indexed: index::build_indexed(&root, files.clone()),
    }));
    settle_imports(&mut app, indexed);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let mut kinds: std::collections::BTreeMap<&str, [usize; 3]> = Default::default();
    let (mut held, mut waited) = (Vec::new(), Vec::new());
    for file in files.iter() {
        let lang = highlight::detect(&file.abs).and_then(Lang::from_key);
        let Some(lang @ (Lang::Latex | Lang::Typst)) = lang else {
            continue;
        };
        open_in(&mut app, &file.rel);
        let source = app.proj.panes[0].as_ref().unwrap().source.clone();
        let Some(tree) = highlight::parse(&source, lang) else {
            continue;
        };
        let references = clew_core::passages::read(&source, &tree, lang).references;
        let shown = !show.is_empty() && file.rel.contains(&show);
        let step = match shown {
            true => 1,
            false => (references.len() / 12).max(1),
        };
        for reference in references.iter().step_by(step) {
            let before = &source[..reference.at];
            let line = before.matches('\n').count();
            let into = &before[before.rfind('\n').map_or(0, |n| n + 1)..];
            let col = crate::viewer::Col::from_offset(
                into,
                into.len(),
                crate::viewer::PositionEncoding::Utf8,
            );
            app.proj.hover = None;
            app.proj.hover_gen += 1;
            let hover_gen = app.proj.hover_gen;
            let started = std::time::Instant::now();
            let asked = app.on_hover_dwell(hover_gen, 0, line, col.0, 0.0, 0.0);
            held.push(started.elapsed());
            let started = std::time::Instant::now();
            let (mut named, mut said) = (false, None);
            for message in runtime.block_on(run_task_async(asked)) {
                if let Message::Hover(HoverMsg::InDocument { found, text, .. }) = message {
                    (named, said) = (found.is_some(), text);
                }
            }
            waited.push(started.elapsed());
            let kind = match reference.names {
                clew_core::passages::Names::Label => "label",
                clew_core::passages::Names::Work => "work",
                clew_core::passages::Names::Command => "command",
            };
            let count = kinds.entry(kind).or_default();
            count[0] += 1;
            count[1] += usize::from(named);
            count[2] += usize::from(said.is_some());
            if shown {
                println!("--- {}:{} {}", file.rel, line + 1, reference.name);
                println!(
                    "{}",
                    said.as_deref()
                        .map_or("(nothing)".into(), formulas_in_dollars)
                );
            }
        }
    }
    println!("kind: asked, over something, said something: {kinds:?}");
    for (what, mut times) in [("held", held), ("waited", waited)] {
        times.sort();
        let total: std::time::Duration = times.iter().sum();
        println!(
            "{what}: {} times, middle {:?}, longest {:?}, all {total:?}",
            times.len(),
            times.get(times.len() / 2),
            times.last()
        );
    }
}

/// Press the header's switch between the page and its source, and have the
/// page it asks for made.
fn turn(app: &mut App) {
    let _ = app.update(Message::Editor(EditorMsg::ToggleMarkdownSource(0)));
    app.settle_page(0);
    let _ = app.update(Message::Noop);
}

/// The block a jump went to in the page of the first pane, as its place in
/// the project; `None` with its source on screen, or at its beginning.
fn gone_to(app: &App) -> Option<(Option<String>, usize)> {
    let v = app.proj.panes[0].as_ref().unwrap();
    let place = v.shows_page()?.place_of(v.page.gone_to?)?;
    Some((place.file.as_deref().map(str::to_string), place.line))
}

/// A LaTeX or a Typst file opens as its source; its page is made when the
/// switch asks for it, the source on screen until it is there, and the files
/// of its language are read as pages from then on — but not a package, nor a
/// file of commands alone, whose switch does nothing.
#[test]
fn a_latex_file_is_read_as_its_page_when_asked_for() {
    let mut files = PAPER.to_vec();
    files.push((
        "commands.tex",
        "\\newcommand{\\R}{\\mathbb{R}}\n\\newcommand{\\ball}[1]{B(#1)}\n",
    ));
    let (mut app, _) = calls_project("documents-page", &files, true);
    open_synchronously(&mut app, "main.tex", None);
    let shown = |app: &App| {
        let v = app.proj.panes[0].as_ref().unwrap();
        (v.show_source, v.awaits_page(), v.shows_page().is_some())
    };
    assert_eq!(shown(&app), (true, false, false));
    assert!(app.proj.panes[0].as_ref().unwrap().page.asked.is_none());

    // Asked for: its source stands until the page is there.
    let _ = app.update(Message::Editor(EditorMsg::ToggleMarkdownSource(0)));
    assert_eq!(shown(&app), (true, false, false));
    assert!(app.proj.panes[0].as_ref().unwrap().page.asked.is_some());
    app.settle_page(0);
    let _ = app.update(Message::Noop);
    assert_eq!(shown(&app), (false, false, true));
    // What it takes in is in it, known by its own file.
    let v = app.proj.panes[0].as_ref().unwrap();
    let doc = v.shows_page().unwrap();
    assert!(doc.item_at(Some("proofs.tex"), 5).is_some());
    // Another message makes it no second time.
    let _ = app.update(Message::Noop);
    let v = app.proj.panes[0].as_ref().unwrap();
    assert!(v.page.asked.is_none());

    // The next one is read as its page at once, from its beginning.
    open_synchronously(&mut app, "proofs.tex", None);
    assert_eq!(shown(&app), (false, true, false));
    app.settle_page(0);
    assert_eq!(shown(&app), (false, false, true));
    // A package has none; a file of commands has nothing to make one of.
    open_synchronously(&mut app, "norms.sty", None);
    assert!(!app.proj.panes[0].as_ref().unwrap().has_page_made());
    open_synchronously(&mut app, "commands.tex", None);
    app.settle_page(0);
    assert_eq!(shown(&app), (true, false, false));
    let v = app.proj.panes[0].as_ref().unwrap();
    assert!(v.has_page_made() && app.has_no_page(v));
    turn(&mut app);
    assert_eq!(shown(&app), (true, false, false));

    // Turned back, the next one is read as its source again.
    open_synchronously(&mut app, "main.tex", None);
    app.settle_page(0);
    assert_eq!(shown(&app), (false, false, true));
    turn(&mut app);
    assert_eq!(shown(&app), (true, false, false));
    open_synchronously(&mut app, "proofs.tex", None);
    assert_eq!(shown(&app), (true, false, false));
    // Asked for and not, before it was there: its source, for good.
    let press = Message::Editor(EditorMsg::ToggleMarkdownSource(0));
    let _ = app.update(press.clone());
    let _ = app.update(press);
    app.settle_page(0);
    let _ = app.update(Message::Noop);
    assert_eq!(shown(&app), (true, false, false));
}

/// A jump to a line of a file read as its page goes to the block there, and
/// marks it; to what the page has nothing of — what a paper sets up before
/// its text, a command — to its source, the pages still what is read next.
/// A press on a reference, a listed work, goes there in the page, and Back
/// returns.
#[test]
fn a_jump_in_a_page_goes_to_the_block_there() {
    let (mut app, _) = calls_project("documents-page-jump", PAPER, true);
    open_synchronously(&mut app, "main.tex", None);
    turn(&mut app);
    let jump = |app: &mut App, line: usize| {
        let _ = app.update(Message::Editor(EditorMsg::OutlineJump(line)));
    };
    let introduction = line_at(&app, "\\section{Introduction}");
    let proofs = line_at(&app, "\\section{Proofs}");
    jump(&mut app, proofs);
    assert_eq!(gone_to(&app), Some((None, proofs)));
    // Where it takes a file in, what is in that.
    jump(&mut app, proofs + 1);
    assert_eq!(gone_to(&app), Some((Some("proofs.tex".into()), 1)));
    // Its first line is its beginning: no block of it.
    jump(&mut app, 1);
    assert_eq!(gone_to(&app), None);
    let v = app.proj.panes[0].as_ref().unwrap();
    assert!(v.shows_page().is_some());
    // Its second, the source's: the page has nothing of it.
    jump(&mut app, 2);
    let v = app.proj.panes[0].as_ref().unwrap();
    assert!(v.show_source);
    assert_eq!(v.target_line, Some(2));
    assert!(app.read_as_pages.contains("latex"));
    let toggled = app.update(Message::Editor(EditorMsg::ToggleMarkdownSource(0)));
    drop(toggled);
    let _ = app.update(Message::Noop);
    assert!(app.proj.panes[0].as_ref().unwrap().shows_page().is_some());

    // The reference to the theorem, as the page has it: to where it is
    // taken in, not out of the page.
    let press = |app: &mut App, url: &str| {
        let _ = app.update(Message::Editor(EditorMsg::PageLink {
            pane: 0,
            url: url.into(),
        }));
    };
    jump(&mut app, introduction);
    press(&mut app, "clew:proofs.tex:5");
    let rel = |app: &App| app.proj.panes[0].as_ref().unwrap().rel.clone();
    assert_eq!(rel(&app), "main.tex");
    assert_eq!(gone_to(&app), Some((Some("proofs.tex".into()), 5)));
    press(&mut app, "clew:refs.bib:1");
    assert_eq!(rel(&app), "main.tex");
    assert_eq!(gone_to(&app), Some((Some("refs.bib".into()), 1)));
    // A file it has nothing of opens.
    press(&mut app, "clew:norms.sty:5");
    let abs = app.proj.project.as_ref().unwrap().root.join("norms.sty");
    land_active_load(&mut app, abs, Some(5));
    assert_eq!(rel(&app), "norms.sty");
}

/// A Typst file's page, with what it includes, its figure, and the marks of
/// a block from a file it includes.
#[test]
fn a_typst_file_is_read_as_its_page() {
    let (mut app, _) = calls_project("documents-page-typst", NOTE, true);
    open_synchronously(&mut app, "main.typ", None);
    turn(&mut app);
    let v = app.proj.panes[0].as_ref().unwrap();
    let doc = v.shows_page().expect("its page").clone();
    let heading = doc.item_at(None, line_at(&app, "= Introduction")).unwrap();
    assert!(
        doc.item_at(Some("proofs.typ"), 3)
            .is_some_and(|at| at < heading)
    );
    let figure = doc.item_at(None, line_at(&app, "#figure(")).unwrap();
    assert!(figure > heading);
    // A file it only imports is no part of it.
    assert!(doc.item_at(Some("lib.typ"), 1).is_none());
    // The other language is read as it was.
    assert!(!app.read_as_pages.contains("latex"));

    // Written anew, the page stands until it is made again, and what is
    // marked in it is where its line is now.
    let _ = app.update(Message::Editor(EditorMsg::OutlineJump(line_at(
        &app, "#figure(",
    ))));
    let was = gone_to(&app).unwrap().1;
    let source = app.proj.panes[0].as_ref().unwrap().source.to_string();
    let longer = source.replace("By @main", "Words.\n\nBy @main");
    let v = app.proj.panes[0].as_mut().unwrap();
    v.reload(
        Arc::new(longer.clone()),
        crate::highlight::plain_lines(&longer),
    );
    assert!(v.shows_page().is_some());
    let _ = app.update(Message::Noop);
    assert!(app.proj.panes[0].as_ref().unwrap().page.asked.is_some());
    app.settle_page(0);
    let now = app.proj.panes[0].as_ref().unwrap().shows_page().unwrap();
    assert_eq!(now.items(), doc.items() + 1);
    assert_eq!(gone_to(&app), Some((None, was)));
}

/// The line (1-based) `needle` is on in the file of the first pane.
fn line_at(app: &App, needle: &str) -> usize {
    place_of(app, needle, 0).0 + 1
}

/// A link to another Markdown file's heading opens that file at it.
#[test]
fn a_link_to_a_heading_of_another_file_opens_there() {
    let files = [
        (
            "README.md",
            "# Start\n\nSee [the rest](docs/more.md#the-second-part).\n",
        ),
        (
            "docs/more.md",
            "# More\n\nWords.\n\n## The second part\n\nMore of them.\n",
        ),
    ];
    let (mut app, _) = calls_project("documents-heading", &files, true);
    open_synchronously(&mut app, "README.md", None);
    let _ = app.update(Message::Editor(EditorMsg::PageLink {
        pane: 0,
        url: "docs/more.md#the-second-part".into(),
    }));
    let abs = app.proj.project.as_ref().unwrap().root.join("docs/more.md");
    land_active_load(&mut app, abs, None);
    let v = app.proj.panes[0].as_ref().unwrap();
    assert_eq!(v.rel, "docs/more.md");
    assert_eq!(v.target_line, Some(5));
    assert_eq!(gone_to(&app), Some((None, 5)));
    // And of the file it is in.
    let _ = app.update(Message::Editor(EditorMsg::PageLink {
        pane: 0,
        url: "#more".into(),
    }));
    assert_eq!(app.proj.panes[0].as_ref().unwrap().target_line, Some(1));
    // A name it has not: the file itself.
    let _ = app.update(Message::Editor(EditorMsg::PageLink {
        pane: 0,
        url: "#nothing-so-called".into(),
    }));
    assert_eq!(app.proj.panes[0].as_ref().unwrap().rel, "docs/more.md");
}

/// What is compiled of a chapter is the book: the file that takes it in, up
/// to one that nothing takes in, the one with a class, the one called `main`
/// of two — and a document of its own is itself, whatever shows it.
#[test]
fn a_part_of_a_document_is_compiled_as_the_whole() {
    use crate::app::documents::whole::{main_of, mains};
    let class = "\\documentclass{book}\n";
    let files = [
        ("thesis.tex", format!("{class}\\input{{parts/all}}\n")),
        (
            "parts/all.tex",
            "\\input{parts/one}\n\\input{parts/two}\n".to_string(),
        ),
        (
            "parts/one.tex",
            "\\chapter{One}\n\\input{parts/fig}\n".to_string(),
        ),
        ("parts/two.tex", "\\chapter{Two}\n".to_string()),
        // A picture with a class of its own is compiled by itself.
        (
            "parts/fig.tex",
            "\\documentclass{standalone}\n\\begin{document}x\\end{document}\n".to_string(),
        ),
        // Another document of one of them, and what no document takes in.
        ("a4/main.tex", format!("{class}\\input{{../parts/two}}\n")),
        ("drafts.tex", "\\input{parts/two}\n".to_string()),
        ("macros.sty", "\\newcommand{\\R}{R}\n".to_string()),
        ("loose.tex", "\\section{Loose}\n".to_string()),
    ];
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(rel, text)| (*rel, text.as_str()))
        .collect();
    let (app, root) = calls_project("documents-mains", &files, true);
    let graph = &app.proj.import_graph;
    let of = |file: &str| -> Vec<String> {
        let mains = mains(graph, &root.join(file));
        let rel = |path: &PathBuf| path.strip_prefix(&root).unwrap().display().to_string();
        mains.iter().map(rel).collect()
    };
    assert_eq!(of("parts/one.tex"), ["thesis.tex"]);
    assert_eq!(of("parts/two.tex"), ["a4/main.tex", "thesis.tex"]);
    assert_eq!(of("parts/fig.tex"), ["parts/fig.tex"]);
    assert_eq!(of("thesis.tex"), ["thesis.tex"]);
    assert_eq!(of("loose.tex"), ["loose.tex"]);
    assert!(of("macros.sty").len() == 1 && of("no/such.rs").is_empty());
    let kept = root.join("thesis.tex");
    let two = root.join("parts/two.tex");
    assert_eq!(main_of(graph, &two, Some(&kept)), Some(kept));
    assert_eq!(
        main_of(graph, &two, Some(&two)),
        Some(root.join("a4/main.tex"))
    );
}

/// Typst's server is told which file the one being read is a part of, once
/// it is up, and again when that is another or the server is.
#[tokio::test]
async fn typsts_server_is_told_the_main_file() {
    let files = [
        (
            "book.typ",
            "#include \"chapters/one.typ\"\n#include \"chapters/two.typ\"\n",
        ),
        ("chapters/one.typ", "#import \"../lib.typ\": f\n= One\n"),
        ("chapters/two.typ", "= Two\n"),
        ("other/main.typ", "#include \"../chapters/two.typ\"\n"),
        ("lib.typ", "#let f(x) = x\n"),
    ];
    let (mut app, root) = calls_project("typst-main", &files, true);
    // (Opened before there is a server, which the opens would wait for.)
    let [two, lib, one] = ["chapters/two.typ", "lib.typ", "chapters/one.typ"].map(|file| {
        open_synchronously(&mut app, file, None);
        app.proj.panes[0].clone()
    });
    assert!(one.is_some());
    assert_eq!(app.proj.link.typst_main, None);
    let (client, mut told) = told_lsp_client(&root, "typst", serde_json::json!([])).await;
    app.lsp_gen.insert("typst".into(), 1);
    let slot = LspSlot::Ready(client);
    app.proj.link.lsp.insert("typst".into(), slot);
    let telling = app.update(Message::Noop);
    tokio::spawn(run_task_async(telling));
    let said = loop {
        let said = next_told(&mut told).await;
        if said["method"] == "workspace/executeCommand" {
            break said;
        }
    };
    assert_eq!(said["params"]["command"], "tinymist.pinMain");
    let book = root.join("book.typ");
    assert_eq!(said["params"]["arguments"][0], book.to_str().unwrap());

    let main = |app: &App| {
        app.proj
            .link
            .typst_main
            .as_ref()
            .map(|told| told.main.clone())
    };
    // Of two that take it in, the one it knows; a file that is loaded, and
    // no part of the text, is its own.
    let read = |app: &mut App, file: &Option<Viewer>| {
        app.proj.panes[0] = file.clone();
        let _ = app.update(Message::Noop);
    };
    read(&mut app, &two);
    assert_eq!(main(&app), Some(book));
    read(&mut app, &lib);
    assert_eq!(main(&app), Some(root.join("lib.typ")));
    read(&mut app, &two);
    assert_eq!(main(&app), Some(root.join("other/main.typ")));
    // Started again, it knows nothing.
    app.lsp_gen.insert("typst".into(), 2);
    assert!(app.sync_typst_main().is_some());
    assert!(app.sync_typst_main().is_none());
}

/// Run on any part of a document makes the whole of it: a chapter, a
/// style, the list of works it cites, the PDF made of it. Which of several
/// is the one that takes the part in, the one its comment names, the last
/// one made. Debug makes it too: there is no debugger to speak of.
#[test]
fn run_on_a_part_of_a_document_makes_the_whole() {
    let class = "\\documentclass{article}\n";
    let files = [
        (
            "main.tex",
            format!("{class}\\usepackage{{norms}}\n\\input{{parts/one}}\n\\bibliography{{refs}}\n"),
        ),
        ("norms.sty", "\\newcommand{\\R}{R}\n".to_string()),
        ("refs.bib", "@book{a, title = {A}}\n".to_string()),
        ("parts/one.tex", "\\section{One}\n".to_string()),
        // Taken in by nothing: one says what it is a part of.
        (
            "parts/loose.tex",
            "% !TEX root = ../main\n\\section{Loose}\n".to_string(),
        ),
        ("parts/lost.tex", "\\section{Lost}\n".to_string()),
        (
            "slides/talk.tex",
            format!("{class}\\input{{../parts/one}}\n"),
        ),
        ("build/main.pdf", "%PDF-1.4".to_string()),
        ("build/other.pdf", "%PDF-1.4".to_string()),
        (
            "book.typ",
            "#import \"lib.typ\": f\n#include \"two.typ\"\n".to_string(),
        ),
        ("two.typ", "= Two\n".to_string()),
        ("lib.typ", "#let f(x) = x\n".to_string()),
        ("spare.typ", "#let g(x) = x\n".to_string()),
    ];
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(rel, text)| (*rel, text.as_str()))
        .collect();
    let (mut app, root) = calls_project("documents-run", &files, true);
    // What Run makes with `file` open, and what the status line says where
    // it makes nothing.
    let mut made = |file: &str, debug: bool| -> Result<String, String> {
        app.proj.split = false;
        app.proj.active = 0;
        app.debug.session = None;
        app.debug.plan = None;
        open_in(&mut app, file);
        dismiss_overlays(&mut app);
        app.status.clear();
        let press = match debug {
            true => DebugMsg::Start,
            false => DebugMsg::Run,
        };
        let _ = app.update(Message::Debug(press));
        assert!(
            !app.status.contains("without the debugger"),
            "{}",
            app.status
        );
        let Some(plan) = app.debug.plan.as_ref() else {
            return Err(app.status.clone());
        };
        assert!(app.debug.no_debug, "{file}");
        let document = plan.document().expect("a document").to_string();
        // Its settings are the document's, whatever part was being read.
        let ran = app.debug.ran.as_ref().expect("a row of Run's");
        let row = crate::app::runchoice::RunTarget::File {
            rel: document.clone(),
        };
        assert_eq!(ran.target, Some(row), "{file}");
        assert_eq!(ran.subject.as_ref().unwrap().abs, root.join(&document));
        Ok(document)
    };
    for file in [
        "main.tex",
        "parts/one.tex",
        "norms.sty",
        "refs.bib",
        "parts/loose.tex",
    ] {
        assert_eq!(made(file, false).as_deref(), Ok("main.tex"), "{file}");
        assert_eq!(made(file, true).as_deref(), Ok("main.tex"), "{file}");
    }
    assert_eq!(made("build/main.pdf", false).as_deref(), Ok("main.tex"));
    assert_eq!(
        made("slides/talk.tex", false).as_deref(),
        Ok("slides/talk.tex")
    );
    for file in ["book.typ", "two.typ", "lib.typ"] {
        assert_eq!(made(file, false).as_deref(), Ok("book.typ"), "{file}");
    }
    for file in ["parts/lost.tex", "spare.typ", "build/other.pdf"] {
        let name = file.rsplit('/').next().unwrap();
        let said = format!("{name} has nothing to run.");
        assert_eq!(made(file, false), Err(said), "{file}");
    }

    // The last one made, of two that take the chapter in.
    app.debug.session = None;
    open_in(&mut app, "slides/talk.tex");
    let _ = app.update(Message::Debug(DebugMsg::Run));
    open_in(&mut app, "parts/one.tex");
    let target = app.reading_target();
    assert!(
        matches!(target, Some(crate::app::runchoice::RunTarget::File { rel }) if rel == "slides/talk.tex")
    );
}

/// A document is known by its class where that is in a file it begins with:
/// a preamble of its own, or the whole of a book that a few lines before it
/// set for another paper.
#[test]
fn a_document_may_begin_with_the_file_that_has_its_class() {
    let files = [
        (
            "paper.tex",
            "\\input{setup}\n\\begin{document}\n\\input{one}\n\\end{document}\n",
        ),
        (
            "setup.tex",
            "\\documentclass{article}\n\\title{On Bounds}\n\\newcommand{\\R}{\\mathbb{R}}\n",
        ),
        ("one.tex", "\\section{One}\nWords.\n\n\\input{drawing}\n"),
        (
            "drawing.tex",
            "\\documentclass{standalone}\n\\begin{document}\nx\n\\end{document}\n",
        ),
    ];
    let (mut app, root) = calls_project("documents-setup", &files, true);
    assert_eq!(app.documents_of_project(), [root.join("paper.tex")]);
    for (file, document) in [
        ("paper.tex", "paper.tex"),
        ("setup.tex", "paper.tex"),
        ("one.tex", "paper.tex"),
        ("drawing.tex", "drawing.tex"),
    ] {
        open_in(&mut app, file);
        let v = app.active_viewer().expect(file);
        assert_eq!(app.document_of(v), Some(root.join(document)), "{file}");
    }
    let texts = app.texts_of_project();
    assert!(texts["paper.tex"].document);
    assert!(!texts["setup.tex"].document && texts["setup.tex"].commands);
    assert!(!texts["one.tex"].document);

    // A book, and what sets it for other paper.
    let book = "\\documentclass{book}\n\\begin{document}\n\\input{one}\n\\end{document}\n";
    let files = [
        ("a4.tex", "\\def\\size{a4}\n\\input{main}\n"),
        ("letter.tex", "\\def\\size{letter}\n\\input{main}\n"),
        ("main.tex", book),
        ("one.tex", "\\chapter{One}\nWords.\n"),
    ];
    let (mut app, root) = calls_project("documents-papers", &files, true);
    assert_eq!(
        app.documents_of_project(),
        [root.join("a4.tex"), root.join("letter.tex")]
    );
    open_in(&mut app, "a4.tex");
    assert_eq!(
        app.document_of(app.active_viewer().unwrap()),
        Some(root.join("a4.tex"))
    );
    // Of a chapter it is the book, and the others are at hand.
    open_in(&mut app, "one.tex");
    assert_eq!(
        app.document_of(app.active_viewer().unwrap()),
        Some(root.join("main.tex"))
    );
    let over = crate::app::documents::whole::mains(&app.proj.import_graph, &root.join("one.tex"));
    assert_eq!(over.len(), 3);
    let texts = app.texts_of_project();
    assert!(texts["main.tex"].document && !texts["one.tex"].document);
}

/// The Overview is written from what a text is: its documents, its files as
/// they are read with the sections of each, and what it refers to the most.
#[test]
fn the_overview_is_told_of_a_text_in_its_order() {
    let files = [
        (
            "book.tex",
            "\\documentclass{book}\n\\title{On Bounds}\n\\begin{document}\n\\part{Basics}\n\
             \\input{zero}\n\\part{Use}\n\\input{all}\n\\end{document}\n",
        ),
        (
            "zero.tex",
            "\\chapter{Numbers}\nWords.\n\\section{Sums}\nWords.\n\\subsection{Small}\nWords.\n\
             \\begin{theorem}[Main]\\label{thm:main}\nA bound.\n\\end{theorem}\n",
        ),
        (
            "all.tex",
            "\\chapter{Bounds}\nBy \\ref{thm:main}.\n\\section{Uses}\nBy \\ref{thm:main} again.\n",
        ),
    ];
    let (mut app, _) = calls_project("documents-overview", &files, true);
    let opened = open_calls_unchecked(&mut app);
    settle_graphs(&mut app, opened);
    let inputs = app.gather_overview_inputs();
    assert!(inputs.of_texts);
    assert_eq!(inputs.entry_points, ["On Bounds (book.tex)"]);
    assert_eq!(
        inputs.call_paths,
        [
            "book.tex: Basics → Use",
            "zero.tex, in Basics: Numbers → Sums",
            "all.tex, in Use: Bounds → Uses",
        ]
    );
    assert_eq!(inputs.key_types, ["`Main` (zero.tex)"]);
    let told = app.gather_walkthrough_context();
    assert!(
        told.contains("\nDocuments:\n- On Bounds (book.tex)\n"),
        "{told}"
    );
    assert!(
        told.contains("order it is read:\n- book.tex: Basics → Use\n"),
        "{told}"
    );

    // With as much code as text, or less, it is told of as a text still.
    let files = [("paper.tex", PAPER[0].1), ("plot.py", "print(1)\n")];
    let (app, _) = calls_project("documents-overview-plot", &files, true);
    assert!(app.gather_overview_inputs().of_texts);
    let files = [
        ("paper.tex", PAPER[0].1),
        ("a.py", "x = 1\n"),
        ("b.py", "x = 1\n"),
    ];
    let (app, _) = calls_project("documents-overview-code", &files, true);
    assert!(!app.gather_overview_inputs().of_texts);
}

/// By hand: `ORDER_DIR=<folder>` prints what an overview of it is told, and
/// the documents Run offers.
#[test]
#[ignore = "reads a folder"]
fn the_order_of_a_real_folder() {
    let Some(dir) = std::env::var_os("ORDER_DIR") else {
        return;
    };
    let mut app = blank_app();
    let root = PathBuf::from(dir);
    scan_synchronously(&mut app, root.clone());
    let files = app.proj.project.as_ref().unwrap().files.clone();
    let indexed = app.update(Message::Watch(WatchMsg::SymbolIndexDone {
        stamp: app.stamp(),
        indexed: index::build_indexed(&root, files),
    }));
    settle_imports(&mut app, indexed);
    let opened = open_calls_unchecked(&mut app);
    settle_graphs(&mut app, opened);
    let begun = std::time::Instant::now();
    let inputs = app.gather_overview_inputs();
    println!("in {:?}, a text: {}", begun.elapsed(), inputs.of_texts);
    println!("Documents:\n  {}", inputs.entry_points.join("\n  "));
    println!("Order:\n  {}", inputs.call_paths.join("\n  "));
    println!("Referred to:\n  {}", inputs.key_types.join("\n  "));
    let begun = std::time::Instant::now();
    let offered = app.documents_of_project();
    println!("Run, in {:?}:", begun.elapsed());
    offered
        .iter()
        .for_each(|file| println!("  {}", app.rel_of(file)));
}

/// With no file open, Run makes a project's one document, and offers them
/// where there are several; not in a project of code with a paper in it.
#[test]
fn run_with_no_file_open_offers_the_documents() {
    use crate::app::runchoice::RunTarget;
    let class = "\\documentclass{article}\n";
    let chapter = format!("{class}\\input{{one}}\n");
    let files = [
        ("paper.tex", chapter.as_str()),
        ("one.tex", "\\section{One}\n"),
        ("plot.py", "print(1)\n"),
    ];
    let (app, _) = calls_project("documents-one", &files, true);
    let file = |rel: &str| RunTarget::File { rel: rel.into() };
    assert_eq!(app.reading_target(), Some(file("paper.tex")));

    let files = [
        ("talk/slides.tex", class),
        ("main.typ", "= One\n"),
        ("lib.typ", "#let f = 1\n"),
        ("notes.typ", "= Notes\n"),
    ];
    let (mut app, _) = calls_project("documents-several", &files, true);
    assert_eq!(app.reading_target(), None);
    let _ = app.update(Message::Debug(DebugMsg::Run));
    let chooser = app.proj.run_chooser.as_ref().expect("the menu");
    let rows: Vec<_> = chooser.rows.iter().map(|row| row.target.clone()).collect();
    assert_eq!(
        rows,
        [file("main.typ"), file("notes.typ"), file("talk/slides.tex")]
    );
    assert!(chooser.rows.iter().all(|row| !row.debugs));
    // Picked from it, it is made.
    let _ = app.run_choice(file("notes.typ"), None, true);
    assert_eq!(
        app.debug.plan.as_ref().and_then(|p| p.document()),
        Some("notes.typ")
    );

    let files = [
        ("docs/paper.tex", class),
        ("a.py", "print(1)\n"),
        ("b.py", "print(2)\n"),
    ];
    let (app, _) = calls_project("documents-beside-code", &files, true);
    assert_eq!(app.reading_target(), None);
}

/// The margin marks where a LaTeX document begins, and offers to run it —
/// with no debugger, and no breakpoint to set.
#[test]
fn a_document_has_a_run_mark_and_no_breakpoints() {
    let (mut app, root) = calls_project("documents-mark", PAPER, true);
    open_in(&mut app, "main.tex");
    dismiss_overlays(&mut app);
    let v = app.proj.panes[0].as_ref().unwrap();
    assert_eq!(app.run_marks(v), std::collections::HashSet::from([1]));
    assert_eq!(app.main_at(0, 1).as_deref(), Some("main.tex"));
    let _ = app.on_run_mark_clicked(0, 1, 0.0, 0.0);
    let menu = app.proj.context_menu.take().expect("the mark's menu");
    let run = menu.gutter.expect("what runs there");
    assert_eq!((run.main.as_deref(), run.debug), (Some("main.tex"), false));
    let _ = app.update(Message::Debug(DebugMsg::RunMain {
        line: 1,
        no_debug: true,
    }));
    assert_eq!(
        app.debug.plan.as_ref().and_then(|p| p.document()),
        Some("main.tex")
    );

    app.status.clear();
    let path = root.join("main.tex");
    let _ = app.update(Message::Debug(DebugMsg::BreakpointToggle {
        path: path.clone(),
        line: 4,
    }));
    assert!(!app.debug.breakpoints.contains_key(&path));
    assert_eq!(
        app.status,
        "A document has no debugger, so a breakpoint here would stop nothing."
    );
    open_in(&mut app, "proofs.tex");
    let v = app.proj.panes[0].as_ref().unwrap();
    assert!(app.run_marks(v).is_empty());
}

/// The run on screen says `lines`, then ends.
#[cfg(target_os = "macos")]
fn run_ends(app: &mut App, lines: &[&str], code: i64) {
    let event = |app: &mut App, event: dap::DapEvent| {
        let message = Message::Debug(DebugMsg::DapEvent {
            stamp: app.transport_stamp(),
            run: app.debug_run,
            event,
        });
        let task = app.update(message);
        drive(app, task, |m| {
            matches!(
                m,
                Message::Editor(
                    EditorMsg::FileLoaded { .. }
                        | EditorMsg::PdfOpened { .. }
                        | EditorMsg::PdfPageDrawn { .. }
                )
            )
        });
    };
    for line in lines {
        let output = dap::proto::Output {
            category: "stdout".into(),
            text: format!("{line}\n"),
        };
        event(app, dap::DapEvent::Output(output));
    }
    event(app, dap::DapEvent::Exited { code });
    event(app, dap::DapEvent::Terminated);
}

/// The PDF a run makes is shown beside the source, in the half that shows
/// one already or in the other, opened for it; the reader stays in the
/// source. Made again, its pages stand until they are drawn anew.
#[cfg(target_os = "macos")]
#[test]
fn a_documents_pdf_is_shown_beside_its_source() {
    use crate::editor::media::Body;
    let (mut app, root) = calls_project("documents-pdf", PAPER, true);
    open_in(&mut app, "proofs.tex");
    dismiss_overlays(&mut app);
    let pdf = root.join("build/main.pdf");
    std::fs::create_dir_all(root.join("build")).unwrap();
    let write = |pages: &[(u32, u32)]| {
        std::fs::write(&pdf, crate::editor::pdf::sample(pages)).unwrap();
    };
    let shown = |app: &App| -> Vec<String> {
        let panes = if app.proj.split { 2 } else { 1 };
        let panes = app.proj.panes[..panes].iter();
        panes
            .map(|pane| pane.as_ref().map_or_else(String::new, |v| v.rel.clone()))
            .collect()
    };
    let run = |app: &mut App| {
        let _ = app.update(Message::Debug(DebugMsg::Run));
        assert_eq!(
            app.debug.plan.as_ref().and_then(|p| p.document()),
            Some("main.tex")
        );
    };
    let said = "Output written on build/main.pdf (1 page, 800 bytes).";

    // A run that made none shows none.
    run(&mut app);
    run_ends(
        &mut app,
        &["pdflatex main.tex", "./main.tex:9: Emergency stop."],
        12,
    );
    assert_eq!(shown(&app), ["proofs.tex"]);

    // Made after errors, it is shown all the same.
    write(&[(300, 500)]);
    run(&mut app);
    app.code_focused = false;
    run_ends(
        &mut app,
        &["./main.tex:5: Undefined control sequence.", said, ""],
        12,
    );
    assert_eq!(shown(&app), ["proofs.tex", "build/main.pdf"]);
    assert_eq!(app.proj.active, 0, "the reader stays in the source");
    assert!(!app.code_focused, "nor do the keys go anywhere");
    assert!(app.status.is_empty(), "{}", app.status);
    let body = |app: &App| match &app.proj.panes[1]
        .as_ref()
        .unwrap()
        .media
        .as_ref()
        .unwrap()
        .body
    {
        Body::Pdf(pdf) => pdf.clone(),
        _ => panic!("a PDF"),
    };
    assert_eq!(body(&app).pages.len(), 1);
    let measured = app.update(Message::Editor(EditorMsg::MediaRoom {
        pane: 1,
        room: iced::Size::new(500.0, 400.0),
    }));
    drive(&mut app, measured, |m| {
        matches!(m, Message::Editor(EditorMsg::PdfPageDrawn { .. }))
    });
    assert!(body(&app).drawn.contains_key(&0));

    // Read while it is being written, it is as it was; then as it is now,
    // each page as it was drawn until it is drawn again.
    let refreshed = |app: &mut App, bytes: Vec<u8>| {
        let body = clew_protocol::FileBody::Pdf { bytes };
        app.refresh_file_data(&pdf, 100, body)
    };
    let opened = |m: &Message| matches!(m, Message::Editor(EditorMsg::PdfOpened { .. }));
    let whole = crate::editor::pdf::sample(&[(300, 500), (300, 500)]);
    let task = refreshed(&mut app, whole[..40].to_vec());
    drive(&mut app, task, opened);
    assert_eq!(body(&app).pages.len(), 1);
    assert!(body(&app).drawn.contains_key(&0) && body(&app).asked.is_empty());
    let task = refreshed(&mut app, whole);
    drive(&mut app, task, opened);
    let now = body(&app);
    assert_eq!(now.pages.len(), 2);
    assert_eq!(
        now.drawn.get(&0).map(|(width, _)| *width),
        Some(0),
        "as it was drawn"
    );
    assert!(
        now.asked.contains_key(&0) && now.asked.contains_key(&1),
        "and asked for anew"
    );

    // Run again with it on screen: read again where it stands.
    write(&[(300, 500), (300, 500), (300, 500)]);
    run(&mut app);
    run_ends(&mut app, &["pdflatex main.tex", said], 0);
    assert_eq!(shown(&app), ["proofs.tex", "build/main.pdf"]);
    assert_eq!(body(&app).pages.len(), 3);

    // The half being read is never taken, nor is the reader brought back
    // from a page they have gone to; one still on the page Run was pressed
    // on is shown it.
    let _ = app.update(Message::Editor(EditorMsg::ClosePane(1)));
    open_in(&mut app, "norms.sty");
    run(&mut app);
    app.proj.overview.showing = true;
    run_ends(&mut app, &[said], 0);
    assert_eq!(shown(&app), ["norms.sty"]);
    assert!(app.proj.overview.showing);
    run(&mut app);
    run_ends(&mut app, &[said], 0);
    assert_eq!(shown(&app), ["norms.sty", "build/main.pdf"]);
    assert!(!app.proj.overview.showing);

    // Another document's PDF in the split's first half gives way to it.
    app.proj.panes.swap(0, 1);
    app.proj.active = 1;
    let other = app.proj.panes[0].as_mut().unwrap();
    other.abs = root.join("other.pdf");
    other.rel = "other.pdf".into();
    run(&mut app);
    run_ends(
        &mut app,
        &["main.pdf is up to date.", "build/main.pdf is up to date."],
        0,
    );
    assert_eq!(shown(&app), ["build/main.pdf", "norms.sty"]);
    assert_eq!(app.proj.active, 1);
}

/// A text is not indented as code is: its sections fold under their
/// headings, and are pinned over what is read in them; and Skim, which
/// folds a program's bodies, folds its proofs and the text of its sections,
/// and leaves what is stated.
#[test]
fn a_documents_sections_fold_and_skim_leaves_what_is_stated() {
    let text = "\\section{One}\nText.\n\nMore.\n\n\\section{Two}\nIt holds:\n\
        \\begin{theorem}[Main]\nTrue.\n\\end{theorem}\n\
        \\begin{proof}\nAs said.\nSo.\nAnd so.\nAll.\n\\end{proof}\n";
    // (A list of works has nothing a skim would leave out.)
    let works = "@book{a,\n  title = {A},\n}\n";
    let files = [("main.tex", text), ("refs.bib", works)];
    let (mut app, _) = calls_project("documents-folds", &files, false);
    open_synchronously(&mut app, "refs.bib", None);
    assert_eq!(app.skim_state(), None);
    open_synchronously(&mut app, "main.tex", None);
    let shown = |app: &App| -> Vec<String> {
        let v = app.active_viewer().unwrap();
        let lines: Vec<&str> = v.source.lines().collect();
        (0..v.content_rows())
            .map(|row| lines[v.line_at_row(row)].to_string())
            .collect()
    };
    let v = app.active_viewer().unwrap();
    assert_eq!(v.fold_at(0), Some((0, 3)));
    assert_eq!(v.fold_at(5), Some((5, 15)));
    assert_eq!(app.skim_state(), Some(false));
    let _ = app.update(Message::Editor(EditorMsg::SkimFile));
    assert_eq!(app.skim_state(), Some(true));
    assert_eq!(
        shown(&app),
        [
            "\\section{One}",
            "",
            "\\section{Two}",
            "It holds:",
            "\\begin{theorem}[Main]",
            "True.",
            "\\end{theorem}",
            "\\begin{proof}",
            "\\end{proof}",
        ]
    );
    let _ = app.update(Message::Editor(EditorMsg::SkimFile));
    assert_eq!(app.skim_state(), Some(false));
    assert_eq!(shown(&app).len(), text.lines().count());
    // In the proof, its section and it are pinned.
    let v = app.active_viewer().unwrap();
    assert_eq!(v.sticky_at_row(11), [5, 10]);
}

/// The maps of a book follow its text: the Architecture is its document and
/// its chapters as they are read, for the people who read it, a reference
/// from one to another drawn only once one is pointed at; the Roadmap leads
/// from chapter to chapter, and in one through its sections. What sets it
/// comes after, and a command that is short for a line is nothing to read.
#[test]
fn a_books_maps_follow_its_text() {
    use crate::archlevel::{Band, What};
    let chapter = |title: &str, rest: &str| format!("\\chapter{{{title}}}\n{rest}\n");
    let files = [
        (
            "book.tex",
            "\\documentclass{book}\n\\usepackage{own}\n\\title{On Sets}\n\\begin{document}\n\\maketitle\n\
             \\include{sets}\n\\include{maps}\n\\include{axioms}\n\\end{document}\n"
                .to_string(),
        ),
        ("own.sty", "\\ProvidesPackage{own}\n\\newcommand{\\R}{\\mathbb{R}}\n".to_string()),
        (
            "axioms.tex",
            chapter("Axioms", "What we took as given in \\cref{def:set}."),
        ),
        (
            "maps.tex",
            chapter(
                "Maps",
                "Between sets.\n\\section{One to One}\n\\begin{theorem}[Cantor]\\label{thm:cantor}\nNone is onto.\n\
                 \\end{theorem}\n\\begin{proof}\nBy \\cref{def:set}.\n\\end{proof}\n\\section{Onto}\nAnd the rest.",
            ),
        ),
        (
            "sets.tex",
            chapter("Sets", "\\begin{definition}[Set]\\label{def:set}\nMany as one.\n\\end{definition}"),
        ),
    ];
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(rel, text)| (*rel, text.as_str()))
        .collect();
    let (mut app, _) = calls_project("documents-maps", &files, true);

    let shown = app.update(Message::Arch(ArchMsg::Show));
    settle_graphs(&mut app, shown);
    let level = app.proj.arch.level.clone().expect("the system's level");
    assert!(level.is_of_texts());
    let inside = level
        .in_band(Band::Inside)
        .into_iter()
        .map(|n| &level.nodes[n]);
    let said: Vec<(&str, Option<&str>)> = inside
        .map(|n| (n.name.as_str(), n.about.as_deref()))
        .collect();
    assert_eq!(
        said,
        [
            ("book.tex", Some("On Sets")),
            ("sets.tex", Some("Sets")),
            ("maps.tex", Some("Maps")),
            ("axioms.tex", Some("Axioms")),
            ("own.sty", None),
        ]
    );
    let outside = level
        .nodes
        .iter()
        .find(|n| matches!(n.what, What::Outside { .. }));
    assert!(outside.is_some(), "those who read it");
    let edge = |from: &str, to: &str| {
        let at = |name: &str| level.nodes.iter().position(|n| n.name == name);
        let (from, to) = (at(from)?, at(to)?);
        level
            .edges
            .iter()
            .find(|e| (e.from, e.to) == (from, to))
            .map(|e| e.aside)
    };
    assert_eq!(edge("book.tex", "maps.tex"), Some(false));
    assert_eq!(edge("maps.tex", "sets.tex"), Some(true), "a reference");
    assert_eq!(edge("sets.tex", "maps.tex"), None);

    let shown = app.update(Message::Road(RoadMsg::Show));
    settle_graphs(&mut app, shown);
    let names = |app: &App| -> Vec<String> {
        let map = app.proj.road.map.as_ref().expect("a level");
        map.order
            .iter()
            .map(|&n| map.stops[n].name.clone())
            .collect()
    };
    assert_eq!(
        names(&app),
        ["book.tex", "sets.tex", "maps.tex", "axioms.tex"]
    );
    let map = app.proj.road.map.clone().unwrap();
    let at_rest = map.roads.iter().filter(|e| !e.aside);
    let order: Vec<(usize, usize)> = map.order.windows(2).map(|two| (two[0], two[1])).collect();
    assert_eq!(at_rest.map(|e| (e.from, e.to)).collect::<Vec<_>>(), order);

    let maps = map.stops.iter().position(|s| s.name == "maps.tex").unwrap();
    let entered = app.update(Message::Road(RoadMsg::Enter(maps)));
    settle_graphs(&mut app, entered);
    let map = app.proj.road.map.as_ref().unwrap();
    let rows: Vec<Vec<&str>> = map
        .stages
        .iter()
        .map(|stage| {
            stage
                .stops
                .iter()
                .map(|&n| map.stops[n].name.as_str())
                .collect()
        })
        .collect();
    assert_eq!(rows[0], ["Maps"], "{rows:?}");
    assert_eq!(rows[1][..2], ["One to One", "Cantor"], "{rows:?}");
    assert_eq!(rows[2], ["Onto"], "{rows:?}");
}

/// A paper beside the code it is about is one of the project's parts: the
/// code is read as its own roads lead, and the paper as it was written once
/// it is gone into.
#[test]
fn a_paper_beside_code_leaves_the_code_its_roads() {
    let part = |title: &str| format!("\\section{{{title}}}\nAs measured.\n");
    let (tides, method) = (part("Tides"), part("Method"));
    let files = [
        (
            "src/app.py",
            "from store import load\n\n\ndef run():\n    return load()\n",
        ),
        (
            "src/store.py",
            "def load():\n    return 1\n\n\ndef drop():\n    return 0\n",
        ),
        ("src/shape.py", "def area():\n    return 2\n"),
        ("src/plot.py", "def draw():\n    return 3\n"),
        (
            "paper/main.tex",
            "\\documentclass{article}\n\\begin{document}\n\\input{tides}\n\\input{method}\n\\end{document}\n",
        ),
        ("paper/tides.tex", tides.as_str()),
        ("paper/method.tex", method.as_str()),
    ];
    let (mut app, _) = calls_project("documents-beside", &files, true);
    let shown = app.update(Message::Road(RoadMsg::Show));
    settle_graphs(&mut app, shown);
    let map = app.proj.road.map.clone().expect("a level");
    let roads: Vec<(&str, &str)> = map
        .roads
        .iter()
        .map(|e| {
            (
                map.stops[e.from].name.as_str(),
                map.stops[e.to].name.as_str(),
            )
        })
        .collect();
    assert!(roads.contains(&("app.py", "store.py")), "{roads:?}");
    assert_eq!(map.drawn, crate::roadmap::Drawn::ByRoads);
}
