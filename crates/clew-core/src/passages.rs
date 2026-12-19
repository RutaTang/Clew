//! Documents — LaTeX's, Typst's and BibTeX's files — as Clew reads them: a
//! document is made of passages (its sections, theorems, definitions,
//! figures), which refer to each other by their labels as functions call
//! each other by their names.
//!
//! So a passage is a node of the call graph ([`crate::projectcalls`]), what
//! it refers to is what it calls, and a theorem, a definition or a section
//! is explained as a function is, after what it builds on. What is read of
//! one file is a [`Document`], the same for each of the languages
//! ([`read`]); which passage a label elsewhere in the project means is
//! [`link`]'s to say, once every file is read.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use tree_sitter::Tree;

use crate::highlight::Lang;
use crate::imports::RawImport;
use crate::outline::{Located, Owner, Symbol};
use crate::projectcalls::{CallSite, FileCalls, FileContext, Receiver};

pub(crate) mod comment;
pub mod folds;
pub mod order;
pub mod page;
pub mod peek;
pub mod pointed;
pub mod terms;

/// The kinds of passage, besides a `theorem` (a kind Lean has too). Named
/// apart from what another language calls so: a notebook's cells are headed
/// by a `section`, and Lean declares an `example`, and neither is called.
pub mod kind {
    /// A chapter, a section, a paragraph with a title: all up to the next
    /// heading of its level.
    pub const HEADING: &str = "heading";
    /// A theorem, a lemma, a proposition, a corollary, a claim — with its
    /// proof.
    pub const THEOREM: &str = "theorem";
    pub const DEFINITION: &str = "definition";
    /// An axiom, an assumption, a hypothesis: stated, and not proved.
    pub const ASSUMPTION: &str = "assumption";
    /// An example, and a counterexample.
    pub const EXAMPLE: &str = "sample";
    pub const REMARK: &str = "remark";
    /// An exercise or a problem, with its solution.
    pub const EXERCISE: &str = "exercise";
    /// A proof that stands apart from what it proves.
    pub const PROOF: &str = "proof";
    pub const ALGORITHM: &str = "algorithm";
    /// A slide of a presentation.
    pub const SLIDE: &str = "slide";
    pub const FIGURE: &str = "figure";
    /// A table. (`table` is a SQL schema's.)
    pub const TABLE: &str = "tabular";
    /// A listing of code.
    pub const LISTING: &str = "listing";
    /// A formula with a label.
    pub const EQUATION: &str = "equation";
    /// A work of the bibliography.
    pub const WORK: &str = "reference";
    /// An environment a file defines (`\newtheorem`, `\newenvironment`).
    pub const ENVIRONMENT: &str = "environment";
    /// A label, in the symbol index: the name others refer to a passage by.
    pub const LABEL: &str = "label";
}

/// Whether `kind` is a passage's: a node of the call graph that no other
/// language has.
pub fn is_passage(kind: &str) -> bool {
    has_text(kind) || is_item(kind)
}

/// Whether `kind` is of a passage with a text of its own to explain.
pub fn has_text(kind: &str) -> bool {
    matches!(
        kind,
        kind::HEADING
            | kind::DEFINITION
            | kind::ASSUMPTION
            | kind::EXAMPLE
            | kind::REMARK
            | kind::EXERCISE
            | kind::PROOF
            | kind::ALGORITHM
            | kind::SLIDE
    )
}

/// `kind` of a passage with a text of its own, or a theorem.
pub fn textual(kind: &str) -> Option<&'static str> {
    const KINDS: &[&str] = &[
        kind::HEADING,
        kind::THEOREM,
        kind::DEFINITION,
        kind::ASSUMPTION,
        kind::EXAMPLE,
        kind::REMARK,
        kind::EXERCISE,
        kind::PROOF,
        kind::ALGORITHM,
        kind::SLIDE,
    ];
    KINDS.iter().find(|k| **k == kind).copied()
}

/// The passage's or the item's `kind`, as its name here.
pub fn known(kind: &str) -> Option<&'static str> {
    const ITEMS: &[&str] = &[
        kind::FIGURE,
        kind::TABLE,
        kind::LISTING,
        kind::EQUATION,
        kind::WORK,
    ];
    textual(kind).or_else(|| ITEMS.iter().find(|k| **k == kind).copied())
}

