//! The Calls sidebar tab: the language-server call hierarchy of the function
//! the caret is in — followed as the caret goes into another — its lazily
//! fetched children, direction flip and expand-all.
//!
//! Its messages, [`CallsMsg`], arrive through `App::update_calls`.

use crate::app::prelude::*;
use crate::callgraph::NoTree;
use crate::*;

/// The function the caret is in, as the Calls view follows it.
pub(crate) struct CaretFn {
    /// What it is, as the margin names it.
    pub id: explain::Node,
    /// The pane showing it, and where its name stands there (line and
    /// display column, from 0): where its language server is asked.
    pub pane: usize,
    pub line: usize,
    pub col: usize,
}

/// How many lines from where a function starts its name is looked for: past
/// a decorator, an attribute, a signature begun on the line before.
const NAME_WITHIN: usize = 12;

/// How long after a change to its code a tree waits before it is traced
/// again: the change reaches the language server first, and a burst of
/// changes is one trace.
const CALL_SETTLE: std::time::Duration = std::time::Duration::from_millis(400);

/// How long the caret rests in another function before that one's tree is
/// asked for: a held arrow key crosses many, and each would be asked about.
const CALL_REST: std::time::Duration = std::time::Duration::from_millis(150);

/// How many times in a row a tree is traced again after no answer: a server
/// still reading the change answers with an error.
const CALL_RETRIES: u8 = 3;

impl App {
    /// Whether the Calls view is on screen: only then does it follow.
    pub(crate) fn calls_shown(&self) -> bool {
        self.show_left_sidebar && self.sidebar == SidebarTab::Calls
    }

    /// The innermost function, method or theorem the active pane's caret is
    /// in.
    pub(crate) fn caret_function(&self) -> Option<CaretFn> {
        let pane = self.proj.active;
        let v = self.active_viewer()?;
        let line1 = v.caret.map(|(l, _)| l + 1)?;
        let sym = v
            .symbols
            .iter()
            .filter(|s| outline::is_callable(&s.kind))
            .filter(|s| s.line <= line1 && line1 <= s.end_line)
            .min_by_key(|s| s.end_line.saturating_sub(s.line))?;
        let first = sym.line.checked_sub(1)?;
        let (line, col) = (first..sym.end_line.min(first + NAME_WITHIN))
            .find_map(|l| name_col(v.source_line(l)?, &sym.name).map(|col| (l, col)))
            // A document's passage may be named by words its source writes
            // another way (`\emph{…}`), or by its label.
            .or_else(|| highlight::is_document(&v.abs).then_some((first, 0)))?;
        Some(CaretFn {
            id: explain::Node::Function {
                file: v.abs.clone(),
                name: sym.name.clone(),
                ordinal: outline::fn_ordinal(&v.symbols, sym),
            },
            pane,
            line,
            col,
        })
    }

