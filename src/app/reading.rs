//! The reading session a reader builds up in a project: the navigation trail,
//! notes on symbols and on lines, what is ticked as understood, and the
//! `#[cfg]` reading target — kept in memory and persisted locally or on the
//! remote host.
//!
//! Its messages, [`ReadingMsg`], arrive through `App::update_reading`.

use crate::app::prelude::*;
use crate::app::{OutlineEntry, outline_entries};
use crate::*;

/// Write one trail on the blocking pool (`history::save_text`: under the
/// store's lock, after its replaceability check), reporting as
/// `ReadingMsg::TrailSaved`. In turn with every other (`WRITING`): the
/// writes a closing window still had waiting start with its teardown,
/// behind the one already running, never ahead of it.
pub(crate) fn write_trail((root, text): TrailWrite) -> Task<Message> {
    static WRITING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    Task::perform(
        async move {
            let _turn = WRITING.lock().await;
            let task_root = root.clone();
            let result = tokio::task::spawn_blocking(move || {
                history::save_text(&task_root, text.as_deref()).map_err(|e| e.to_string())
            })
            .await
            .unwrap_or_else(|e| Err(tr!("the write failed unexpectedly: {error}", error = e)));
            (root, result)
        },
        |(root, result)| Message::Reading(ReadingMsg::TrailSaved { root, result }),
    )
}

/// What a note is kept on: a symbol of its file — by the name its note is
/// kept under (`notes::note_keys`), which follows the symbol through edits
/// to the file — or a line of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NoteAt {
    Symbol(String),
    Line(usize),
}

/// How far the reader is through a file, or the project: what is ticked as
/// understood, of what is read through (`notes::is_read_through`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Ticked {
    pub done: usize,
    pub total: usize,
}

/// One symbol of a file of the project's outline ([`ProjectOutline`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OutlineSymbol {
    pub name: String,
    /// Its name in lower case: what a search reads.
    pub lower: String,
    /// Its kind as an outline shows it: a class's function is its method
    /// (`ui::shown_kind`).
    pub kind: String,
    /// What its tick is kept under (`notes::note_keys`).
    pub key: String,
    pub line: usize,
    /// How deep it sits under the symbols that hold it
    /// (`outline_entries`).
    pub depth: usize,
    /// Whether it is read through and ticked off
    /// (`notes::is_read_through`).
    pub read_through: bool,
}

/// One file of the project's outline: its symbols in line order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OutlineFile {
    pub rel: String,
    /// Its path in lower case: what a search reads.
    pub lower: String,
    pub symbols: Vec<OutlineSymbol>,
    /// How many of them are read through.
    pub total: usize,
}

/// Every file of the project with something to read through, by path, each
/// with its outline as the symbol index has it: what the Progress view
/// lists of the project. The index keeps where each symbol ends, so a
/// symbol sits as deep, and its tick is kept under the same name, as in
/// the outline of its file open.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct ProjectOutline {
    pub files: Vec<OutlineFile>,
}

impl ProjectOutline {
    /// The outline of the files whose indexed symbols are `files`.
    pub(crate) fn of<'a>(files: impl Iterator<Item = &'a [index::SymbolEntry]>) -> Self {
        let mut files: Vec<OutlineFile> = files.filter_map(outline_file).collect();
        files.sort_by(|a, b| a.rel.cmp(&b.rel));
        ProjectOutline { files }
    }
}

/// A file's outline from its indexed symbols; `None` with nothing in it to
/// read through.
fn outline_file(entries: &[index::SymbolEntry]) -> Option<OutlineFile> {
    let rel = &entries.first()?.rel;
    let total = entries
        .iter()
        .filter(|s| notes::is_read_through(&s.kind, &s.name))
        .count();
    if total == 0 {
        return None;
    }
    let symbols: Vec<clew_protocol::Symbol> = entries
        .iter()
        .map(|s| clew_protocol::Symbol {
            name: s.name.clone(),
            kind: s.kind.clone(),
            line: s.line,
            end_line: s.end_line.max(s.line),
        })
        .collect();
    let keys = notes::note_keys(&symbols);
    let depths = outline_entries(&symbols, &[]).into_iter().map(|entry| {
        let (OutlineEntry::Symbol { depth, .. } | OutlineEntry::Group { depth, .. }) = entry;
        depth
    });
    // What holds the symbol being placed, outermost first.
    let mut holders: Vec<usize> = Vec::new();
    let mut listed = Vec::with_capacity(symbols.len());
    for (at, ((s, key), depth)) in symbols.iter().zip(keys).zip(depths).enumerate() {
        holders.truncate(depth);
        let holder = holders
            .iter()
            .rev()
            .map(|&holder| &symbols[holder])
            .find(|holder| holder.end_line >= s.end_line);
        let kind = match holder.map(|holder| holder.kind.as_str()) {
            Some("class" | "struct" | "interface" | "trait") if s.kind == "function" => "method",
            _ => s.kind.as_str(),
        };
        listed.push(OutlineSymbol {
            lower: s.name.to_lowercase(),
            kind: kind.to_string(),
            key,
            line: s.line,
            depth,
            read_through: notes::is_read_through(&s.kind, &s.name),
            name: s.name.clone(),
        });
        holders.push(at);
    }
    Some(OutlineFile {
        lower: rel.to_lowercase(),
        rel: rel.clone(),
        symbols: listed,
        total,
    })
}