/// What the instructions to a model about a whole project add where the
/// project is a text ([`mostly_documents`]): they are written for a program.
pub const PROJECT_NOTE: &str = "\n\nThis project is a written text — the LaTeX or Typst \
sources of a paper, a book, slides — and not a program. What you are given as its functions \
and symbols are its passages (sections, definitions, theorems, proofs, figures, the works it \
cites) and the commands it defines; a call from one to another is a reference. Write about \
what the text says, how it is argued and how it is organised. Where these instructions speak \
of code, of a developer or of a run, read them as of the text, its reader and reading it.";

/// Whether a project with files at `paths` is a text rather than a program:
/// as many of its files are documents' as code's, or more — a paper with the
/// script of its figure. (Its data and its pages — JSON, YAML, HTML — say
/// nothing either way.)
pub fn mostly_documents<'a>(paths: impl IntoIterator<Item = &'a Path>) -> bool {
    let (mut documents, mut code) = (0usize, 0usize);
    for path in paths {
        match crate::highlight::detect(path).and_then(Lang::from_key) {
            Some(lang) if lang.is_document() => documents += 1,
            None
            | Some(
                Lang::Json
                | Lang::Yaml
                | Lang::Toml
                | Lang::Html
                | Lang::Css
                | Lang::Scss
                | Lang::Less,
            ) => {}
            Some(_) => code += 1,
        }
    }
    documents > 0 && documents >= code
}

/// The short word a passage of `kind` is marked by in a list, as its own
/// text abbreviates it (`Thm.`, `Fig.`); none for another kind.
pub fn badge(kind: &str) -> Option<&'static str> {
    Some(match kind {
        kind::HEADING => "§",
        kind::THEOREM => "thm",
        kind::DEFINITION => "def",
        kind::ASSUMPTION => "asm",
        kind::EXAMPLE => "ex",
        kind::REMARK => "rem",
        kind::EXERCISE => "exer",
        kind::PROOF => "proof",
        kind::ALGORITHM => "alg",
        kind::SLIDE => "slide",
        kind::FIGURE => "fig",
        kind::TABLE => "tab",
        kind::LISTING => "code",
        kind::EQUATION => "eq",
        kind::WORK => "work",
        kind::ENVIRONMENT => "env",
        kind::LABEL => "label",
        _ => return None,
    })
}

/// What a passage of `kind` is called in a sentence.
pub fn word(kind: &str) -> &str {
    match kind {
        kind::HEADING => "section",
        kind::EXAMPLE => "example",
        kind::TABLE => "table",
        kind::WORK => "work",
        kind => kind,
    }
}

/// Whether `kind` is of a thing a text refers to and that says nothing by
/// itself: explained with the section it is in, not apart.
pub fn is_item(kind: &str) -> bool {
    matches!(
        kind,
        kind::FIGURE | kind::TABLE | kind::LISTING | kind::EQUATION | kind::WORK
    )
}

/// What an outline lists of a document's file: a passage, or a command or an
/// environment it defines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Passage {
    pub kind: &'static str,
    pub name: String,
    /// Its bytes: from the first of its heading, or its `\begin`, to its
    /// end.
    pub start: usize,
    pub end: usize,
    /// Where its heading ends and its text begins.
    pub head: usize,
    /// Whether its name is a title its author gave it, and not its label or
    /// the words it begins with.
    pub titled: bool,
}

/// A label, and the byte it is written at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    pub name: String,
    pub at: usize,
}

/// What a reference names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Names {
    /// A label: `\ref{thm:main}`, `@thm:main`.
    Label,
    /// A work of the bibliography: `\cite{knuth84}`.
    Work,
    /// A command or a function of the project's own: `\norm`, `#theorem`.
    Command,
}

impl Names {
    /// How a [`CallSite`] says which it is (its `qualifier`); a label, with
    /// nothing.
    fn qualifier(self) -> Option<String> {
        match self {
            Names::Label => None,
            Names::Work => Some("cite".to_string()),
            Names::Command => Some("command".to_string()),
        }
    }

    fn of(call: &CallSite) -> Names {
        match call.qualifier.as_deref() {
            Some("cite") => Names::Work,
            Some("command") => Names::Command,
            _ => Names::Label,
        }
    }
}

