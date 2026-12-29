//! Ignored files in the Files view: what the project's tree leaves out —
//! the files and folders an ignore rule hides, the build's and the packages'
//! folders — shown in their place, dim, when asked for (the switch beside
//! the view's search, `WindowMsg::ToggleIgnoredFiles`).
//!
//! The project is as it was: its tree, its file list, and so its search,
//! index, graphs and explanations hold none of them. They are read apart,
//! a folder at a time and one level of it (`fs_scan::left_out`): the root's
//! and each open folder's. A folder left out — a `node_modules`, a `target`
//! — is a row, and is read when it is opened.

use crate::app::prelude::*;
use crate::*;
use clew_core::fs_scan::LeftOut;

/// What the Files view shows of what the tree leaves out, for the open
/// project.
#[derive(Debug, Default)]
pub struct LeftOutRows {
    /// By folder (the root is `""`): what it leaves out, as last read.
    pub listed: HashMap<String, LeftOut>,
    /// The folders asked of, whose answer is on its way.
    pub asked: HashSet<String>,
    /// The folders to read again: something in them may have changed.
    pub stale: HashSet<String>,
    /// The project's tree with what is listed in it, each folder in the
    /// tree's order: what the Files view draws. `None` with nothing listed.
    pub tree: Option<DirNode>,
    /// The rows of [`Self::tree`] that are not the project's, drawn dim: a
    /// path, and whether it is a folder.
    pub rels: HashMap<String, bool>,
    /// The files among [`Self::rels`], in the tree's order, for the view's
    /// search.
    pub files: Vec<String>,
}

/// Where what a folder leaves out is read: this disk, or the server's.
#[derive(Clone)]
pub(crate) enum FolderSource {
    Local(PathBuf),
    Remote(crate::app::rpc::AiClient, String),
}

impl FolderSource {
    /// What each of `dirs` leaves out; `None` for one that could not be
    /// asked of.
    pub(crate) async fn left_out(self, dirs: Vec<String>) -> Vec<(String, Option<LeftOut>)> {
        match self {
            FolderSource::Local(root) => {
                let asked = dirs.clone();
                tokio::task::spawn_blocking(move || {
                    asked
                        .into_iter()
                        .map(|dir| {
                            let listed = clew_core::fs_scan::left_out(&root, &dir);
                            (dir, Some(listed))
                        })
                        .collect()
                })
                .await
                .unwrap_or_else(|_| dirs.into_iter().map(|dir| (dir, None)).collect())
            }
            FolderSource::Remote(server, root) => {
                let mut out = Vec::with_capacity(dirs.len());
                for dir in dirs {
                    let request = clew_protocol::Request::LeftOut { dir: dir.clone() };
                    let listed = match server.request(request).await {
                        // Of this project, and of the folder asked of.
                        Ok(clew_protocol::Event::LeftOut {
                            root: of,
                            dir: said,
                            entries,
                            omitted,
                        }) if of == root && said == dir => Some(LeftOut { entries, omitted }),
                        _ => None,
                    };
                    out.push((dir, listed));
                }
                out
            }
        }
    }
}

/// `tree` with what `listed` has of each of its folders in it, in the
/// tree's order (`fs_scan`'s: folders by name in any case, then files); and
/// the rows that came of `listed`, each with whether it is a folder. What
/// the tree holds already under a name is the project's, and stays so: a
/// file git tracks although a rule ignores it, the folder such a file is in.
pub(crate) fn merged(
    tree: &DirNode,
    listed: &HashMap<String, LeftOut>,
) -> (DirNode, HashMap<String, bool>) {
    fn merge(
        node: &mut DirNode,
        prefix: &str,
        listed: &HashMap<String, LeftOut>,
        rels: &mut HashMap<String, bool>,
    ) {
        if let Some(left) = listed.get(prefix).filter(|left| !left.entries.is_empty()) {
            for entry in &left.entries {
                let rel = crate::ui::join_rel(prefix, &entry.name);
                if entry.is_dir {
                    if !node.dirs.iter().any(|(name, _)| *name == entry.name) {
                        node.dirs.push((entry.name.clone(), DirNode::default()));
                        rels.insert(rel, true);
                    }
                } else if !node.files.contains(&entry.name) {
                    node.files.push(entry.name.clone());
                    rels.insert(rel, false);
                }
            }
            node.dirs
                .sort_by_cached_key(|(name, _)| name.to_lowercase());
            node.files
                .sort_by_cached_key(|name| (name.to_lowercase(), name.clone()));
        }
        for (name, child) in &mut node.dirs {
            merge(child, &crate::ui::join_rel(prefix, name), listed, rels);
        }
    }
    let mut tree = tree.clone();
    let mut rels = HashMap::new();
    merge(&mut tree, "", listed, &mut rels);
    (tree, rels)
}

/// Whether the folder `dir` shows in a tree with `expanded` folders open:
/// every folder over it is open.
fn shows(dir: &str, expanded: &HashSet<String>) -> bool {
    dir.match_indices('/')
        .all(|(at, _)| expanded.contains(&dir[..at]))
}