/// The files of the project's outline the Progress view lists, each with
/// how far it is and which of its symbols show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProgressSection {
    /// `outline.files[file]`.
    pub file: usize,
    pub ticked: Ticked,
    /// Its symbols listed, in order; `None` for all of them.
    pub shown: Option<Vec<u32>>,
}

impl ProgressSection {
    /// How many of its file's symbols are listed.
    pub(crate) fn rows(&self, outline: &ProjectOutline) -> usize {
        match &self.shown {
            Some(shown) => shown.len(),
            None => outline.files[self.file].symbols.len(),
        }
    }
}

/// What the Progress view lists of the project (`App::project_progress`):
/// how far the whole is, and the files with something listed.
#[derive(Debug, Clone)]
pub(crate) struct ProjectProgress {
    pub outline: Arc<ProjectOutline>,
    pub all: Ticked,
    pub sections: Vec<ProgressSection>,
}

impl App {
    /// Back or Forward (`step`), past visits to files of this machine's no
    /// longer there, as the trail leaves them out: each is marked gone. The
    /// way back stopped at a deleted file — its open failed with the
    /// system's error, the trail moved onto it, and the next Back stopped
    /// there again. With only gone files that way, the trail stays where it
    /// is and says so.
    fn step_trail(&mut self, step: fn(&mut History, usize) -> Option<Loc>) -> Task<Message> {
        let before = self.proj.history.clone();
        // The stop gone from: back at it, its file is as it was left there.
        let from = self.proj.history.current_loc().cloned();
        let rows = self.first_rows();
        let mut gone: Option<std::path::PathBuf> = None;
        while let Some(loc) = step(&mut self.proj.history, rows) {
            if !self.is_gone(&loc.path) {
                let saved = self.save_history();
                self.proj.trail_from_next = Some(from);
                let opened = self.open_file(loc.path, loc.line, false);
                // Passed over on the way: said so — the reader expected it,
                // and landed on another file with no reason given.
                if let Some(path) = &gone {
                    self.status = tr!("{file} is no longer there", file = self.rel_of(path));
                }
                return Task::batch([saved, opened]);
            }
            self.proj.gone_files.insert(loc.path.clone());
            gone = Some(loc.path);
        }
        if let Some(path) = gone {
            self.proj.history = before;
            self.say_gone(&path);
        }
        Task::none()
    }