/// A place that refers to something by its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    pub names: Names,
    pub name: String,
    /// The byte its name is written at.
    pub at: usize,
    /// What a Typst function is called on (`utils.merge(…)`): the module it
    /// is of, or a value whose method it is.
    pub on: Option<String>,
}

/// What a document's file holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Document {
    /// In the order they begin, the one that holds others before them.
    pub passages: Vec<Passage>,
    pub labels: Vec<Label>,
    pub references: Vec<Reference>,
    pub imports: Vec<RawImport>,
}

/// `source`, parsed as `tree`, read as a document of `lang`; an empty one
/// for a language of code.
pub fn read(source: &str, tree: &Tree, lang: Lang) -> Document {
    match lang {
        Lang::Latex => crate::latex::document(source),
        Lang::Bibtex => crate::latex::bibliography(source),
        Lang::Typst => crate::typst::document(source, tree),
        _ => Document::default(),
    }
}

/// What the document `source` of `lang` calls itself, as its author gives
/// it to what sets its title page, in plain words.
pub fn title(source: &str, lang: Lang) -> Option<String> {
    // (A title page is at the beginning.)
    const HEAD: usize = 64 * 1024;
    let head = &source[..source.floor_char_boundary(HEAD)];
    match lang {
        Lang::Latex => crate::latex::title(head),
        Lang::Typst => crate::typst::title(head),
        _ => None,
    }
}

/// The 1-based line of a byte, for many bytes of one text.
pub(crate) struct Lines {
    starts: Vec<usize>,
    len: usize,
}

impl Lines {
    pub(crate) fn of(source: &str) -> Lines {
        let mut starts = vec![0];
        starts.extend(source.match_indices('\n').map(|(at, _)| at + 1));
        Lines {
            starts,
            len: source.len(),
        }
    }

    pub(crate) fn at(&self, byte: usize) -> usize {
        self.starts.partition_point(|&start| start <= byte)
    }

    /// The line the text `start..end` ends on: of its last byte, not of the
    /// line after its line break.
    pub(crate) fn last(&self, start: usize, end: usize) -> usize {
        self.at(end.min(self.len).saturating_sub(1).max(start))
    }
}

impl Document {
    /// The outline: each passage, with what a definition of any other
    /// language says of itself.
    pub fn located(&self, source: &str) -> Vec<Located> {
        let lines = Lines::of(source);
        self.passages
            .iter()
            .map(|p| {
                let line = lines.at(p.start);
                let end_line = lines.last(p.start, p.end).max(line);
                Located {
                    symbol: Symbol {
                        name: p.name.clone(),
                        kind: p.kind.to_string(),
                        line,
                        end_line,
                    },
                    declaration: (p.start, p.end),
                    signature_end: p.head,
                    cpp_public: None,
                    decl_line: line,
                    body: (!is_item(p.kind)).then_some((line, end_line)),
                    container: None,
                    owner: Owner {
                        scope: (0, source.len()),
                        member_of: None,
                    },
                    accessed: false,
                    internal: false,
                    cpp_only: false,
                }
            })
            .collect()
    }

    /// Each label with the line and the name of the passage it names: the
    /// innermost that holds it. (By both: a theorem and a formula in it may
    /// begin on one line.)
    pub fn labelled(&self, source: &str) -> Vec<(String, usize, String)> {
        let lines = Lines::of(source);
        let mut within = Within::new(&self.passages, |p| crate::outline::is_callable(p.kind));
        let mut order: Vec<&Label> = self.labels.iter().collect();
        order.sort_by_key(|l| l.at);
        order
            .into_iter()
            .filter_map(|label| {
                let passage = &self.passages[within.at(label.at)?];
                let line = lines.at(passage.start);
                Some((label.name.clone(), line, passage.name.clone()))
            })
            .collect()
    }

    /// What the call graph reads of the file besides its calls: its labels.
    pub fn context(&self, source: &str) -> FileContext {
        FileContext {
            labels: self.labelled(source),
            ..FileContext::default()
        }
    }