    /// Keep the Calls view on the function being read. Run after every
    /// update ([`App::update`]), while the view shows: the caret gone into
    /// another function — by the reader's own move, not a press on one of
    /// the tree's rows, and not while it stays in the function a row sent
    /// it into — asks for that one's tree once it has rested there (it
    /// showed the first function it was asked about, wherever the caret
    /// went); a function whose language server was not ready is asked
    /// about once it is; and a tree whose code changed is traced again, a
    /// moment after.
    pub(crate) fn sync_call_hierarchy(&mut self) -> Option<Task<Message>> {
        use crate::graph::tree::Step;
        if !self.calls_shown() {
            return None;
        }
        // A document's is read off the call graph: again, once that is
        // another.
        if self.proj.call_rev != self.proj.project_calls.graph_rev
            && self.proj.call_for.is_some()
            && match self.proj.call_graph {
                Some(_) => self.tree_of_passages(),
                None => self.calls_of_a_document(),
            }
        {
            return Some(self.passages_again());
        }
        let now = self.active_viewer().map(|v| (v.abs.clone(), v.caret));
        match self.proj.call_follow.step(now) {
            Step::Still => {}
            // Where one of the tree's rows sent them: theirs to read
            // around in, the tree as it is.
            Step::Shown => self.proj.call_held = self.caret_function().map(|here| here.id),
            Step::Moved => {
                if self.follows_into_another_function() {
                    self.call_token += 1;
                    let token = self.call_token;
                    self.proj.call_due = Some(token);
                    let stamp = self.stamp();
                    return Some(Task::perform(
                        async { tokio::time::sleep(CALL_REST).await },
                        move |()| {
                            Message::Calls(CallsMsg::Rested {
                                stamp: stamp.clone(),
                                token,
                            })
                        },
                    ));
                }
            }
        }
        if self.proj.call_graph.is_none()
            && self.proj.call_pending.is_none()
            && matches!(self.proj.call_why, Some(NoTree::Waiting | NoTree::NoServer))
            && self
                .active_viewer()
                .and_then(|v| v.lsp_lang())
                .is_some_and(|lang| {
                    matches!(
                        self.proj.link.lsp.get(lang),
                        Some(LspSlot::Ready(c)) if c.alive() && !c.loading()
                    )
                })
            && let Some(here) = self.caret_function()
            && self.proj.call_for.as_ref() == Some(&here.id)
        {
            return Some(self.trace_function(here));
        }
        // (A change while a trace is awaited waits for its answer: the
        // tree that comes is then traced again in its turn.)
        if self.proj.call_settle.is_none()
            && self.proj.call_pending.is_none()
            && self
                .proj
                .call_graph
                .as_mut()
                .is_some_and(|t| std::mem::take(&mut t.stale))
        {
            self.call_token += 1;
            let token = self.call_token;
            self.proj.call_settle = Some(token);
            let stamp = self.stamp();
            return Some(Task::perform(
                async { tokio::time::sleep(CALL_SETTLE).await },
                move |()| {
                    Message::Calls(CallsMsg::Settled {
                        stamp: stamp.clone(),
                        token,
                    })
                },
            ));
        }
        None
    }

    /// Whether the caret is in a function the view is to follow it into:
    /// not the one the tree is of, nor the one a row of the tree sent the
    /// reader into.
    fn follows_into_another_function(&self) -> bool {
        self.caret_function().is_some_and(|here| {
            self.proj.call_for.as_ref() != Some(&here.id)
                && self.proj.call_held.as_ref() != Some(&here.id)
        })
    }

    /// The tree of the function the caret went into.
    fn trace_function(&mut self, here: CaretFn) -> Task<Message> {
        self.proj.call_for = Some(here.id);
        self.ask_call_hierarchy(here.pane, here.line, here.col, true)
    }

    /// A tree of another function, or none: where the one before it sent
    /// the reader is not this one's.
    pub(crate) fn forget_call_places(&mut self) {
        self.proj.call_follow.reset();
        self.proj.call_held = None;
    }

    /// No tree for the function the caret is in, and why.
    pub(crate) fn no_call_tree(&mut self, why: NoTree) {
        self.proj.call_graph = None;
        self.proj.call_pending = None;
        self.proj.call_why = Some(why);
        self.forget_call_places();
    }

    /// Prepare a call hierarchy at a (display line, col) in `pane`, asked
    /// for by the reader (`gc`, the context menu, the margin): it stays
    /// while the caret stays in the function it is in now.
    pub(crate) fn call_hierarchy_at(
        &mut self,
        pane: usize,
        line: usize,
        col: usize,
    ) -> Task<Message> {
        self.proj.call_for = self.caret_function().map(|here| here.id);
        self.ask_call_hierarchy(pane, line, col, false)
    }

