//! What Explain reads of a project's documents (LaTeX, Typst): each passage's
//! own text, with what the names in it stand for, and what it is explained
//! after — what it holds, and what stands before it that it refers to
//! (`clew_core::passages::order`).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use clew_core::explain::{self, FnKey};
use clew_core::highlight::{self, Lang};
use clew_core::lsp::client::CallItem;
use clew_core::outline;
use clew_core::passages::{self, kind, order};
use clew_core::projectcalls::{Def, FileCalls, ProjectCallGraph, SymEdges};
use iced::Task;

pub(crate) mod around;
mod contents;
mod made;
pub(crate) mod pointed;
pub mod sync;
pub(crate) mod whole;

use crate::app::state::PerFile;
use crate::graph::callgraph::{self, CallTree, Direction, Key, NoTree};
use crate::graph::imports::{ImportGraph, Target};
use crate::graph::index::SymbolEntry;
use crate::{App, Message, SidebarTab, tr};

/// A file as a pass analyzed it: its path, its text and what is in it.
type Analyzed = (PathBuf, String, outline::Analysis);

/// A passage as it is explained.
#[derive(Debug, Default)]
pub(crate) struct Passage {
    /// Its own text, and a line for each name in it that stands for
    /// something else of the project.
    pub text: String,
    /// What it is explained after, in the order it is read.
    pub after: Vec<FnKey>,
    /// Whether another passage of its file holds it: that one is the
    /// file's, and it is that one's.
    pub inner: bool,
}

/// Which files each of the project's document files loads: what the call
/// graph knows a document's parts by. Empty for a project with none.
pub(crate) fn loads(
    analyzed: &[Analyzed],
    graph: &ImportGraph,
) -> HashMap<PathBuf, HashSet<PathBuf>> {
    let documents: Vec<&PathBuf> = analyzed
        .iter()
        .filter(|(_, _, analysis)| analysis.lang.is_document())
        .map(|(path, ..)| path)
        .collect();
    if documents.is_empty() {
        return HashMap::new();
    }
    let packages = graph.packages();
    documents
        .into_iter()
        .map(|path| {
            let files = graph.imported_files(path, &packages);
            (path.clone(), files.into_iter().collect())
        })
        .collect()
}

/// What a document's file defines, and what it refers to.
type ReadFile = (Arc<Vec<SymbolEntry>>, Option<Arc<FileCalls>>);

/// Where a call graph that language servers check ([`crate::app::tasks::
/// RefinePass`]) has the documents' part of it from. A passage refers to
/// another by its label, which no server need be asked about: left to the
/// servers, a paper beside a project's code was dropped from its graph the
/// moment the code was checked.
#[derive(Debug)]
pub(crate) enum PassageGraph {
    /// The documents as the window has read them, linked again: what each
    /// file defines, and what it refers to. (A handle to each of them, and
    /// no share of the project's index, which a pass would hold to its end.)
    Read {
        files: Vec<ReadFile>,
        imports: Arc<ImportGraph>,
    },
    /// The graph a remote project's host linked.
    Linked(Arc<ProjectCallGraph>),
    /// A project with no documents.
    None,
}

impl PassageGraph {
    /// The documents of a local project.
    pub(crate) fn read(
        symbols: &PerFile<Arc<Vec<SymbolEntry>>>,
        calls: &PerFile<Arc<FileCalls>>,
        imports: &Arc<ImportGraph>,
    ) -> PassageGraph {
        let files: Vec<_> = symbols
            .iter()
            .filter(|(path, _)| highlight::is_document(path))
            .map(|(path, symbols)| (symbols.clone(), calls.get(path).cloned()))
            .collect();
        match files.is_empty() {
            true => PassageGraph::None,
            false => PassageGraph::Read {
                files,
                imports: imports.clone(),
            },
        }
    }