impl App {
    /// The tree the Files view draws: the project's, or, while ignored
    /// files are shown, the project's with them in it.
    pub(crate) fn files_tree(&self) -> Option<&DirNode> {
        let project = self.proj.project.as_ref()?;
        Some(
            self.proj
                .left_out
                .tree
                .as_ref()
                .filter(|_| self.show_ignored)
                .unwrap_or(&project.tree),
        )
    }

    /// Whether the Files view's row for `rel` is not the project's: a file
    /// or a folder its tree leaves out, shown because they are asked for.
    pub(crate) fn left_out_row(&self, rel: &str) -> bool {
        self.show_ignored && self.proj.left_out.rels.contains_key(rel)
    }

    /// The switch: ignored files shown, or not. Kept for the next launch,
    /// and every window's.
    pub(crate) fn on_toggle_ignored_files(&mut self) -> Task<Message> {
        self.show_ignored = !self.show_ignored;
        self.keep_view_pref(crate::app::runtime::VIEW_IGNORED_FILES, self.show_ignored);
        if !self.show_ignored {
            // Read anew when next asked for.
            self.proj.left_out = LeftOutRows::default();
            // A row that went with them is no place for the keyboard.
            self.proj.tree_cursor = None;
        }
        Task::none()
    }

    /// Where this project's folders are read (see [`FolderSource`]).
    fn folder_source(&self) -> Option<FolderSource> {
        let root = self.proj.project.as_ref()?.root.clone();
        Some(if self.local_project_state() {
            FolderSource::Local(root)
        } else {
            FolderSource::Remote(self.ai_client(), root.to_string_lossy().into_owned())
        })
    }

    /// What the root and each open folder leave out, read where it is not
    /// yet or may have changed: while ignored files are shown and the tree
    /// is on screen — they are read for nothing else. `None` with nothing
    /// to read.
    pub(crate) fn sync_left_out(&mut self) -> Option<Task<Message>> {
        if !self.show_ignored
            || !self.show_left_sidebar
            || self.sidebar != SidebarTab::Files
            || self.proj.project.is_none()
        {
            return None;
        }
        let rows = &self.proj.left_out;
        let wanted = |dir: &str| {
            !rows.asked.contains(dir)
                && (!rows.listed.contains_key(dir) || rows.stale.contains(dir))
        };
        let mut ask: Vec<String> = Vec::new();
        if wanted("") {
            ask.push(String::new());
        }
        ask.extend(
            self.proj
                .expanded
                .iter()
                .filter(|dir| shows(dir, &self.proj.expanded) && wanted(dir))
                .cloned(),
        );
        if ask.is_empty() {
            return None;
        }
        ask.sort();
        let source = self.folder_source()?;
        let rows = &mut self.proj.left_out;
        for dir in &ask {
            rows.asked.insert(dir.clone());
            rows.stale.remove(dir);
        }
        let stamp = self.stamp();
        Some(Task::perform(source.left_out(ask), move |listings| {
            Message::Project(ProjectMsg::LeftOutRead {
                stamp: stamp.clone(),
                listings,
            })
        }))
    }

    /// What folders leave out, read ([`App::sync_left_out`]). One that
    /// could not be asked of keeps what it had.
    pub(crate) fn on_left_out_read(
        &mut self,
        listings: Vec<(String, Option<LeftOut>)>,
    ) -> Task<Message> {
        let mut changed = false;
        for (dir, listed) in listings {
            let rows = &mut self.proj.left_out;
            rows.asked.remove(&dir);
            let listed = match listed {
                Some(listed) => listed,
                // Not asked again on every message: when it next changes.
                None if rows.listed.contains_key(&dir) => continue,
                None => LeftOut::default(),
            };
            if rows.listed.get(&dir) == Some(&listed) {
                continue;
            }
            // More than is listed: said once, as it comes to be so.
            let before = rows.listed.get(&dir).map_or(0, |was| was.omitted);
            if listed.omitted > 0 && listed.omitted != before {
                let shown = listed.entries.len();
                self.status = tr!(
                    "{folder}: showing {shown} of {total} ignored entries",
                    folder = if dir.is_empty() { "." } else { dir.as_str() },
                    shown = shown,
                    total = shown + listed.omitted
                );
            }
            self.proj.left_out.listed.insert(dir, listed);
            changed = true;
        }
        if changed {
            self.merge_left_out();
        }
        Task::none()
    }

    /// The Files view's tree made again of the project's and what is
    /// listed: as either changes.
    pub(crate) fn merge_left_out(&mut self) {
        let rows = &mut self.proj.left_out;
        let Some(project) = self.proj.project.as_ref().filter(|_| self.show_ignored) else {
            *rows = LeftOutRows::default();
            return;
        };
        if rows.listed.values().all(|left| left.entries.is_empty()) {
            rows.tree = None;
            rows.rels.clear();
            rows.files.clear();
            return;
        }
        let (tree, rels) = merged(&project.tree, &rows.listed);
        let mut files: Vec<String> = rels
            .iter()
            .filter(|(_, is_dir)| !**is_dir)
            .map(|(rel, _)| rel.clone())
            .collect();
        files.sort_by_cached_key(|rel| (rel.to_lowercase(), rel.clone()));
        rows.tree = Some(tree);
        rows.rels = rels;
        rows.files = files;
    }