    /// What its passages refer to, as a function's calls: each thing once
    /// for each passage that names it.
    ///
    /// The commands a text uses are not what it refers to — a theorem
    /// would be joined to each of its signs — so only a command or a
    /// function calls another.
    pub fn calls(&self, source: &str) -> Vec<CallSite> {
        let lines = Lines::of(source);
        // (What a formula or a figure's caption refers to, the text it
        // stands in does.)
        let mut within = Within::new(&self.passages, |p| {
            (crate::outline::is_callable(p.kind) && !is_item(p.kind)) || p.kind == "macro"
        });
        let mut order: Vec<&Reference> = self.references.iter().collect();
        order.sort_by_key(|r| r.at);
        let mut seen: HashSet<(usize, Names, &str)> = HashSet::new();
        let mut out = Vec::new();
        for reference in order {
            let Some(caller) = within.at(reference.at) else {
                continue;
            };
            // (A command of one line is no node: what it uses is nobody's.)
            let passage = &self.passages[caller];
            if passage.kind == "macro"
                || (reference.names == Names::Command && passage.kind != "function")
                || !seen.insert((caller, reference.names, reference.name.as_str()))
            {
                continue;
            }
            out.push(CallSite {
                caller: Some(passage.name.clone()),
                callee: reference.name.clone(),
                method: reference.on.is_some(),
                receiver: reference.on.clone().map(Receiver::Type),
                qualifier: reference.names.qualifier(),
                arity: None,
                arguments: None,
                more_lists: 0,
                constant: None,
                line: lines.at(reference.at),
            });
        }
        out
    }
}

/// Which passage holds a byte, asked of bytes in their order.
pub(crate) struct Within<'a> {
    passages: &'a [Passage],
    counts: Vec<usize>,
    next: usize,
    /// The ones begun and not ended, the innermost last.
    open: Vec<usize>,
}

impl<'a> Within<'a> {
    pub(crate) fn new(passages: &'a [Passage], counts: impl Fn(&Passage) -> bool) -> Self {
        let counts = (0..passages.len())
            .filter(|&i| counts(&passages[i]))
            .collect();
        Within {
            passages,
            counts,
            next: 0,
            open: Vec::new(),
        }
    }

    /// The innermost passage around byte `at`, which is not before the last
    /// one asked of.
    pub(crate) fn at(&mut self, at: usize) -> Option<usize> {
        while let Some(&passage) = self.counts.get(self.next)
            && self.passages[passage].start <= at
        {
            self.open.push(passage);
            self.next += 1;
        }
        while let Some(&last) = self.open.last()
            && self.passages[last].end <= at
        {
            self.open.pop();
        }
        // (One that ends before another it began in: passed over.)
        self.open
            .iter()
            .rev()
            .copied()
            .find(|&p| self.passages[p].end > at)
    }
}

/// A definition [`link`] joins: one of the graph's nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target<'a> {
    pub name: &'a str,
    pub kind: &'a str,
    pub file: &'a Path,
    pub line: usize,
}