    /// The passages, and which refers to which — whole-project work, for
    /// the blocking pool.
    pub(crate) fn part(self) -> (Vec<Def>, SymEdges) {
        let (files, imports) = match self {
            PassageGraph::None => return Default::default(),
            PassageGraph::Linked(graph) => return graph.part(highlight::is_document),
            PassageGraph::Read { files, imports } => (files, imports),
        };
        let defs: Vec<Def> = files
            .iter()
            .flat_map(|(symbols, _)| symbols.iter())
            .map(|s| Def {
                name: s.name.clone(),
                kind: s.kind.clone(),
                file: s.abs.clone(),
                line: s.line,
            })
            .collect();
        ProjectCallGraph::build_from_calls(
            defs,
            files.iter().filter_map(|(_, calls)| calls.as_deref()),
            &imports.scope_map(),
        )
        .part(highlight::is_document)
    }
}

/// The Calls view of a document: what refers to the passage the caret is in,
/// and what it refers to, from the call graph Clew links itself. No language
/// server keeps a hierarchy of them, and all of it is at hand: its rows are
/// there as they are opened, with nothing to wait for.
impl App {
    /// `system`, the instructions to a model about the whole project, as
    /// they are for this one: with what a text asks besides
    /// ([`clew_core::passages::PROJECT_NOTE`]).
    pub(crate) fn about_the_project(&self, system: &str) -> String {
        match self.is_of_documents() {
            true => format!("{system}{}", clew_core::passages::PROJECT_NOTE),
            false => system.to_string(),
        }
    }

    /// Whether the Calls view is of a document: it draws from the call
    /// graph then ([`App::call_graph_in_use`]).
    pub(crate) fn calls_of_a_document(&self) -> bool {
        self.calls_shown()
            && self
                .active_viewer()
                .is_some_and(|v| highlight::is_document(&v.abs))
    }

    /// Whether the tree the Calls view shows is of a document's passage.
    pub(crate) fn tree_of_passages(&self) -> bool {
        let root = self.proj.call_graph.as_ref().and_then(CallTree::root);
        root.is_some_and(|root| highlight::is_document(&root.item.path))
    }

    /// The tree of the passage at `line` (from 0) of `pane`; asked for at a
    /// name (`col`), of what that stands for.
    pub(crate) fn trace_passage(
        &mut self,
        pane: usize,
        line: usize,
        col: Option<usize>,
        followed: bool,
    ) -> Task<Message> {
        // (Read of the graph as it is: one on its way brings the tree up to
        // date as it lands, [`App::passages_again`].)
        let building = self.ensure_call_graph();
        self.proj.call_rev = self.proj.project_calls.graph_rev;
        let Some(v) = self.proj.panes.get(pane).and_then(Option::as_ref) else {
            return building;
        };
        let around = v
            .symbols
            .iter()
            .filter(|s| outline::is_callable(&s.kind))
            .filter(|s| s.line <= line + 1 && line < s.end_line)
            .min_by_key(|s| s.end_line.saturating_sub(s.line));
        // (`\begin{theorem}` is asked of the theorem, not of what the project
        // has `theorem` do.)
        let begins = around.is_some_and(|s| s.line == line + 1);
        let around = around.map(|s| {
            (
                v.abs.clone(),
                s.name.clone(),
                outline::fn_ordinal(&v.symbols, s),
            )
        });
        let meant = col
            .and_then(|col| self.meant_in_document(pane, line, col))
            .filter(|(of, _)| !begins || passages::known(&of.kind).is_some())
            .map(|(of, ordinal)| (of.abs, of.name, ordinal));
        let graph = &self.proj.project_calls.graph;
        let node = [meant, around]
            .into_iter()
            .flatten()
            .find_map(|(file, name, ordinal)| graph.id_of_key(&file, &name, ordinal));
        let Some(node) = node else {
            if self.proj.project_calls.building {
                self.no_call_tree(NoTree::Waiting);
            } else if followed {
                self.no_call_tree(NoTree::Nothing);
            } else {
                self.status = tr!("No call hierarchy for the symbol under the cursor").into();
            }
            return building;
        };
        let direction = self.call_dir;
        self.forget_call_places();
        self.proj.call_pending = None;
        self.proj.call_why = None;
        self.proj.call_graph = Some(self.passage_tree(node, direction, Vec::new()));
        if !followed {
            self.sidebar = SidebarTab::Calls;
            self.show_left_sidebar = true;
            self.status.clear();
        }
        building
    }