    /// Persist the navigation tree to the project's `.clew/` — on the local
    /// disk, or over the protocol for a remote project. A local write that
    /// fails is reported in the status line; the trail is kept for the
    /// session either way.
    ///
    /// Whole-tree write on purpose: with the project open in two windows the
    /// one that navigated last owns the stored trail (see
    /// `history::save_text` for why merging two readers' trees would be worse
    /// than that).
    ///
    /// Locally the trail is ENCODED here, where it lives — cheap — and
    /// WRITTEN on the blocking pool by the window's serial writer
    /// ([`TrailWriter`]): the write (a lock, the replaceability check, a
    /// sync and a rename) ran on this thread on every navigation. One write
    /// at a time, in order, and only the newest trail waits behind the one
    /// running. The returned task is that write, when one starts.
    pub(crate) fn save_history(&mut self) -> Task<Message> {
        let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone()) else {
            return Task::none();
        };
        let text = history::to_text(&root, &self.proj.history);
        if !self.local_project_state() {
            self.write_remote_state("history.json", text);
            return Task::none();
        }
        // While the project's stored trail is still being read, what is in
        // memory is only the visits made since it opened: writing it would
        // replace the stored trail with them. They are replayed onto the
        // stored trail when it lands, and saved from there
        // (`on_project_state_loaded`).
        if self.proj.inflight.state_loading || self.proj.inflight.state_unread {
            return Task::none();
        }
        match self.trail_writer.submit((root, text)) {
            Some(write) => write_trail(write),
            None => Task::none(),
        }
    }

    /// A write of a trail finished: report a failure (an unreadable
    /// history.json is left alone, never overwritten — and said so), and
    /// start the next waiting write.
    pub(crate) fn on_trail_saved(
        &mut self,
        root: PathBuf,
        result: Result<(), String>,
    ) -> Task<Message> {
        if let Err(e) = result {
            let open = self.proj.project.as_ref().is_some_and(|p| p.root == root);
            self.status = if open {
                tr!("Reading trail not saved: {error}", error = e)
            } else {
                tr!(
                    "Reading trail of {path} not saved: {error}",
                    path = root.display(),
                    error = e
                )
            };
        }
        match self.trail_writer.finished() {
            Some(write) => write_trail(write),
            None => Task::none(),
        }
    }

    /// Drop the trail's collapsed-branch marks once the history's node ids no
    /// longer mean what they meant when the marks were made: the oldest
    /// visits evicted at the cap renumber every survivor, and a clear empties
    /// the tree. Checked here, after every message, because the eviction
    /// happens inside `History::push`, which every navigation reaches; left
    /// standing, the marks fold unrelated nodes of the trail on screen. (A
    /// trail REPLACED wholesale — loaded, adopted from the remote host —
    /// clears the marks where it is replaced.)
    pub(crate) fn sync_trail_collapsed(&mut self) {
        let stamp = self.proj.history.renumbering();
        if stamp != self.proj.trail_renumbering {
            self.proj.trail_renumbering = stamp;
            self.proj.trail_collapsed.clear();
        }
        // A trail begun after a clear: the one before it is let go, no
        // longer to be brought back over it.
        if self.proj.trail_cleared.is_some() && self.proj.history.current_loc().is_some() {
            self.proj.trail_cleared = None;
        }
    }

    /// Whether `rel` names a file of the project, which notes and ticks
    /// are kept for; says why not when it is not. A file opened from
    /// outside it — a definition in a dependency — is named by its absolute
    /// path, which the stores hide when they load: a note kept for one
    /// showed for the session, then was gone without a word.
    fn keeps_notes(&mut self, rel: &str) -> bool {
        let path = std::path::Path::new(rel);
        if !path.is_absolute() {
            return true;
        }
        let name = path
            .file_name()
            .map_or_else(|| rel.to_string(), |n| n.to_string_lossy().into_owned());
        self.status = tr!(
            "{file} is outside the project. Only project files can have notes.",
            file = name
        );
        false
    }

    /// What a note written on 1-based `line` of `v` is kept on: the line,
    /// where it has a note of its own already; else the symbol that starts
    /// there — a note on `fn parse` stays with `parse` when lines are
    /// added above it — else the line.
    pub(crate) fn note_anchor(&self, v: &Viewer, line: usize) -> NoteAt {
        let on_line = self
            .proj
            .bookmarks
            .iter()
            .any(|b| b.rel == v.rel && b.line == line);
        match v.symbols.iter().position(|s| s.line == line) {
            Some(index) if !on_line => {
                NoteAt::Symbol(notes::note_keys(&v.symbols).swap_remove(index))
            }
            _ => NoteAt::Line(line),
        }
    }

    /// The note the reader has at 1-based `line` of `v`, and what it is
    /// kept on: the line's own, or that of the symbol starting there. A
    /// line kept with nothing written (an earlier Clew's bookmark) is `""`.
    pub(crate) fn note_on_line(&self, v: &Viewer, line: usize) -> Option<(NoteAt, &str)> {
        if let Some(b) = self
            .proj
            .bookmarks
            .iter()
            .find(|b| b.rel == v.rel && b.line == line)
        {
            let note = b.note.as_deref().unwrap_or_default().trim();
            return Some((NoteAt::Line(line), note));
        }
        // No note on a symbol of this file: no names to work out.
        let noted = |n: &&notes::Note| n.rel == v.rel && !n.text.trim().is_empty();
        if !self.proj.notes.iter().any(|n| noted(&n)) {
            return None;
        }
        let index = v.symbols.iter().position(|s| s.line == line)?;
        let key = notes::note_keys(&v.symbols).swap_remove(index);
        let note = self
            .proj
            .notes
            .iter()
            .filter(noted)
            .find(|n| n.symbol == key)?;
        Some((NoteAt::Symbol(key), note.text.as_str()))
    }

    /// The 1-based lines of `v` the reader has a note at — on the line, or
    /// on the symbol starting there: the gutter's ribbons.
    pub(crate) fn noted_lines(&self, v: &Viewer) -> std::collections::HashSet<usize> {
        let mut lines: std::collections::HashSet<usize> = self
            .proj
            .bookmarks
            .iter()
            .filter(|b| b.rel == v.rel)
            .map(|b| b.line)
            .collect();
        let on_symbols: Vec<&str> = self
            .proj
            .notes
            .iter()
            .filter(|n| n.rel == v.rel && !n.text.trim().is_empty())
            .map(|n| n.symbol.as_str())
            .collect();
        if !on_symbols.is_empty() {
            for (key, symbol) in notes::note_keys(&v.symbols).iter().zip(&v.symbols) {
                if on_symbols.contains(&key.as_str()) {
                    lines.insert(symbol.line);
                }
            }
        }
        lines
    }

    /// The Progress view's list of the project, read from its top: what a
    /// search, the filter or the switch leaves of it is another list.
    fn progress_from_the_top(&mut self) -> Task<Message> {
        self.proj.progress_scroll = 0.0;
        operation::scroll_to(ui::progress_list_id(), AbsoluteOffset { x: 0.0, y: 0.0 })
    }

    /// The project's outline ([`ProjectOutline`]), made once for each state
    /// of the symbol index.
    pub(crate) fn project_outline(&self) -> Arc<ProjectOutline> {
        self.proj
            .view_memo
            .project_outline
            .get_or(self.proj.symbol_index_rev, || {
                ProjectOutline::of(
                    self.proj
                        .symbol_index_by_file
                        .values()
                        .map(|symbols| symbols.as_slice()),
                )
            })
    }

    /// What the Progress view lists of the project ([`ProjectProgress`]):
    /// the symbols whose name, or whose file's path, has each of `words`
    /// (lower case), and that `filter` leaves, each under what holds it.
    pub(crate) fn project_progress(&self, words: &[String], filter: ReadFilter) -> ProjectProgress {
        let outline = self.project_outline();
        // What is ticked, by file.
        let mut ticked: HashMap<&str, HashSet<&str>> = HashMap::new();
        for n in self.proj.notes.iter().filter(|n| n.understood) {
            ticked.entry(&n.rel).or_default().insert(&n.symbol);
        }
        let mut all = Ticked::default();
        let mut sections = Vec::new();
        for (at, file) in outline.files.iter().enumerate() {
            let keys = ticked.get(file.rel.as_str());
            let is_ticked = |s: &OutlineSymbol| {
                s.read_through && keys.is_some_and(|k| k.contains(s.key.as_str()))
            };
            let done = match keys {
                Some(_) => file.symbols.iter().filter(|s| is_ticked(s)).count(),
                None => 0,
            };
            let file_ticked = Ticked {
                done,
                total: file.total,
            };
            all.done += done;
            all.total += file.total;
            // Nothing asked for: the whole file, and nothing to work out.
            if words.is_empty() && filter == ReadFilter::All {
                sections.push(ProgressSection {
                    file: at,
                    ticked: file_ticked,
                    shown: None,
                });
                continue;
            }
            let in_path = |word: &String| file.lower.contains(word.as_str());
            let mut shown: Vec<u32> = Vec::new();
            // The rows holding the one looked at, outermost first; each is
            // listed once something under it is.
            let mut holders: Vec<(u32, bool)> = Vec::new();
            for (i, s) in file.symbols.iter().enumerate() {
                while holders.len() > s.depth {
                    holders.pop();
                }
                let named = words
                    .iter()
                    .all(|word| s.lower.contains(word.as_str()) || in_path(word));
                let wanted = named
                    && match filter {
                        ReadFilter::All => true,
                        ReadFilter::ToDo => s.read_through && !is_ticked(s),
                        ReadFilter::Done => is_ticked(s),
                    };
                if wanted {
                    for (holder, listed) in holders.iter_mut().filter(|(_, listed)| !listed) {
                        shown.push(*holder);
                        *listed = true;
                    }
                    shown.push(i as u32);
                }
                holders.push((i as u32, wanted));
            }
            if !shown.is_empty() {
                sections.push(ProgressSection {
                    file: at,
                    ticked: file_ticked,
                    shown: Some(shown),
                });
            }
        }
        ProjectProgress {
            outline,
            all,
            sections,
        }
    }

    /// How far the reader is through `v`'s file, by its own outline.
    pub(crate) fn file_ticked(&self, v: &Viewer) -> Ticked {
        let names: Vec<String> = notes::note_keys(&v.symbols)
            .into_iter()
            .zip(&v.symbols)
            .filter(|(_, s)| notes::is_read_through(&s.kind, &s.name))
            .map(|(key, _)| key)
            .collect();
        let (done, total) = notes::coverage(&self.proj.notes, &v.rel, &names);
        Ticked { done, total }
    }

    /// The Add Note key: the note at the caret's line.
    pub(crate) fn on_note_at_caret(&mut self) -> Task<Message> {
        let line_height = self.line_height();
        let Some(line) = self.active_viewer().map(|v| v.current_line(line_height)) else {
            return Task::none();
        };
        self.note_line(self.proj.active, line)
    }

    /// From the code's context menu: the note on the line it was opened on.
    pub(crate) fn on_note_from_menu(&mut self) -> Task<Message> {
        let Some(menu) = self.proj.context_menu.take() else {
            return Task::none();
        };
        // menu.line is 0-based; notes are kept by 1-based lines.
        self.note_line(menu.pane, menu.line + 1)
    }

    /// The note on 1-based `line` of pane `pane`'s file, opened to be
    /// written or changed: its symbol's or the line's own
    /// ([`Self::note_anchor`]). Nothing is kept until it is saved with
    /// something written.
    fn note_line(&mut self, pane: usize, line: usize) -> Task<Message> {
        // A past revision on screen: its lines are not the live file's, and
        // the note went on the hidden live file's line instead.
        if ui::time_travel_pane(self).is_some() {
            self.status = tr!("Exit Time Travel to add a note").into();
            return Task::none();
        }
        if self.proj.project.is_none() {
            return Task::none();
        }
        let Some(v) = self.proj.panes.get(pane).and_then(Option::as_ref) else {
            return Task::none();
        };
        let (rel, at) = (v.rel.clone(), self.note_anchor(v, line));
        if !self.keeps_notes(&rel) {
            return Task::none();
        }
        match at {
            NoteAt::Symbol(symbol) => {
                self.update_reading(ReadingMsg::NoteEditStart { rel, symbol })
            }
            NoteAt::Line(line) => self.on_line_note_edit(rel, line),
        }
    }

    /// From the code's context menu: the function, class or type its line
    /// is in (`notes::read_through_at`), ticked as understood or its tick
    /// taken off.
    pub(crate) fn on_understood_from_menu(&mut self) -> Task<Message> {
        let Some(menu) = self.proj.context_menu.take() else {
            return Task::none();
        };
        let Some((rel, symbol)) = self
            .proj
            .panes
            .get(menu.pane)
            .and_then(Option::as_ref)
            .and_then(|v| {
                let index = notes::read_through_at(&v.symbols, menu.line + 1)?;
                Some((
                    v.rel.clone(),
                    notes::note_keys(&v.symbols).swap_remove(index),
                ))
            })
        else {
            return Task::none();
        };
        self.update_reading(ReadingMsg::NoteToggleUnderstood { rel, symbol })
    }

    pub(crate) fn on_line_note_removed(&mut self, rel: &str, line: usize) -> Task<Message> {
        // Checked before the branch: with no project open the remote arm
        // would write this window's leftover list into whichever project the
        // server has, replacing its notes with ours.
        if self.proj.project.is_none() {
            return Task::none();
        }
        // Removed from its own editor: that closes with it.
        if self
            .proj
            .note_edit
            .as_ref()
            .is_some_and(|(r, l, _)| r == rel && *l == line)
        {
            self.proj.note_edit = None;
        }
        let Some(idx) = self
            .proj
            .bookmarks
            .iter()
            .position(|b| b.rel == rel && b.line == line)
        else {
            return Task::none();
        };
        let gone = self.proj.bookmarks[idx].clone();
        if !self.local_project_state() {
            // Identity, not index, remotely too: an index points into this
            // window's snapshot, and the server removes from a file another
            // client may have inserted into (the list is kept sorted), which
            // shifts every entry after the insertion point.
            let merge = bookmarks::merge_remove(&gone.rel, gone.line);
            if self.edit_remote_state(bookmarks::REL, merge) {
                self.proj.bookmarks.remove(idx);
            }
        } else if let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone()) {
            // Identity, not index: an index points into this window's
            // snapshot, and the merge below re-reads a list another window may
            // have inserted into (the list is kept sorted), which shifts
            // every entry after the insertion point.
            let (merged, saved) =
                bookmarks::edit_with_fallback(&root, &self.proj.bookmarks, |list| {
                    list.retain(|b| !(b.rel == gone.rel && b.line == gone.line))
                });
            // Adopted on failure too: the removal is the user's own action, so
            // the list stays as they left it for the session. Only the write
            // is lost, and the status line says so rather than the entry
            // silently reappearing on the next render.
            self.proj.bookmarks = merged;
            self.touch_project_state(bookmarks::REL);
            if let Err(e) = saved {
                self.status = tr!(
                    "Note removed for this session only. Cannot write .clew/bookmarks.json: {error}",
                    error = e
                );
            }
        }
        Task::none()
    }

    pub(crate) fn on_line_note_edit(&mut self, rel: String, line: usize) -> Task<Message> {
        let existing = self
            .proj
            .bookmarks
            .iter()
            .find(|b| b.rel == rel && b.line == line)
            .and_then(|b| b.note.clone())
            .unwrap_or_default();
        self.proj.note_edit = Some((rel, line, existing));
        // The note editor's input takes the keyboard.
        self.code_focused = false;
        operation::focus(ui::note_input_id())
    }

    /// Save the note being written on a line: kept with what the line
    /// reads, to list it by — or, with nothing written, not kept, and one
    /// that was there taken away, as a symbol's emptied note is. (Saved
    /// empty, a line was left marked with no note: a bookmark.)
    pub(crate) fn on_line_note_save(&mut self) -> Task<Message> {
        let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone()) else {
            return Task::none();
        };
        let Some((rel, line, draft)) = self.proj.note_edit.take() else {
            return Task::none();
        };
        let kept = self
            .proj
            .bookmarks
            .iter()
            .find(|b| b.rel == rel && b.line == line)
            .map(|b| b.preview.clone());
        let draft = draft.trim().to_string();
        if draft.is_empty() {
            return match kept {
                Some(_) => self.on_line_note_removed(&rel, line),
                None => Task::none(),
            };
        }
        // The line as it reads now, where its file is open; else as it was
        // kept.
        let preview = self
            .proj
            .panes
            .iter()
            .flatten()
            .find(|v| v.rel == rel)
            .map(|v| {
                v.line_text(line)
                    .trim()
                    .chars()
                    .take(80)
                    .collect::<String>()
            })
            .or(kept)
            .unwrap_or_default();
        if !self.local_project_state() {
            // A remote project's notes persist over the protocol, where the
            // project lives — never in a same-pathed local .clew. One merge,
            // replayed by the SERVER on the remote file: the words set on
            // the entry there, or the entry put there with them, so what
            // another client added since — and everything else in the file
            // — survives the save. Applied here as well, so the gutter and
            // the list answer without waiting for the round trip.
            let merge = bookmarks::merge_note_put(&rel, line, preview.clone(), &draft);
            if self.edit_remote_state(bookmarks::REL, merge) {
                bookmarks::set_present(&mut self.proj.bookmarks, &rel, line, preview, true);
                bookmarks::set_note(&mut self.proj.bookmarks, &rel, line, Some(draft));
            } else {
                // Refused (the status line says why): the editor stays open
                // on what was typed, to be saved again.
                self.proj.note_edit = Some((rel, line, draft));
            }
            return Task::none();
        }
        // Applied to what is on disk now, not to this window's open-time
        // snapshot: a second window on the same project has been writing
        // the same file, and a wholesale write of our copy erased
        // everything it added. A store that cannot be read is never
        // overwritten; the change is then applied to this window's own
        // list, so the other notes stay on screen.
        let (merged, saved) = bookmarks::edit_with_fallback(&root, &self.proj.bookmarks, |list| {
            bookmarks::set_present(list, &rel, line, preview, true);
            bookmarks::set_note(list, &rel, line, Some(draft));
        });
        self.touch_project_state(bookmarks::REL);
        // Adopted whether or not the write landed: `note_edit` was taken
        // above, so the typed note lives ONLY in the merged list. Dropping
        // it on an unwritable `.clew/` deleted what the user had just
        // written, with the editor already closed.
        self.proj.bookmarks = merged;
        if let Err(e) = saved {
            self.status = tr!(
                "Notes updated for this session only. Cannot write .clew/bookmarks.json: {error}",
                error = e
            );
        }
        Task::none()
    }

    /// Apply one change to the reading notes and persist it.
    ///
    /// The change is handed down rather than applied to `self.notes` first,
    /// because locally it is replayed on the list read under the store lock:
    /// `self.notes` is this window's copy from project open, so writing it
    /// wholesale erased every note a second window on the same project had
    /// written since — invisibly, since each window kept rendering its own copy
    /// until the next launch (see `notes::edit`). The merged list is adopted so
    /// this window stops disagreeing with disk.
    ///
    /// Remotely the same change goes out as `merge`, which the SERVER replays
    /// on the file — the only place both clients' writes are visible. The
    /// local change still runs on `self.notes` there, so the UI does not wait
    /// for the round trip; the merged file that comes back replaces it.
    ///
    /// Returns false when the change was not made: no project, or a remote
    /// change the journal refused (`edit_remote_state`, whose status line
    /// says why).
    #[must_use = "a caller that took the user's draft must give it back when the change was not made"]
    pub(crate) fn edit_notes(
        &mut self,
        merge: clew_protocol::StateMerge,
        change: impl FnOnce(&mut Vec<notes::Note>),
    ) -> bool {
        let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone()) else {
            return false;
        };
        if !self.local_project_state() {
            if !self.edit_remote_state(notes::REL, merge) {
                return false;
            }
            change(&mut self.proj.notes);
            return true;
        }
        // The merged list is adopted whether or not the write landed. The
        // caller has already taken the user's draft (`NoteEditSave` empties
        // `reading_note_edit` before getting here), so on an unwritable
        // `.clew/` — a read-only checkout, a full disk — dropping it deleted
        // prose that existed nowhere else, the moment the user pressed save.
        // Kept in memory it is still readable and re-savable this session;
        // only the persistence failed, and the status line says exactly that.
        // A store that cannot be read is never overwritten: the change is then
        // applied to this window's own list, so the other notes stay on screen.
        let (merged, saved) = notes::edit_with_fallback(&root, &self.proj.notes, change);
        self.proj.notes = merged;
        self.touch_project_state(notes::REL);
        if let Err(e) = saved {
            self.status = tr!(
                "Notes updated for this session only. Cannot write .clew/notes.json: {error}",
                error = e
            );
        }
        true
    }

    /// The live 1-based line of a noted symbol — `None` when the symbol no
    /// longer exists (an orphaned note). By its file's own outline where it
    /// is open; else against the index, as near as that can say.
    pub fn note_symbol_line(&self, rel: &str, symbol: &str) -> Option<usize> {
        let open = self.proj.panes.iter().flatten().find(|v| v.rel == rel);
        if let Some(v) = open
            && let Some(index) = notes::note_keys(&v.symbols)
                .iter()
                .position(|key| key == symbol)
        {
            return Some(v.symbols[index].line);
        }
        self.indexed_symbol_line(rel, symbol)
    }

    /// [`Self::note_symbol_line`] by the symbol index alone.
    pub(crate) fn indexed_symbol_line(&self, rel: &str, symbol: &str) -> Option<usize> {
        let root = &self.proj.project.as_ref()?.root;
        let abs = root.join(rel);
        let symbols = self.proj.symbol_index_by_file.get(&abs)?;
        if let Some(s) = symbols.iter().find(|s| s.name == symbol) {
            return Some(s.line);
        }
        // A name the file has twice is kept under what it is inside
        // (`notes::note_keys`) — the first of the name after that — and two
        // alike still by their order (`new#2`).
        let (base, nth) = match symbol.rsplit_once('#') {
            Some((base, n)) => n.parse::<usize>().map_or((symbol, 1), |n| (base, n)),
            None => (symbol, 1),
        };
        let mut lines: Vec<usize> = match symbols.iter().any(|s| s.name == base) {
            true => symbols
                .iter()
                .filter(|s| s.name == base)
                .map(|s| s.line)
                .collect(),
            false => {
                let (outer, name) = base.rsplit_once('.')?;
                let after = symbols.iter().find(|s| s.name == outer)?.line;
                symbols
                    .iter()
                    .filter(|s| s.name == name && s.line > after)
                    .map(|s| s.line)
                    .collect()
            }
        };
        lines.sort_unstable();
        lines.get(nth.checked_sub(1)?).copied()
    }

    pub(crate) fn on_target_selected(&mut self, target: inactive::Target) -> Task<Message> {
        if self.proj.project.is_some()
            && !self.local_project_state()
            && !self.edit_remote_state("reading.toml", reading::merge_target(&target))
        {
            return Task::none();
        }
        self.proj.reading_target = target;
        self.show_tools_menu = false;
        self.show_target_menu = false;
        // The reading target is per-project state; with none open there is
        // nothing to persist it to, and the remote arm below would otherwise
        // write it into whichever project the server currently has.
        if self.proj.project.is_none() {
            return Task::none();
        }
        // Re-evaluate the dimming for every open file.
        self.redim_open_panes();
        if !self.local_project_state() {
            return Task::none();
        }
        // The user's pick is newer than whatever the project-state load is
        // still reading.
        self.touch_project_state("reading.toml");
        if let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone())
            && let Err(e) = reading::save_target(&root, &self.proj.reading_target)
        {
            self.status = tr!("Could not save the reading target: {error}", error = e);
        }
        Task::none()
    }

    /// The current reading target in its protocol wire form.
    pub(crate) fn target_spec(&self) -> clew_protocol::TargetSpec {
        clew_protocol::TargetSpec {
            label: self.proj.reading_target.label.clone(),
            os: self.proj.reading_target.os.clone(),
            arch: self.proj.reading_target.arch.clone(),
            family: self.proj.reading_target.family.clone(),
            env: self.proj.reading_target.env.clone(),
        }
    }
}

