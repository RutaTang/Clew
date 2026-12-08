//! The lazily-expanded tree arena shared by the call hierarchy
//! ([`crate::callgraph::CallTree`]) and the import tree
//! ([`crate::imports::ImportTree`]): nodes live in one `Vec`, refer to each
//! other by index, and are walked in display order without recursion.

/// What the shared walks need from a node.
pub trait TreeNode {
    fn parent(&self) -> Option<usize>;
    /// `None` until the node's children have been loaded.
    fn children(&self) -> Option<&[usize]>;
    fn expanded(&self) -> bool;
}

/// Node ids in display order: depth-first from `roots`, descending only into
/// expanded nodes. Iterative, so a deep chain cannot overflow the stack; ids
/// out of range (never produced by the arenas) are skipped, not panicked on.
pub fn visible<N: TreeNode>(nodes: &[N], roots: &[usize]) -> Vec<usize> {
    let mut out = Vec::new();
    let mut stack: Vec<usize> = roots.iter().rev().copied().collect();
    while let Some(id) = stack.pop() {
        let Some(n) = nodes.get(id) else { continue };
        out.push(id);
        if n.expanded()
            && let Some(children) = n.children()
        {
            stack.extend(children.iter().rev());
        }
    }
    out
}

/// Whether `start` or any of its ancestors satisfies `pred` — how both trees
/// spot a node that repeats one on its own path (a cycle).
pub fn any_on_path<N: TreeNode>(
    nodes: &[N],
    mut start: Option<usize>,
    pred: impl Fn(&N) -> bool,
) -> bool {
    // Bounded by the arena size, so a corrupted parent link cannot loop.
    let mut steps = 0;
    while let Some(id) = start {
        let Some(n) = nodes.get(id) else { return false };
        if pred(n) {
            return true;
        }
        steps += 1;
        if steps > nodes.len() {
            return false;
        }
        start = n.parent();
    }
    false
}

/// How a tree's node the size cap cut short ends: "… and 12 more".
pub fn more(hidden: usize) -> String {
    crate::tr!("… and {n} more", n = hidden)
}

/// Where the reader is: a file, and the caret in it (line and column, from
/// 0) when it has one.
pub type Place = (std::path::PathBuf, Option<(usize, usize)>);

/// What a move of the reader is to a tree view that follows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// They are where they were.
    Still,
    /// They are where one of the tree's own rows sent them: the tree stays,
    /// so its rows can be read one after another.
    Shown,
    /// They went somewhere themselves: the tree is theirs to follow.
    Moved,
}

/// The reader as a tree view that follows them last saw them, and the places
/// its own rows sent them. The Call hierarchy showed the function it was
/// first asked about wherever the caret went; the Imports view was built
/// anew on the file a press on one of its rows opened, and the tree being
/// read was gone.
#[derive(Debug, Clone, Default)]
pub struct Follow {
    seen: Option<Place>,
    /// The file a press on one of the tree's rows is opening.
    going: Option<std::path::PathBuf>,
    /// Where its rows have sent the reader, as each landed.
    places: Vec<Place>,
}

impl Follow {
    /// A row of the tree was pressed, and opens `to`.
    pub fn press(&mut self, to: std::path::PathBuf) {
        self.going = Some(to);
    }

    /// A new tree: the places the one before it sent the reader are not
    /// this one's.
    pub fn reset(&mut self) {
        self.going = None;
        self.places.clear();
    }