    /// The document's tree read again, its rows open as they were: the call
    /// graph it is of is another one now.
    pub(crate) fn passages_again(&mut self) -> Task<Message> {
        self.proj.call_rev = self.proj.project_calls.graph_rev;
        let shown = self.proj.call_graph.as_ref().and_then(|tree| {
            let root = tree.root()?;
            Some((root.item.clone(), tree.direction, tree.open_rows()))
        });
        let Some((item, direction, open)) = shown else {
            // None for want of the graph: asked for again.
            return match self.caret_function() {
                Some(here) if self.calls_shown() => {
                    self.proj.call_for = Some(here.id);
                    self.trace_passage(here.pane, here.line, None, true)
                }
                _ => Task::none(),
            };
        };
        // Found by its name: lines above it have come and gone.
        let graph = &self.proj.project_calls.graph;
        let node = (0..)
            .map_while(|nth| graph.id_of_key(&item.path, &item.name, nth))
            .min_by_key(|&id| graph.node(id).line.abs_diff(item.line + 1));
        match node {
            Some(node) => {
                self.proj.call_graph = Some(self.passage_tree(node, direction, open));
                Task::none()
            }
            None => self.call_tree_gone(),
        }
    }

    /// The document's tree, read the other way.
    pub(crate) fn turn_passages(&mut self) {
        let Some(tree) = &self.proj.call_graph else {
            return;
        };
        let direction = tree.direction.toggled();
        self.call_dir = direction;
        if let Some(node) = tree.root().and_then(|root| self.passage_node(&root.item)) {
            self.proj.call_graph = Some(self.passage_tree(node, direction, Vec::new()));
        }
    }

    /// Row `id` of the document's tree opened, or folded.
    pub(crate) fn toggle_passage(&mut self, id: usize) {
        let Some(mut tree) = self.proj.call_graph.take() else {
            return;
        };
        match tree.get(id).is_some_and(|row| row.expanded) {
            true => tree.toggle(id),
            false => {
                self.open_passage(&mut tree, id);
            }
        }
        self.proj.call_graph = Some(tree);
    }

    /// Every row of the document's tree open, as far as a tree goes.
    pub(crate) fn open_all_passages(&mut self) {
        let Some(mut tree) = self.proj.call_graph.take() else {
            return;
        };
        let mut left: std::collections::VecDeque<usize> = tree.roots().iter().copied().collect();
        while let Some(row) = left.pop_front() {
            if tree.node_count() >= callgraph::MAX_NODES && tree.needs_fetch(row) {
                continue;
            }
            left.extend(self.open_passage(&mut tree, row));
        }
        self.proj.call_graph = Some(tree);
    }

    /// The tree of the passage `node`, the rows `open` opened.
    fn passage_tree(&mut self, node: usize, direction: Direction, open: Vec<Vec<Key>>) -> CallTree {
        self.call_token += 1;
        let item = self.passage_item(node, None);
        let language = highlight::detect(&item.path).unwrap_or_default();
        let mut tree = CallTree::new(self.call_token, direction, language, vec![item]);
        tree.reopen = open;
        let mut left = tree.roots().to_vec();
        while let Some(row) = left.pop() {
            let under = self.open_passage(&mut tree, row);
            left.extend(under.into_iter().filter(|&row| tree.was_open(row)));
        }
        tree
    }