/// The references of the project's documents, each to `found` as `(the passage
/// that refers, what it refers to, the reference)`, by their places among
/// `nodes`, a file's in the order they are written. `caller` finds the node
/// a reference is made from.
///
/// A name several files give — each paper of a folder of papers has its
/// `sec:intro` — is the one of the same document: the files an `\input` or
/// an `#include` joins ([`parts`]). Where that does not say, it is the
/// nearest in the project's folders, and where two are as near, neither.
pub(crate) fn link(
    nodes: &[Target],
    files: &[&FileCalls],
    scope: &HashMap<PathBuf, HashSet<PathBuf>>,
    caller: impl Fn(&FileCalls, &CallSite) -> Option<usize>,
    mut found: impl FnMut(usize, usize, &CallSite),
) {
    let documents: Vec<&&FileCalls> = files.iter().filter(|f| f.lang.is_document()).collect();
    if documents.is_empty() {
        return;
    }
    let at: HashMap<(&Path, usize), Vec<usize>> = {
        let mut at: HashMap<(&Path, usize), Vec<usize>> = HashMap::new();
        for (i, n) in nodes.iter().enumerate() {
            at.entry((n.file, n.line)).or_default().push(i);
        }
        at
    };
    let mut named: HashMap<(Names, &str), Vec<usize>> = HashMap::new();
    for file in &documents {
        for (label, line, passage) in &file.context.labels {
            let begun = at.get(&(file.file.as_path(), *line));
            if let Some(&node) = begun
                .into_iter()
                .flatten()
                .find(|&&node| nodes[node].name == passage)
            {
                named
                    .entry((Names::Label, label.as_str()))
                    .or_default()
                    .push(node);
            }
        }
    }
    let document_files: HashSet<&Path> = documents.iter().map(|f| f.file.as_path()).collect();
    for (i, n) in nodes.iter().enumerate() {
        if !document_files.contains(n.file) {
            continue;
        }
        let names = match n.kind {
            kind::WORK => Names::Work,
            "function" => Names::Command,
            _ => continue,
        };
        named.entry((names, n.name)).or_default().push(i);
    }
    let language: HashMap<&Path, Lang> = documents
        .iter()
        .map(|f| (f.file.as_path(), f.lang))
        .collect();
    let part = parts(scope);
    for file in &documents {
        let own_part = part.get(file.file.as_path());
        let mut loaded: Option<HashSet<&Path>> = None;
        for call in &file.calls {
            // Typst names a label and a work alike (`@knuth84`).
            let mut names = Names::of(call);
            let mut alike = named.get(&(names, call.callee.as_str()));
            if alike.is_none() && names == Names::Label && file.lang == Lang::Typst {
                names = Names::Work;
                alike = named.get(&(names, call.callee.as_str()));
            }
            let Some(alike) = alike else { continue };
            let from = From {
                file: &file.file,
                lang: file.lang,
                names,
                on: match &call.receiver {
                    Some(Receiver::Type(module)) => Some(module.as_str()),
                    _ => None,
                },
            };
            let Some(target) = meant(
                &from,
                alike,
                nodes,
                |other| language.get(other).copied(),
                |other| {
                    loaded
                        .get_or_insert_with(|| loaded_by(&file.file, scope))
                        .contains(other)
                },
                |other| own_part.is_some() && own_part == part.get(other),
            ) else {
                continue;
            };
            let Some(from) = caller(file, call) else {
                continue;
            };
            if from != target {
                found(from, target, call);
            }
        }
    }
}

/// Where a reference is made, and what by.
struct From<'a> {
    file: &'a Path,
    lang: Lang,
    names: Names,
    /// What a Typst function is called on ([`Reference::on`]).
    on: Option<&'a str>,
}

/// Which of `alike`, the nodes that go by its name, the reference `from`
/// means. `language` is a file's, `loads` whether `from`'s file loads
/// another, and `same_document` whether the two are parts of one.
fn meant(
    from: &From,
    alike: &[usize],
    nodes: &[Target],
    language: impl Fn(&Path) -> Option<Lang>,
    mut loads: impl FnMut(&Path) -> bool,
    same_document: impl Fn(&Path) -> bool,
) -> Option<usize> {
    // (A bibliography is LaTeX's and Typst's alike, a label and a command
    // its own language's.)
    let mut meant: Vec<usize> = alike
        .iter()
        .copied()
        .filter(|&i| from.names == Names::Work || language(nodes[i].file) == Some(from.lang))
        .take(MOST_ALIKE)
        .collect();
    // A Typst function is known where it is defined and where its file is
    // loaded, and a module's by the module's name.
    if from.names == Names::Command && from.lang == Lang::Typst {
        meant.retain(|&i| {
            let other = nodes[i].file;
            (other == from.file || loads(other))
                && from
                    .on
                    .is_none_or(|on| other.file_stem().is_some_and(|stem| stem == on))
        });
    }
    nearest(&meant, nodes, from.file, same_document)
}

