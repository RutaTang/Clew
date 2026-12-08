//! Call-hierarchy tree state: a lazily-expanded arena of callers (or callees)
//! around a symbol, backed by the LSP call-hierarchy API. Each node fetches its
//! children only when expanded; a node whose callable already appears among its
//! ancestors is marked cyclic and never expanded further, so recursion can't
//! loop forever.

use crate::graph::tree::{self, TreeNode};
use crate::lsp::client::CallItem;
use crate::tr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Who calls this symbol.
    Incoming,
    /// What this symbol calls.
    Outgoing,
}

impl Direction {
    pub fn label(self) -> &'static str {
        match self {
            // As the margin says them: "Callers / Callees" here beside
            // "Called by / Calls" there named one thing two ways.
            Direction::Incoming => tr!("Called By"),
            Direction::Outgoing => tr!("Calls"),
        }
    }

    pub fn toggled(self) -> Direction {
        match self {
            Direction::Incoming => Direction::Outgoing,
            Direction::Outgoing => Direction::Incoming,
        }
    }

    /// What the view says, in its middle, of a function with none.
    pub fn none(self) -> &'static str {
        match self {
            Direction::Incoming => tr!("No Callers"),
            Direction::Outgoing => tr!("No Calls"),
        }
    }
}

/// What a row is, to find it again in a tree traced anew: its file and its
/// name.
pub type Key = (std::path::PathBuf, String);

/// Why the view has no tree for the function the caret is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoTree {
    /// Its language's server is starting, or still reading the project:
    /// asked once it has.
    Waiting,
    /// Its language has no server running.
    NoServer,
    /// The server has no call hierarchy for it.
    Nothing,
}

#[derive(Debug, Clone)]
pub struct Node {
    pub item: CallItem,
    pub depth: usize,
    pub parent: Option<usize>,
    /// `None` until this node's children have been fetched.
    pub children: Option<Vec<usize>>,
    pub expanded: bool,
    /// A fetch of this node's children is in flight.
    pub loading: bool,
    /// The callable already appears on the ancestor path — treated as a leaf.
    pub cyclic: bool,
    /// Callers/callees the server reported that are NOT shown because the
    /// tree reached [`MAX_NODES`]. Non-zero means "more exist" — without it a
    /// node fetched once the arena was full read as "no callers".
    pub hidden: usize,
    /// Asked, ahead of the reader, what it has under it
    /// ([`CallTree::ask_ahead`]): until that is known it has no arrow.
    pub asked_ahead: bool,
}

impl Node {
    /// Whether the row has an arrow to open or fold it by: something under
    /// it, or — never asked ahead — maybe something. A row asked ahead has
    /// none until it is known to have rows: every row had an arrow until it
    /// was pressed, and the press of one with nothing under it only took
    /// its arrow away.
    pub fn opens(&self) -> bool {
        !self.cyclic
            && match &self.children {
                Some(children) => !children.is_empty(),
                None => !self.asked_ahead,
            }
    }
}

impl TreeNode for Node {
    fn parent(&self) -> Option<usize> {
        self.parent
    }
    fn children(&self) -> Option<&[usize]> {
        self.children.as_deref()
    }
    fn expanded(&self) -> bool {
        self.expanded
    }
}

#[derive(Debug, Clone)]
pub struct CallTree {
    /// Identity of this tree (minted from `App::call_token`). Child fetches
    /// carry it back; node ids are bare indices, so a result may only attach
    /// to the exact tree it was requested from.
    pub token: u64,
    pub direction: Direction,
    /// Language of the server used for every fetch in this tree.
    pub lang: &'static str,
    pub root_name: String,
    /// A file this tree references changed on disk — the tree may be out of date.
    pub stale: bool,
    /// "Expand All": newly fetched children are auto-expanded recursively (up to
    /// the project boundary / a node cap).
    pub full: bool,
    /// The rows that were open in the tree this one was traced again from
    /// ([`CallTree::open_rows`]): opened again as they come.
    pub reopen: Vec<Vec<Key>>,
    nodes: Vec<Node>,
    roots: Vec<usize>,
}