    /// Open `row` of `tree`, and look whether anything is under each of its
    /// rows: one with nothing has no arrow. The rows under it.
    fn open_passage(&self, tree: &mut CallTree, row: usize) -> Vec<usize> {
        let Some(node) = tree.get(row) else {
            return Vec::new();
        };
        if node.cyclic {
            return Vec::new();
        }
        if node.children.is_none() {
            let items = self.passages_beside(&node.item, tree.direction);
            tree.set_children(row, items);
        } else if !node.expanded {
            tree.toggle(row);
        }
        let under = tree.get(row).and_then(|n| n.children.clone());
        let under = under.unwrap_or_default();
        for &row in under.iter().take(callgraph::AHEAD_MAX) {
            if tree.needs_fetch(row) {
                let items = self.passages_beside(&tree.node(row).item, tree.direction);
                tree.know_children(row, items);
            }
        }
        under
    }

    /// The node of the call graph a row of a document's tree is.
    fn passage_node(&self, item: &CallItem) -> Option<usize> {
        let graph = &self.proj.project_calls.graph;
        (0..)
            .map_while(|nth| graph.id_of_key(&item.path, &item.name, nth))
            .find(|&id| graph.node(id).line == item.line + 1)
    }

    /// A row of a document's tree: the passage `node`, and the line (from
    /// 1) it is there for, where it is one that refers to another.
    fn passage_item(&self, node: usize, site: Option<usize>) -> CallItem {
        let node = self.proj.project_calls.graph.node(node);
        CallItem {
            name: node.name.clone(),
            detail: String::new(),
            kind: 0,
            path: node.file.clone(),
            line: node.line.saturating_sub(1),
            character: 0,
            raw: serde_json::Value::Null,
            site: site.map(|line| (line.saturating_sub(1), 0)),
        }
    }

    /// The passages that refer to the one of a row, or that it refers to, as
    /// they stand in their files.
    fn passages_beside(&self, of: &CallItem, direction: Direction) -> Vec<CallItem> {
        let graph = &self.proj.project_calls.graph;
        let Some(id) = self.passage_node(of) else {
            return Vec::new();
        };
        let mut others = match direction {
            Direction::Incoming => graph.callers_of(id).to_vec(),
            Direction::Outgoing => graph.callees_of(id).to_vec(),
        };
        others.sort_by_key(|&i| (&graph.node(i).file, graph.node(i).line));
        others
            .into_iter()
            .map(|other| {
                let site = match direction {
                    Direction::Incoming => self.referred_at(other, id),
                    Direction::Outgoing => self.referred_at(id, other),
                };
                self.passage_item(other, site)
            })
            .collect()
    }

    /// The first line (from 1) on which the passage `from` refers to the
    /// passage `to`. None where the file's references are not at hand: a
    /// remote project's graph comes without them.
    pub(crate) fn referred_at(&self, from: usize, to: usize) -> Option<usize> {
        let graph = &self.proj.project_calls.graph;
        let (from, to) = (graph.node(from), graph.node(to));
        let calls = &self.proj.calls_by_file;
        let labels: HashSet<&str> = calls
            .get(&to.file)
            .into_iter()
            .flat_map(|file| &file.context.labels)
            .filter(|(_, line, name)| *line == to.line && *name == to.name)
            .map(|(label, ..)| label.as_str())
            .collect();
        calls
            .get(&from.file)?
            .calls
            .iter()
            .filter(|site| site.line >= from.line)
            .filter(|site| site.caller.as_deref() == Some(from.name.as_str()))
            .filter(|site| site.callee == to.name || labels.contains(site.callee.as_str()))
            .map(|site| site.line)
            .min()
    }
}

