//! Which file a document is compiled from: a chapter has no class of its own
//! and what it refers to is in the others, so it is the book that is compiled
//! — by Run — and that its language's server is told of.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use clew_core::highlight::{self, Lang};
use clew_core::latex::{self, CLASS, PART_OF};
use clew_core::passages::{self, order};
use iced::Task;

use crate::app::model::LspSlot;
use crate::app::runplan::RunPlan;
use crate::graph::imports::{Edge, ImportGraph, Target, normalize};
use crate::viewer::Viewer;
use crate::{App, Message};

/// How many files on the way up from one are looked at.
const MOST_WAYS: usize = 2_000;

/// The files `file`, a LaTeX or a Typst one, is compiled from: those that
/// take it in and that nothing takes in themselves — the one named `main`
/// first, then by path. Itself, where nothing does, and where it is a
/// document on its own: a LaTeX file with a class.
pub(crate) fn mains(graph: &ImportGraph, file: &Path) -> Vec<PathBuf> {
    let lang = highlight::detect(file).and_then(Lang::from_key);
    let Some(lang) = lang.filter(|lang| matches!(lang, Lang::Latex | Lang::Typst)) else {
        return Vec::new();
    };
    if has_class(graph, file) {
        return vec![file.to_path_buf()];
    }
    above(graph, file, |by, part| takes_in(graph, by, part, lang))
}

/// The documents that take `file` in, however many files lie between, the
/// one named `main` first: of a chapter that is a document on its own too,
/// of which [`mains`] has itself alone.
pub(super) fn over(graph: &ImportGraph, file: &Path) -> Vec<PathBuf> {
    let Some(lang) = highlight::detect(file).and_then(Lang::from_key) else {
        return Vec::new();
    };
    let mut tops = above(graph, file, |by, part| takes_in(graph, by, part, lang));
    tops.retain(|top| top != file);
    tops
}

/// The documents made with `file`, which is no text of one — commands, a
/// class, a list of works: those that load it, themselves or by a file they
/// load. Nothing where no document does.
fn made_with(graph: &ImportGraph, file: &Path) -> Vec<PathBuf> {
    let mut tops = above(graph, file, |_, _| true);
    tops.retain(|top| top != file && makes_one(graph, top));
    tops
}

/// Whether `file` is compiled on its own: a Typst file, or a LaTeX document.
fn makes_one(graph: &ImportGraph, file: &Path) -> bool {
    match highlight::detect(file) {
        Some("latex") => is_document(graph, file),
        lang => lang == Some("typst"),
    }
}

/// Whether `file` is a LaTeX document: it begins with a class, or nothing
/// takes it in and a file it begins with does — a paper whose settings are a
/// file of their own, a book set for another paper by a few lines before it.
fn is_document(graph: &ImportGraph, file: &Path) -> bool {
    if has_class(graph, file) {
        return true;
    }
    if !graph.importers(file).is_empty() {
        return false;
    }
    let mut met: HashSet<&Path> = HashSet::from([file]);
    let mut ways = vec![file];
    while let Some(at) = ways.pop() {
        for edge in graph.imports(at) {
            if let Target::Internal(to) = &edge.target
                && order::taken_in(&edge.specifier, Lang::Latex).is_some()
                && met.len() < MOST_WAYS
                && met.insert(to)
            {
                if gives_class(graph, to) {
                    return true;
                }
                ways.push(to);
            }
        }
    }
    false
}

/// Whether the class `file` begins with is that of what takes it in too: it
/// is no drawing made on its own, and no chapter that names its book.
pub(super) fn gives_class(graph: &ImportGraph, file: &Path) -> bool {
    let of = |edge: &Edge| {
        edge.specifier
            .strip_prefix(CLASS)
            .is_some_and(|c| c != "standalone")
    };
    has_class(graph, file) && graph.imports(file).iter().any(of)
}

/// The files at the end of every way up from `file`, by those that have it
/// by `has(by, part)`: the one named `main` first, then those in the fewest
/// folders. `file`, where nothing does.
fn above(graph: &ImportGraph, file: &Path, has: impl Fn(&Path, &Path) -> bool) -> Vec<PathBuf> {
    let mut met: HashSet<PathBuf> = HashSet::from([file.to_path_buf()]);
    let mut ways = vec![file.to_path_buf()];
    let mut tops = Vec::new();
    let mut at = 0;
    while at < ways.len() && at < MOST_WAYS {
        let part = &ways[at];
        at += 1;
        let mut by = graph.importers(part);
        by.retain(|by| has(by, part));
        if by.is_empty() || (part != file && has_class(graph, part)) {
            tops.push(part.clone());
        }
        ways.extend(by.into_iter().filter(|by| met.insert(by.clone())));
    }
    // (Files that take each other in have no top.)
    if tops.is_empty() {
        tops.push(file.to_path_buf());
    }
    // A file no document takes in is none.
    if tops.iter().any(|top| is_document(graph, top)) {
        tops.retain(|top| is_document(graph, top));
    }
    tops.sort_by_key(|path| main_first(path));
    tops
}