impl App {
    /// Handle a [`ReadingMsg`]: this feature's share of what `dispatch` routes
    /// (after its one ownership check and the menu bookkeeping).
    pub(crate) fn update_reading(&mut self, message: ReadingMsg) -> Task<Message> {
        match message {
            ReadingMsg::NoteAtCaret => self.on_note_at_caret(),
            ReadingMsg::NoteFromMenu => self.on_note_from_menu(),
            ReadingMsg::UnderstoodFromMenu => self.on_understood_from_menu(),
            ReadingMsg::LineNoteRemove { rel, line } => self.on_line_note_removed(&rel, line),
            ReadingMsg::LineNoteEdit(rel, line) => self.on_line_note_edit(rel, line),
            ReadingMsg::LineNoteInput(s) => {
                if let Some((_, _, draft)) = &mut self.proj.note_edit {
                    *draft = s;
                }
                Task::none()
            }
            ReadingMsg::LineNoteSave => self.on_line_note_save(),
            ReadingMsg::LineNoteCancel => {
                self.proj.note_edit = None;
                Task::none()
            }
            ReadingMsg::NotesSearch(query) => {
                self.proj.notes_query = query;
                Task::none()
            }
            ReadingMsg::NotesLevel(level) => {
                self.proj.notes_level = level;
                Task::none()
            }
            ReadingMsg::OutlineSearch(query) => self.outline_search(query),
            ReadingMsg::OutlineSubmitted => self.outline_submitted(),
            ReadingMsg::OutlineGo(part) => self.outline_go(part),
            ReadingMsg::OutlineScrolled(to) => {
                self.outline_scrolled(to);
                Task::none()
            }
            ReadingMsg::TrailSearch(query) => {
                self.proj.trail_query = query;
                // What it finds is read from its top; the trail again, with
                // nothing typed, from the place being read.
                if self.proj.trail_query.trim().is_empty() {
                    self.trail_to_current()
                } else {
                    operation::scroll_to(ui::trail_scroll_id(), AbsoluteOffset { x: 0.0, y: 0.0 })
                }
            }
            ReadingMsg::ProgressSearch(query) => {
                self.proj.progress_query = query;
                self.progress_from_the_top()
            }
            ReadingMsg::ProgressLevel(level) => {
                self.proj.progress_level = level;
                self.progress_from_the_top()
            }
            ReadingMsg::ProgressFilter(filter) => {
                self.proj.progress_filter = filter;
                self.progress_from_the_top()
            }
            ReadingMsg::ProblemsSearch(query) => {
                self.proj.problems_query = query;
                self.problems_from_the_top()
            }
            ReadingMsg::ProblemsLevel(level) => {
                self.proj.problems_level = level;
                self.problems_from_the_top()
            }
            ReadingMsg::ProblemsFilter(filter) => {
                self.proj.problems_filter = filter;
                self.problems_from_the_top()
            }
            ReadingMsg::ProblemsShow => self.on_problems_show(),
            ReadingMsg::ProblemOpen {
                abs,
                line,
                character,
                encoding,
            } => self.on_problem_open(abs, line, character, encoding),
            ReadingMsg::ProblemStep(forward) => self.step_problem(forward),
            ReadingMsg::ProgressScrolled(to) => {
                self.proj.progress_scroll = to;
                Task::none()
            }
            ReadingMsg::NoteToggleUnderstood { rel, .. } if !self.keeps_notes(&rel) => Task::none(),
            ReadingMsg::NoteEditStart { rel, .. } if !self.keeps_notes(&rel) => Task::none(),
            ReadingMsg::NoteToggleUnderstood { rel, symbol } => {
                // The flag the user is asking for is the opposite of the one
                // they can see, resolved HERE so BOTH arms carry that value
                // rather than replaying a flip against a file they may find in
                // a different state. The local arm is not the safe one: its
                // change is replayed inside `notes::edit` on the list read from
                // disk under the lock, so a flip there lands inverted whenever
                // a second window has already marked the same symbol.
                let want =
                    !notes::find(&self.proj.notes, &rel, &symbol).is_some_and(|n| n.understood);
                // Refused, nothing changed, and the status line says why.
                let _ = self.edit_notes(notes::merge_understood(&rel, &symbol, want), |list| {
                    notes::set_understood(list, &rel, &symbol, want);
                });
                Task::none()
            }
            ReadingMsg::NoteEditStart { rel, symbol } => {
                let existing = notes::find(&self.proj.notes, &rel, &symbol)
                    .map(|n| n.text.clone())
                    .unwrap_or_default();
                self.proj.reading_note_edit = Some((rel, symbol, existing));
                // The note editor's input takes the keyboard: motion keys must
                // type into it, not move the code cursor behind the modal.
                self.code_focused = false;
                operation::focus(ui::note_input_id())
            }
            ReadingMsg::NoteEditInput(s) => {
                if let Some((_, _, draft)) = &mut self.proj.reading_note_edit {
                    *draft = s;
                }
                Task::none()
            }
            ReadingMsg::NoteEditSave => {
                if let Some((rel, symbol, draft)) = self.proj.reading_note_edit.take() {
                    let saved = self.edit_notes(notes::merge_text(&rel, &symbol, &draft), |list| {
                        notes::set_text(list, &rel, &symbol, &draft)
                    });
                    if !saved {
                        // Not made (the status line says why): the editor
                        // stays open on what was typed, to be saved again.
                        self.proj.reading_note_edit = Some((rel, symbol, draft));
                    }
                }
                Task::none()
            }
            ReadingMsg::NoteEditCancel => {
                self.proj.reading_note_edit = None;
                Task::none()
            }
            ReadingMsg::NoteRemove { rel, symbol } => {
                // Removed from its own editor: that closes with it.
                if self
                    .proj
                    .reading_note_edit
                    .as_ref()
                    .is_some_and(|(r, s, _)| *r == rel && *s == symbol)
                {
                    self.proj.reading_note_edit = None;
                }
                // The note's words only: a symbol ticked as understood
                // stays ticked — the whole entry went, and with it a tick
                // the Progress view had counted. Refused, nothing changed,
                // and the status line says why.
                let _ = self.edit_notes(notes::merge_text(&rel, &symbol, ""), |list| {
                    notes::set_text(list, &rel, &symbol, "")
                });
                Task::none()
            }
            ReadingMsg::NoteJump { rel, symbol } => {
                let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone()) else {
                    return Task::none();
                };
                let line = self.note_symbol_line(&rel, &symbol);
                self.open_file(root.join(&rel), line, true)
            }
            // Over a map in its dialog, Back and Forward are along the
            // nodes picked there: the files read are under the dialog.
            ReadingMsg::GoBack | ReadingMsg::GoForward if self.proj.overlay.is_some() => {
                match self.steps_graph_picks() {
                    true => self.step_graph_picks(matches!(message, ReadingMsg::GoForward)),
                    false => Task::none(),
                }
            }
            // Inside a part on the Architecture page, Back is out of it, a
            // level at a time: it put the whole page away, from however far
            // in ("go back", said there, left the page).
            ReadingMsg::GoBack
                if matches!(ui::pane_cover(self), Some(ui::PaneCover::Architecture))
                    && !self.proj.arch.path.is_empty() =>
            {
                let up = self.proj.arch.path.len() - 1;
                self.update(Message::Arch(ArchMsg::Up(up)))
            }
            // The same inside a level of the Roadmap.
            ReadingMsg::GoBack
                if matches!(ui::pane_cover(self), Some(ui::PaneCover::Roadmap))
                    && !self.proj.road.path.is_empty() =>
            {
                let up = self.proj.road.path.len() - 1;
                self.update(Message::Road(RoadMsg::Up(up)))
            }
            // Along the pages of a plugin, while one of them is shown.
            ReadingMsg::GoBack | ReadingMsg::GoForward
                if self.can_step_pages(matches!(message, ReadingMsg::GoForward)) =>
            {
                self.go_along_pages(matches!(message, ReadingMsg::GoForward))
            }
            // Back from a page over the file being read is to that file —
            // it went to the one read before it, skipping this one.
            ReadingMsg::GoBack if self.active_viewer().is_some() && self.put_away_page() => {
                Task::none()
            }
            ReadingMsg::GoBack => self.step_trail(History::back_showing),
            ReadingMsg::GoForward => self.step_trail(History::forward_showing),
            // A click names the visit it drew: an id that no longer points
            // there (renumbered by an eviction, or a trail replaced since)
            // is dropped rather than jumping to whatever holds it now.
            ReadingMsg::HistoryJump { id, loc } => {
                if self.proj.history.loc(id) != Some(&loc) {
                    return Task::none();
                }
                // A file of this machine's deleted since it was read: said
                // so, and the trail left where it is — it moved on to the
                // gone file, said the system's error, and named as read a
                // file the pane did not show.
                if self.is_gone(&loc.path) {
                    self.say_gone(&loc.path);
                    return Task::none();
                }
                let from = self.proj.history.current_loc().cloned();
                match self.proj.history.goto(id) {
                    Some(loc) => {
                        let saved = self.save_history();
                        self.proj.trail_from_next = Some(from);
                        Task::batch([saved, self.open_file(loc.path, loc.line, false)])
                    }
                    None => Task::none(),
                }
            }
            ReadingMsg::TrailToggleCollapse { id, loc } => {
                if self.proj.history.loc(id) != Some(&loc) {
                    return Task::none();
                }
                if !self.proj.trail_collapsed.remove(&id) {
                    self.proj.trail_collapsed.insert(id);
                }
                Task::none()
            }
            ReadingMsg::HistoryClear => {
                // Kept, to be brought back until a new trail begins: the
                // view's Clear is one press, with nothing asked first.
                if self.proj.history.current_loc().is_some() {
                    self.proj.trail_cleared = Some(self.proj.history.clone());
                }
                self.proj.history.clear();
                // Collapse marks are node ids of the tree just cleared; left
                // standing they would fold unrelated nodes of the new trail.
                self.proj.trail_collapsed.clear();
                self.save_history()
            }
            ReadingMsg::HistoryRestore => {
                // Only over an empty trail: one begun since is not thrown
                // away for the one before it.
                if self.proj.history.current_loc().is_some() {
                    self.proj.trail_cleared = None;
                    return Task::none();
                }
                let Some(was) = self.proj.trail_cleared.take() else {
                    return Task::none();
                };
                self.proj.history = was;
                self.proj.trail_collapsed.clear();
                Task::batch([self.save_history(), self.trail_to_current()])
            }
            ReadingMsg::TrailSaved { root, result } => self.on_trail_saved(root, result),
            ReadingMsg::TargetSelected(target) => self.on_target_selected(target),
        }
    }
}