/// The passages of the project's documents, each by its identity. `calls` is
/// the call graph of `files`, built with the `loaded` of [`loads`].
pub(crate) fn passages_read(
    analyzed: &[Analyzed],
    graph: &ImportGraph,
    calls: &ProjectCallGraph,
    files: &[FileCalls],
    loaded: &HashMap<PathBuf, HashSet<PathBuf>>,
) -> HashMap<FnKey, Passage> {
    let documents: Vec<&Analyzed> = analyzed
        .iter()
        .filter(|(_, _, analysis)| analysis.lang.is_document())
        .collect();
    if documents.is_empty() {
        return HashMap::new();
    }
    let part: HashMap<&Path, usize> = documents
        .iter()
        .enumerate()
        .map(|(i, (path, ..))| (path.as_path(), i))
        .collect();
    let parts: Vec<order::Part> = documents
        .iter()
        .map(|(path, source, analysis)| order::Part {
            source,
            symbols: &analysis.symbols,
            takes_in: graph
                .imports(path)
                .iter()
                .filter_map(|edge| {
                    let Target::Internal(target) = &edge.target else {
                        return None;
                    };
                    Some(order::TakenIn {
                        line: edge.line,
                        named: order::taken_in(&edge.specifier, analysis.lang)?,
                        part: *part.get(target.as_path())?,
                    })
                })
                .collect(),
        })
        .collect();
    let excerpts = order::excerpts(&parts);

    // Each passage by its identity, a work and a figure too: what a name in
    // another stands for.
    let keys: Vec<Vec<FnKey>> = documents
        .iter()
        .map(|(path, _, analysis)| {
            let symbols: Vec<outline::Symbol> =
                analysis.symbols.iter().map(|l| l.symbol.clone()).collect();
            outline::fn_ordinals(&symbols)
                .into_iter()
                .zip(symbols)
                .map(|(ordinal, s)| (path.clone(), s.name, ordinal))
                .collect()
        })
        .collect();
    let mut at: HashMap<&FnKey, order::At> = HashMap::new();
    for (i, keys) in keys.iter().enumerate() {
        for (j, key) in keys.iter().enumerate() {
            if outline::is_callable(&documents[i].2.symbols[j].symbol.kind) {
                at.entry(key).or_insert((i, j));
            }
        }
    }
    let works = Works::of(&documents);
    let references = calls.references(files, loaded);

    let mut out = HashMap::new();
    for (&(i, j), excerpt) in &excerpts {
        let key = &keys[i][j];
        // (Of two alike that begin on one line, the first is the one.)
        if at.get(key) != Some(&(i, j)) {
            continue;
        }
        let mut after: Vec<FnKey> = excerpt
            .holds
            .iter()
            .map(|&(i, j)| keys[i][j].clone())
            .collect();
        let mut held: HashSet<FnKey> = after.iter().cloned().collect();
        let mut named: Vec<String> = Vec::new();
        for (name, target) in references.get(key).into_iter().flatten() {
            let Some(&(ti, tj)) = at.get(target) else {
                continue;
            };
            if named.len() < MOST_NAMED
                && let Some(line) = stands_for(documents[ti], tj, name, &works)
            {
                named.push(line);
            }
            let before = excerpts
                .get(&(ti, tj))
                .is_some_and(|of| of.ends < excerpt.ends);
            if before && held.insert(target.clone()) {
                after.push(target.clone());
            }
        }
        let lang = documents[i].2.lang;
        out.insert(
            key.clone(),
            Passage {
                text: with_names(&excerpt.text, &named, lang),
                after,
                inner: false,
            },
        );
    }
    for (&(i, _), excerpt) in &excerpts {
        for &(hi, hj) in excerpt.holds.iter().filter(|(hi, _)| *hi == i) {
            if let Some(passage) = out.get_mut(&keys[hi][hj]) {
                passage.inner = true;
            }
        }
    }
    out
}

/// Most names one passage's text is given the meaning of.
const MOST_NAMED: usize = 60;

/// `text`, and after it what the names in it stand for, as a comment of its
/// language.
fn with_names(text: &str, named: &[String], lang: Lang) -> String {
    if named.is_empty() {
        return text.to_string();
    }
    let mark = match lang {
        Lang::Typst => "//",
        _ => "%",
    };
    let mut out = format!("{}\n\n{mark} The names used above:\n", text.trim_end());
    for line in named {
        out.push_str(&format!("{mark} {line}\n"));
    }
    out
}