    /// Ask the language server of `pane`'s file for the call hierarchy at a
    /// (display line, col) there, gated on the server actually supporting
    /// it. `followed`: for the function the caret went into — what stands
    /// in its way is said in the view, where the reader's own ask is
    /// answered on the status line; and a server still reading the project
    /// is waited for, as it answers with callers missing.
    fn ask_call_hierarchy(
        &mut self,
        pane: usize,
        line: usize,
        col: usize,
        followed: bool,
    ) -> Task<Message> {
        // A document's passages refer to each other by their labels: asked
        // of no server.
        let shown = self.proj.panes.get(pane).and_then(Option::as_ref);
        if shown.is_some_and(|v| highlight::is_document(&v.abs)) {
            return self.trace_passage(pane, line, (!followed).then_some(col), followed);
        }
        // The language its server runs under, and the path the server
        // knows it by: a `.tsx` file was told "No tsx server ready" beside
        // TypeScript's server, which reads it.
        let Some((lang, path, source_line)) = self
            .proj
            .panes
            .get(pane)
            .and_then(Option::as_ref)
            .and_then(|v| {
                v.lsp_lang().map(|l| {
                    (
                        l,
                        v.lsp_path(),
                        v.source_line(line).unwrap_or("").to_string(),
                    )
                })
            })
        else {
            if followed {
                self.no_call_tree(NoTree::Nothing);
            }
            return Task::none();
        };
        let client = match self.proj.link.lsp.get(lang) {
            Some(LspSlot::Ready(c)) if c.alive() => c.clone(),
            slot => {
                if followed {
                    self.no_call_tree(match slot {
                        Some(LspSlot::Starting) => NoTree::Waiting,
                        _ => NoTree::NoServer,
                    });
                } else {
                    self.status = tr!(
                        "No {language} server ready",
                        language = crate::app::languages::language_name(lang)
                    );
                }
                return Task::none();
            }
        };
        if !client.call_hierarchy {
            if followed {
                self.no_call_tree(NoTree::Nothing);
            } else {
                self.status = tr!(
                    "Call hierarchy isn't supported for {language}",
                    language = crate::app::languages::language_name(lang)
                );
            }
            return Task::none();
        }
        if followed && client.loading() {
            self.no_call_tree(NoTree::Waiting);
            return Task::none();
        }
        // The display column, in the server's own position encoding.
        let character = viewer::Col(col).to_offset(&source_line, client.encoding);
        if !followed {
            self.status = tr!("Building call hierarchy…").into();
        }
        let direction = self.call_dir;
        // Mint this request's identity; only the awaited prepare installs.
        self.call_token += 1;
        let token = self.call_token;
        self.proj.call_pending = Some(token);
        let stamp = self.stamp();
        Task::perform(
            async move { client.prepare_call_hierarchy(&path, line, character).await },
            move |items| {
                Message::Calls(CallsMsg::Prepared {
                    stamp: stamp.clone(),
                    token,
                    direction,
                    lang,
                    items,
                    again: false,
                    followed,
                })
            },
        )
    }

    /// The call hierarchy of the function the margin's Calls shows, asked of
    /// its name where it is defined — as a right-click there asks. The
    /// margin's "Open the Call Hierarchy" only showed the sidebar's Calls,
    /// empty until a function was right-clicked; the caret, inside the body,
    /// is on some other name.
    pub(crate) fn call_hierarchy_of_function(&mut self) -> Task<Message> {
        // (Of a document, the figure or the formula the caret is in.)
        let of = self
            .caret_item_node()
            .or_else(|| self.proj.explain.view.clone());
        let show = self.on_sidebar_tab_picked(SidebarTab::Calls);
        let Some(explain::Node::Function {
            file,
            name,
            ordinal,
        }) = of
        else {
            return show;
        };
        let at = self.proj.panes.iter().enumerate().find_map(|(pane, v)| {
            let v = v.as_ref().filter(|v| v.abs == file)?;
            let sym = v.symbols.iter().find(|s| {
                s.name == name
                    && outline::is_callable(&s.kind)
                    && outline::fn_ordinal(&v.symbols, s) == ordinal
            })?;
            let line = sym.line.checked_sub(1)?;
            let col = name_col(v.source_line(line)?, &name)
                .or_else(|| highlight::is_document(&file).then_some(0))?;
            Some((pane, line, col))
        });
        match at {
            Some((pane, line, col)) => Task::batch([show, self.call_hierarchy_at(pane, line, col)]),
            None => show,
        }
    }