/// Cap on tree size so "Expand All" on a hub symbol can't fan out unboundedly.
pub const MAX_NODES: usize = 800;

/// How many of a row's rows are asked about ahead of the reader at a time
/// ([`CallTree::ask_ahead`]): a hub's hundreds of callers are not each asked
/// what calls them.
pub const AHEAD_MAX: usize = 40;

/// How full the tree may be with what was asked ahead kept in it: the rest
/// of [`MAX_NODES`] is for the rows the reader opens.
const AHEAD_ROOM: usize = MAX_NODES / 2;

impl CallTree {
    pub fn new(token: u64, direction: Direction, lang: &'static str, roots: Vec<CallItem>) -> Self {
        let root_name = roots.first().map(|i| i.name.clone()).unwrap_or_default();
        let mut tree = CallTree {
            token,
            direction,
            lang,
            root_name,
            stale: false,
            full: false,
            reopen: Vec::new(),
            nodes: Vec::new(),
            roots: Vec::new(),
        };
        for item in roots {
            let id = tree.push(item, 0, None);
            tree.roots.push(id);
        }
        tree
    }

    pub fn roots(&self) -> &[usize] {
        &self.roots
    }

    /// The function the tree is of.
    pub fn root(&self) -> Option<&Node> {
        self.roots.first().and_then(|&r| self.nodes.get(r))
    }

    /// The rows from under the root down to `id`, each by what it is.
    fn row_path(&self, id: usize) -> Vec<Key> {
        let mut path = Vec::new();
        let mut at = Some(id);
        while let Some(n) = at.and_then(|i| self.nodes.get(i)) {
            if n.parent.is_none() || path.len() > self.nodes.len() {
                break;
            }
            path.push((n.item.path.clone(), n.item.name.clone()));
            at = n.parent;
        }
        path.reverse();
        path
    }

    /// The rows open under the root, each as the rows on the way to it:
    /// what a tree traced again from the same function opens again.
    pub fn open_rows(&self) -> Vec<Vec<Key>> {
        self.visible()
            .into_iter()
            .filter(|&id| {
                self.nodes[id].parent.is_some()
                    && self.nodes[id].expanded
                    && self.nodes[id]
                        .children
                        .as_ref()
                        .is_some_and(|c| !c.is_empty())
            })
            .map(|id| self.row_path(id))
            .collect()
    }

    /// Whether row `id` was open in the tree this one was traced again from.
    pub fn was_open(&self, id: usize) -> bool {
        !self.reopen.is_empty() && self.reopen.contains(&self.row_path(id))
    }

    /// Whether anything on screen can still be opened: a row not asked
    /// about, or one folded over what it has.
    pub fn can_expand(&self) -> bool {
        self.visible().into_iter().any(|id| {
            let n = &self.nodes[id];
            n.parent.is_some()
                && !n.cyclic
                && match &n.children {
                    None => true,
                    Some(children) => !children.is_empty() && !n.expanded,
                }
        })
    }

    /// Node `id`. Panics on an id this tree never issued; message handlers
    /// that carry ids across a possible tree swap use [`CallTree::get`].
    pub fn node(&self, id: usize) -> &Node {
        &self.nodes[id]
    }

    /// Node `id`, or `None` for a stale id (from a tree since replaced).
    pub fn get(&self, id: usize) -> Option<&Node> {
        self.nodes.get(id)
    }

    fn push(&mut self, item: CallItem, depth: usize, parent: Option<usize>) -> usize {
        let cyclic = tree::any_on_path(&self.nodes, parent, |n| {
            n.item.path == item.path && n.item.line == item.line && n.item.name == item.name
        });
        let id = self.nodes.len();
        self.nodes.push(Node {
            item,
            depth,
            parent,
            children: None,
            expanded: false,
            loading: false,
            cyclic,
            hidden: 0,
            asked_ahead: false,
        });
        id
    }

