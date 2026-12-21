//! Per-project memos for view work that depends only on slowly-changing state.
//!
//! The view is rebuilt after every message — a scroll, a mouse move — and a
//! few panels used to recompute whole-collection results each time: the
//! Explain tab scanned and sorted the entire explanation cache for the open
//! node's children, the DOCS tab regrouped every documented item, and the
//! import overlay re-ranked every file by fan-in and fan-out. Each of those
//! now lives here, keyed by the generation of the data it is derived from
//! (plus the view options that shape it), and is recomputed only when that
//! key changes. The memos live in the project's session, so a generation
//! only has to be unique within one project: a new project starts from an
//! empty set.
//!
//! `view` only gets `&App`, so a memo fills itself through a `RefCell` — the
//! same shape the viewer's own memos use (`viewer::Memo`). Values are handed
//! out as `Arc`s so no borrow of the cell outlives the lookup.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;

/// One memoized value and the key it was computed for.
#[derive(Debug)]
pub(crate) struct Memo<K, V> {
    slot: RefCell<Option<(K, Arc<V>)>>,
}

impl<K, V> Default for Memo<K, V> {
    fn default() -> Self {
        Memo {
            slot: RefCell::new(None),
        }
    }
}

impl<K: PartialEq, V> Memo<K, V> {
    /// The value for `key`: the held one when it was computed for an equal
    /// key, else `compute()`'s (which then replaces it). `compute` runs with
    /// the cell released, so it may consult other memos freely.
    pub(crate) fn get_or(&self, key: K, compute: impl FnOnce() -> V) -> Arc<V> {
        if let Some((held, value)) = self.slot.borrow().as_ref()
            && *held == key
        {
            return Arc::clone(value);
        }
        let value = Arc::new(compute());
        *self.slot.borrow_mut() = Some((key, Arc::clone(&value)));
        value
    }

    /// What `read` makes of the value held, and of the key it is for.
    pub(crate) fn held<R>(&self, read: impl FnOnce(&K, &V) -> R) -> Option<R> {
        let slot = self.slot.borrow();
        slot.as_ref().map(|(key, value)| read(key, value))
    }
}

