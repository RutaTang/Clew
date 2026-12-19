//! LaTeX and BibTeX, as Clew reads them.
//!
//! By code of Clew's own, with no grammar: what a LaTeX file means is
//! decided as it runs — a command may change what a brace is — and a
//! grammar that does not follow it loses its place. The one there is (44 MB
//! of C) read a quarter of an ordinary guide to LaTeX as errors, and with
//! each error what came after it. So a file is cut into its pieces as TeX
//! would cut it ([`read`]): what is taken as written stays whole, a formula
//! left open ends with its paragraph and an environment with the section —
//! a slip costs its own paragraph, and nothing else.
//!
//! What a file holds is the same as of any document ([`crate::passages`]):
//! [`document`], and [`bibliography`] of a `.bib` file. How it is drawn in
//! the editor is [`mod@shade`]'s.

use std::cmp::Reverse;
use std::path::{Component, Path, PathBuf};

mod bib;
mod expand;
mod letters;
mod marked;
mod outline;
mod packages;
mod page;
mod plain;
mod pointed;
pub mod read;
mod shade;
mod symbols;
mod title;

pub use bib::{Entry, bibliography, entries};
pub use expand::Commands;
pub(crate) use expand::join as joined_tex;
pub(crate) use letters::letters;
pub(crate) use marked::marked;
pub use outline::{BIBLIOGRAPHY, CLASS, PACKAGE, PART_OF, PERHAPS, VERBATIM, document, statement};
pub(crate) use outline::{loaded, sentence, statement_kind, statement_name};
pub use page::page;
pub(crate) use plain::spaced;
pub use pointed::pointed;
pub(crate) use shade::{PLAIN, Shades, shade, shade_bibliography};
pub(crate) use symbols::{doubled, lowered, raised, sign as sign_of};
pub(crate) use title::title;

/// How much of `text`, a passage, states it: the environment it begins with,
/// and not the proof after it. All of it where it begins with none.
pub(crate) fn stated(text: &str) -> usize {
    let reading = read::Reading::new(text);
    let first = reading.environments.iter().find(|e| e.begin == 0);
    let last = first.and_then(|e| reading.tokens.get(e.after.checked_sub(1)?));
    last.map_or(text.len(), |token| token.end)
}

/// Whether the command `name` only sets a document up: one that defines
/// another, loads a package, changes a length.
pub(crate) fn is_set_up(name: &str) -> bool {
    read::defines(name)
        || matches!(
            name,
            "usepackage"
                | "RequirePackage"
                | "PassOptionsToPackage"
                | "documentclass"
                | "LoadClass"
                | "PassOptionsToClass"
                | "input"
                | "include"
                | "begin"
                | "end"
                | "makeatletter"
                | "makeatother"
                | "setlength"
                | "addtolength"
                | "setcounter"
                | "addtocounter"
                | "renewenvironment"
                | "hypersetup"
                | "geometry"
        )
}

/// The 1-based line a document begins on: its `\documentclass`'s, not one
/// a book on LaTeX prints as it is written. `None` for a part of a document,
/// and for its settings, whose text begins in the file that takes them in.
pub fn class_line(source: &str) -> Option<usize> {
    // (Most files of a book are its chapters.)
    let begins = ["\\documentclass", "\\documentstyle"]
        .iter()
        .any(|name| source.contains(name));
    if !begins || !source.contains("\\begin{document}") {
        return None;
    }
    let reading = read::Reading::new(source);
    Some(reading.line(reading.tokens[reading.class()?].start))
}

/// The document a comment at the top of `source` says it is a part of, as
/// LaTeX's editors have it written: `% !TEX root = ../main.tex`.
pub fn root_said(source: &str) -> Option<&str> {
    source.lines().take(20).find_map(|line| {
        let comment = line
            .trim_start()
            .strip_prefix('%')?
            .trim_start_matches(['%', ' ']);
        let (name, path) = comment.split_once('=')?;
        let name: String = name.split_whitespace().collect();
        let path = path.trim();
        (name.eq_ignore_ascii_case("!texroot") && !path.is_empty()).then_some(path)
    })
}

/// LaTeX `text` as plain text, in one line: a title, a name.
pub fn plain_text(text: &str) -> String {
    let reading = read::Reading::new(text);
    let all = 0..reading.tokens.len();
    plain::plain(&reading, all)
}