pub(super) fn named_main(path: &Path) -> bool {
    path.file_stem().is_some_and(|stem| stem == "main")
}

/// The order documents stand in: one named `main` first, then those in the
/// fewest folders.
fn main_first(path: &Path) -> (bool, usize, PathBuf) {
    (
        !named_main(path),
        path.components().count(),
        path.to_path_buf(),
    )
}

/// The one of [`mains`] to compile: `kept`, the last one that was, where it
/// is among them.
pub(crate) fn main_of(graph: &ImportGraph, file: &Path, kept: Option<&Path>) -> Option<PathBuf> {
    let mains = mains(graph, file);
    let kept = mains.iter().find(|main| Some(main.as_path()) == kept);
    kept.or(mains.first()).cloned()
}

/// Whether `file` begins with a class: a LaTeX document, not a part of one.
pub(crate) fn has_class(graph: &ImportGraph, file: &Path) -> bool {
    let of_one = |module: &str| module.starts_with(CLASS) || module.starts_with(PART_OF);
    let is_text = file
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("tex"))
        || file
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("ltx"));
    is_text
        && graph
            .imports(file)
            .iter()
            .any(|edge| of_one(&edge.specifier))
}

/// Whether `file` is a PDF, by its name.
pub(crate) fn is_pdf(file: &Path) -> bool {
    file.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}

/// Whether `by` takes `part` in as a part of its text.
fn takes_in(graph: &ImportGraph, by: &Path, part: &Path, lang: Lang) -> bool {
    graph.imports(by).iter().any(|edge| {
        matches!(&edge.target, Target::Internal(to) if to == part)
            && order::taken_in(&edge.specifier, lang).is_some()
    })
}

/// A main file, as Typst's server was told of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Told {
    /// Which start of the server (`App::lsp_gen`).
    server: u64,
    pub(crate) main: PathBuf,
    /// What it was worked out of: the file being read, and the import graph
    /// by its revision.
    read: PathBuf,
    graph: u64,
}

impl App {
    /// The document made where `v`'s file is read: itself, or the one it is
    /// a part of — a chapter, commands, a list of works — or was made of it,
    /// a PDF. `None` for what is a part of none.
    pub(crate) fn document_of(&self, v: &Viewer) -> Option<PathBuf> {
        let graph = &self.proj.import_graph;
        let file = v.abs.as_path();
        // The last one made, of several it is a part of.
        let kept = self.last_made();
        let of = |found: Vec<PathBuf>| {
            let kept = found
                .iter()
                .find(|main| Some(*main) == kept.as_ref())
                .cloned();
            kept.or_else(|| found.into_iter().next())
        };
        // What only serves documents says nothing of which of several.
        let serves = |found: Vec<PathBuf>| {
            let one = found.len() == 1 || found.first().is_some_and(|main| named_main(main));
            let kept = kept.as_ref().is_some_and(|kept| found.contains(kept));
            of(found).filter(|_| one || kept)
        };
        match v.lang_key {
            Some("latex") => {
                if let Some(root) = self.root_said(v) {
                    return Some(root);
                }
                // (Before the imports are read, as it says itself. Settings
                // with the class in them are the document's that has them.)
                let begins = !v.runnables().is_empty();
                let is_taken_in = !graph.importers(file).is_empty();
                if begins || (has_class(graph, file) && !is_taken_in) {
                    return Some(file.to_path_buf());
                }
                let over = above(graph, file, |by, part| {
                    takes_in(graph, by, part, Lang::Latex)
                });
                let part = of(over).filter(|top| is_document(graph, top));
                part.or_else(|| serves(made_with(graph, file)))
            }
            Some("typst") if self.has_no_page(v) => serves(made_with(graph, file)),
            Some("typst") => of(mains(graph, file)),
            Some("bibtex") => serves(made_with(graph, file)),
            None if is_pdf(file) => self.source_of(file, kept),
            _ => None,
        }
    }

    /// Whether the project is made of documents, more than of code: a
    /// paper, with the script of its figures.
    pub(crate) fn is_of_documents(&self) -> bool {
        let files = self.proj.project.as_ref().map(|project| &project.files);
        let files = files.into_iter().flat_map(|files| files.iter());
        passages::mostly_documents(files.map(|file| file.abs.as_path()))
    }