    /// The open call tree traced again from its own function — asked where
    /// it is now (lines added above it move it), of the server the tree was
    /// built with, the way it reads, its rows open as they were — as code
    /// it was traced from has changed. The caret is not asked: it may be on
    /// another name by now.
    pub(crate) fn refresh_call_hierarchy(&mut self) -> Task<Message> {
        if self.tree_of_passages() {
            return self.passages_again();
        }
        let Some(tree) = &self.proj.call_graph else {
            return Task::none();
        };
        let Some(root) = tree.root() else {
            return Task::none();
        };
        let (lang, direction) = (tree.lang, tree.direction);
        let open = tree.open_rows();
        let item = root.item.clone();
        let Some(LspSlot::Ready(client)) = self.proj.link.lsp.get(lang) else {
            return Task::none();
        };
        let client = client.clone();
        let path = item.path.clone();
        let (line, character) = match self.lines_of(&path) {
            // Its text unread (a remote project's file not open): where it
            // was.
            None => (item.line, item.character),
            Some(lines) => match name_nearest(&lines, &item.name, item.line) {
                Some((line, col)) => (
                    line,
                    viewer::Col(col).to_offset(&lines[line], client.encoding),
                ),
                // Gone from its file: there is nothing to be the tree of.
                None => return self.call_tree_gone(),
            },
        };
        self.proj.call_reopen = open;
        self.call_token += 1;
        let token = self.call_token;
        self.proj.call_pending = Some(token);
        let stamp = self.stamp();
        Task::perform(
            async move {
                client
                    .try_prepare_call_hierarchy(&path, line, character)
                    .await
            },
            move |answer| {
                Message::Calls(match answer {
                    Ok(items) => CallsMsg::Prepared {
                        stamp: stamp.clone(),
                        token,
                        direction,
                        lang,
                        items,
                        again: true,
                        followed: true,
                    },
                    Err(_) => CallsMsg::NotTraced {
                        stamp: stamp.clone(),
                        token,
                    },
                })
            },
        )
    }

    /// The tree's function is no longer in its file: the view goes back to
    /// the function the caret is in.
    pub(crate) fn call_tree_gone(&mut self) -> Task<Message> {
        self.proj.call_graph = None;
        self.proj.call_pending = None;
        self.proj.call_why = None;
        self.proj.call_for = None;
        self.proj.call_reopen.clear();
        self.forget_call_places();
        match self.caret_function().filter(|_| self.calls_shown()) {
            Some(here) => self.trace_function(here),
            None => Task::none(),
        }
    }

    /// The text of `path`, by line: an open pane's, else — the project on
    /// this machine — the file's on disk, read as the index reads it.
    fn lines_of(&self, path: &Path) -> Option<Vec<String>> {
        let text = self
            .proj
            .panes
            .iter()
            .flatten()
            .find(|v| v.abs == path)
            .map(|v| v.source.as_ref().clone())
            .or_else(|| {
                self.proj
                    .project
                    .as_ref()
                    .filter(|_| self.local_project_state())
                    .and_then(|p| {
                        clew_core::fs_scan::read_confined_capped(
                            &p.root,
                            path,
                            index::MAX_INDEX_FILE_BYTES,
                        )
                    })
            })?;
        Some(text.lines().map(str::to_string).collect())
    }

    /// `again`: the tree shown, traced again after its code changed.
    /// `followed`: asked for the function the caret went into.
    pub(crate) fn on_call_hierarchy_prepared(
        &mut self,
        token: u64,
        direction: callgraph::Direction,
        lang: &'static str,
        items: Vec<lsp::client::CallItem>,
        again: bool,
        followed: bool,
    ) -> Task<Message> {
        if items.is_empty() {
            return match (again, followed) {
                // Its function is not where it was looked for.
                (true, _) => self.call_tree_gone(),
                // The function the caret is in has none: the view says so,
                // where it stayed on the function before.
                (false, true) => {
                    self.no_call_tree(NoTree::Nothing);
                    Task::none()
                }
                // What the reader asked about has none: said, over the
                // tree they had.
                (false, false) => {
                    self.status = tr!("No call hierarchy for the symbol under the cursor").into();
                    Task::none()
                }
            };
        }
        // The new tree inherits the prepare request's token (already unique).
        let mut tree = callgraph::CallTree::new(token, direction, lang, items);
        if again {
            // The rows open in the tree it replaces open again as they
            // come — those, and not every row of a tree once expanded in
            // full: what the reader folded since stays folded.
            tree.reopen = std::mem::take(&mut self.proj.call_reopen);
            self.proj.call_retries = 0;
            // Its code changed again while it was being traced: traced
            // again in its turn.
            tree.stale = self.proj.call_graph.as_ref().is_some_and(|t| t.stale);
        } else {
            // Another function's: where the tree before it sent the reader
            // is not this one's.
            self.forget_call_places();
        }
        self.proj.call_graph = Some(tree);
        self.proj.call_why = None;
        if !followed {
            // Asked for from the code: its view is shown, and the tree is
            // the answer — the "Building…" said meanwhile goes.
            self.sidebar = SidebarTab::Calls;
            self.show_left_sidebar = true;
            self.status.clear();
        }
        let roots = self.proj.call_graph.as_ref().unwrap().roots().to_vec();
        Task::batch(
            roots
                .into_iter()
                .map(|r| self.fetch_children(r))
                .collect::<Vec<_>>(),
        )
    }