/// What the name at `reference`, written in `file`, is the name of among
/// `nodes`, the project's definitions: what [`link`] joins the passage it
/// stands in to — and, where it names a command or an environment, one that
/// is no node of the graph too, defined in a line.
///
/// `files` say which passage each label is on, and `scope` — asked for only
/// where it decides — which files each of them loads.
pub fn named<'a, 's>(
    reference: &Reference,
    file: &Path,
    lang: Lang,
    nodes: impl IntoIterator<Item = Target<'a>>,
    files: impl IntoIterator<Item = &'a FileCalls>,
    scope: impl FnOnce() -> &'s HashMap<PathBuf, HashSet<PathBuf>>,
) -> Option<Target<'a>> {
    let name = reference.name.as_str();
    // The places a label of this name is at: their file, line and passage.
    let labelled: HashSet<(&Path, usize, &str)> = match reference.names {
        Names::Label => files
            .into_iter()
            .filter(|f| f.lang == lang)
            .flat_map(|f| f.context.labels.iter().map(|l| (f.file.as_path(), l)))
            .filter(|(_, (label, ..))| label == name)
            .map(|(file, (_, line, passage))| (file, *line, passage.as_str()))
            .collect(),
        _ => HashSet::new(),
    };
    let (mut passages, mut works, mut commands) = (Vec::new(), Vec::new(), Vec::new());
    for node in nodes {
        if labelled.contains(&(node.file, node.line, node.name)) {
            passages.push(node);
        } else if node.name == name {
            match node.kind {
                kind::WORK => works.push(node),
                "function" | "macro" | "constant" | kind::ENVIRONMENT => commands.push(node),
                _ => {}
            }
        }
    }
    let (names, found) = match reference.names {
        // Typst names a label and a work alike (`@knuth84`).
        Names::Label if passages.is_empty() && lang == Lang::Typst => (Names::Work, works),
        Names::Label => (Names::Label, passages),
        Names::Work => (Names::Work, works),
        Names::Command => (Names::Command, commands),
    };
    let only = found.len() == 1;
    let known = match &found[..] {
        [] => return None,
        [one] => names != Names::Command || lang != Lang::Typst || one.file == file,
        _ => false,
    };
    let language = |path: &Path| crate::highlight::detect(path).and_then(Lang::from_key);
    let from = From {
        file,
        lang,
        names,
        on: reference.on.as_deref(),
    };
    let all: Vec<usize> = (0..found.len()).collect();
    let target = if only && known {
        meant(&from, &all, &found, language, |_| true, |_| false)
    } else {
        let scope = scope();
        let loaded = loaded_by(file, scope);
        let part = parts(scope);
        let own_part = part.get(file);
        meant(
            &from,
            &all,
            &found,
            language,
            |other| loaded.contains(other),
            |other| own_part.is_some() && own_part == part.get(other),
        )
    };
    target.map(|i| found[i])
}

/// The one of `found` a reference in `file` means: of its own file, of its
/// own document, or the nearest.
fn nearest(
    found: &[usize],
    nodes: &[Target],
    file: &Path,
    same_document: impl Fn(&Path) -> bool,
) -> Option<usize> {
    if let [only] = found {
        return Some(*only);
    }
    let shared = |other: &Path| {
        file.components()
            .zip(other.components())
            .take_while(|(a, b)| a == b)
            .count()
    };
    let ranked: Vec<((bool, bool, usize), usize)> = found
        .iter()
        .map(|&i| {
            let other = nodes[i].file;
            ((other == file, same_document(other), shared(other)), i)
        })
        .collect();
    let best = ranked.iter().map(|(rank, _)| *rank).max()?;
    let mut first = ranked.iter().filter(|(rank, _)| *rank == best);
    let (_, node) = first.next()?;
    // A label given twice in one document is one of them, to LaTeX too; in
    // two documents as near as each other, neither.
    (best.0 || best.1 || first.next().is_none()).then_some(*node)
}

/// How many definitions of one name are looked through: past some hundreds,
/// the name says nothing.
const MOST_ALIKE: usize = 256;

/// The files `file` loads, and those they load.
fn loaded_by<'a>(file: &Path, scope: &'a HashMap<PathBuf, HashSet<PathBuf>>) -> HashSet<&'a Path> {
    const MOST_LOADED: usize = 10_000;
    let mut out: HashSet<&Path> = HashSet::new();
    let mut left: Vec<&PathBuf> = scope.get(file).into_iter().flatten().collect();
    while let Some(next) = left.pop() {
        if out.len() < MOST_LOADED && out.insert(next.as_path()) {
            left.extend(scope.get(next).into_iter().flatten());
        }
    }
    out
}