/// The file of a project that the one at `from` names `path`, of a kind with
/// the extension `extension` (`.tex`; none for one shown as it is).
///
/// From the folder LaTeX is run in — the main file's: the naming file's own
/// or one above it, up to `root` — and with its extension written or not;
/// one that is in none of those folders (a `sty/` the build names in
/// `TEXINPUTS`) is the nearest file whose path ends so. `has` says whether
/// the project has a file, `called` which of its files have a name.
pub fn file_named<'f>(
    path: &str,
    extension: &str,
    from: &Path,
    root: &Path,
    has: impl Fn(&Path) -> bool,
    called: impl Fn(&str) -> &'f [PathBuf],
) -> Option<PathBuf> {
    // `intro` is `intro.tex`, and `fig.pgf` is looked for as it is written
    // once `fig.pgf.tex` is not there.
    let names: Vec<String> = match path.ends_with(extension) {
        true => vec![path.to_string()],
        false => vec![format!("{path}{extension}"), path.to_string()],
    };
    let folders = from.ancestors().skip(1);
    for folder in folders.take_while(|folder| folder.starts_with(root)) {
        for name in &names {
            let file = crate::normalized(&folder.join(name));
            if file != from && has(&file) {
                return Some(file);
            }
        }
    }
    let shared = |file: &Path| {
        let both = file.components().zip(from.components());
        both.take_while(|(a, b)| a == b).count()
    };
    names.iter().find_map(|name| {
        let rel: PathBuf = Path::new(name)
            .components()
            .filter(|part| matches!(part, Component::Normal(_)))
            .collect();
        called(rel.file_name()?.to_str()?)
            .iter()
            .filter(|file| file.as_path() != from && file.ends_with(&rel))
            .max_by_key(|file| (shared(file), Reverse(file.components().count())))
            .cloned()
    })
}

/// Whether a file `name`, loaded by its name alone, comes with TeX: what no
/// project has and none is missing.
pub fn is_distributed(name: &str) -> bool {
    const NAMES: &[&str] = &[
        "IEEEabrv",
        "IEEEfull",
        "amssym",
        "amstex",
        "biblatex-examples",
        "cyracc.def",
        "docstrip",
        "epsf",
        "glyphtounicode",
        "ieeetr",
        "insdljs",
        "mmltex",
        "mtpmods",
        "pdfcolor",
        "pdftexcmds",
        "pgf",
        "pictex",
        "prepictex",
        "postpictex",
        "psfig",
        "texinfo",
        "tikz",
        "ushyphex",
        "xy",
        "xypic",
    ];
    let name = name
        .strip_suffix(".tex")
        .or_else(|| name.strip_suffix(".bib"))
        .unwrap_or(name);
    NAMES.contains(&name)
}

/// Whether the command `name` is LaTeX's own, or a package's every document
/// uses: no project defines it, and a use of it says nothing.
fn is_builtin(name: &str) -> bool {
    BUILTINS.binary_search(&name).is_ok() || symbols::sign(name).is_some()
}

/// In the order of their names.
const BUILTINS: &[&str] = &[
    "addtocounter",
    "addtolength",
    "addvspace",
    "appendix",
    "author",
    "autocite",
    "autoref",
    "bar",
    "begin",
    "begingroup",
    "bfseries",
    "bibitem",
    "bibliography",
    "bibliographystyle",
    "big",
    "bigg",
    "bigskip",
    "binom",
    "bm",
    "boldsymbol",
    "bottomrule",
    "caption",
    "centering",
    "centerline",
    "chapter",
    "cite",
    "citep",
    "citet",
    "clearpage",
    "cline",
    "color",
    "cref",
    "csname",
    "date",
    "def",
    "dfrac",
    "displaystyle",
    "documentclass",
    "draw",
    "edef",
    "else",
    "emph",
    "end",
    "endcsname",
    "endgroup",
    "ensuremath",
    "eqref",
    "expandafter",
    "fi",
    "fill",
    "footnote",
    "footnotesize",
    "frac",
    "frametitle",
    "global",
    "hat",
    "hfill",
    "hline",
    "href",
    "hskip",
    "hspace",
    "huge",
    "hyperref",
    "ifx",
    "include",
    "includegraphics",
    "input",
    "item",
    "itshape",
    "label",
    "large",
    "left",
    "let",
    "linewidth",
    "long",
    "makeatletter",
    "makeatother",
    "maketitle",
    "mathbb",
    "mathbf",
    "mathcal",
    "mathfrak",
    "mathit",
    "mathrm",
    "mathsf",
    "mathtt",
    "mbox",
    "medskip",
    "middle",
    "midrule",
    "multicolumn",
    "multirow",
    "newcommand",
    "newenvironment",
    "newline",
    "newpage",
    "newtheorem",
    "node",
    "noindent",
    "nonumber",
    "normalfont",
    "normalsize",
    "operatorname",
    "overbrace",
    "overline",
    "pageref",
    "pagestyle",
    "par",
    "paragraph",
    "parbox",
    "parencite",
    "path",
    "phantom",
    "protect",
    "providecommand",
    "qedhere",
    "ref",
    "relax",
    "renewcommand",
    "right",
    "rule",
    "scriptsize",
    "scshape",
    "section",
    "setcounter",
    "setlength",
    "small",
    "smallskip",
    "stackrel",
    "subsection",
    "subsubsection",
    "tableofcontents",
    "text",
    "textbf",
    "textcite",
    "textcolor",
    "textit",
    "textrm",
    "textsc",
    "textsf",
    "textstyle",
    "texttt",
    "textwidth",
    "tfrac",
    "the",
    "tilde",
    "tiny",
    "title",
    "toprule",
    "underbrace",
    "underline",
    "underset",
    "url",
    "usepackage",
    "vec",
    "verb",
    "vfill",
    "vskip",
    "vspace",
    "widehat",
    "widetilde",
    "xspace",
];

#[cfg(test)]
mod tests;