    /// Mark a node loading, then kick its fetch — the panel shows a spinner in
    /// the gap before the children arrive.
    pub(crate) fn fetch_children(&mut self, id: usize) -> Task<Message> {
        if let Some(t) = &mut self.proj.call_graph {
            t.set_loading(id);
        }
        self.call_fetch_task(id)
    }

    /// Off-thread fetch of a call-tree node's callers/callees (direction from
    /// the tree), delivered as `CallsMsg::Children`.
    pub(crate) fn call_fetch_task(&self, id: usize) -> Task<Message> {
        let Some(tree) = &self.proj.call_graph else {
            return Task::none();
        };
        let client = match self.proj.link.lsp.get(tree.lang) {
            Some(LspSlot::Ready(c)) => c.clone(),
            _ => return Task::none(),
        };
        let raw = tree.raw_of(id);
        let direction = tree.direction;
        // Children carry the identity of the tree they were fetched for.
        let token = tree.token;
        let stamp = self.stamp();
        Task::perform(
            async move {
                match direction {
                    callgraph::Direction::Incoming => client.incoming_calls(raw).await,
                    callgraph::Direction::Outgoing => client.outgoing_calls(raw).await,
                }
            },
            move |items| {
                Message::Calls(CallsMsg::Children {
                    stamp: stamp.clone(),
                    token,
                    id,
                    items,
                })
            },
        )
    }

    pub(crate) fn on_call_hierarchy_children(
        &mut self,
        id: usize,
        items: Vec<lsp::client::CallItem>,
    ) -> Task<Message> {
        // Keep only project-internal callers/callees — don't descend into
        // external libraries / std.
        let root = self.proj.project.as_ref().map(|p| p.root.clone());
        let items: Vec<_> = match &root {
            Some(r) => items
                .into_iter()
                .filter(|i| i.path.starts_with(r))
                .collect(),
            None => items,
        };
        // Asked ahead of the reader ([`App::look_ahead`]) — its row is not
        // one waiting to open: what it has is kept, and it stays folded.
        let opening = self
            .proj
            .call_graph
            .as_ref()
            .and_then(|t| t.get(id))
            .is_some_and(|n| n.loading);
        if !opening {
            if let Some(t) = &mut self.proj.call_graph {
                t.know_children(id, items);
            }
            return Task::none();
        }
        let new_ids = match &mut self.proj.call_graph {
            Some(t) => t.set_children(id, items),
            None => return Task::none(),
        };
        // In "expand all" mode, recurse into the new project-internal
        // children until the frontier is empty or the node cap is hit; in a
        // tree traced again, into the rows that were open.
        let Some(tree) = &self.proj.call_graph else {
            return Task::none();
        };
        let all = tree.full && tree.node_count() < callgraph::MAX_NODES;
        let to_fetch: Vec<usize> = new_ids
            .into_iter()
            .filter(|&cid| tree.needs_fetch(cid) && (all || tree.was_open(cid)))
            .collect();
        let mut tasks: Vec<Task<Message>> = to_fetch
            .into_iter()
            .map(|cid| self.fetch_children(cid))
            .collect();
        tasks.push(self.look_ahead(id));
        Task::batch(tasks)
    }