    /// The rows under `id` to ask about ahead of the reader — the first
    /// [`AHEAD_MAX`] of them not asked — marked as asked: whether each has
    /// anything under it is known before it is given an arrow
    /// ([`Node::opens`]).
    pub fn ask_ahead(&mut self, id: usize) -> Vec<usize> {
        let Some(children) = self.nodes.get(id).and_then(|n| n.children.clone()) else {
            return Vec::new();
        };
        let ids: Vec<usize> = children
            .into_iter()
            .filter(|&c| {
                let n = &self.nodes[c];
                n.children.is_none() && !n.cyclic && !n.loading && !n.asked_ahead
            })
            .take(AHEAD_MAX)
            .collect();
        for &c in &ids {
            self.nodes[c].asked_ahead = true;
        }
        ids
    }

    /// What row `id` has under it, learnt ahead of the reader opening it
    /// ([`CallTree::ask_ahead`]): kept, the row left folded — opened, it
    /// has its rows at once. A no-op for a row that has its answer, or
    /// that the reader has asked to open meanwhile (that answer opens it).
    /// With no room to keep what it has, the row is one not asked ahead
    /// again: it has its arrow, and is asked when opened.
    pub fn know_children(&mut self, id: usize, items: Vec<CallItem>) {
        let Some(node) = self.nodes.get(id) else {
            return;
        };
        if node.children.is_some() || node.loading {
            return;
        }
        if !items.is_empty() && self.nodes.len() + items.len() > AHEAD_ROOM {
            self.nodes[id].asked_ahead = false;
            return;
        }
        let depth = node.depth + 1;
        let child_ids: Vec<usize> = items
            .into_iter()
            .map(|item| self.push(item, depth, Some(id)))
            .collect();
        self.nodes[id].children = Some(child_ids);
    }

    /// Attach freshly fetched children to a node and expand it. A no-op (beyond
    /// re-expanding) if the children were already loaded, so a duplicate fetch
    /// can't orphan or double the arena — and for a stale `id`.
    /// Returns the ids of the newly created children (empty if already loaded),
    /// so an "expand all" walk can recurse into them.
    ///
    /// Children past [`MAX_NODES`] are counted in [`Node::hidden`]. When the
    /// arena is already full the node stays UNFETCHED (not "no callers"): the
    /// UI shows how many exist, and nothing claims the symbol has none.
    pub fn set_children(&mut self, id: usize, items: Vec<CallItem>) -> Vec<usize> {
        let Some(node) = self.nodes.get_mut(id) else {
            return Vec::new();
        };
        node.loading = false;
        if node.children.is_some() {
            node.expanded = true;
            return Vec::new();
        }
        // Enforce the cap per batch, not just between batches: one response
        // for a hub symbol can carry thousands of callers, and the arena must
        // never exceed MAX_NODES no matter how it grows.
        let room = MAX_NODES.saturating_sub(self.nodes.len());
        let hidden = items.len().saturating_sub(room);
        if room == 0 && hidden > 0 {
            self.nodes[id].hidden = hidden;
            return Vec::new();
        }
        let depth = self.nodes[id].depth + 1;
        let child_ids: Vec<usize> = items
            .into_iter()
            .take(room)
            .map(|item| self.push(item, depth, Some(id)))
            .collect();
        let node = &mut self.nodes[id];
        node.children = Some(child_ids.clone());
        node.expanded = true;
        node.hidden = hidden;
        child_ids
    }