/// Which document each file is a part of, by number: the files that load one
/// another, directly or through others. Not through what documents share: a
/// style, a class, a bibliography.
pub(crate) fn parts(scope: &HashMap<PathBuf, HashSet<PathBuf>>) -> HashMap<&Path, usize> {
    let shared = |file: &Path| {
        file.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| matches!(e, "sty" | "cls" | "bib" | "bbx" | "cbx"))
    };
    let mut number: HashMap<&Path, usize> = HashMap::new();
    let mut parent: Vec<usize> = Vec::new();
    fn find(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    for (file, loaded) in scope {
        for path in std::iter::once(file).chain(loaded) {
            number.entry(path.as_path()).or_insert_with(|| {
                parent.push(parent.len());
                parent.len() - 1
            });
        }
        let root = find(&mut parent, number[file.as_path()]);
        for other in loaded.iter().filter(|_| !shared(file)) {
            if shared(other) {
                continue;
            }
            let other = find(&mut parent, number[other.as_path()]);
            parent[other] = root;
        }
    }
    number
        .into_iter()
        .map(|(path, i)| (path, find(&mut parent, i)))
        .collect()
}

/// Text read out of a file's markup, in one line: its spaces one each, and
/// none before a sign that ends a phrase, where a `\cite` or a note that is
/// no part of it stood.
pub(crate) fn tidy(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        let ends = word
            .chars()
            .all(|c| matches!(c, ',' | '.' | ';' | ':' | '!' | '?' | ')' | '”'))
            && word.chars().count() == 1;
        if !out.is_empty() && !ends && !out.ends_with('(') {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// `text` as a name in one line: its spaces one each, and cut after a word
/// where it is long.
pub(crate) fn one_line(text: &str) -> String {
    const LONGEST: usize = 90;
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    // (What a citation left out of a title leaves: `, Theorem 2.1`.)
    let text = text
        .trim_start_matches([',', ';', ':', ' '])
        .trim_end_matches([',', ';', ' '])
        .to_string();
    if text.chars().count() <= LONGEST {
        return text;
    }
    let cut: String = text.chars().take(LONGEST).collect();
    let whole = match cut.rfind(' ') {
        Some(space) if space > LONGEST / 2 => &cut[..space],
        _ => &cut,
    };
    format!("{}…", whole.trim_end_matches([',', ';', ':', ' ', '(']))
}

/// Whether what `runs` of words say is a text someone reads, and not the few
/// words a file of settings has outside its commands: some sentences long.
pub(crate) fn is_prose<'a>(runs: impl IntoIterator<Item = &'a str>) -> bool {
    /// How many words a text has at least.
    const WORDS: usize = 15;
    /// The same in letters, of a script that puts no spaces between words.
    const LETTERS: usize = 30;
    let (mut words, mut letters) = (0, 0);
    for run in runs {
        let (of, dense) = run_length(run);
        words += of;
        letters += dense;
        if words >= WORDS || letters >= LETTERS {
            return true;
        }
    }
    false
}

/// How long `run` is in words, and in letters of a script that puts no
/// spaces between them: neither, where it is too short to be a sentence's.
pub(crate) fn run_length(run: &str) -> (usize, usize) {
    let words = run
        .split_whitespace()
        .filter(|w| w.chars().filter(|c| c.is_alphabetic()).count() > 1)
        .count();
    let letters = run
        .chars()
        .filter(|c| *c > '\u{2E7F}' && c.is_alphabetic())
        .count();
    match (words >= 4, letters >= 8) {
        (_, true) => (0, letters),
        (true, _) => (words, 0),
        _ => (0, 0),
    }
}

/// The first words of `text`, a passage with no title and no label: what it
/// begins with says which it is better than its kind does.
pub(crate) fn opening_words(text: &str) -> String {
    const WORDS: usize = 8;
    const LETTERS: usize = 48;
    let mut out = String::new();
    let mut whole = true;
    for (i, word) in text.split_whitespace().enumerate() {
        let longer = out.chars().count() + word.chars().count() + 1;
        if i == WORDS || (i > 0 && longer > LETTERS) {
            whole = false;
            break;
        }
        if i > 0 {
            out.push(' ');
        }
        out.push_str(word);
    }
    // Text with no spaces between its words: Chinese, Japanese.
    if out.chars().count() > LETTERS {
        out = out.chars().take(LETTERS / 2).collect();
        whole = false;
    }
    match whole {
        true => out,
        false => format!(
            "{}…",
            out.trim_end_matches([',', ';', ':', '.', '，', '。', '、'])
        ),
    }
}

#[cfg(test)]
mod tests;