    /// Ask, ahead of the reader, what each row under `id` — now open — has
    /// under it, so a row with nothing to open is not given an arrow: every
    /// row had one, and the press of one with nothing under it did nothing
    /// but take it away. With no server to ask, no row is marked as asked,
    /// and each keeps its arrow.
    fn look_ahead(&mut self, id: usize) -> Task<Message> {
        let Some(tree) = &self.proj.call_graph else {
            return Task::none();
        };
        if !matches!(self.proj.link.lsp.get(tree.lang), Some(LspSlot::Ready(_)))
            || !tree.get(id).is_some_and(|n| n.expanded)
        {
            return Task::none();
        }
        let ids = self
            .proj
            .call_graph
            .as_mut()
            .map(|t| t.ask_ahead(id))
            .unwrap_or_default();
        Task::batch(
            ids.into_iter()
                .map(|cid| self.call_fetch_task(cid))
                .collect::<Vec<_>>(),
        )
    }

    pub(crate) fn on_call_hierarchy_expand(&mut self, id: usize) -> Task<Message> {
        // Node ids are bare indices into the CURRENT tree, which is replaced
        // asynchronously (a prepared hierarchy, a direction flip). An id from
        // the tree the view was drawn from may not exist in this one, and
        // every tree operation below indexes with it — out of range was a
        // panic that closed every window.
        if self
            .proj
            .call_graph
            .as_ref()
            .is_none_or(|t| id >= t.node_count())
        {
            return Task::none();
        }
        if self.tree_of_passages() {
            self.toggle_passage(id);
            return Task::none();
        }
        let needs = self
            .proj
            .call_graph
            .as_ref()
            .is_some_and(|t| t.needs_fetch(id));
        if needs {
            self.fetch_children(id)
        } else {
            if let Some(t) = &mut self.proj.call_graph {
                t.toggle(id);
            }
            // Opened on rows it already had: those are asked about in turn.
            self.look_ahead(id)
        }
    }

    pub(crate) fn on_call_hierarchy_direction(&mut self) -> Task<Message> {
        if self.tree_of_passages() {
            self.turn_passages();
            return Task::none();
        }
        let Some(tree) = &self.proj.call_graph else {
            return Task::none();
        };
        let toggled = tree.direction.toggled();
        let lang = tree.lang;
        let root_items: Vec<_> = tree
            .roots()
            .iter()
            .map(|&r| tree.node(r).item.clone())
            .collect();
        // The way the next function's tree reads too.
        self.call_dir = toggled;
        // The flipped tree is a new identity: in-flight children fetched from
        // the old one carry its token and can no longer graft onto this one.
        // It opens one level, as the Imports view's does: "expand all" was
        // kept across the flip here and dropped there, and a hub's callers
        // open in full asked the server for all it calls as well.
        self.call_token += 1;
        let rebuilt = callgraph::CallTree::new(self.call_token, toggled, lang, root_items);
        self.proj.call_graph = Some(rebuilt);
        let roots = self.proj.call_graph.as_ref().unwrap().roots().to_vec();
        Task::batch(
            roots
                .into_iter()
                .map(|r| self.fetch_children(r))
                .collect::<Vec<_>>(),
        )
    }

    pub(crate) fn on_call_hierarchy_expand_all(&mut self) -> Task<Message> {
        if self.tree_of_passages() {
            self.open_all_passages();
            return Task::none();
        }
        let frontier = match &mut self.proj.call_graph {
            Some(t) => {
                t.full = true;
                t.open_all();
                t.unfetched_frontier()
            }
            None => return Task::none(),
        };
        Task::batch(
            frontier
                .into_iter()
                .map(|id| self.fetch_children(id))
                .collect::<Vec<_>>(),
        )
    }
}