/// What `name`, written in a passage, stands for: the `j`th symbol of `file`.
fn stands_for(file: &Analyzed, j: usize, name: &str, works: &Works) -> Option<String> {
    let (path, source, analysis) = file;
    let item = &analysis.symbols[j];
    let of = item.symbol.kind.as_str();
    let text = || {
        let (start, end) = item.declaration;
        let text = source.get(start..end).unwrap_or("");
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        shortened(&text, 240)
    };
    let said = match of {
        kind::WORK => match works.said(path, &item.symbol.name) {
            Some(said) => said,
            // A work listed in the paper itself: as it is written there.
            None if analysis.lang != Lang::Bibtex => text(),
            None => return None,
        },
        // What it says, not what it is called.
        kind::EQUATION => format!("equation {}", text()),
        _ if passages::is_passage(of) || of == kind::THEOREM => match item.symbol.name.as_str() {
            // (With no title: how its text begins.)
            title if title == name => format!(
                "{} “{}”",
                passages::word(of),
                shortened(&begins(source, item, analysis.lang), 160)
            ),
            title => format!("{} “{title}”", passages::word(of)),
        },
        _ => return None,
    };
    Some(format!("{name}: {said}"))
}

/// How the text of the passage `item` begins, past its heading and its
/// label.
fn begins(source: &str, item: &outline::Located, lang: Lang) -> String {
    let text = source
        .get(item.signature_end..item.declaration.1)
        .unwrap_or("");
    // (Enough for a few words, not a chapter.)
    let text = match text.char_indices().nth(600) {
        Some((cut, _)) => &text[..cut],
        None => text,
    };
    match lang {
        Lang::Typst => clew_core::typst::plain_text(text),
        _ => clew_core::latex::plain_text(text),
    }
}

fn shortened(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((cut, _)) => format!("{}…", text[..cut].trim_end()),
        None => text.to_string(),
    }
}

/// The works of the project's bibliographies, as a reader is told them.
struct Works<'a> {
    files: BTreeMap<&'a Path, HashMap<String, String>>,
}

