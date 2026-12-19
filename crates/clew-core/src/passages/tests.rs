use super::*;
use crate::passages::pointed::{What, pointed};

/// A project of `files`, each with the files it loads.
struct Project {
    files: Vec<(PathBuf, String)>,
    symbols: Vec<(PathBuf, Vec<Symbol>)>,
    calls: Vec<FileCalls>,
    scope: HashMap<PathBuf, HashSet<PathBuf>>,
}

impl Project {
    fn of(files: &[(&str, &str, &[&str])]) -> Project {
        let read = files.iter().map(|(path, source, _)| {
            let key = crate::highlight::detect(Path::new(path)).expect("a language");
            let source = source.replace('‸', "");
            (PathBuf::from(path), crate::outline::extract(&source, key))
        });
        let scope = files.iter().map(|(path, _, loads)| {
            let loads = loads.iter().map(PathBuf::from).collect();
            (PathBuf::from(path), loads)
        });
        Project {
            files: files
                .iter()
                .map(|(path, source, _)| (PathBuf::from(path), source.to_string()))
                .collect(),
            symbols: read.collect(),
            calls: files
                .iter()
                .filter_map(|(path, source, _)| {
                    FileCalls::read(Path::new(path), &source.replace('‸', ""))
                })
                .collect(),
            scope: scope.collect(),
        }
    }

    /// What the name at `‸` in the one file that has it stands for, as
    /// `file:line name`.
    fn meant(&self) -> Option<String> {
        let (file, marked) = self
            .files
            .iter()
            .find(|(_, source)| source.contains('‸'))
            .expect("a place");
        let at = marked.find('‸').expect("a place");
        let source = marked.replace('‸', "");
        let lang = crate::highlight::detect(file)
            .and_then(Lang::from_key)
            .expect("a language");
        let reference = pointed(&source, lang, at)
            .into_iter()
            .find_map(|p| match p.what {
                What::Name(reference) => Some(reference),
                _ => None,
            })
            .expect("a name");
        let nodes = self.symbols.iter().flat_map(|(file, symbols)| {
            symbols.iter().map(move |s| Target {
                name: &s.name,
                kind: &s.kind,
                file,
                line: s.line,
            })
        });
        let found = named(&reference, file, lang, nodes, &self.calls, || &self.scope)?;
        Some(format!(
            "{}:{} {}",
            found.file.display(),
            found.line,
            found.name
        ))
    }
}

/// What the name at `‸` in `files` stands for.
fn meant(files: &[(&str, &str, &[&str])]) -> Option<String> {
    Project::of(files).meant()
}

#[test]
fn a_label_names_the_passage_it_is_on() {
    let paper = "\\begin{document}\n\\section{Bounds}\n\\begin{theorem}[Main]\n\\label{thm:main}x\n\\end{theorem}\nBy \\ref{thm:m‸ain}.\n\\end{document}";
    assert_eq!(meant(&[("a.tex", paper, &[])]), Some("a.tex:3 Main".into()));
    // In another file of it.
    let part = "By \\cref{sec:a, thm:m‸ain}.";
    let whole = paper.replace('‸', "");
    assert_eq!(
        meant(&[("a.tex", &whole, &["part.tex"]), ("part.tex", part, &[])]),
        Some("a.tex:3 Main".into())
    );
    assert_eq!(meant(&[("a.tex", "By \\ref{thm:m‸ain}.", &[])]), None);
    let typst = "= Bounds <sec:bounds>\nSee @sec:bo‸unds.";
    assert_eq!(
        meant(&[("a.typ", typst, &[])]),
        Some("a.typ:1 Bounds".into())
    );
    // A label of another language's is none of its own.
    assert_eq!(
        meant(&[("a.typ", "See @thm:m‸ain.", &[]), ("b.tex", &whole, &[]),]),
        None
    );
}

#[test]
fn a_label_two_papers_give_is_the_one_of_the_same_paper() {
    let intro = |at: &str| format!("\\section{{Of {at}}}\\label{{sec:intro}}\n");
    let (one, two) = (intro("one"), intro("two"));
    let by = "As \\ref{sec:int‸ro} says.";
    // Its own file's first.
    let own = format!("\n{}{by}", intro("own"));
    assert_eq!(
        meant(&[("one/a.tex", &one, &[]), ("two/b.tex", &own, &[])]),
        Some("two/b.tex:2 Of own".into())
    );
    // Then the one of the files that make one document, however far.
    let files: [(&str, &str, &[&str]); 4] = [
        (
            "main.tex",
            "\\input{far/one}\\input{near/by}",
            &["far/one.tex", "near/by.tex"],
        ),
        ("far/one.tex", &one, &[]),
        ("near/two.tex", &two, &[]),
        ("near/by.tex", by, &[]),
    ];
    assert_eq!(meant(&files), Some("far/one.tex:1 Of one".into()));
    // Then the nearest, and neither of two as near.
    let files: [(&str, &str, &[&str]); 3] = [
        ("one/a.tex", &one, &[]),
        ("two/b.tex", &two, &[]),
        ("two/c.tex", by, &[]),
    ];
    assert_eq!(meant(&files), Some("two/b.tex:1 Of two".into()));
    let files: [(&str, &str, &[&str]); 3] = [
        ("one/a.tex", &one, &[]),
        ("two/b.tex", &two, &[]),
        ("three/c.tex", by, &[]),
    ];
    assert_eq!(meant(&files), None);
}