    /// "… and 12 more" for a node the size cap cut short, as every list cut
    /// short ends: "12 more callers not shown (tree limit 800)" stood in
    /// orange over the callers it had shown.
    pub fn hidden_note(&self, id: usize) -> Option<String> {
        let hidden = self.get(id)?.hidden;
        (hidden > 0).then(|| crate::graph::tree::more(hidden))
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// All currently-visible nodes that still need their children fetched — the
    /// frontier "Expand All" kicks off from.
    pub fn unfetched_frontier(&self) -> Vec<usize> {
        self.visible()
            .into_iter()
            .filter(|&id| self.needs_fetch(id))
            .collect()
    }

    /// The raw LSP item to pass to incoming/outgoing when expanding `id`
    /// (`Null` for a stale id).
    pub fn raw_of(&self, id: usize) -> serde_json::Value {
        self.get(id)
            .map(|n| n.item.raw.clone())
            .unwrap_or(serde_json::Value::Null)
    }

    /// Whether `id` still needs its children fetched (not a cyclic leaf;
    /// false for a stale id).
    pub fn needs_fetch(&self, id: usize) -> bool {
        self.get(id)
            .is_some_and(|n| n.children.is_none() && !n.cyclic)
    }

    /// Mark a node as having a fetch in flight (for the loading indicator).
    pub fn set_loading(&mut self, id: usize) {
        if let Some(n) = self.nodes.get_mut(id) {
            n.loading = true;
        }
    }

    /// Whether any node in the tree references `path` — i.e. a change to `path`
    /// could make this call hierarchy out of date.
    pub fn depends_on(&self, path: &std::path::Path) -> bool {
        self.nodes.iter().any(|n| n.item.path == path)
    }

    /// Collapse/expand a node whose children are already loaded.
    pub fn toggle(&mut self, id: usize) {
        if let Some(n) = self.nodes.get_mut(id)
            && n.children.is_some()
        {
            n.expanded = !n.expanded;
        }
    }

    /// Every row that has rows under it, open: "Expand All" asked only
    /// about the rows not yet asked, and one the reader had folded stayed
    /// folded.
    pub fn open_all(&mut self) {
        for n in &mut self.nodes {
            if n.children.as_ref().is_some_and(|c| !c.is_empty()) {
                n.expanded = true;
            }
        }
    }

    /// Node ids in display order (depth-first; children only under expanded nodes).
    pub fn visible(&self) -> Vec<usize> {
        tree::visible(&self.nodes, &self.roots)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn item(name: &str, line: usize) -> CallItem {
        CallItem {
            name: name.into(),
            detail: String::new(),
            kind: 12,
            path: std::path::PathBuf::from("/p/x.rs"),
            line,
            character: 0,
            raw: json!({}),
            site: None,
        }
    }

    #[test]
    fn expands_and_flattens_in_order() {
        let mut t = CallTree::new(1, Direction::Incoming, "rust", vec![item("root", 1)]);
        assert_eq!(t.visible(), t.roots().to_vec());
        let root = t.roots()[0];
        assert!(t.needs_fetch(root));

        t.set_children(root, vec![item("a", 2), item("b", 3)]);
        // root + its two children, in order.
        assert_eq!(t.visible().len(), 3);
        assert_eq!(t.node(t.visible()[1]).item.name, "a");

        // Collapsing hides the children.
        t.toggle(root);
        assert_eq!(t.visible(), t.roots().to_vec());
    }

    #[test]
    fn frontier_tracks_unfetched_visible_nodes() {
        let mut t = CallTree::new(1, Direction::Incoming, "rust", vec![item("root", 1)]);
        let root = t.roots()[0];
        assert_eq!(t.unfetched_frontier(), vec![root]);

        let kids = t.set_children(root, vec![item("a", 2), item("b", 3)]);
        assert_eq!(kids.len(), 2);
        // Both children are now the unfetched frontier.
        assert_eq!(t.unfetched_frontier(), kids);

        // Fetching `a` (it has no project-internal callers) drops it from the
        // frontier; only `b` remains to expand.
        assert!(t.set_children(kids[0], vec![]).is_empty());
        assert_eq!(t.unfetched_frontier(), vec![kids[1]]);
    }

    #[test]
    fn one_batch_cannot_exceed_max_nodes() {
        // A hub symbol's single response can carry thousands of callers; the
        // arena caps per batch, not just between batches.
        let mut t = CallTree::new(1, Direction::Incoming, "rust", vec![item("root", 1)]);
        let root = t.roots()[0];
        let many: Vec<CallItem> = (0..MAX_NODES * 2)
            .map(|i| item(&format!("f{i}"), i + 2))
            .collect();
        let kids = t.set_children(root, many);
        assert!(t.node_count() <= MAX_NODES, "count {}", t.node_count());
        assert_eq!(kids.len(), MAX_NODES - 1); // root already occupied one slot
    }

    /// What is asked ahead of the reader is known and left folded: a row
    /// with nothing under it has no arrow, one with rows opens at once, and
    /// one asked and not answered has none to press in the meantime.
    #[test]
    fn what_is_asked_ahead_is_known_and_left_folded() {
        let mut t = CallTree::new(1, Direction::Outgoing, "rust", vec![item("root", 1)]);
        let root = t.roots()[0];
        let kids = t.set_children(root, vec![item("leaf", 2), item("hub", 3), item("slow", 4)]);
        assert!(
            kids.iter().all(|&k| t.node(k).opens()),
            "not asked: an arrow"
        );
        assert_eq!(t.ask_ahead(root), kids);
        assert!(t.ask_ahead(root).is_empty(), "asked once");
        assert!(
            kids.iter().all(|&k| !t.node(k).opens()),
            "asked: none until known"
        );

        t.know_children(kids[0], Vec::new());
        t.know_children(kids[1], vec![item("inner", 5)]);
        assert!(!t.node(kids[0]).opens(), "nothing under it");
        assert!(t.node(kids[1]).opens());
        assert!(!t.node(kids[1]).expanded, "left folded");
        assert_eq!(t.visible().len(), 4, "its rows are not on screen");
        assert!(!t.node(kids[2]).opens(), "not answered");
        // Opened, it has its rows at once, with nothing to ask.
        assert!(!t.needs_fetch(kids[1]));
        t.toggle(kids[1]);
        assert_eq!(t.visible().len(), 5);
        // The reader's own asking wins over what was asked ahead.
        t.set_loading(kids[2]);
        t.know_children(kids[2], vec![item("late", 6)]);
        assert!(t.node(kids[2]).children.is_none());
        assert_eq!(t.set_children(kids[2], vec![item("late", 6)]).len(), 1);
        assert!(t.node(kids[2]).expanded);
    }

    /// With no room to keep what a row asked ahead has, it is a row not
    /// asked again: it keeps its arrow, and is asked when it is opened.
    #[test]
    fn a_full_tree_keeps_nothing_asked_ahead() {
        let mut t = CallTree::new(1, Direction::Outgoing, "rust", vec![item("root", 1)]);
        let root = t.roots()[0];
        let many: Vec<CallItem> = (0..AHEAD_ROOM)
            .map(|i| item(&format!("f{i}"), i + 2))
            .collect();
        let kids = t.set_children(root, many);
        assert_eq!(t.ask_ahead(root).len(), AHEAD_MAX);
        let before = t.node_count();
        t.know_children(kids[0], vec![item("inner", 9000)]);
        assert_eq!(t.node_count(), before);
        assert!(t.node(kids[0]).opens() && t.needs_fetch(kids[0]));
        // One with nothing under it is still known to have nothing.
        t.know_children(kids[1], Vec::new());
        assert!(!t.node(kids[1]).opens());
    }

    /// Whatever the cap cuts is counted on the node, and a node fetched once
    /// the arena is full stays unfetched instead of claiming "no callers".
    #[test]
    fn the_cap_is_visible_and_never_reads_as_no_callers() {
        let mut t = CallTree::new(1, Direction::Incoming, "rust", vec![item("root", 1)]);
        let root = t.roots()[0];
        let many: Vec<CallItem> = (0..MAX_NODES + 10)
            .map(|i| item(&format!("f{i}"), i + 2))
            .collect();
        let kids = t.set_children(root, many);
        assert_eq!(
            t.node(root).hidden,
            11,
            "10 over the cap plus the root's slot"
        );
        // Said as every list cut short ends.
        assert_eq!(t.hidden_note(root).as_deref(), Some("… and 11 more"));
        // The arena is full: a child fetched now keeps needing a fetch and
        // says how many callers exist.
        let child = kids[0];
        assert!(
            t.set_children(child, vec![item("g", 9000), item("h", 9001)])
                .is_empty()
        );
        assert!(
            t.node(child).children.is_none(),
            "not recorded as 'no callers'"
        );
        assert!(t.needs_fetch(child));
        assert_eq!(t.node(child).hidden, 2);
        // An ordinary node shows no note.
        assert_eq!(t.hidden_note(kids[1]), None);
    }

    /// A tree traced again from the same function knows the rows that were
    /// open in the one before it — by what each is, not by its id — and
    /// "Expand All" has something to do only while a row on screen can
    /// still be opened.
    #[test]
    fn a_tree_traced_again_knows_the_rows_that_were_open() {
        let mut t = CallTree::new(1, Direction::Incoming, "rust", vec![item("root", 1)]);
        let root = t.roots()[0];
        assert!(!t.can_expand(), "nothing under the root to open");
        let kids = t.set_children(root, vec![item("a", 2), item("b", 3)]);
        assert!(t.can_expand(), "rows not asked about");
        let under_a = t.set_children(kids[0], vec![item("c", 4)]);
        t.set_children(kids[1], Vec::new());
        t.set_children(under_a[0], Vec::new());
        assert!(!t.can_expand(), "every row asked about, and open");
        let open = t.open_rows();
        assert_eq!(open.len(), 1, "the root is not a row: {open:?}");
        // Folded: it can be opened, and is not among the open.
        t.toggle(kids[0]);
        assert!(t.can_expand());
        assert!(t.open_rows().is_empty());
        t.open_all();
        assert!(!t.can_expand());

        // Traced again, other ids: `a` was open, `b` and `c` were not.
        let mut again = CallTree::new(2, Direction::Incoming, "rust", vec![item("root", 5)]);
        again.reopen = open;
        let root = again.roots()[0];
        let kids = again.set_children(root, vec![item("b", 7), item("a", 6)]);
        assert!(!again.was_open(kids[0]));
        assert!(again.was_open(kids[1]));
        let under_a = again.set_children(kids[1], vec![item("c", 8)]);
        assert!(!again.was_open(under_a[0]));
        // A tree of its own has no rows to open again.
        assert!(!t.was_open(kids[1]));
    }

    /// Ids carried in messages can outlive the tree they came from (a new
    /// hierarchy replaces it); every id-taking method tolerates that.
    #[test]
    fn stale_ids_are_ignored_not_panicked_on() {
        let mut t = CallTree::new(1, Direction::Incoming, "rust", vec![item("root", 1)]);
        let stale = 99;
        assert!(t.get(stale).is_none());
        assert!(!t.needs_fetch(stale));
        assert_eq!(t.raw_of(stale), serde_json::Value::Null);
        t.set_loading(stale);
        t.toggle(stale);
        assert!(t.set_children(stale, vec![item("x", 2)]).is_empty());
        assert_eq!(t.node_count(), 1);
        assert_eq!(t.hidden_note(stale), None);
    }

    #[test]
    fn recursion_is_marked_cyclic_not_infinite() {
        let mut t = CallTree::new(1, Direction::Incoming, "rust", vec![item("f", 1)]);
        let root = t.roots()[0];
        // f calls f (same path/line/name) → the child is cyclic and won't fetch.
        t.set_children(root, vec![item("f", 1)]);
        let child = t.visible()[1];
        assert!(t.node(child).cyclic);
        assert!(!t.needs_fetch(child));
    }
}