impl<'a> Works<'a> {
    fn of(documents: &[&'a Analyzed]) -> Works<'a> {
        let files = documents
            .iter()
            .filter(|(_, _, analysis)| analysis.lang == Lang::Bibtex)
            .map(|(path, source, _)| {
                let works = clew_core::latex::entries(source)
                    .into_iter()
                    .filter(|entry| !entry.title.is_empty())
                    .map(|entry| (entry.key.clone(), work_said(&entry)))
                    .collect();
                (path.as_path(), works)
            })
            .collect();
        Works { files }
    }

    fn said(&self, file: &Path, key: &str) -> Option<String> {
        self.files.get(file)?.get(key).cloned()
    }
}

/// A work in a line: who wrote it, what it is called, where and when.
pub(crate) fn work_said(entry: &clew_core::latex::Entry) -> String {
    let mut parts: Vec<String> = Vec::new();
    match entry.authors.as_slice() {
        [] => {}
        [one] => parts.push(one.clone()),
        [one, other] => parts.push(format!("{one} and {other}")),
        [one, ..] => parts.push(format!("{one} et al.")),
    }
    parts.push(format!("“{}”", entry.title));
    for part in [&entry.venue, &entry.year] {
        if !part.is_empty() {
            parts.push(part.clone());
        }
    }
    parts.join(", ")
}

/// What a file of a document holds besides its passages, for what it is
/// explained from: its figures and formulas, its works — or its text, of a
/// file with no passage at all (a picture drawn in TikZ).
pub(crate) fn rest_of(file: &Analyzed, passages: usize) -> String {
    let (_, source, analysis) = file;
    if analysis.lang == Lang::Bibtex {
        let works: Vec<String> = clew_core::latex::entries(source)
            .iter()
            .map(work_said)
            .collect();
        return match works.len() {
            0 => String::new(),
            n => format!("Works ({n}):\n{}\n", works.join("\n")),
        };
    }
    let items: Vec<String> = analysis
        .symbols
        .iter()
        .filter(|item| {
            let of = item.symbol.kind.as_str();
            passages::is_item(of) || !outline::is_callable(of)
        })
        .map(|item| format!("{} {}", passages::word(&item.symbol.kind), item.symbol.name))
        .collect();
    let mut out = String::new();
    if !items.is_empty() {
        out.push_str(&format!("Holds: {}\n", items.join(", ")));
    }
    if passages == 0 && !source.trim().is_empty() {
        out.push_str(&format!("Text:\n{}\n", source.trim()));
    }
    out
}

/// The summaries of what `item` of `analysis` refers to in its own file, by
/// the names of the passages: what a walk through it is given beside its
/// text. (Elsewhere in the project a label's passage is not known from one
/// file.)
pub(crate) fn referred_summaries(
    analysis: &outline::Analysis,
    item: &outline::Located,
    summaries: &HashMap<String, Option<String>>,
) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for call in analysis.calls_made_by(item) {
        let labelled = analysis
            .context
            .labels
            .iter()
            .find(|(label, ..)| *label == call.callee);
        let Some((_, line, name)) = labelled else {
            continue;
        };
        let name = analysis
            .symbols
            .iter()
            .filter(|l| l.symbol.line == *line && l.symbol.name == *name)
            .find(|l| passages::textual(&l.symbol.kind).is_some())
            .map(|l| l.symbol.name.as_str());
        if let Some(name) = name
            && let Some(Some(summary)) = summaries.get(name)
            && out.iter().all(|(other, _)| other != name)
        {
            out.push((name.to_string(), summary.clone()));
        }
    }
    out
}

/// What a passage's prompt takes it for ([`explain::AskedAs`]).
pub(crate) fn asked_as(item: &outline::Located, lang: Lang) -> explain::AskedAs {
    explain::AskedAs::of(&item.symbol.kind, lang)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tasks::{ExplainSources, gather_explain_inputs_from};

    fn inputs(files: &[(&str, &str)]) -> explain::Inputs {
        let root = PathBuf::from("/p");
        let sources = ExplainSources {
            read: files
                .iter()
                .map(|(rel, text)| {
                    let path = root.join(rel);
                    let lang = clew_core::highlight::detect(&path).unwrap();
                    (path, (text.to_string(), lang))
                })
                .collect(),
            ..ExplainSources::default()
        };
        gather_explain_inputs_from(sources, root, &explain::Cache::new())
    }

    /// A paper in several files is explained as it is read: a section after
    /// what it holds, wherever that is written, and after what it refers to
    /// that stands before it — and no two of its parts are one knot,
    /// though they refer to each other.
    #[test]
    fn a_paper_is_explained_in_the_order_it_is_read() {
        let main = r"\documentclass{article}
\newcommand{\R}{\mathbb{R}}
\begin{document}
\section{Introduction}\label{sec:intro}
\input{sections/intro}
\section{Results}\label{sec:results}
\input{sections/results}
\bibliography{refs}
\end{document}
";
        let intro = "We study how primes are spread among the numbers, and prove in\n\
                     \\cref{sec:results} what \\cite{euclid} knew about them long ago.\n";
        let results = r"Following \cref{sec:intro}, here is what we prove and how it goes, step by
step, for each of the cases that a reader may ask about.
\begin{equation}\label{eq:bound}
  p_n < 2^{2^n}
\end{equation}
\begin{theorem}[Euclid]\label{thm:main}
There are infinitely many primes, by \eqref{eq:bound}.
\end{theorem}
\begin{corollary}\label{cor:next}
By \cref{thm:main}, and as \cref{cor:last} says.
\end{corollary}
\begin{corollary}\label{cor:last}
By \cref{cor:next}.
\end{corollary}
";
        let refs = "@book{euclid, author = {Euclid}, title = {Elements}, year = {1482}}\n";
        let inputs = inputs(&[
            ("main.tex", main),
            ("sections/intro.tex", intro),
            ("sections/results.tex", results),
            ("refs.bib", refs),
        ]);
        let of = |name: &str| {
            inputs
                .functions
                .iter()
                .find(|f| f.name.starts_with(name))
                .unwrap_or_else(|| panic!("{name} of {:?}", inputs.functions))
        };
        let after =
            |name: &str| -> Vec<&str> { of(name).callees.iter().map(|k| k.1.as_str()).collect() };
        assert_eq!(after("Introduction").len(), 1);
        assert!(after("Introduction")[0].starts_with("We study how primes"));
        // (Its "see Section 2" is no reason to read that first.)
        assert!(after("We study").is_empty());
        assert_eq!(after("cor:next"), ["Euclid"]);
        assert_eq!(after("cor:last"), ["cor:next"]);
        assert_eq!(after("Following")[..3], ["Euclid", "cor:next", "cor:last"]);
        let groups = explain::schedule(&inputs);
        assert!(groups.iter().all(|g| g.nodes.len() == 1), "a knot");

        // What the names in a text stand for is told with it.
        let text = &of("We study").body;
        assert!(text.contains("% sec:results: section “Results”"), "{text}");
        assert!(
            text.contains("% euclid: Euclid, “Elements”, 1482"),
            "{text}"
        );
        let text = &of("Euclid").body;
        assert!(
            text.contains("% eq:bound: equation \\begin{equation}"),
            "{text}"
        );

        // A file's own are the passages no other of it holds.
        let file = |name: &str| {
            let path = PathBuf::from("/p").join(name);
            inputs.files.iter().find(|f| f.path == path).unwrap()
        };
        let own: Vec<&str> = file("sections/results.tex")
            .functions
            .iter()
            .map(|k| k.1.as_str())
            .collect();
        assert_eq!(own.len(), 1, "{own:?}");
        assert!(
            file("refs.bib")
                .structure
                .contains("Euclid, “Elements”, 1482")
        );
        assert!(file("main.tex").structure.contains("\\R"));
    }

    /// Prints what Explain would read of the folder `DOCS_DIR` names: how
    /// many passages, the largest group explained as one, and the passages
    /// whose name holds `DOCS_SHOW`.
    #[test]
    #[ignore = "reads the folder DOCS_DIR names"]
    fn what_explain_reads_of_a_folder() {
        let Ok(dir) = std::env::var("DOCS_DIR") else {
            return;
        };
        let show = std::env::var("DOCS_SHOW").unwrap_or_default();
        let root = PathBuf::from(dir).canonicalize().unwrap();
        let files: Vec<PathBuf> = clew_core::fs_scan::scan(root.clone())
            .files
            .iter()
            .map(|f| f.abs.clone())
            .collect();
        let start = std::time::Instant::now();
        let inputs =
            crate::app::tasks::gather_explain_inputs(files, root, &explain::Cache::new()).unwrap();
        println!("gathered in {:?}", start.elapsed());
        let groups = explain::schedule(&inputs);
        let largest = groups.iter().max_by_key(|g| g.nodes.len());
        println!(
            "{} passages and functions, {} files, {} groups, the largest of {}",
            inputs.functions.len(),
            inputs.files.len(),
            groups.len(),
            largest.map_or(0, |g| g.nodes.len())
        );
        if let Some(largest) = largest.filter(|g| g.nodes.len() > 1) {
            println!("{:#?}", largest.nodes);
        }
        let mut sizes: Vec<(usize, &str)> = inputs
            .functions
            .iter()
            .map(|f| (f.body.len(), f.name.as_str()))
            .collect();
        sizes.sort_unstable_by(|a, b| b.cmp(a));
        println!("longest: {:?}", &sizes[..sizes.len().min(5)]);
        if show.is_empty() {
            return;
        }
        for f in inputs.functions.iter().filter(|f| f.name.contains(&show)) {
            println!("=== {:?} {} ({})", f.asked, f.name, f.file.display());
            println!("{}", f.body);
            let after: Vec<&str> = f.callees.iter().map(|k| k.1.as_str()).collect();
            println!("--- after {after:?}");
        }
        for f in inputs
            .files
            .iter()
            .filter(|f| f.path.display().to_string().contains(&show))
        {
            let own: Vec<&str> = f.functions.iter().map(|k| k.1.as_str()).collect();
            println!(
                "=== file {}\n{}\n--- {own:?}",
                f.path.display(),
                f.structure
            );
        }
    }
}