    /// The project's tree was read anew: what each folder leaves out may
    /// have changed with it (a rule written, a file made), and is read
    /// again — shown as it was, over the new tree, until it is.
    pub(crate) fn left_out_after_tree(&mut self) {
        let rows = &mut self.proj.left_out;
        let listed: Vec<String> = rows.listed.keys().cloned().collect();
        rows.stale.extend(listed);
        self.merge_left_out();
    }

    /// Files changed on disk, `rels` of the project: a folder shown with
    /// what it leaves out is read again where one of them is in it, or is
    /// it.
    pub(crate) fn left_out_changed(&mut self, rels: &[String]) {
        if !self.show_ignored {
            return;
        }
        let rows = &mut self.proj.left_out;
        if rows.listed.is_empty() {
            return;
        }
        for rel in rels {
            let parent = rel.rsplit_once('/').map_or("", |(parent, _)| parent);
            for dir in [parent, rel.as_str()] {
                if rows.listed.contains_key(dir) {
                    rows.stale.insert(dir.to_string());
                }
            }
        }
    }

    /// Everything shown of what folders leave out is read again: the
    /// window is back in front, and what a build or an install made while
    /// it was away — in folders no change is told of — is on disk.
    pub(crate) fn left_out_all_stale(&mut self) {
        let rows = &mut self.proj.left_out;
        let listed: Vec<String> = rows.listed.keys().cloned().collect();
        rows.stale.extend(listed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clew_protocol::DirEntry;

    fn entry(name: &str, is_dir: bool) -> DirEntry {
        DirEntry {
            name: name.into(),
            is_dir,
        }
    }

    fn left(entries: &[(&str, bool)]) -> LeftOut {
        LeftOut {
            entries: entries.iter().map(|(n, d)| entry(n, *d)).collect(),
            omitted: 0,
        }
    }

    /// What is listed of a folder stands in it in the tree's own order,
    /// folders by name in any case and then files; what the tree has under
    /// a name stays the project's; and a folder left out holds what is
    /// listed of it in its turn.
    #[test]
    fn what_is_left_out_stands_in_the_tree_in_its_order() {
        let tree = DirNode {
            dirs: vec![(
                "src".into(),
                DirNode {
                    dirs: vec![],
                    files: vec!["main.rs".into()],
                },
            )],
            files: vec![".gitignore".into(), "Cargo.toml".into(), "kept.log".into()],
        };
        let listed: HashMap<String, LeftOut> = [
            (
                String::new(),
                left(&[
                    ("target", true),
                    ("Build", true),
                    // The project's already: a file git tracks.
                    ("kept.log", false),
                    (".env", false),
                    ("debug.log", false),
                ]),
            ),
            ("src".to_string(), left(&[("secret.rs", false)])),
            (
                "target".to_string(),
                left(&[("debug", true), ("CACHEDIR.TAG", false)]),
            ),
            // Not in the tree, nor listed of its folder: nowhere.
            ("gone".to_string(), left(&[("x", false)])),
        ]
        .into_iter()
        .collect();
        let (tree, rels) = merged(&tree, &listed);
        let names = |node: &DirNode| -> (Vec<String>, Vec<String>) {
            (
                node.dirs.iter().map(|(n, _)| n.clone()).collect(),
                node.files.clone(),
            )
        };
        assert_eq!(
            names(&tree),
            (
                vec!["Build".to_string(), "src".into(), "target".into()],
                vec![
                    ".env".to_string(),
                    ".gitignore".into(),
                    "Cargo.toml".into(),
                    "debug.log".into(),
                    "kept.log".into()
                ]
            )
        );
        assert_eq!(names(&tree.dirs[1].1).1, ["main.rs", "secret.rs"]);
        assert_eq!(
            names(&tree.dirs[2].1),
            (vec!["debug".to_string()], vec!["CACHEDIR.TAG".to_string()])
        );
        let mut dim: Vec<(&str, bool)> = rels.iter().map(|(r, d)| (r.as_str(), *d)).collect();
        dim.sort();
        assert_eq!(
            dim,
            [
                (".env", false),
                ("Build", true),
                ("debug.log", false),
                ("src/secret.rs", false),
                ("target", true),
                ("target/CACHEDIR.TAG", false),
                ("target/debug", true),
            ]
        );
    }

    /// A folder shows while every folder over it is open.
    #[test]
    fn a_folder_shows_while_those_over_it_are_open() {
        let open: HashSet<String> = ["a", "a/b", "c/d"].into_iter().map(String::from).collect();
        assert!(shows("a", &open));
        assert!(shows("a/b", &open));
        assert!(shows("a/b/c", &open));
        assert!(!shows("c/d", &open), "c is closed");
        assert!(shows("top", &open));
    }
}