/// The view's memos (one set per open project, on `ProjectSession::view_memo`).
#[derive(Default, Debug)]
pub struct ViewMemo {
    /// The project's outline, as the Progress view lists it
    /// (`App::project_outline`). Keyed by
    /// `ProjectSession::symbol_index_rev`.
    pub(crate) project_outline: Memo<u64, crate::app::ProjectOutline>,
    /// The Explain tab's "CONTAINS" rows for the open node: `(label, node)`,
    /// sorted by label. Keyed by `(ExplainState::cache_seq, node)` — the
    /// cache's generation, bumped by every change to it.
    pub(crate) explain_children: Memo<(u64, crate::explain::Node), Vec<ChildRow>>,
    /// The DOCS tree's groups. Keyed by [`DocsKey`].
    pub(crate) docs_groups: Memo<DocsKey, Vec<DocsGroup>>,
    /// The project-calls overlay's rankings, keyed by
    /// `(ProjectCallsState::graph_rev, ProjectSession::symbol_index_rev)`: the
    /// graph they rank, and the symbol index that says which nodes are tests.
    pub(crate) calls_summary: Memo<(u64, u64, crate::app::Only), CallsSummary>,
    /// Each of the call graph's nodes as its list's search reads it — its
    /// name as it is called from outside its owner (`SymbolEntry::shown_name`),
    /// in lower case — by node id. Keyed as `calls_summary` is.
    pub(crate) calls_names: Memo<(u64, u64), Vec<String>>,
    /// What the Call Graph's list finds for a query, best first: node ids.
    /// Keyed by the graph's and the index's generation and the query.
    pub(crate) calls_found: Memo<(u64, u64, crate::app::Only, String), Vec<usize>>,
    /// What the Import Graph's list finds for a query (`ui::imports_found`).
    /// Keyed by the import graph's generation, which rankings its places
    /// are in (`App::import_ranks_id`) and the query.
    pub(crate) imports_found: Memo<(u64, u64, String), ImportsFound>,
    /// The languages of the call graph's functions and passages, the one
    /// with the most first (`App::graph_languages`). Keyed by the graph's
    /// generation.
    pub(crate) calls_languages: Memo<u64, Vec<&'static str>>,
    /// The languages of the type graph's types, likewise. Keyed by what
    /// the graph was built from.
    pub(crate) types_languages: Memo<Option<(u64, u64)>, Vec<&'static str>>,
    /// How many types, relations and inheritance links the Type Graph's
    /// list holds of the languages it is narrowed to (`ui::listed`).
    pub(crate) types_counted: Memo<TypesCountedKey, (usize, usize, usize)>,
    /// What the Type Graph's list finds for a query, best first: type ids
    /// (`ui::types_found`).
    pub(crate) types_found: Memo<TypesFoundKey, Vec<usize>>,
    /// How many inheritance links run between the types the Type Graph's
    /// map draws (`ui::types_drawn`). Keyed by the layout's generation.
    pub(crate) types_inherited: Memo<u64, usize>,
    /// What the node picked on a map is linked with, as its panel lists
    /// it (`ui::node_links`). Keyed by the layout's, the call graph's and
    /// the import graph's generation, what the type graph was built from,
    /// and the node.
    pub(crate) node_links: Memo<NodeLinksKey, crate::ui::NodeLinks>,
    /// A project graph's list (`ui::map_listed`): its rankings and its
    /// nodes by kind. Keyed by the graphs read and which of them it is.
    pub(crate) map_listed: Memo<(Graphs, usize), MapListed>,
    /// What a project graph's list finds for a query, best first: node
    /// ids (`ui::maps_found`). Keyed as `map_listed` is, and by the query.
    pub(crate) maps_found: Memo<(Graphs, usize, String), Vec<usize>>,
    /// The "reached from" chains of the explained function: node ids, entry
    /// first, keyed by graph and index generation and the function's node id
    /// in that graph — the id the walk starts from, which tells a file's
    /// second `new` from its first where the file and name cannot.
    pub(crate) entry_paths: Memo<(u64, u64, usize), Vec<Vec<usize>>>,
    /// The files the last debug run stopped in, keyed by the trace's
    /// revision: the map rings them.
    pub(crate) trace_files: Memo<u64, std::collections::HashSet<std::path::PathBuf>>,
    /// The call graph's nodes the last run stopped in, with their stop
    /// counts, most first; keyed by graph and trace revision.
    pub(crate) trace_visits: Memo<(u64, u64), Vec<super::graph::TraceVisit>>,
    /// The call-graph languages the symbol index holds a function of, sorted
    /// — what a refinement covering none of theirs leaves out — keyed by
    /// `ProjectSession::symbol_index_rev`.
    pub(crate) function_languages: Memo<u64, Vec<&'static str>>,
    /// The project glossary, keyed on the docs generation and the explain
    /// cache sequence it was built from (`App::glossary`).
    pub(crate) glossary: Memo<(u64, u64), crate::app::glossary::Glossary>,
    /// What the Glossary page's search finds, best first
    /// (`Glossary::found`). Keyed as `glossary` is, and by the query.
    pub(crate) glossary_found: Memo<(u64, u64, String), Vec<usize>>,
    /// The Glossary page's list as it is set at one width
    /// (`ui::glossary`). Keyed as `glossary_found` is, and by the width.
    pub(crate) glossary_list: Memo<(u64, u64, String, u32), super::glossary::GlossaryList>,
    /// The open Rust file's `impl` blocks, which head its outline's items
    /// (`App::outline_groups`), keyed by the file and the very text they
    /// were read from — held, so a new text is never taken for it.
    pub(crate) outline_groups:
        Memo<(std::path::PathBuf, Arc<String>), Vec<clew_core::outline::ImplBlock>>,
    /// The parts of the file being read, as the Outline lists them
    /// (`App::outline`).
    pub(crate) outline: Memo<crate::app::outline::ReadOf, crate::app::outline::Outline>,
}

/// What a picked node's links are of ([`ViewMemo::node_links`]).
pub(crate) type NodeLinksKey = (u64, u64, u64, Option<(u64, u64)>, usize);

/// A key that is one allocation, equal to itself alone: what a memo of
/// something with no generation of its own is keyed by. Held by the memo,
/// so nothing else is made at its address while it is the key.
#[derive(Debug)]
pub(crate) struct Same<T>(pub(crate) Arc<T>);

impl<T> PartialEq for Same<T> {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// The project's graphs as last read, as a memo's key: these, and no
/// others read since.
pub(crate) type Graphs = Same<Vec<clew_protocol::ProjectMap>>;

/// A project graph's list, arranged (`ui::map_listed`): node ids
/// throughout.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct MapListed {
    /// For each node, how many others have an arrow to it, and how many it
    /// has an arrow to.
    pub(crate) from: Vec<usize>,
    pub(crate) to: Vec<usize>,
    /// For a node with an arrow to one other alone, that arrow: its place
    /// among the graph's edges.
    pub(crate) only: Vec<Option<usize>>,
    /// Whether the graph has nodes of more than one kind: a row says its
    /// node's kind where a heading has not.
    pub(crate) several: bool,
    /// A large graph of one kind's rankings: the nodes the most others
    /// lead to, and the ones that lead to the most, the first of each
    /// first. Empty for any other graph.
    pub(crate) most_from: Vec<usize>,
    pub(crate) most_to: Vec<usize>,
    /// Each kind of node, the kind of the most linked node first, with the
    /// nodes of it the list has rows for — the most linked first — and how
    /// many it leaves out. Empty where the rankings stand for them.
    pub(crate) kinds: Vec<(String, Vec<usize>, usize)>,
}