    /// The documents of a project made of them, each by the file it is
    /// compiled from, the one named `main` first: what Run offers with no
    /// file open.
    pub(crate) fn documents_of_project(&self) -> Vec<PathBuf> {
        let Some(project) = self
            .proj
            .project
            .as_ref()
            .filter(|_| self.is_of_documents())
        else {
            return Vec::new();
        };
        let graph = &self.proj.import_graph;
        // (A Typst file of functions for others to use is none.)
        let has_text = |file: &Path| {
            let symbols = self.proj.symbol_index_by_file.get(file);
            let passages = symbols.is_some_and(|symbols| {
                let mut symbols = symbols.iter();
                symbols.any(|symbol| passages::known(&symbol.kind).is_some())
            });
            let takes = |module: &str| order::taken_in(module, Lang::Typst).is_some();
            let mut edges = graph.imports(file).iter();
            passages || edges.any(|edge| takes(&edge.specifier))
        };
        let files = project.files.iter().map(|file| file.abs.as_path());
        let mut documents: Vec<PathBuf> = files
            .filter(|file| makes_one(graph, file) && graph.importers(file).is_empty())
            .filter(|file| highlight::detect(file) == Some("latex") || has_text(file))
            .map(Path::to_path_buf)
            .collect();
        documents.sort_by_key(|path| main_first(path));
        documents
    }

    /// The document the comments at the top of `v`'s file say it is a part
    /// of: `% !TEX root = ../main.tex`.
    fn root_said(&self, v: &Viewer) -> Option<PathBuf> {
        let said = latex::root_said(&v.source)?;
        let beside = v.abs.parent()?;
        let files = &self.proj.project.as_ref()?.files;
        let there = |name: String| {
            let path = normalize(&beside.join(name));
            files.iter().any(|file| file.abs == path).then_some(path)
        };
        there(said.to_string()).or_else(|| there(format!("{said}.tex")))
    }

    /// The document the PDF `file` was made of: one of its name, `kept`
    /// before another, else the one fewest folders away.
    pub(super) fn source_of(&self, file: &Path, kept: Option<PathBuf>) -> Option<PathBuf> {
        let graph = &self.proj.import_graph;
        let project = self.proj.project.as_ref()?;
        let stem = file.file_stem()?;
        let away = |path: &Path| {
            let shared = path
                .components()
                .zip(file.components())
                .take_while(|(a, b)| a == b);
            let shared = shared.count();
            path.components().count() + file.components().count() - 2 * shared
        };
        let of_name = project.files.iter().map(|entry| entry.abs.as_path());
        let of_name = of_name.filter(|path| path.file_stem() == Some(stem));
        of_name
            .filter(|path| makes_one(graph, path))
            .min_by_key(|path| {
                (
                    Some(*path) != kept.as_deref(),
                    away(path),
                    path.to_path_buf(),
                )
            })
            .map(Path::to_path_buf)
    }

    /// The document the run in the panel makes or made, else the one
    /// Typst's server was told of.
    pub(super) fn last_made(&self) -> Option<PathBuf> {
        let root = &self.proj.project.as_ref()?.root;
        let made = self.debug.plan.as_ref().and_then(RunPlan::document);
        let told = || {
            self.proj
                .link
                .typst_main
                .as_ref()
                .map(|told| told.main.clone())
        };
        made.map(|rel| root.join(rel)).or_else(told)
    }

    /// Typst's server is told which file the one being read is a part of,
    /// once it is up and whenever that is another: see
    /// [`clew_core::lsp::client::LspClient::pin_main`].
    pub(crate) fn sync_typst_main(&mut self) -> Option<Task<Message>> {
        let client = match self.proj.link.lsp.get("typst")? {
            LspSlot::Ready(client) => client,
            _ => return None,
        };
        let server = self.lsp_gen.get("typst").copied()?;
        let v = self.active_viewer()?;
        if v.lsp_lang() != Some("typst") {
            return None;
        }
        let graph = self.proj.import_graph_rev;
        let before = self.proj.link.typst_main.as_ref();
        let before = before.filter(|told| told.server == server);
        if before.is_some_and(|told| told.read == v.abs && told.graph == graph) {
            return None;
        }
        let kept = before.map(|told| told.main.as_path());
        let main = main_of(&self.proj.import_graph, &v.abs, kept)?;
        let known = kept == Some(main.as_path());
        let telling = (!known).then(|| {
            let (client, main) = (client.clone(), main.clone());
            // (One that knows no such command goes on as it was.)
            Task::future(async move { client.pin_main(&main).await }).discard()
        });
        self.proj.link.typst_main = Some(Told {
            server,
            main,
            read: v.abs.clone(),
            graph,
        });
        telling
    }
}