impl App {
    /// Handle a [`CallsMsg`]: this feature's share of what `dispatch` routes
    /// (after its one ownership check and the menu bookkeeping).
    pub(crate) fn update_calls(&mut self, message: CallsMsg) -> Task<Message> {
        match message {
            CallsMsg::Requested => {
                let pane = self.proj.active;
                let Some((line, col)) = self.active_viewer().and_then(|v| v.caret) else {
                    return Task::none();
                };
                self.call_hierarchy_at(pane, line, col)
            }
            CallsMsg::FromMenu => {
                let Some(menu) = self.proj.context_menu.take() else {
                    return Task::none();
                };
                self.call_hierarchy_at(menu.pane, menu.line, menu.col)
            }
            CallsMsg::OfFunction => self.call_hierarchy_of_function(),
            CallsMsg::Open { abs, line } => {
                // The tree's own doing: it stays as the reader lands.
                self.proj.call_follow.press(abs.clone());
                self.open_file(abs, Some(line), true)
            }
            CallsMsg::Rested { token, .. } => {
                if self.proj.call_due.take_if(|t| *t == token).is_none() {
                    return Task::none();
                }
                // Where the caret is now, the wait over: back where it
                // was, or the view put away, there is nothing to ask.
                if !self.calls_shown() || !self.follows_into_another_function() {
                    return Task::none();
                }
                match self.caret_function() {
                    Some(here) => self.trace_function(here),
                    None => Task::none(),
                }
            }
            CallsMsg::Settled { token, .. } => {
                if self.proj.call_settle.take_if(|t| *t == token).is_none() {
                    return Task::none();
                }
                // Asked for since: that answer is the newer.
                if self.proj.call_pending.is_some() {
                    return Task::none();
                }
                // Put away meanwhile: traced again when it shows.
                if !self.calls_shown() {
                    if let Some(t) = &mut self.proj.call_graph {
                        t.stale = true;
                    }
                    return Task::none();
                }
                if let Some(t) = &mut self.proj.call_graph {
                    t.stale = false;
                }
                self.refresh_call_hierarchy()
            }
            CallsMsg::Prepared {
                token,
                direction,
                lang,
                items,
                again,
                followed,
                ..
            } => {
                // Only the awaited prepare may install a tree.
                if self.proj.call_pending.take_if(|t| *t == token).is_none() {
                    return Task::none();
                }
                self.on_call_hierarchy_prepared(token, direction, lang, items, again, followed)
            }
            CallsMsg::NotTraced { token, .. } => {
                if self.proj.call_pending.take_if(|t| *t == token).is_none() {
                    return Task::none();
                }
                // The tree stays as it was, and is asked about again after
                // the next wait, a few times.
                self.proj.call_reopen.clear();
                if self.proj.call_retries < CALL_RETRIES
                    && let Some(t) = &mut self.proj.call_graph
                {
                    self.proj.call_retries += 1;
                    t.stale = true;
                }
                Task::none()
            }
            CallsMsg::ExpandNode { token, id } => {
                // The view named the tree it drew; a click that raced a
                // replacement (direction flip, a new hierarchy) acts on nothing.
                if self.proj.call_graph.as_ref().map(|t| t.token) != Some(token) {
                    return Task::none();
                }
                self.on_call_hierarchy_expand(id)
            }
            CallsMsg::Children {
                token, id, items, ..
            } => {
                // Children may only attach to the exact tree they were fetched
                // for — node ids are bare indices into it.
                if self.proj.call_graph.as_ref().map(|t| t.token) != Some(token) {
                    return Task::none();
                }
                self.on_call_hierarchy_children(id, items)
            }
            CallsMsg::Direction => self.on_call_hierarchy_direction(),
            CallsMsg::ExpandAll => self.on_call_hierarchy_expand_all(),
        }
    }
}

/// The line of `lines` nearest `near` that names `name` as a whole word, and
/// the display column it starts at there.
fn name_nearest(lines: &[String], name: &str, near: usize) -> Option<(usize, usize)> {
    lines
        .iter()
        .enumerate()
        .filter_map(|(i, l)| name_col(l, name).map(|col| (i, col)))
        .min_by_key(|(i, _)| i.abs_diff(near))
}

/// The display column where `name` first stands as a whole word on `line` —
/// a function's name on the line that defines it, past `def`, `fn`, `pub`.
pub(crate) fn name_col(line: &str, name: &str) -> Option<usize> {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    line.match_indices(name)
        .find(|&(at, _)| {
            !line[..at].chars().next_back().is_some_and(word)
                && !line[at + name.len()..].chars().next().is_some_and(word)
        })
        .map(|(at, _)| viewer::Col::from_offset(line, at, viewer::PositionEncoding::Utf8).0)
}