/// One "CONTAINS" row: what it shows, and the node it opens.
pub(crate) type ChildRow = (String, crate::explain::Node);

/// What the Type Graph's counts of some languages are kept by: what the
/// type graph was built from, and the languages.
pub(crate) type TypesCountedKey = (Option<(u64, u64)>, crate::app::Only);

/// What a search of the Type Graph's list is of: what the type graph was
/// built from (`ProjectSession::type_graph_key`), the languages it is
/// narrowed to, and the query.
pub(crate) type TypesFoundKey = (Option<(u64, u64)>, crate::app::Only, String);

/// What the DOCS grouping depends on: the index generation
/// (`DocsState::generation`) and the three view options that shape it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DocsKey {
    pub(crate) generation: u64,
    pub(crate) by_module: bool,
    pub(crate) show_all: bool,
    /// The trimmed, lowercased filter.
    pub(crate) query: String,
}

/// One DOCS group: its label (a file rel or a module path) and its visible
/// items as `(file index, item index)` into `DocsState::files`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DocsGroup {
    pub(crate) label: String,
    pub(crate) items: Vec<(usize, usize)>,
}

/// The import overlay's numbers: counts, external packages, and the two
/// top-12 rankings with each file's `(fan-in, fan-out)`. Computed by the
/// import job ([`crate::ui::import_ranks`]), held on the project session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ImportRanks {
    pub(crate) files: usize,
    pub(crate) internal_edges: usize,
    /// Each external package with how many of the project's files import
    /// it, the most imported first (ties by name).
    pub(crate) externals: Vec<(String, usize)>,
    pub(crate) by_fan_in: Vec<RankedFile>,
    pub(crate) by_fan_out: Vec<RankedFile>,
    /// Every file of the graph with its counts, by path: what the list's
    /// search finds its files among.
    pub(crate) all: Vec<RankedFile>,
}

/// The part of the import graph some languages' files make
/// (`ImportGraph::only`): which languages, its counts and rankings, and
/// the cycles among its files — with the number of the layout it came
/// with, which tells it from the part before it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportsOf {
    pub(crate) only: crate::app::Only,
    pub(crate) ranks: ImportRanks,
    pub(crate) cycles: Vec<Vec<PathBuf>>,
    pub(crate) seq: u64,
}

/// What the Import Graph's list finds for a query, best first: files, as
/// places in [`ImportRanks::all`], and external packages, as places in
/// [`ImportRanks::externals`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ImportsFound {
    pub(crate) files: Vec<usize>,
    pub(crate) packages: Vec<usize>,
}

/// A ranked file with its fan-in and fan-out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RankedFile {
    pub(crate) path: PathBuf,
    pub(crate) fan_in: usize,
    pub(crate) fan_out: usize,
}

/// The project-calls overlay's rankings: the most-called functions and the
/// uncalled ones (test functions left out), each as `(node id, count)` — the
/// caller count for a hub, the callee count for an uncalled function.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct CallsSummary {
    pub(crate) hubs: Vec<(usize, usize)>,
    pub(crate) uncalled: Vec<(usize, usize)>,
    /// What a document has to be referred to — a figure, a labelled
    /// formula, a work of its bibliography — and nothing refers to.
    pub(crate) unused: Vec<usize>,
    /// The entry points among the graph's nodes — mains, routes, commands,
    /// handlers (see `clew_core::outline::entry_kind`) — each with its kind's
    /// label, by kind then name. Not "uncalled": execution enters through
    /// them.
    pub(crate) entries: Vec<(usize, &'static str)>,
    /// How many nodes are ranked — the graph's, or those of the language
    /// it is narrowed to — and of them how many are functions and how
    /// many a document's passages; and the calls between them.
    pub(crate) nodes: usize,
    pub(crate) functions: usize,
    pub(crate) passages: usize,
    pub(crate) edges: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn a_memo_recomputes_only_when_its_key_changes() {
        let memo: Memo<u64, String> = Memo::default();
        let runs = Cell::new(0);
        let compute = |s: &str| {
            runs.set(runs.get() + 1);
            s.to_string()
        };
        assert_eq!(*memo.get_or(1, || compute("one")), "one");
        assert_eq!(*memo.get_or(1, || compute("again")), "one", "same key");
        assert_eq!(runs.get(), 1);
        assert_eq!(*memo.get_or(2, || compute("two")), "two");
        assert_eq!(runs.get(), 2);
        // Going back to an older key recomputes: only the latest is held.
        assert_eq!(*memo.get_or(1, || compute("one'")), "one'");
        assert_eq!(runs.get(), 3);
    }
}