    /// The reader is at `now`: what that is to the tree.
    pub fn step(&mut self, now: Option<Place>) -> Step {
        let moved = now != self.seen;
        self.seen = now.clone();
        let Some(now) = now else {
            self.going = None;
            return Step::Still;
        };
        if self.going.as_ref() == Some(&now.0) {
            // A row's press has landed — here, even where the reader was
            // here already.
            self.going = None;
            if !self.places.contains(&now) {
                self.places.push(now);
            }
            return Step::Shown;
        }
        if !moved {
            // A press whose file is still being read: awaited.
            return Step::Still;
        }
        self.going = None;
        if self.places.contains(&now) {
            Step::Shown
        } else {
            Step::Moved
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tree follows the reader's own moves, and stays through the ones
    /// its rows make — also when Back returns to one of them.
    #[test]
    fn a_tree_follows_the_reader_and_not_its_own_rows() {
        let at = |file: &str, line: usize| Some((std::path::PathBuf::from(file), Some((line, 0))));
        let mut follow = Follow::default();
        assert_eq!(follow.step(at("a.rs", 1)), Step::Moved);
        assert_eq!(follow.step(at("a.rs", 1)), Step::Still);
        assert_eq!(follow.step(at("a.rs", 9)), Step::Moved);
        // A row opens b.rs: still at a.rs while it is read, then there.
        follow.press("b.rs".into());
        assert_eq!(follow.step(at("a.rs", 9)), Step::Still);
        assert_eq!(follow.step(at("b.rs", 4)), Step::Shown);
        assert_eq!(follow.step(at("b.rs", 4)), Step::Still);
        // Another row, in the file open: landed at once.
        follow.press("b.rs".into());
        assert_eq!(follow.step(at("b.rs", 30)), Step::Shown);
        // Back, to where the first row sent them: the tree's still.
        assert_eq!(follow.step(at("b.rs", 4)), Step::Shown);
        // Their own move, in the same file.
        assert_eq!(follow.step(at("b.rs", 5)), Step::Moved);
        // A press to where they are already lands there, and the move
        // after it is theirs.
        follow.press("b.rs".into());
        assert_eq!(follow.step(at("b.rs", 5)), Step::Shown);
        assert_eq!(follow.step(at("b.rs", 6)), Step::Moved);
        // A new tree forgets the places of the one before.
        follow.reset();
        assert_eq!(follow.step(at("b.rs", 4)), Step::Moved);
        // A press the reader walks away from is not awaited any longer.
        follow.press("c.rs".into());
        assert_eq!(follow.step(at("a.rs", 2)), Step::Moved);
        assert_eq!(follow.step(at("c.rs", 0)), Step::Moved);
        // No file open: nothing to follow.
        assert_eq!(follow.step(None), Step::Still);
    }

    struct N {
        parent: Option<usize>,
        children: Option<Vec<usize>>,
        expanded: bool,
    }

    impl TreeNode for N {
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

    fn n(parent: Option<usize>, children: Option<Vec<usize>>, expanded: bool) -> N {
        N {
            parent,
            children,
            expanded,
        }
    }

    #[test]
    fn visible_is_depth_first_through_expanded_nodes_only() {
        // 0 ─┬─ 1 ── 3
        //    └─ 2 ── 4   (2 collapsed)
        let nodes = vec![
            n(None, Some(vec![1, 2]), true),
            n(Some(0), Some(vec![3]), true),
            n(Some(0), Some(vec![4]), false),
            n(Some(1), None, false),
            n(Some(2), None, false),
        ];
        assert_eq!(visible(&nodes, &[0]), [0, 1, 3, 2]);
        assert!(any_on_path(&nodes, Some(3), |x| x.children.as_deref()
            == Some(&[1, 2][..])));
        assert!(!any_on_path(&nodes, Some(4), |x| x.children.as_deref() == Some(&[3][..])));
    }

    /// A chain far deeper than any recursion limit walks fine.
    #[test]
    fn a_deep_chain_does_not_overflow() {
        let depth: usize = 200_000;
        let nodes: Vec<N> = (0..depth)
            .map(|i| {
                let child = (i + 1 < depth).then(|| vec![i + 1]);
                n(i.checked_sub(1), child, true)
            })
            .collect();
        assert_eq!(visible(&nodes, &[0]).len(), depth);
        assert!(any_on_path(&nodes, Some(depth - 1), |x| x.parent.is_none()));
    }
}