#[test]
fn a_work_is_cited_from_either_language() {
    let works =
        "@article{knuth84,\n  title = {Literate Programming},\n}\n@book{lamport94, title={LaTeX}}";
    assert_eq!(
        meant(&[
            ("a.tex", "See \\citep[p.~2]{lam‸port94}.", &["refs.bib"]),
            ("refs.bib", works, &[]),
        ]),
        Some("refs.bib:4 lamport94".into())
    );
    assert_eq!(
        meant(&[
            ("a.typ", "See @knu‸th84.", &["refs.bib"]),
            ("refs.bib", works, &[]),
        ]),
        Some("refs.bib:1 knuth84".into())
    );
    // A label of that name is nearer to a Typst reference than a work.
    assert_eq!(
        meant(&[
            ("a.typ", "= Knuth <knuth84>\nSee @knu‸th84.", &["refs.bib"]),
            ("refs.bib", works, &[]),
        ]),
        Some("a.typ:1 Knuth".into())
    );
}

#[test]
fn a_command_is_the_one_its_file_loads() {
    let style = "\\newcommand{\\norm}[1]{\\lVert #1 \\rVert}\n\\newtheorem{lem}{Lemma}";
    assert_eq!(
        meant(&[
            ("a.tex", "$\\no‸rm{x}$", &["norms.sty"]),
            ("norms.sty", style, &[]),
        ]),
        Some("norms.sty:1 \\norm".into())
    );
    assert_eq!(
        meant(&[
            ("a.tex", "\\begin{le‸m}x\\end{lem}", &["norms.sty"]),
            ("norms.sty", style, &[]),
        ]),
        Some("norms.sty:2 lem".into())
    );
    // Typst's is known only where its file is loaded, and by its module.
    let lib = "#let theorem(body) = block(body)\n#let mark = 2";
    assert_eq!(
        meant(&[
            (
                "a.typ",
                "#import \"lib.typ\": *\n#the‸orem[x]",
                &["lib.typ"]
            ),
            ("lib.typ", lib, &[]),
        ]),
        Some("lib.typ:1 theorem".into())
    );
    assert_eq!(
        meant(&[("a.typ", "#the‸orem[x]", &[]), ("lib.typ", lib, &[]),]),
        None
    );
    assert_eq!(
        meant(&[
            (
                "a.typ",
                "#import \"lib.typ\"\n#lib.the‸orem[x]",
                &["lib.typ"]
            ),
            ("lib.typ", lib, &[]),
            ("other.typ", lib, &[]),
        ]),
        Some("lib.typ:1 theorem".into())
    );
}

/// A document's title is what it gives its class, its template or Typst
/// itself, in plain words.
#[test]
fn a_document_says_its_title() {
    let said = |source: &str, lang: Lang| title(source, lang).unwrap_or_default();
    for (source, name) in [
        (
            "\\documentclass{book}\n\\title{\\Huge\\textbf{On \\emph{Trees}}\\\\ and Roots\\thanks{Us.}}",
            "On Trees and Roots",
        ),
        (
            "\\title[Short]{The $n$-th Root}\\begin{document}\\maketitle",
            "The n-th Root",
        ),
        // One told its class among other things, or the PDF alone.
        (
            "\\sjtusetup{info = {title = {A Thesis}, title* = {B}}}\\begin{document}",
            "A Thesis",
        ),
        (
            "\\hypersetup{pdftitle={Homotopy}}\n\\begin{document}",
            "Homotopy",
        ),
        // Neither a command's own, nor a box's in the text.
        (
            "\\newcommand{\\cover}[1]{\\title{#1}}\\begin{document}\\end{document}",
            "",
        ),
        (
            "\\begin{document}\\begin{tcolorbox}[title={A Box}]x\\end{tcolorbox}\\end{document}",
            "",
        ),
        ("\\title{}", ""),
    ] {
        assert_eq!(said(source, Lang::Latex), name, "{source}");
    }
    for (source, name) in [
        (
            "#set document(title: [On _Trees_], author: \"A\")\n= One",
            "On Trees",
        ),
        (
            "#import \"t.typ\": *\n#show: paper.with(\n  title: \"On\\nTrees\",\n  authors: (),\n)\n",
            "On Trees",
        ),
        (
            "#show: body => thesis(subtitle: [No], ctitle: [On Trees], body)",
            "On Trees",
        ),
        (
            "#paper(title: [On Trees], authors: (\"A\",))[Text]",
            "On Trees",
        ),
        ("#title[On Trees]\n\nText", "On Trees"),
        // A figure's, a list's: not the document's.
        (
            "#outline(title: [Contents])\n#show heading: it => block(title: [No])",
            "",
        ),
        ("#let paper(title: [No], authors: ()) = title", ""),
        ("#show: paper.with(title: title)", ""),
    ] {
        assert_eq!(said(source, Lang::Typst), name, "{source}");
    }
}
