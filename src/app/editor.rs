//! The code panes: opening and loading files (local reads, server content,
//! notebooks), reloading them in place, highlighting, selection, split,
//! scrolling, cursor motion, folding, in-file find, the git gutter and the
//! diff view.
//!
//! Its messages, [`EditorMsg`], arrive through `App::update_editor`.

use crate::app::prelude::*;
use crate::*;

/// The status line for a file just opened: its path — and, when the
/// language's highlight query does not compile (a grammar bump broke it),
/// why the text shows uncolored, instead of leaving that to look like a file
/// without syntax.
pub(crate) fn open_status(rel: &str, lang_key: Option<&str>) -> String {
    // The sheet's header names the file: the status line says something
    // only when there is something to say about it.
    match lang_key.and_then(highlight::highlight_error) {
        Some(e) => tr!(
            "{file} is shown without highlighting: {error}",
            file = rel,
            error = e
        ),
        None => String::new(),
    }
}

impl App {
    /// Open a search result, line `line` of `abs`: at the place a language
    /// server named (`at`), else on what the search matched in it.
    pub(crate) fn open_search_hit(
        &mut self,
        abs: PathBuf,
        line: usize,
        at: Option<(usize, crate::viewer::PositionEncoding)>,
    ) -> Task<Message> {
        use crate::app::state::LandingAt;
        let landing = match (at, self.proj.search.matcher.clone()) {
            (Some((character, encoding)), _) => Some(LandingAt::Char(character, encoding)),
            (None, Some(matcher)) => Some(LandingAt::Match(matcher)),
            (None, None) => None,
        };
        if let Some(landing) = landing {
            self.proj.landing_next = Some((abs.clone(), line.saturating_sub(1), landing));
        }
        self.open_file(abs, Some(line), true)
    }

    /// Open a file into the active pane, optionally jumping to a 1-based line,
    /// and (with `push`) record the jump on the reading trail.
    pub(crate) fn open_file(
        &mut self,
        abs: PathBuf,
        line: Option<usize>,
        push: bool,
    ) -> Task<Message> {
        // A package (a Go or Java import names its directory, a C# `using`
        // its namespace: the Imports tab's row, the map's) opens at its first
        // file: neither is a file. Looked up whatever the name: a namespace's
        // node (`namespace Acme.Core`) reads as though it had an extension.
        let abs = self.proj.import_graph.package_file(&abs).unwrap_or(abs);
        // The stop the trail goes from, where this open is its own.
        let by_trail = self.proj.trail_from_next.take();
        // Whether a page stands over the code (the Overview, a docs page):
        // a file under it, asked for with no line, is where it was.
        let covered = ui::pane_cover(self).is_some();
        // A jump to a file of this machine's deleted since it was listed (a
        // tree row, a result, a citation) is said so before anything is left
        // for it: the trail took it as the place read, and the page over the
        // code, the Ask window, Time Travel went for a pane that then showed
        // what it showed before, with the system's error under it.
        if push && self.is_gone(&abs) {
            self.proj.landing_next = None;
            self.proj.centred_next = None;
            self.say_gone(&abs);
            return Task::none();
        }
        // A jump supersedes a walkthrough step still waiting for its file's
        // symbols (`PendingAnchor`): settled afterwards, the step moved the
        // cursor off where the reader went — even within the step's own
        // file, a jump that starts no load to mark it superseded. The step
        // still records its note, if its pane still shows the file when the
        // symbols land. The walkthrough's own jump sets its anchor after this
        // call.
        if let Some(anchor) = self.proj.walk.pending_anchor.as_mut() {
            anchor.superseded = true;
        }
        // Where this jump lands on its line: on a name only when the jump
        // to it asked so (`landing_next`), else at the line's start.
        self.proj.landing = self.proj.landing_next.take();
        // And where in the view: in its middle only when asked so.
        self.proj.centred = self.proj.centred_next.take();
        // The Files view's keyboard rests on the file being read.
        self.proj.tree_cursor = None;
        // Opening a file leaves the overview / stats / docs page for the code, and
        // ends any time-travel session (which would otherwise stay active-but-hidden
        // and keep capturing Esc/←/→ for a file that's no longer shown).
        self.proj.overview.showing = false;
        self.proj.stats.showing = false;
        self.proj.weak.showing = false;
        self.proj.arch.showing = false;
        self.proj.road.showing = false;
        // The large Ask window steps aside to a card for the code it opens
        // (a citation clicked, a file the agent opened): the code is what
        // the reader goes there to see.
        if self.ask_view == AskView::Expanded {
            self.ask_view = AskView::Compact;
        }
        self.proj.glossary.showing = false;
        self.proj.docs.page = None;
        self.proj.plugin_page = None;
        if self.proj.time_travel.take().is_some() {
            self.forget_failure_of(crate::app::state::FailureOf::Summary);
            self.forget_failure_of(crate::app::state::FailureOf::Story);
        }
        // So does a diff, which stands in for its own file's code: it
        // stayed, unseen, and stood over the code again — as it was when
        // Diff was pressed — once the reader came back to its file.
        if self.proj.diff.as_ref().is_some_and(|d| d.abs != abs) {
            self.proj.diff = None;
            self.proj.diff_refresh = None;
        }
        if self
            .proj
            .diff_pending
            .as_ref()
            .is_some_and(|(_, file)| *file != abs)
        {
            self.forget_diff_pending();
        }
        // (A revision still loading goes with the session: its load answers
        // to the session's own request.) A history still loading is given up
        // only if landing, it would undo this jump: in its own pane, to its
        // own file, or as a re-scope of the session just ended
        // (`jump_gives_up_time_start`). A jump to another file in the other
        // pane leaves it be: jumps used to give up every start, whatever its
        // pane, carrying out the open it held back over the history the
        // reader had asked for there.
        //
        // Given up, the start settles what its history was to: its "Loading
        // history…", and the open it superseded (`SupersededOpen`). In this
        // pane the jump is newer, and wins; in the other, nothing newer was
        // asked for, and the history will never land to carry the open out
        // after all — so that is done now, as a start in this pane does
        // (`on_time_travel_start`).
        let pane = self.proj.active;
        let carried = if self.jump_gives_up_time_start(pane, &abs) {
            match self.give_up_time_travel_start() {
                Some(s) if s.pane != pane => self.carry_out_superseded(s),
                _ => Task::none(),
            }
        } else {
            Task::none()
        };
        if push {
            // The visit being left is made where the reader is in it: Back
            // returns to the line jumped from, not to where the file opened.
            self.settle_visit();
        }
        // What this open says of the trail, for when its file is shown in
        // its pane: the stop the reader leaves, and whether the trail itself
        // goes from it (`app::places`).
        self.proj.leaving[pane] = match by_trail {
            Some(stop) => crate::app::places::Leaving {
                stop,
                by_trail: true,
            },
            None => crate::app::places::Leaving {
                stop: self.proj.history.current_loc().cloned(),
                by_trail: false,
            },
        };
        let saved = if push {
            // Remember the symbol at the target so the trail can re-anchor to it
            // after edits shift its line (see `reanchor` in FilesRehashed).
            let label = line.and_then(|l| self.symbol_name_at(&abs, l));
            if let Some(l) = line {
                let around = self.function_around(&abs, l);
                self.note_trail_fn(&abs, l, around);
            }
            self.proj.history.push(
                Loc {
                    path: abs.clone(),
                    line,
                },
                label,
            );
            self.save_history()
        } else {
            Task::none()
        };
        let opened = self.open_file_at(abs.clone(), line, covered);
        // A jump into the step's own file, in its pane, supersedes the load
        // the step started with one of its own: the step waits for that one
        // instead, to record its note. Still bound to its superseded load, it
        // read as the reader having left for another file — the pane showed
        // one until the jump's load landed — and was dropped with its note.
        self.rebind_step_load(pane, &abs);
        Task::batch([saved, opened, carried])
    }

    /// Bind a walkthrough step waiting in `abs`, in `pane`, to the load of
    /// that file the pane now waits for (none: already on screen) — the one
    /// that shows the step's file there, whoever started it.
    fn rebind_step_load(&mut self, pane: usize, abs: &Path) {
        if let Some(anchor) = self.proj.walk.pending_anchor.as_mut()
            && anchor.pane == pane
            && anchor.abs == abs
        {
            anchor.load = self.proj.link.pane_pending[pane];
        }
    }

    /// The load `req` could not read its file, and `said` is what the status
    /// line says of that. When it is the open a time-travel start took over
    /// (`SupersededOpen`), that is kept with the open, unsaid: the history
    /// the reader asked for since is loading, and its "Loading history…"
    /// stays. Said once the open is carried out (`carry_out_superseded`) —
    /// where it asked for the file again, only to be refused again — and
    /// never, if a session starts.
    pub(crate) fn fail_superseded_open(&mut self, req: u64, said: String) {
        if let Some(held) = self
            .proj
            .link
            .superseded_open
            .as_mut()
            .filter(|superseded| superseded.open.req == req)
        {
            held.failed = Some(said);
        }
    }

    /// Cancel the load `pane` waits for, if any: its answer is dropped as it
    /// lands. What it said — "Loading B…" — goes with it, unless the status
    /// line says something else by now, or B is still on its way to the
    /// other pane: left up, it said B was coming, and stayed, as the dropped
    /// answer never replaced it.
    fn cancel_pane_load(&mut self, pane: usize) {
        self.proj.link.pane_pending[pane] = None;
        let Some(open) = self.proj.link.pane_opening[pane].take() else {
            return;
        };
        let link = &self.proj.link;
        let still_coming =
            link.pane_opening
                .iter()
                .zip(&link.pane_pending)
                .any(|(other, pending)| {
                    other
                        .as_ref()
                        .is_some_and(|other| other.abs == open.abs && *pending == Some(other.req))
                });
        if !still_coming && self.status == open.said {
            self.status.clear();
        }
    }

    /// Carry out an open that going into the history of the file on screen
    /// superseded, that history having brought no session (see
    /// `SupersededOpen`) — unless its pane has closed, or waits for another
    /// load, since. One whose load failed while it was held says so, as the
    /// load itself would have, and after what the caller says of the history
    /// — as a load's answer comes after (`EditorMsg::HeldOpenFailed`) — in
    /// place of a second read, refused again.
    pub(crate) fn carry_out_superseded(&mut self, superseded: SupersededOpen) -> Task<Message> {
        let SupersededOpen {
            pane, open, failed, ..
        } = superseded;
        if !(pane == 0 || self.proj.split) || self.proj.link.pane_pending[pane].is_some() {
            return Task::none();
        }
        if let Some(said) = failed {
            let stamp = self.stamp();
            return Task::done(Message::Editor(EditorMsg::HeldOpenFailed { stamp, said }));
        }
        let loading = self.load_into(pane, open.abs.clone(), open.target);
        self.rebind_step_load(pane, &open.abs);
        loading
    }

    /// The reader moved the caret, the selection or the view in `pane`
    /// themselves. A walkthrough step still waiting to settle in the file
    /// that pane shows (`PendingAnchor`) must not move them again once the
    /// file's symbols land: the reader's own move wins, as a jump does
    /// (`open_file`).
    ///
    /// Called from every way the reader moves them — a click or a drag, a
    /// cursor motion, a find jump, Esc, a fold that pulls the caret onto its
    /// header (`fold_in`), a scroll of the pane by wheel, scrollbar or
    /// minimap — and, for the file's history, from going into it and moving
    /// there (time travel). Never from the app's own moves: the jump itself,
    /// a load, a restore — which is why a scroll counts by what the reader
    /// did (`ReaderScrolled`, `MinimapScrolled`), not by the viewport
    /// changing (`Scrolled`).
    pub(crate) fn reader_moved_caret(&mut self, pane: usize) {
        if let Some(v) = self.proj.panes.get(pane).and_then(Option::as_ref) {
            self.proj.walk.reader_moved_in(&v.abs);
        }
    }

    /// [`Self::open_file`] once the trail is recorded: show `abs` at `line`
    /// in the active pane — moving the cursor when it is already there, else
    /// loading it.
    /// Make the current visit where the reader is: the caret's line in the
    /// file it is of ([`crate::history::History::settle`]).
    fn settle_visit(&mut self) {
        let Some(v) = self.active_viewer() else {
            return;
        };
        // (Of a page, which has no caret, the line it is read at.)
        let caret = v.caret.map(|(l0, _)| l0 + 1);
        let Some(line) = v.page_line().or(caret) else {
            return;
        };
        let Some(here) = self.proj.history.current_loc() else {
            return;
        };
        if here.path != v.abs {
            return;
        }
        // The function a line is in: the same one, the visit moves with the
        // reader; another, the place left is a stop of its own. (Not the
        // symbol named on that very line: a body line has none.)
        let enclosing = |line1: usize| {
            v.symbols
                .iter()
                .filter(|s| outline::is_callable(&s.kind))
                .filter(|s| s.line <= line1 && line1 <= s.end_line)
                .min_by_key(|s| s.end_line.saturating_sub(s.line))
                .map(|s| (s.line, s.name.clone()))
        };
        // A caret still where the visit put it has not moved: a file opened
        // at its top has it on line 1, and made a visit to line 1 Back
        // stopped at, the screen as it was. The stop's function is noted
        // all the same: a jump to a body line lands before the file has
        // loaded, so this is the first time it is known, and the trail would
        // say "lib.rs:4" once the file is closed.
        if here.line.unwrap_or(1) == line {
            // (An outline not in yet says nothing either way.)
            if let Some(at) = here.line.filter(|_| !v.symbols.is_empty()) {
                let around = enclosing(at).map(|(_, name)| name);
                let abs = v.abs.clone();
                self.note_trail_fn(&abs, at, around);
            }
            return;
        }
        let moves = here.line.is_none_or(|at| enclosing(at) == enclosing(line));
        let abs = v.abs.clone();
        // The function the stop is in, kept with it while it is known.
        let around = enclosing(line).map(|(_, name)| name);
        let label = self.symbol_name_at(&abs, line);
        self.note_trail_fn(&abs, line, around);
        self.proj.history.settle(line, label, moves);
    }

    /// How many lines the code view shows from a file's top — what Back,
    /// Forward and the trail take to be a file's first screen. Not measured
    /// yet: none.
    pub(crate) fn first_rows(&self) -> usize {
        let lh = self.line_height();
        self.active_viewer()
            .filter(|v| v.viewport_measured && lh > 0.0)
            .map_or(0, |v| (v.viewport_h / lh) as usize)
    }

    fn open_file_at(&mut self, abs: PathBuf, line: Option<usize>, covered: bool) -> Task<Message> {
        // A jump lands the reader in the code view.
        self.code_focused = true;
        let landing = self.proj.landing.clone();
        let centred = self.proj.centred;
        let heading = self.proj.heading_next.take();
        let pane = self.proj.active;
        let line_height = self.line_height();
        // Same file already in the active pane: move the cursor and scroll.
        if let Some(v) = self.active_viewer_mut()
            && v.abs == abs
        {
            // Cancel any load still in flight for this pane (A → B → A: B's
            // reply would otherwise land and replace the A the user is
            // looking at). The token is what makes it a no-op on arrival.
            self.cancel_pane_load(pane);
            // Back from under a page that covered it, with no place asked
            // for: where it was. The panes are scrolled back there as the
            // page goes (`sync_panes_uncovered`); it was sent to its top.
            let named = heading.as_ref().is_some_and(|(file, _)| *file == abs);
            if covered && line.is_none() && !named && landing.is_none() && centred.is_none() {
                return self.follow_caret(Task::none());
            }
            let Some(v) = self.active_viewer_mut() else {
                return Task::none();
            };
            if let Some(line) = line {
                v.make_way_for_line(line.saturating_sub(1));
            }
            if v.shows_data().is_some() {
                let opened = match line {
                    Some(_) => self.data_opened(pane, line),
                    None => Task::none(),
                };
                return self.follow_caret(opened);
            }
            v.target_line = line;
            v.page_to(line);
            if let Some(l) = line {
                let l0 = l.saturating_sub(1);
                v.reveal(l0); // expand any fold hiding the jump target
                let col = landing_col(&landing, v, l0);
                v.caret = Some((l0, col));
            }
            // Notebook cells have variable height, so their goto scrolls to an
            // estimated cell offset (the target ring points precisely).
            let y = match (v.shows_cells(), line) {
                (Some(doc), Some(l)) => {
                    Self::estimate_notebook_offset(doc, &v.nb_expanded, l, line_height)
                }
                _ if centred.is_some() => {
                    v.scroll_offset_centring(line, centred.unwrap_or(0), line_height)
                }
                _ => v.scroll_offset_for(line, line_height),
            };
            v.scroll_y = y;
            if let Some((_, name)) = heading.filter(|(file, _)| *file == abs) {
                v.page_to_name(&name);
            }
            let x = self.across_to_caret(pane);
            let scroll = self.scroll_to_line(pane, AbsoluteOffset { x, y }, line);
            return self.follow_caret(scroll);
        }
        self.proj.heading_next = heading;
        self.load_for_open(pane, abs, line)
    }

    /// Load `abs` into `pane`, to show it at `line`: the pane's one pending
    /// open from now on, superseding any earlier one. For a load that no
    /// open of the reader's starts — an open held back and carried out, a
    /// file read again, a run's document: the trail did not ask for it,
    /// whatever the last open in this pane said of the trail
    /// (`app::places`).
    pub(crate) fn load_into(
        &mut self,
        pane: usize,
        abs: PathBuf,
        line: Option<usize>,
    ) -> Task<Message> {
        if let Some(open) = self.proj.leaving.get_mut(pane) {
            *open = crate::app::places::Leaving {
                stop: self.proj.history.current_loc().cloned(),
                by_trail: false,
            };
        }
        self.load_for_open(pane, abs, line)
    }

    /// [`Self::load_into`] for the open that `open_file` has just told the
    /// pane of.
    fn load_for_open(&mut self, pane: usize, abs: PathBuf, line: Option<usize>) -> Task<Message> {
        let rel = self.rel_of(&abs);
        // A go-to-def target outside the project (a dependency or stdlib source
        // the LSP resolved) would be refused by the server, whose ReadFile
        // enforces the project boundary. For a LOCAL server, read it directly,
        // read-only — the client already resolved it via the LSP, so reading a
        // dep's source is safe and is core to a code reader. Keep routing
        // through the server for a REMOTE connection, where the boundary is a
        // real security guard and the file lives on the remote host anyway.
        let external_local = self
            .proj
            .project
            .as_ref()
            .is_some_and(|p| !abs.starts_with(&p.root))
            && !self.connection.is_remote();
        // Preferred: fetch the file from clew-server — it reads, highlights, and
        // extracts symbols/docs/inactive server-side. The reply arrives as
        // Event::FileContent and lands via `apply_file_content`.
        if !external_local && self.server.is_up() {
            let request = clew_protocol::Request::ReadFile {
                rel: rel.clone(),
                target: self.target_spec(),
            };
            if let Some(id) = self.send_to_server(request) {
                self.proj
                    .link
                    .pending_reads
                    .insert(id, ReadKind::Open { pane, target: line });
                // This is now the one load the pane is waiting for; any
                // earlier in-flight load for it is superseded.
                self.proj.link.pane_pending[pane] = Some(id);
                self.status = tr!("Loading {file}…", file = rel);
                self.proj.link.pane_opening[pane] = Some(PaneOpen {
                    req: id,
                    abs,
                    target: line,
                    said: self.status.clone(),
                });
                return Task::none();
            }
        }
        // Remote project with the transport down: fail closed. The path names
        // a file on the remote host; a local file at the same absolute path
        // is a different machine's data, so reading it here would silently
        // show (and index) the wrong project.
        if self.connection.is_remote() {
            self.proj.link.pane_pending[pane] = None;
            self.status = tr!(
                "Can't open {file} because you're disconnected from the remote host",
                file = rel
            );
            return Task::none();
        }
        // Fallback: server not up — read + highlight locally. The token comes
        // from the same id space as server reads, so the pane guard is uniform.
        let req = self
            .next_req_id
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.proj.link.pane_pending[pane] = Some(req);
        self.status = tr!("Loading {file}…", file = rel);
        self.proj.link.pane_opening[pane] = Some(PaneOpen {
            req,
            abs: abs.clone(),
            target: line,
            said: self.status.clone(),
        });
        let stamp = self.stamp();
        // A file of the project is read only if it really is one (see
        // `load_file`); one outside it by its path is a dependency's source.
        let confine = self
            .proj
            .project
            .as_ref()
            .filter(|_| !external_local)
            .map(|p| p.root.clone());
        Task::perform(
            load_file(pane, abs, line, confine),
            move |(pane, abs, target, result)| {
                Message::Editor(EditorMsg::FileLoaded {
                    stamp: stamp.clone(),
                    req,
                    pane,
                    abs,
                    target,
                    result,
                })
            },
        )
    }

    /// Whether `abs` is a file of this machine's project that is no longer
    /// there ([`crate::app::model::gone`]).
    pub(crate) fn is_gone(&self, abs: &Path) -> bool {
        !self.connection.is_remote()
            && self
                .proj
                .project
                .as_ref()
                .is_some_and(|p| crate::app::model::gone(&p.root, abs))
    }

    /// `abs`, a file of this machine's, found no longer there: said so, and
    /// marked for the reading trail to leave out.
    pub(crate) fn say_gone(&mut self, abs: &Path) {
        self.status = tr!("{file} is no longer there", file = self.rel_of(abs));
        self.proj.gone_files.insert(abs.to_path_buf());
    }

    /// `abs` is read again after it was gone ([`Self::say_gone`]): in the
    /// trail again, and no longer said to be gone.
    pub(crate) fn back_again(&mut self, abs: &Path) {
        if self.proj.gone_files.remove(abs)
            && self.status == tr!("{file} is no longer there", file = self.rel_of(abs))
        {
            self.status.clear();
        }
    }

    /// The open of `abs` into `pane` failed, the file gone: said so, and
    /// the trail put back on the visit the pane still shows — whichever way
    /// it had stepped (a jump or Forward onto it, Back or a click in the
    /// trail), not on as though the file had been read, nor a visit further
    /// back than the one on screen.
    pub(crate) fn gone_on_load(&mut self, pane: usize, abs: &Path) -> Task<Message> {
        self.say_gone(abs);
        if self
            .proj
            .history
            .current_loc()
            .is_none_or(|l| l.path != abs)
        {
            return Task::none();
        }
        let shown = self
            .proj
            .panes
            .get(pane)
            .and_then(|v| v.as_ref())
            .map(|v| v.abs.clone());
        let mut back = self.proj.history.clone();
        let mut forward = self.proj.history.clone();
        let to = match shown {
            Some(shown) if back.back().is_some_and(|l| l.path == shown) => Some(back),
            Some(shown) if forward.forward().is_some_and(|l| l.path == shown) => Some(forward),
            // Nothing on screen to go back to: the visit before it.
            _ => {
                let mut before = self.proj.history.clone();
                before.back().map(|_| before)
            }
        };
        match to {
            Some(history) => {
                self.proj.history = history;
                self.save_history()
            }
            None => Task::none(),
        }
    }

    pub(crate) fn on_file_loaded(
        &mut self,
        req: u64,
        pane: usize,
        abs: PathBuf,
        target: Option<usize>,
        result: Result<crate::app::media::Loaded, String>,
    ) -> Task<Message> {
        // Only the load the pane is still waiting for may land: a slower
        // earlier open must not overwrite a faster later one, and a load
        // issued before a project switch must not resurrect into it.
        if self.proj.link.pane_pending.get(pane).copied().flatten() != Some(req) {
            if let Err(e) = &result {
                let said = if self.is_gone(&abs) {
                    self.proj.gone_files.insert(abs.clone());
                    tr!("{file} is no longer there", file = self.rel_of(&abs))
                } else {
                    format!("{}: {e}", self.rel_of(&abs))
                };
                self.fail_superseded_open(req, said);
            }
            return Task::none();
        }
        self.proj.link.pane_pending[pane] = None;
        let rel = self.rel_of(&abs);
        let content = match result {
            Err(e) => {
                // A file of this machine's no longer there is said so, and
                // left out of the trail: "empty.py: cannot resolve path: No
                // such file or directory (os error 2)" stood for it.
                let saved = if self.is_gone(&abs) {
                    self.gone_on_load(pane, &abs)
                } else {
                    self.status = format!("{rel}: {e}");
                    Task::none()
                };
                self.forget_history_open(&abs);
                return saved;
            }
            // No text: a picture, a PDF, or a file with no preview.
            Ok(crate::app::media::Loaded::Data { size, body }) => {
                return self.apply_file_data(pane, abs, size, body);
            }
            Ok(crate::app::media::Loaded::Text(content)) => content,
        };
        // Back again (restored, or made anew): in the trail again.
        self.proj.gone_files.remove(&abs);

        let lang_key = highlight::detect(&abs);
        let source = Arc::new(content);
        let lines = highlight::plain_lines(&source);
        let line_height = self.line_height();
        let old_viewport = self.proj.panes[pane]
            .as_ref()
            .map(|v| (v.viewport_h, v.viewport_measured, v.bounds_h));
        let mut v = Viewer::new(abs.clone(), rel, lang_key, source.clone(), lines);
        self.read_data(&mut v);
        self.take_page_form(&mut v);
        // The view's measured height too: without it, a jump that opened
        // a file fell back to "the last line at the top", and a short
        // file's start was scrolled away again.
        if let Some((h, measured, bounds)) = old_viewport {
            v.viewport_h = h;
            v.viewport_measured = measured;
            v.bounds_h = bounds;
        }
        v.target_line = target;
        // Put the block cursor on the jump target (or the top of the file).
        let l0 = target.map(|t| t.saturating_sub(1)).unwrap_or(0);
        v.caret = Some((l0, landing_col(&self.proj.landing, &v, l0)));
        let y = match self.proj.centred {
            Some(end) => v.scroll_offset_centring(target, end, line_height),
            None => v.scroll_offset_for(target, line_height),
        };
        v.scroll_y = y;
        // Just the path here; the right status segment already reports line
        // count — unless the language's highlighting is broken, which reads
        // as uncolored text and is said instead.
        self.status = open_status(&v.rel, lang_key);
        self.keep_place_for(pane, &abs);
        self.proj.panes[pane] = Some(v);
        // The peek open over the file it replaces is of that file's symbol
        // (and an answer still on its way for it is too), as on every other
        // way a pane is replaced.
        self.invalidate_hover();
        self.forget_gutter_tip(Some(pane));
        // Seed the content hash so the watcher can tell real edits from noise
        // — for a file of the project: one outside it (a dependency, the
        // standard library, gone to by a definition) is in no index, and
        // seeding it moved the registry on, every view built from it read
        // stale and was built again for nothing.
        let in_project = self
            .proj
            .project
            .as_ref()
            .is_some_and(|p| abs.starts_with(&p.root));
        if in_project {
            self.proj
                .registry
                .set(abs.clone(), incremental::content_hash(source.as_bytes()));
        }

        let scroll = self.opened_at(pane, target, y);
        // Start (or reuse) a language server for this file and open the doc.
        let lsp_task = match lang_key {
            Some(lang) => self.ensure_lsp(clew_core::lsp::registry::slot_language(lang)),
            None => Task::none(),
        };
        // What the tour's step waits to show of this file, if it does.
        let tour = self.tour_file_loaded(&abs);
        // What the History view waits for this file to open for.
        let after = self.after_history_open(&abs);
        // A SQL file's names peek and go to their definitions from the
        // project's schema: read it now, if it is not.
        let schema = match crate::app::schemainfo::is_schema_file(lang_key, &abs) {
            true => self.ensure_maps(),
            false => Task::none(),
        };
        let content = self.content_tasks(abs, source, lang_key);
        // Symbols arrive later via `Highlighted`; follow_caret there resolves the
        // enclosing function. Here it shows the file until then.
        self.follow_caret(Task::batch([
            scroll, lsp_task, content, tour, after, schema,
        ]))
    }

    /// `pane`'s file, just opened at line `target`, scrolled there: its code
    /// to `y` — or, shown as data, by its rows.
    pub(crate) fn opened_at(
        &mut self,
        pane: usize,
        target: Option<usize>,
        y: f32,
    ) -> Task<Message> {
        // Not known yet what it is: once it is read.
        if self.proj.panes[pane]
            .as_ref()
            .is_some_and(Viewer::awaits_data)
        {
            return self.read_data_apart();
        }
        let heading = self.proj.heading_next.take();
        // Left for another file and back, with no place asked for: where it
        // was read (`app::places`).
        let shown = self.proj.panes[pane].as_ref().map(|v| v.abs.clone());
        let named = heading
            .as_ref()
            .is_some_and(|(file, _)| Some(file) == shown.as_ref());
        if self.back_where_left(pane, target, named) {
            let (x, y) = self.proj.panes[pane]
                .as_ref()
                .map_or((0.0, 0.0), |v| (v.scroll_x, v.scroll_y));
            return operation::scroll_to(ui::code_scroll_id(pane), AbsoluteOffset { x, y });
        }
        if let Some(v) = self.proj.panes[pane].as_mut() {
            if let Some(line) = target {
                v.make_way_for_line(line.saturating_sub(1));
            }
            v.page_to(target);
            if let Some((_, name)) = heading.filter(|(file, _)| *file == v.abs) {
                v.page_to_name(&name);
            }
        }
        let data = self.proj.panes[pane].as_ref().and_then(Viewer::shows_data);
        if data.is_some() {
            return self.data_opened(pane, target);
        }
        let x = match target {
            Some(_) => self.across_to_caret(pane),
            None => 0.0,
        };
        operation::scroll_to(ui::code_scroll_id(pane), AbsoluteOffset { x, y })
    }

    /// How far across `pane`'s code is scrolled for its caret to be in view:
    /// not at all where the line's start shows it too, as it is where it does
    /// already, else with the caret a third of the way across. A paragraph of
    /// a document is often one line, hundreds of characters long: what was
    /// jumped to in it, or stepped to, stood out of sight.
    pub(crate) fn across_to_caret(&mut self, pane: usize) -> f32 {
        let x = self.across(pane).unwrap_or(0.0);
        if let Some(v) = self.proj.panes[pane].as_mut() {
            v.scroll_x = x;
        }
        x
    }

    fn across(&self, pane: usize) -> Option<f32> {
        use unicode_width::UnicodeWidthChar;
        /// How much of what begins at the caret is in view with it.
        const WITH: usize = 12;
        let v = self.proj.panes[pane].as_ref().filter(|v| v.shows_lines())?;
        let (line, col) = v.caret?;
        let narrow = self.code_column();
        // (As short as most lines are, it is in view: not measured.)
        let code = ui::code_rect(self, pane)?;
        let mut x = 0.0;
        let mut at = 0;
        for c in v.source_line(line)?.chars() {
            if at >= col {
                break;
            }
            let wide = c.width() == Some(2);
            at += if c == '\t' { 4 } else { 1 };
            x = match wide {
                true => x + self.font_size,
                false => x + if c == '\t' { 4.0 } else { 1.0 } * narrow,
            };
        }
        let room = crate::editor::codeview::code_room;
        let room = room(code.width, narrow, self.font_size, self.show_minimap).max(narrow);
        let with = (WITH as f32 * narrow).min(room / 2.0);
        let seen = |from: f32| x >= from && x + with <= from + room;
        Some(match () {
            _ if seen(0.0) => 0.0,
            _ if seen(v.scroll_x) => v.scroll_x,
            _ => (x - room / 3.0).max(0.0),
        })
    }

    /// Off-thread re-highlight + git-info tasks for a file's current source,
    /// shared by initial load and live refresh. Both deliver `Highlighted` /
    /// `GitInfoLoaded` keyed by `abs`, so they route to whatever pane shows it.
    pub(crate) fn content_tasks(
        &mut self,
        abs: PathBuf,
        source: Arc<String>,
        lang_key: Option<&'static str>,
    ) -> Task<Message> {
        let hl_abs = abs.clone();
        let inactive_abs = abs.clone();
        let hl_source = source.clone();
        let target = self.proj.reading_target.clone();
        let hl_target = Arc::new(target.clone());
        let facts = self.proj.build_facts.clone();
        let hl_facts = facts.clone();
        let root = self.proj.project.as_ref().map(|p| p.root.clone());
        // Stamped from the bytes being highlighted, so a result that arrives
        // after a newer pass can be recognized as stale and dropped.
        let hl_hash = incremental::content_hash(source.as_bytes());
        let stamp = self.stamp();
        let hl_stamp = stamp.clone();
        let highlight_task = Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let lines = highlight::highlight_lines(&hl_source, lang_key);
                    // The outline, and the author's doc comments for it, from
                    // one parse.
                    let (symbols, docs) = lang_key
                        .map(|key| docs::outline_and_peek(&hl_source, key))
                        .unwrap_or_default();
                    // The lines the build leaves out for the reading target
                    // (dimmed).
                    let inactive = lang_key
                        .map(|key| {
                            crate::app::languages::inactive_of(
                                &hl_source,
                                key,
                                &inactive_abs,
                                root.as_deref(),
                                &target,
                                &facts,
                            )
                        })
                        .unwrap_or_default();
                    (lines, symbols, docs, inactive)
                })
                .await
                .unwrap_or_default()
            },
            move |(lines, symbols, docs, inactive)| {
                Message::Editor(EditorMsg::Highlighted {
                    stamp: hl_stamp.clone(),
                    abs: hl_abs.clone(),
                    src_hash: hl_hash,
                    lines,
                    symbols,
                    docs,
                    inactive,
                    target: hl_target.clone(),
                    facts: hl_facts.clone(),
                })
            },
        );

        // The project's git, for a file of it: asked about a file outside it
        // (a dependency gone to by a definition), git refuses — "outside
        // repository" — and that refusal took the status line at every such
        // jump.
        let git_task = self.local_git_info(abs, stamp);
        Task::batch([highlight_task, git_task])
    }

    /// The blame and change status of `abs`, a file of the project, read
    /// here (the local path's `GitInfo`); none for a file outside it.
    fn local_git_info(&mut self, abs: PathBuf, stamp: Stamp) -> Task<Message> {
        match self
            .proj
            .project
            .as_ref()
            .map(|p| p.root.clone())
            .filter(|root| abs.starts_with(root))
        {
            Some(root) => {
                // This pass is now the newest blame request for the file (see
                // `request_git_info`): only its answer may paint the gutter.
                let req = self.mint_request_id();
                self.proj.git_latest.insert(abs.clone(), req);
                let file = abs.clone();
                Task::perform(
                    async move {
                        // `try_info`, not `info`: a git that could not answer
                        // is reported (`on_git_info_loaded`), not painted as an
                        // empty gutter that reads as "untracked".
                        tokio::task::spawn_blocking(move || {
                            git::try_info(&root, &file)
                                .map(|info| info.map(Arc::new))
                                .map_err(|e| e.to_string())
                        })
                        .await
                        .unwrap_or_else(|e| Err(tr!("the git task failed: {error}", error = e)))
                    },
                    move |info| {
                        Message::Editor(EditorMsg::GitInfoLoaded {
                            stamp: stamp.clone(),
                            abs: abs.clone(),
                            req,
                            info,
                        })
                    },
                )
            }
            None => Task::none(),
        }
    }

    /// The blame and change status of every file open, read again: the
    /// project's history moved (`App::repo_moved`), and what the gutter
    /// showed was of the commit before. Through the server when it is up,
    /// as a file's content came; here otherwise.
    pub(crate) fn refresh_git_of_open_files(&mut self) -> Task<Message> {
        let mut open: Vec<(PathBuf, String)> = self
            .proj
            .panes
            .iter()
            .flatten()
            .map(|v| (v.abs.clone(), v.rel.clone()))
            .collect();
        open.sort();
        open.dedup();
        let mut tasks = Vec::new();
        for (abs, rel) in open {
            if self.server.is_up() {
                self.request_git_info(rel, abs);
            } else {
                let stamp = self.stamp();
                tasks.push(self.local_git_info(abs, stamp));
            }
        }
        Task::batch(tasks)
    }

    pub(crate) fn on_open_rel(&mut self, rel: String, line: Option<usize>) -> Task<Message> {
        let Some(project) = &self.proj.project else {
            return Task::none();
        };
        // Defence in depth, not a live escape from repository content: every
        // caller today passes a rel that is already safe — the sidebar builds
        // its rels by walking the scanned tree, and bookmarks, notes and trail
        // history each `safe_rel`-filter their entries at load. What this
        // guards is the one source that is neither scan-built nor load-filtered
        // on the way in: on a REMOTE project the tree and the Docs index arrive
        // over the wire, so an absolute rel from a hostile or wrong server
        // would reach `join`, which DISCARDS the root for an absolute argument.
        // Purely lexical, so it is identical for local and remote and never
        // probes this machine's disk at a remote path.
        if !clew_core::statefile::safe_rel(&rel) {
            self.status = tr!("Blocked a path outside the project: {file}", file = rel);
            return Task::none();
        }
        let abs = project.root.join(&rel);
        // Cmd+click a file shows its explanation instead of opening it.
        if self.modifiers.command() {
            self.show_right_panel = true;
            return self.show_explanation(explain::Node::File(abs));
        }
        self.open_file(abs, line, true)
    }

    #[allow(clippy::too_many_arguments)] // one highlight pass's whole result
    pub(crate) fn on_highlighted(
        &mut self,
        abs: PathBuf,
        src_hash: incremental::Version,
        lines: Vec<HlLine>,
        symbols: Vec<Symbol>,
        docs: HashMap<usize, String>,
        inactive: HashSet<usize>,
        target: Arc<inactive::Target>,
        facts: Arc<clew_protocol::BuildFacts>,
    ) -> Task<Message> {
        let lines = Arc::new(lines);
        // Lines, symbols and docs follow from the bytes alone, so the hash
        // below vouches for them. `inactive` does not: it also depends on the
        // reading target, and accepting a pass that ran against the PREVIOUS
        // target put the old dimming back over unchanged source. When the
        // target has moved on, keep what the pane already has —
        // `on_target_selected` recomputed it for every open pane at the moment
        // of the change, so it is current by construction.
        let dimming_is_current =
            *target == self.proj.reading_target && Arc::ptr_eq(&facts, &self.proj.build_facts);
        for slot in &mut self.proj.panes {
            // Applied only to a pane still showing the exact bytes this pass
            // ran over. Two passes for one file can be in flight and finish
            // in either order, and the old test — same path, same line COUNT
            // — happily accepted a stale pass whenever an edit left the line
            // count alone. The view then showed the previous highlighting,
            // symbols and doc comments over source the rest of the app (LSP,
            // index, search) already treated as current.
            if let Some(v) = slot
                && v.abs == abs
                && incremental::content_hash(v.source.as_bytes()) == src_hash
            {
                v.set_lines(lines.clone());
                v.symbols = symbols.clone();
                v.docs = docs.clone();
                if dimming_is_current {
                    v.set_inactive_lines(inactive.clone());
                }
                v.highlighted = true;
            }
        }
        // Symbols just landed — resolve the function under the caret.
        self.follow_caret(Task::none())
    }

    /// Build the viewer from a clew-server `FileContent` reply — the server-side
    /// equivalent of `on_file_loaded` + `Highlighted` in one step (content
    /// arrives already highlighted, so there is no plain phase or flash).
    #[allow(clippy::too_many_arguments)] // mirrors the FileContent event's fields
    pub(crate) fn apply_file_content(
        &mut self,
        pane: usize,
        target: Option<usize>,
        rel: String,
        source: String,
        lines: Vec<HlLine>,
        symbols: Vec<Symbol>,
        docs: Vec<(usize, String)>,
        inactive: Vec<usize>,
    ) -> Task<Message> {
        let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone()) else {
            return Task::none();
        };
        // Opening a file leaves the doc page (and the overview/stats homes).
        self.proj.docs.page = None;
        let abs = root.join(&rel);
        // Back again (restored, or made anew): in the trail again.
        self.proj.gone_files.remove(&abs);
        let git_rel = rel.clone();
        let lang_key = highlight::detect(&abs);
        let source = Arc::new(source);
        let line_height = self.line_height();
        let old_viewport = self
            .proj
            .panes
            .get(pane)
            .and_then(|s| s.as_ref())
            .map(|v| (v.viewport_h, v.viewport_measured, v.bounds_h));

        let mut v = Viewer::new(abs.clone(), rel, lang_key, source.clone(), lines);
        self.read_data(&mut v);
        v.symbols = symbols;
        v.docs = docs.into_iter().collect();
        // As in `apply_file_refresh`: the reading target is the client's, and
        // this pane did not exist when `on_target_selected` last refreshed the
        // open ones, so it has no later chance to be corrected.
        let dimmed = match lang_key {
            Some(lang) => self.inactive_for(&source, lang, &abs),
            None => inactive.into_iter().collect(),
        };
        v.set_inactive_lines(dimmed);
        v.highlighted = true;
        self.take_page_form(&mut v);
        // The view's measured height too: without it, a jump that opened
        // a file fell back to "the last line at the top", and a short
        // file's start was scrolled away again.
        if let Some((h, measured, bounds)) = old_viewport {
            v.viewport_h = h;
            v.viewport_measured = measured;
            v.bounds_h = bounds;
        }
        v.target_line = target;
        let l0 = target.map(|t| t.saturating_sub(1)).unwrap_or(0);
        v.caret = Some((l0, landing_col(&self.proj.landing, &v, l0)));
        let y = match self.proj.centred {
            Some(end) => v.scroll_offset_centring(target, end, line_height),
            None => v.scroll_offset_for(target, line_height),
        };
        v.scroll_y = y;
        self.status = open_status(&v.rel, lang_key);
        // The pane's document is being replaced: any hover in flight is
        // about the file that was there.
        self.invalidate_hover();
        self.forget_gutter_tip(Some(pane));
        self.keep_place_for(pane, &abs);
        self.proj.panes[pane] = Some(v);
        // Seed the content hash so the watcher can tell real edits from noise.
        // Local projects only: a remote project's versions come from the index
        // publications, which are the one writer that sees EVERY file (see
        // `ProjectSymbols`). Hashing bytes in here as well would count a single
        // remote edit twice — once when the publication lands, once when this
        // re-read does — and make merely opening an untouched file look like a
        // change, rebuilding Stats and the project call graph for nothing.
        if self.local_project_state() {
            self.proj
                .registry
                .set(abs.clone(), incremental::content_hash(source.as_bytes()));
        }

        let scroll = self.opened_at(pane, target, y);
        let lsp_task = match lang_key {
            Some(lang) => self.ensure_lsp(clew_core::lsp::registry::slot_language(lang)),
            None => Task::none(),
        };
        self.request_git_info(git_rel, abs.clone());
        // What the History view waits for this file to open for.
        let after = self.after_history_open(&abs);
        // A SQL file's names peek from the project's schema: read it now.
        let schema = match crate::app::schemainfo::is_schema_file(lang_key, &abs) {
            true => self.ensure_maps(),
            false => Task::none(),
        };
        self.follow_caret(Task::batch([scroll, lsp_task, after, schema]))
    }

    /// Rough pixel height of one rendered notebook cell, for scroll estimation.
    /// (Cells have variable height; goto scrolls near the cell and the target
    /// ring points precisely.)
    fn estimate_nb_cell_height(cell: &NbCell, expanded: bool, line_height: f32) -> f32 {
        let body = match cell.kind.as_str() {
            "code" => cell.lines.len().max(1) as f32 * (line_height + 1.0) + 34.0,
            _ => cell.source.lines().count().max(1) as f32 * 22.0 + 16.0,
        };
        let outputs = if cell.outputs.is_empty() {
            0.0
        } else if expanded {
            cell.outputs
                .iter()
                .map(|o| match o {
                    NbOutput::Text { spans, .. } => {
                        let lines: usize = spans
                            .iter()
                            .map(|(t, _)| t.matches('\n').count())
                            .sum::<usize>()
                            + 1;
                        lines.min(1_000) as f32 * 17.0 + 12.0
                    }
                    NbOutput::Image(..) | NbOutput::Svg(_) => 332.0,
                    NbOutput::Placeholder(_) => 24.0,
                })
                .sum::<f32>()
                + 26.0
        } else {
            26.0
        };
        body + outputs + 14.0
    }

    /// Scroll `pane` to `offset`, which is where `line` (from 1) of it is —
    /// or, of a notebook's cells, a guess: how tall each is, is known only
    /// where they are drawn. So there on to the cell.
    fn scroll_to_line(
        &self,
        pane: usize,
        offset: AbsoluteOffset,
        line: Option<usize>,
    ) -> Task<Message> {
        let scrolled = operation::scroll_to(ui::code_scroll_id(pane), offset);
        let cells = self.proj.panes[pane].as_ref().and_then(|v| v.shows_cells());
        match cells.zip(line) {
            Some((doc, line)) => {
                let cell = doc.cell_at(line);
                scrolled.chain(ui::scroll_page_to(
                    ui::code_scroll_id(pane),
                    cell,
                    -ui::OVER,
                ))
            }
            None => scrolled,
        }
    }

    /// Estimated scroll offset that brings the cell containing projection
    /// `line` near the top of the notebook view.
    pub(crate) fn estimate_notebook_offset(
        doc: &NotebookDoc,
        expanded: &std::collections::HashSet<usize>,
        line: usize,
        line_height: f32,
    ) -> f32 {
        let target = doc.cell_at(line);
        let y: f32 = doc
            .cells
            .iter()
            .enumerate()
            .take(target)
            .map(|(i, c)| Self::estimate_nb_cell_height(c, expanded.contains(&i), line_height))
            .sum();
        (y - 40.0).max(0.0)
    }

    /// Apply a `NotebookContent` reply: build the render-ready cell doc (markdown
    /// through the richmd pipeline, outputs into image/svg handles) and mount a
    /// viewer whose text is the script projection — so search hits, the outline,
    /// and goto all speak projection lines.
    ///
    /// `panes` is every pane the doc must be mounted into: an open names one, a
    /// refresh names all the panes showing the file (a split shows the same
    /// notebook twice). The cells are parsed once and shared; only the
    /// scroll/expanded state kept across a refresh is per pane.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn apply_notebook_content(
        &mut self,
        panes: &[usize],
        target: Option<usize>,
        rel: String,
        language: String,
        cells: Vec<clew_protocol::NotebookCell>,
        symbols: Vec<Symbol>,
        projection: String,
        // refresh = a watcher-triggered reload of the open notebook: keep
        // scroll and expanded outputs, and skip the open-time side effects
        // (status, leaving the Docs page).
        refresh: bool,
    ) -> Task<Message> {
        let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone()) else {
            return Task::none();
        };
        if !refresh {
            self.proj.docs.page = None;
        }
        let abs = root.join(&rel);
        // Back again (restored, or made anew): in the trail again.
        self.proj.gone_files.remove(&abs);
        // Prepare markdown cells first (this may spawn math/mermaid renders).
        let mut tasks: Vec<Task<Message>> = Vec::new();
        let mut prepared: Vec<NbCell> = Vec::new();
        for c in cells {
            let (segs, lines) = match c.kind.as_str() {
                "code" => (Vec::new(), c.lines),
                _ => {
                    let (segs, task) = self.prepare_segments(&c.source);
                    tasks.push(task);
                    (segs, Vec::new())
                }
            };
            let outputs = c
                .outputs
                .into_iter()
                .map(|o| match o {
                    clew_protocol::NotebookOutput::Text { spans, stderr } => {
                        NbOutput::Text { spans, stderr }
                    }
                    clew_protocol::NotebookOutput::Image { data } => {
                        // Its size from its first bytes, up front: the
                        // renderer reads a picture in the background.
                        let size = imagesize::blob_size(&data)
                            .ok()
                            .filter(|size| size.width > 0 && size.height > 0)
                            .map(|size| iced::Size::new(size.width as f32, size.height as f32));
                        NbOutput::Image(iced::widget::image::Handle::from_bytes(data), size)
                    }
                    clew_protocol::NotebookOutput::Svg(svg) => {
                        NbOutput::Svg(iced::widget::svg::Handle::from_memory(svg.into_bytes()))
                    }
                    clew_protocol::NotebookOutput::Placeholder(label) => {
                        NbOutput::Placeholder(label)
                    }
                })
                .collect();
            prepared.push(NbCell {
                kind: c.kind,
                source: c.source,
                segs,
                lines,
                proj_line: c.proj_line,
                outputs,
                execution_count: c.execution_count,
            });
        }
        // Single-threaded UI state; Arc only for cheap clones into iced
        // widgets (the prepared markdown items are not Sync).
        #[allow(clippy::arc_with_non_send_sync)]
        let doc = std::sync::Arc::new(NotebookDoc {
            language,
            cells: prepared,
        });

        let source = Arc::new(projection);
        // Its code's language, as its script is read: highlighted as that
        // language in the script view, and by its language server.
        let script_lang = highlight::static_key(&doc.language);
        let lines = highlight::highlight_lines(&source, script_lang);
        if !refresh {
            self.status.clear();
        }
        // The pane's document is being replaced: any hover in flight is
        // about the file that was there.
        self.invalidate_hover();
        for &pane in panes {
            self.forget_gutter_tip(Some(pane));
        }
        for &pane in panes {
            // Each pane keeps ITS own scroll and expanded outputs across a
            // refresh; the two halves of a split are read at different places.
            let Some(slot) = self.proj.panes.get(pane) else {
                continue;
            };
            let old = slot.as_ref().map(|v| {
                (
                    v.viewport_h,
                    v.viewport_measured,
                    v.scroll_y,
                    v.nb_expanded.clone(),
                    // Read as its script: kept for the same notebook only.
                    v.show_source && v.abs == abs,
                )
            });
            let mut v = Viewer::new(
                abs.clone(),
                rel.clone(),
                None,
                source.clone(),
                lines.clone(),
            );
            v.symbols = symbols.clone();
            v.highlighted = true;
            v.notebook = Some(doc.clone());
            v.script_lang = script_lang;
            if let Some((h, measured, old_scroll, old_expanded, as_script)) = old {
                v.viewport_h = h;
                v.viewport_measured = measured;
                if refresh {
                    v.nb_expanded = old_expanded;
                    v.scroll_y = old_scroll;
                    v.show_source = as_script;
                }
            }
            v.target_line = target;
            if let Some(line) = target.filter(|_| !refresh) {
                v.caret = Some((line.saturating_sub(1), 0));
                v.page.at_caret = true;
            }
            // The cell view has variable-height cells, so a goto scrolls to an
            // estimate of the target cell's offset, and from there to the cell
            // (`scroll_to_line`). A refresh keeps the reader where they were
            // instead.
            let y = if refresh {
                v.scroll_y
            } else {
                target
                    .map(|line| {
                        Self::estimate_notebook_offset(
                            &doc,
                            &v.nb_expanded,
                            line,
                            self.line_height(),
                        )
                    })
                    .unwrap_or(0.0)
            };
            v.scroll_y = y;
            self.keep_place_for(pane, &abs);
            self.proj.panes[pane] = Some(v);
            let gone_to = target.filter(|_| !refresh);
            tasks.push(self.scroll_to_line(pane, AbsoluteOffset { x: 0.0, y }, gone_to));
        }
        // The projection's hash stands in for the notebook's bytes — local
        // only, for the reason given in `apply_file_content`.
        if self.local_project_state() {
            self.proj
                .registry
                .set(abs.clone(), incremental::content_hash(source.as_bytes()));
        }
        // Its script, sent to its language server again as the notebook
        // changes, once it was opened there (read as its script).
        if script_lang.is_some() && refresh {
            self.resync_open_doc(
                &viewer::notebook_script_path(&abs),
                &clew_core::notebook::script_for_server(&source),
            );
        }
        Task::batch(tasks)
    }

    /// Ask the server to read `rel` again so the panes showing it can reload in
    /// place. The reply lands as `ReadKind::Refresh`, which rebuilds a plain
    /// file through `apply_file_refresh` and a notebook through
    /// `apply_notebook_content` — the only way to rebuild a notebook pane, whose
    /// text is the parsed script projection rather than the file's bytes.
    pub(crate) fn request_file_refresh(&mut self, rel: &str) {
        let request = clew_protocol::Request::ReadFile {
            rel: rel.to_string(),
            target: self.target_spec(),
        };
        if let Some(id) = self.send_to_server(request) {
            // Retire any earlier refresh still in flight for this file: only
            // the newest may apply, and replies for one rel are not ordered
            // (the server reads off its request loop).
            for kind in self.proj.link.pending_reads.values_mut() {
                if matches!(kind, ReadKind::Refresh { rel: r } if r == rel) {
                    *kind = ReadKind::Retired;
                }
            }
            self.proj.link.pending_reads.insert(
                id,
                ReadKind::Refresh {
                    rel: rel.to_string(),
                },
            );
        }
    }

    /// Reload every pane showing `rel` in place after an on-disk change, keeping
    /// scroll / caret / folds (unlike opening, which jumps to a target line).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn apply_file_refresh(
        &mut self,
        rel: String,
        source: String,
        lines: Vec<HlLine>,
        symbols: Vec<Symbol>,
        docs: Vec<(usize, String)>,
        inactive: Vec<usize>,
    ) -> Task<Message> {
        let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone()) else {
            return Task::none();
        };
        let abs = root.join(&rel);
        let source = Arc::new(source);
        let docs: HashMap<usize, String> = docs.into_iter().collect();
        // Evaluate the cfg dimming against the client's CURRENT reading
        // target rather than trusting the server's answer. The two agree
        // normally, but the server evaluated whatever `reading.toml` said when
        // this read started, and a target the user picked meanwhile would
        // otherwise be undone by the reply.
        let inactive: HashSet<usize> = match highlight::detect(&abs) {
            Some(lang) => self.inactive_for(&source, lang, &abs),
            None => inactive.into_iter().collect(),
        };
        let mut on_screen = false;
        let follow = self.logs_followed(&abs);
        for slot in &mut self.proj.panes {
            if let Some(v) = slot
                && v.abs == abs
            {
                // Keeps scroll / caret / collapsed folds; then restore the
                // highlighting bundle the reload cleared.
                v.reload(source.clone(), lines.clone());
                // Text now, whatever it was shown as before.
                v.media = None;
                v.symbols = symbols.clone();
                v.docs = docs.clone();
                v.set_inactive_lines(inactive.clone());
                v.highlighted = true;
                on_screen = true;
                // `reload` clears the derived per-line state it cannot trust
                // across a content change, but not `git`, whose `blame` and
                // `status` vectors are indexed by 0-based line and describe
                // bytes that are now gone. Drop it here for the same reason,
                // and re-request below: a single insertion above shifts every
                // gutter bar, and the caret-line blame then names a plausible
                // but wrong commit, which "Explain why this line exists" would
                // hand to the LLM as fact. Cleared BEFORE the request so the
                // round trip shows nothing rather than something wrong, and so
                // a refresh with no transport leaves it empty, not lying.
                v.git = None;
            }
        }
        // Only the panes' gutters consume blame, so a file refreshed purely to
        // resync the language server (off screen) needs no git pass.
        if on_screen {
            self.request_git_info(rel, abs.clone());
        }
        // The server's copy of an open document is not refreshed by this
        // reload either — on a remote project this reply is the only carrier
        // of the new bytes the client ever sees (see `resync_open_doc`).
        self.resync_open_doc(&abs, &source);
        self.forget_loose_blocks(&abs);
        // Track the new bytes so the next change is detected against them —
        // local only, for the reason given in `apply_file_content`: remotely,
        // the publication that reported this change already bumped the version,
        // and hashing here would bump it a second time for the same edit.
        if self.local_project_state() {
            self.proj
                .registry
                .set(abs, incremental::content_hash(source.as_bytes()));
        }
        let shown = Task::batch([
            self.read_data_apart(),
            self.follow_logs(&follow),
            self.draw_mermaid(),
        ]);
        self.follow_caret(shown)
    }

    /// Ask the server for `rel`'s per-line blame + change status. It fills in
    /// asynchronously via `Event::GitInfo`, routed back to this file by the
    /// recorded `abs` rather than by re-deriving it from the current root (a
    /// project switch would otherwise paint another project's same-named file).
    ///
    /// Ordering: every blame request — this one, and a local `git::try_info`
    /// pass (`content_tasks`) — takes an id from the one request-id space, and
    /// `git_latest` records the newest per file. `on_git_info_loaded` paints
    /// only that one, so an older pass that lands last (the same file opened
    /// in a second pane mid-pass) is dropped instead of repainting the gutter
    /// from bytes the pane no longer shows.
    pub(crate) fn request_git_info(&mut self, rel: String, abs: PathBuf) {
        let request = clew_protocol::Request::GitInfo { rel };
        if let Some(id) = self.send_to_server(request) {
            // Retire any earlier blame still in flight for this file: only the
            // newest may paint, and replies for one file are not ordered (the
            // server reads off its request loop), so an older one landing last
            // would describe bytes the pane no longer shows. Same reasoning as
            // `request_file_refresh`.
            self.retire_git_requests_for(&abs);
            self.proj.git_latest.insert(abs.clone(), id);
            self.proj.link.pending_git.insert(id, abs);
        }
    }

    /// Retire every `GitInfo` request still in flight for `abs` (see
    /// `ProjectLink::retired_git`): its reply must neither paint nor report.
    pub(crate) fn retire_git_requests_for(&mut self, abs: &Path) {
        let link = &mut self.proj.link;
        let retired: Vec<u64> = link
            .pending_git
            .iter()
            .filter(|(_, p)| p.as_path() == abs)
            .map(|(id, _)| *id)
            .collect();
        for id in retired {
            link.pending_git.remove(&id);
            link.retired_git.insert(id);
        }
    }

    /// Blame + change status for `abs` arrived, from request `req` (a local
    /// `git::try_info` pass or a server `GitInfo` — one id space). Painted
    /// only when it is still the newest request for that file: two passes for
    /// one file are not ordered against each other, and the older one landing
    /// last repainted the gutter from bytes the pane no longer shows.
    ///
    /// `Err` is a git that could not answer (timed out, not installed, an
    /// object it could not read): the reason goes to the status bar — worded
    /// like the server's refusal of a remote `GitInfo` — and the gutter is
    /// cleared, since what it showed describes bytes this pass replaced. It
    /// used to arrive as `None`, an empty gutter that reads as "untracked".
    pub(crate) fn on_git_info_loaded(
        &mut self,
        abs: PathBuf,
        req: u64,
        info: Result<Option<Arc<git::GitInfo>>, String>,
    ) -> Task<Message> {
        if self.proj.git_latest.get(&abs) != Some(&req) {
            return Task::none();
        }
        self.proj.git_latest.remove(&abs);
        let info = match info {
            Ok(info) => info,
            Err(e) => {
                self.status = tr!(
                    "Couldn't read git blame for {file}: {error}",
                    file = self.rel_of(&abs),
                    error = e
                );
                None
            }
        };
        for slot in &mut self.proj.panes {
            if let Some(v) = slot
                && v.abs == abs
            {
                v.git = info.clone();
            }
        }
        Task::none()
    }

    /// Put `pane`'s code view back where its reader left it — both offsets —
    /// after a transition that rebuilt its scrollable in another widget's
    /// place (the diff view closing, the markdown source shown again, time
    /// travel left): a fresh scrollable starts at the top and reports it,
    /// which would overwrite the offsets the viewer keeps. Captured here,
    /// before that report can arrive. So is the place a page is read at.
    pub(crate) fn restore_code_scroll(&self, pane: usize) -> Task<Message> {
        let Some(v) = self.proj.panes.get(pane).and_then(Option::as_ref) else {
            return Task::none();
        };
        if v.shows_page().is_some() {
            let seen = v.page.seen.get();
            return ui::scroll_page_to(ui::doc_scroll_id(pane), seen.top, seen.into);
        }
        operation::scroll_to(
            ui::code_scroll_id(pane),
            AbsoluteOffset {
                x: v.scroll_x,
                y: v.scroll_y,
            },
        )
    }

    pub(crate) fn on_toggle_diff(&mut self) -> Task<Message> {
        let active_abs = self.active_viewer().map(|v| v.abs.clone());
        // A second press while this file's diff is still being computed
        // cancels it: its reply finds no pending request and is dropped,
        // instead of opening the view the user just asked to turn off.
        // Another file's, still on its way, gives way to this one's: the
        // press cancelled that one, and showed neither.
        if let Some((_, pending)) = self.proj.diff_pending.take()
            && Some(&pending) == active_abs.as_ref()
        {
            self.status = tr!("Diff cancelled").into();
            return Task::none();
        }
        // Toggle off if already showing this file's diff.
        if let (Some(d), Some(abs)) = (&self.proj.diff, &active_abs)
            && d.abs == *abs
        {
            self.proj.diff = None;
            self.proj.diff_refresh = None;
            // The code view is built anew in the diff's place: put it back
            // where the reader left it.
            return self.restore_code_scroll(self.proj.active);
        }
        let Some(abs) = active_abs else {
            return Task::none();
        };
        // A picture, a PDF: no lines to set side by side.
        if self.active_viewer().is_some_and(|v| v.media.is_some()) {
            return Task::none();
        }
        let Some(git) = self.git_source() else {
            return Task::none();
        };
        let others = self.one_file_view(FileView::Diff);
        let req = self.mint_request_id();
        self.proj.diff_pending = Some((req, abs.clone()));
        self.status = tr!("Computing the diff of {file}…", file = self.rel_of(&abs));
        Task::batch([others, self.load_diff(git, req, abs)])
    }

    /// The file's other views put away for `keep`. Skim, Diff and Time
    /// Travel each show the file another way, and only one shows at a time:
    /// a diff asked for while Time Travel was on never showed, its button
    /// lit all the same, and Skim folded a view no one could see.
    pub(crate) fn one_file_view(&mut self, keep: FileView) -> Task<Message> {
        let mut tasks = Vec::new();
        if keep != FileView::TimeTravel && ui::time_travel_pane(self) == Some(self.proj.active) {
            tasks.push(self.update(Message::TimeTravel(TimeTravelMsg::Exit)));
        }
        if keep != FileView::Diff {
            self.forget_diff_pending();
            if self.proj.diff.take().is_some() {
                self.proj.diff_refresh = None;
                tasks.push(self.restore_code_scroll(self.proj.active));
            }
        }
        if keep != FileView::Skim
            && let Some(abs) = self.active_viewer().map(|v| v.abs.clone())
        {
            let sig_lines = self.skim_lines(&abs);
            if self.active_viewer().is_some_and(|v| v.skimmed(&sig_lines)) {
                tasks.push(self.fold_in(self.proj.active, |v| v.skim_bodies(&sig_lines)));
            }
        }
        Task::batch(tasks)
    }

    /// The diff on its way given up, and what the status line said of it
    /// taken back: "Computing the diff of…" stood there for good once
    /// Skim or Time Travel, or another file, had taken its place.
    pub(crate) fn forget_diff_pending(&mut self) {
        if let Some((_, abs)) = self.proj.diff_pending.take() {
            self.forget_computing_diff(&abs);
        }
    }

    /// What the status line says while `abs`'s diff is computed, cleared —
    /// if that is still what it says.
    fn forget_computing_diff(&mut self, abs: &Path) {
        if self.status == tr!("Computing the diff of {file}…", file = self.rel_of(abs)) {
            self.status.clear();
        }
    }

    /// The diff on screen again, when `path` — just changed or deleted on
    /// disk — is its file: it showed the file as it was when Diff was
    /// pressed, and said "no uncommitted changes" over a file just edited.
    pub(crate) fn refresh_open_diff(&mut self, path: &Path) -> Task<Message> {
        if self.proj.diff.as_ref().is_none_or(|d| d.abs != path) {
            return Task::none();
        }
        let Some(git) = self.git_source() else {
            return Task::none();
        };
        let req = self.mint_request_id();
        self.proj.diff_refresh = Some(req);
        self.load_diff(git, req, path.to_path_buf())
    }

    /// Compute `abs`'s diff against `HEAD`, arriving as `DiffLoaded`.
    fn load_diff(&self, git: crate::app::rpc::GitSource, req: u64, abs: PathBuf) -> Task<Message> {
        let rel = self.rel_of(&abs);
        let stamp = self.stamp();
        Task::perform(
            async move {
                let result = git
                    .run::<Option<Vec<git::DiffLine>>>(clew_protocol::GitOp::DiffLines {
                        rel: rel.clone(),
                    })
                    .await;
                (abs, rel, result)
            },
            move |(abs, rel, result)| {
                Message::Editor(EditorMsg::DiffLoaded {
                    stamp: stamp.clone(),
                    req,
                    abs,
                    rel,
                    result,
                })
            },
        )
    }

    /// A diff load finished. Applied only while it is still the load the user
    /// is waiting for, and only onto the file the active pane still shows. A
    /// failure is reported as a failure — it used to become an empty diff,
    /// which reads as "no changes".
    pub(crate) fn on_diff_loaded(
        &mut self,
        req: u64,
        abs: PathBuf,
        rel: String,
        result: Result<Option<Vec<git::DiffLine>>, String>,
    ) -> Task<Message> {
        if self.proj.diff_refresh == Some(req) {
            self.proj.diff_refresh = None;
            // The view takes the new lines while it still shows that file;
            // a failure leaves what it showed (the edit's own status stands).
            if let Ok(lines) = result
                && self.proj.diff.as_ref().is_some_and(|d| d.abs == abs)
            {
                // Untracked still: every line added, as the first load showed
                // it — it turned into "No uncommitted changes" at the first
                // save made elsewhere.
                self.proj.diff = match lines {
                    Some(lines) => Some(self.with_file_length(DiffState::new(abs, rel, lines))),
                    None => self.all_added(abs, rel),
                };
            }
            return Task::none();
        }
        if self.proj.diff_pending.as_ref().map(|(r, _)| *r) != Some(req) {
            return Task::none();
        }
        self.proj.diff_pending = None;
        match result {
            Err(e) => {
                self.status = tr!(
                    "Couldn't compute the diff of {file}: {error}",
                    file = rel,
                    error = e
                )
            }
            // Not tracked: every line of it is new — the diff of a file
            // added, which it will be. It said only that there was none.
            Ok(None) => match self.all_added(abs, rel.clone()) {
                Some(d) => {
                    self.status.clear();
                    self.proj.diff = Some(d);
                }
                None => {
                    self.status = tr!(
                        "{file} isn't tracked by git, so there's no diff",
                        file = rel
                    );
                }
            },
            Ok(Some(lines)) => {
                // Show the diff only if the active pane still shows that file —
                // a slow diff must not display against another file.
                if self.active_viewer().is_some_and(|v| v.abs == abs) {
                    // No changes is said by the diff's own pane; the status
                    // line said it again under it.
                    self.status.clear();
                    let d = DiffState::new(abs, rel, lines);
                    self.proj.diff = Some(self.with_file_length(d));
                } else {
                    // Shown over no other file — and no longer on its way.
                    self.forget_computing_diff(&abs);
                }
            }
        }
        Task::none()
    }

    /// The diff of a file git will add — untracked, or in a repository with
    /// no commit yet — as every line added, where the active pane shows it.
    /// `None` for one git ignores or a project that is no repository: git
    /// answers those as it does an untracked file, and they were shown
    /// "compared with HEAD", every line added, against a HEAD there is not.
    fn all_added(&self, abs: PathBuf, rel: String) -> Option<DiffState> {
        let v = self.active_viewer().filter(|v| v.abs == abs)?;
        if !matches!(self.proj.git_status.get(&rel), Some('U' | 'A')) {
            return None;
        }
        let source = std::sync::Arc::clone(&v.source);
        Some(DiffState::new(abs, rel, untracked_diff(&source)).of_file(&source))
    }

    /// `d`, knowing how long its file is where the active pane shows it: a
    /// `⋯` then follows a last change the file goes on after.
    fn with_file_length(&self, d: DiffState) -> DiffState {
        // Not a notebook's: its pane holds the cells as a script, while the
        // diff numbers the lines of its JSON — a count of one from the
        // other's length meant nothing.
        match self
            .active_viewer()
            .filter(|v| v.abs == d.abs && v.notebook.is_none())
        {
            Some(v) => {
                let source = std::sync::Arc::clone(&v.source);
                d.of_file(&source)
            }
            None => d,
        }
    }

    pub(crate) fn on_toggle_split(&mut self) -> Task<Message> {
        // Panes are about to move or close under the cursor.
        self.invalidate_hover();
        // And a gutter's tip with them: the pane closed could not put it
        // away, and the one opened, at the same scroll, drew it again.
        self.forget_gutter_tip(None);
        if self.proj.split {
            // The pane kept is the one being read: closing the split while
            // reading the second pane, opened to the side, closed that one,
            // and the file being read went.
            let kept = usize::from(self.proj.active == 1 && self.proj.panes[1].is_some());
            return self.close_split(kept);
        }
        self.proj.split = true;
        // Duplicate the current file for side-by-side reading.
        self.proj.panes[1] = self.proj.panes[0].clone();
        self.proj.active = 1;
        // As far down it as it was read: its view is a new one, at the top.
        self.restore_code_scroll(1)
    }

    /// Close `pane` of a split, by its own ×: the other is kept, whichever
    /// the reader was in. (The split could only be closed by its key or the
    /// View menu, which keep the pane being read: nothing on screen closed
    /// it.)
    pub(crate) fn on_close_pane(&mut self, pane: usize) -> Task<Message> {
        if !self.proj.split || pane > 1 {
            return Task::none();
        }
        self.invalidate_hover();
        self.forget_gutter_tip(None);
        // What stood in its place, or over it, goes with it: a past
        // revision or a diff there would show again in the pane kept,
        // should that read the same file — the very thing just closed — and
        // the find bar would stand over another pane's code with this
        // one's matches.
        let mut tasks = Vec::new();
        if self.proj.active == pane {
            if ui::time_travel_pane(self) == Some(pane) {
                tasks.push(self.update(Message::TimeTravel(TimeTravelMsg::Exit)));
            }
            if ui::diff_on_screen(self) {
                tasks.push(self.update(Message::Editor(EditorMsg::ToggleDiff)));
            }
            if self.proj.find.open {
                tasks.push(self.update(Message::Editor(EditorMsg::FindClosed)));
            }
        }
        tasks.push(self.close_split(1 - pane));
        Task::batch(tasks)
    }

    /// Close the split, pane `kept` staying — as the first and only one.
    fn close_split(&mut self, kept: usize) -> Task<Message> {
        let closed = 1 - kept;
        self.proj.split = false;
        // Where its file was read, for when that is opened again.
        let stop = self.proj.history.current_loc().cloned();
        self.keep_place(closed, None, stop.as_ref());
        self.proj.panes[closed] = None;
        // A load still in flight for the closed pane must not resurrect
        // it as an invisible viewer — nor one a time-travel start there
        // superseded, carried out once its history came to nothing: into
        // a new second pane, should the split be open again by then.
        self.cancel_pane_load(closed);
        self.proj.link.superseded_open.take_if(|s| s.pane == closed);
        // A time-travel start made there goes on in the pane left, should
        // that show its file — its history shows there, and a jump there
        // gives it up (`jump_gives_up_time_start`) — and is given up
        // otherwise: its history would bring a session no pane shows,
        // replacing the one there is, which opening its file ends.
        let shown = self.proj.panes[kept].as_ref().map(|v| v.abs.clone());
        if let Some(start) = self.proj.time_start.as_mut().filter(|s| s.pane == closed) {
            if shown.as_ref() == Some(&start.abs) {
                start.pane = kept;
            } else {
                // What it held back went with the pane, above.
                let _ = self.give_up_time_travel_start();
            }
        }
        self.proj.context_menu = None;
        // The second pane kept becomes the first, where it is: what
        // waits on it waits there. A load still on its way to it would
        // land in no pane, and is let go.
        let mut moved = Task::none();
        if kept == 1 {
            self.proj.panes.swap(0, 1);
            self.cancel_pane_load(1);
            if let Some(s) = self.proj.link.superseded_open.as_mut() {
                s.pane = 0;
            }
            if let Some(start) = self.proj.time_start.as_mut() {
                start.pane = 0;
            }
            if let Some(anchor) = self.proj.walk.pending_anchor.as_mut() {
                anchor.pane = 0;
            }
            moved = self.restore_code_scroll(0);
        }
        self.proj.active = 0;
        // The margin is back, beside the pane left: its card is of
        // that pane's caret — it went on telling of the closed one's
        // ("subtotal, line 11" over line 1) until a click in the code.
        let follow = self.follow_caret(Task::none());
        Task::batch([moved, follow, self.sync_reading_context()])
    }

    pub(crate) fn on_select_start(
        &mut self,
        pane: usize,
        line: usize,
        col: usize,
    ) -> Task<Message> {
        if pane == 0 || self.proj.split {
            self.proj.active = pane;
        }
        // Clicking the code gives it keyboard focus for cursor motion.
        self.code_focused = true;
        // Cmd/Ctrl-click is go-to-definition, not selection.
        if self.modifiers.command() && !self.modifiers.shift() {
            return self.goto_definition(pane, line, col);
        }
        let extend = self.modifiers.shift();
        // The pointer's now: the jump labels go, and a selection being
        // made from the keys is the pointer's to go on with, or to end.
        self.code_jump = None;
        if let Some(v) = self.proj.panes.get_mut(pane).and_then(Option::as_mut) {
            v.visual = None;
            let head = (line, col);
            match (extend, v.selection) {
                // Shift-click keeps the existing anchor and moves the head.
                (true, Some((anchor, _))) => v.selection = Some((anchor, head)),
                _ => v.selection = Some((head, head)),
            }
            v.caret = Some(head);
            self.selecting = true;
            self.reader_moved_caret(pane);
            self.source_pressed();
        }
        let follow = self.follow_caret(Task::none());
        Task::batch([follow, self.sync_reading_context()])
    }

    pub(crate) fn on_select_drag(&mut self, pane: usize, line: usize, col: usize) -> Task<Message> {
        if self.selecting
            && pane == self.proj.active
            && let Some(v) = self.proj.panes.get_mut(pane).and_then(Option::as_mut)
            && let Some((anchor, _)) = v.selection
        {
            let head = (line, col);
            v.selection = Some((anchor, head));
            v.caret = Some(head);
            self.reader_moved_caret(pane);
        }
        Task::none()
    }

    /// The code goes on after a selection dragged past its edge: in the
    /// pane, or in the past revision that stands in it, which scrolls by
    /// the same name.
    fn on_drag_scrolled(&mut self, pane: usize, by: iced::Vector) -> Task<Message> {
        if !self.selecting || pane != self.proj.active {
            return Task::none();
        }
        operation::scroll_by(
            ui::code_scroll_id(pane),
            AbsoluteOffset { x: by.x, y: by.y },
        )
    }

    /// All of the file in view selected — the past revision's, where one
    /// stands in its place. The caret and the view stay where they are.
    fn on_select_all(&mut self) -> Task<Message> {
        if ui::data_on_screen(self).is_some() {
            return self.on_data(self.proj.active, crate::app::data::DataMsg::PickAll);
        }
        if !ui::code_on_screen(self) {
            return Task::none();
        }
        if ui::time_travel_on_screen(self).is_some() {
            let past = self.proj.time_travel.as_mut();
            if let Some(v) = past.and_then(|t| t.viewer.as_mut()) {
                v.select_all();
            }
            return self.reader_selected_in_history();
        }
        self.code_jump = None;
        if let Some(v) = self.active_viewer_mut() {
            v.select_all();
        }
        Task::none()
    }

    pub(crate) fn on_copy_selection(&mut self) -> Task<Message> {
        if ui::data_on_screen(self).is_some() {
            return self.copy_data();
        }
        // In time travel, copy the historical selection, not the live one —
        // while the session is on screen: off it, the reader is copying from
        // the file that is.
        let viewer = ui::time_travel_on_screen(self)
            .and_then(|t| t.viewer.as_ref())
            .or_else(|| self.active_viewer());
        let Some(text) = viewer.and_then(Viewer::selected_text) else {
            return Task::none();
        };
        let n = text.lines().count();
        self.status = trn!("Copied 1 line", "Copied {n} lines", n);
        iced::clipboard::write(text)
    }

    pub(crate) fn on_minimap_scrolled(&mut self, pane: usize, fraction: f32) -> Task<Message> {
        let lh = self.line_height();
        if let Some(v) = self.proj.panes.get_mut(pane).and_then(Option::as_mut) {
            let total = v.content_rows() as f32 * lh;
            // As far as the code scrolls: on past its last line, until that
            // is the first in view (the room `ui::code_view` leaves after
            // it). Stopped a view short of it, a press near the map's foot
            // went less far than the wheel does.
            let max_y = (total - lh).max(0.0);
            // Center the clicked fraction in the viewport.
            let y = (fraction * total - v.viewport_h / 2.0).clamp(0.0, max_y);
            v.scroll_y = y;
            // Across, it stays where it was: the minimap moves the file down.
            let x = v.scroll_x;
            self.reader_moved_caret(pane);
            return operation::scroll_to(ui::code_scroll_id(pane), AbsoluteOffset { x, y });
        }
        Task::none()
    }

    /// The code panes back from under a page that covered them (Statistics,
    /// the Overview, Weak spots, the Glossary, a docs page): drawn afresh,
    /// their code views start at the top, so each is scrolled back to where
    /// the reader left it — the caret's line still on screen. `None` while
    /// nothing was put away.
    pub(crate) fn sync_panes_uncovered(&mut self) -> Option<Task<Message>> {
        let covered = ui::pane_cover(self).is_some();
        let was = std::mem::replace(&mut self.panes_covered, covered);
        if !was || covered {
            return None;
        }
        let scrolls: Vec<Task<Message>> = self
            .proj
            .panes
            .iter()
            .enumerate()
            .filter_map(|(pane, v)| {
                let v = v.as_ref()?;
                let seen = v.page.seen.get();
                let scrolled = match v.shows_page() {
                    Some(_) => seen.top > 0 || seen.into > 0.0,
                    None => v.scroll_x > 0.0 || v.scroll_y > 0.0,
                };
                scrolled.then(|| self.restore_code_scroll(pane))
            })
            .collect();
        (!scrolls.is_empty()).then(|| Task::batch(scrolls))
    }

    pub(crate) fn on_outline_jump(&mut self, line: usize) -> Task<Message> {
        let Some(v) = self.active_viewer() else {
            return Task::none();
        };
        let abs = v.abs.clone();
        // Cmd+click an outline symbol explains it; a plain click jumps. A
        // heading or a key is no symbol, and the file it is in was explained.
        if self.modifiers.command() && v.lang_key.is_some_and(highlight::is_code) {
            self.explain_symbol_at(abs, line)
        } else {
            self.open_file(abs, Some(line), true)
        }
    }

    /// Keep the top visible line stable across a line-height change.
    pub(crate) fn rescale_scroll(&mut self, old_line_height: f32) -> Task<Message> {
        let new_line_height = self.line_height();
        if (new_line_height - old_line_height).abs() < f32::EPSILON {
            return Task::none();
        }
        // Both ways: a character is as much wider as a line is taller, so the
        // column at the left edge stays there — set to 0, it threw the reader
        // back to the start of every line.
        let scale = new_line_height / old_line_height;
        self.fit_data();
        // The past revision on screen scrolls apart from the pane's live file:
        // scaled too, and the one the pane's scrollable is told.
        let shown_tt = ui::time_travel_pane(self);
        let tt = self.proj.time_travel.as_mut().map(|tt| {
            tt.scroll_x *= scale;
            tt.scroll_y *= scale;
            (tt.scroll_x, tt.scroll_y)
        });
        let mut tasks = Vec::new();
        for (pane, slot) in self.proj.panes.iter_mut().enumerate() {
            if let Some(v) = slot {
                v.scroll_x *= scale;
                v.scroll_y *= scale;
                let (x, y) = match tt {
                    Some(offset) if shown_tt == Some(pane) => offset,
                    _ => (v.scroll_x, v.scroll_y),
                };
                tasks.push(operation::scroll_to(
                    ui::code_scroll_id(pane),
                    AbsoluteOffset { x, y },
                ));
            }
        }
        Task::batch(tasks)
    }

    /// How much of `pane`'s code view is seen: its height, less the foot of
    /// it the Ask pill floats over ([`ui::pill_over_code`]). The caret kept
    /// in view is kept in this — moved down a line at a time in a narrow
    /// window, it went on under the pill — and a page is as many lines.
    pub(crate) fn code_seen_h(&self, pane: usize) -> f32 {
        let line_height = self.line_height();
        self.proj
            .panes
            .get(pane)
            .and_then(Option::as_ref)
            .map_or(0.0, |v| {
                (v.viewport_h - ui::pill_over_code(self, pane)).max(line_height)
            })
    }

    /// Move the active pane's block cursor and scroll it into view.
    pub(crate) fn move_cursor(&mut self, motion: viewer::Motion) -> Task<Message> {
        self.move_cursor_times(motion, 1)
    }

    /// Scroll the active pane by `pages` screens — down when positive — the
    /// caret going as far, so it stays where it was on the screen; at the
    /// end it goes to the last line (the first, scrolling up).
    pub(crate) fn scroll_pages(&mut self, pages: i32) -> Task<Message> {
        if let Some(task) = self.scroll_page_on_screen(ui::Scroll::Views(pages as f32)) {
            return task;
        }
        let line_height = self.line_height();
        if self.active_viewer().is_none() {
            return Task::none();
        }
        let seen_h = self.code_seen_h(self.proj.active);
        let page = ((seen_h / line_height).floor() as i64 - 1).max(1);
        self.scroll_rows(page * i64::from(pages))
    }

    /// [`Self::scroll_pages`] by `rows` lines of the screen.
    pub(crate) fn scroll_rows(&mut self, by: i64) -> Task<Message> {
        let pane = self.proj.active;
        let line_height = self.line_height();
        if let Some(task) = self.scroll_page_on_screen(ui::Scroll::By(by as f32 * line_height)) {
            return task;
        }
        let Some(v) = self.active_viewer_mut() else {
            return Task::none();
        };
        let rows = v.content_rows() as i64;
        // As far as the view scrolls: on past the end until the last line
        // is the first in view (`ui::panes`' room after the code). Capped a
        // screen short of that, "scroll down" from near the end moved up.
        let most = ((rows - 1).max(0)) as f32 * line_height;
        let before = v.scroll_y;
        v.scroll_y = (before + by as f32 * line_height).clamp(0.0, most);
        let moved = ((v.scroll_y - before) / line_height).round() as i64;
        let row = match v.caret {
            _ if moved == 0 => {
                if by > 0 {
                    rows - 1
                } else {
                    0
                }
            }
            Some((line, _)) => v.row_of(line) as i64 + moved,
            None => (v.scroll_y / line_height) as i64,
        };
        let line = v.line_at_row(row.clamp(0, (rows - 1).max(0)) as usize);
        v.caret = Some((line, 0));
        v.extend_visual();
        let y = v.scroll_y;
        self.reader_moved_caret(pane);
        let scroll = operation::scroll_to(ui::code_scroll_id(pane), AbsoluteOffset { x: 0.0, y });
        let follow = self.follow_caret(scroll);
        Task::batch([follow, self.sync_reading_context()])
    }

    /// Change `pane`'s folds with `fold`. A fold that hides the caret pulls
    /// it onto its header, which is the reader moving it as much as a click
    /// is (`reader_moved_caret`). The line at the top of the view stays at
    /// the top — its fold's header, folded away — and the view no further
    /// down than the code now runs: left where it was, a file folded short
    /// (Skim near its end) showed nothing but its last line.
    fn fold_in(&mut self, pane: usize, fold: impl FnOnce(&mut Viewer)) -> Task<Message> {
        let line_height = self.line_height();
        // Time Travel shows its own view in this pane's place, by this
        // pane's scroll id: the live file's rows are not its.
        let in_time_travel = ui::time_travel_pane(self) == Some(pane);
        let Some(v) = self.proj.panes.get_mut(pane).and_then(Option::as_mut) else {
            return Task::none();
        };
        let caret = v.caret;
        let rows = v.content_rows();
        let top = v.line_at_row((v.scroll_y / line_height.max(1.0)) as usize);
        fold(v);
        // Scrolled by the code's rows only where the view is them, and only
        // when the fold changed them: a notebook's cells and a rendered
        // document scroll by their own measure, and a fold that changed
        // nothing (`za` off a fold, `zR` with none closed) snapped the view
        // to a row.
        let by_rows = !in_time_travel && v.shows_lines() && v.content_rows() != rows;
        if !by_rows {
            if v.caret != caret {
                self.reader_moved_caret(pane);
            }
            return Task::none();
        }
        let row = v.row_of(top);
        // Folded away: its fold's header, the visible line before it.
        let row = if v.line_at_row(row) == top {
            row
        } else {
            row.saturating_sub(1)
        };
        // No further than puts the last line at the view's foot: Skim on a
        // file scrolled to line 8 kept line 8 at the top of what now fitted
        // whole, lines 1-7 above the view and its lower half empty.
        let most = v.most_scroll(line_height);
        let y = (row as f32 * line_height).min(most);
        let scroll = if (y - v.scroll_y).abs() >= 0.5 {
            v.scroll_y = y;
            operation::scroll_to(
                ui::code_scroll_id(pane),
                AbsoluteOffset { x: v.scroll_x, y },
            )
        } else {
            Task::none()
        };
        if v.caret != caret {
            self.reader_moved_caret(pane);
        }
        scroll
    }

    /// Toggle the fold enclosing the caret (`za`).
    pub(crate) fn fold_toggle_at_cursor(&mut self) -> Task<Message> {
        self.fold_in(self.proj.active, |v| {
            let line = v.caret.map(|(l, _)| l).unwrap_or(0);
            if let Some(header) = v.fold_header_for(line) {
                v.toggle_fold(header);
            }
        })
    }

    /// Collapse (`zM`) or expand (`zR`) every fold in the active pane.
    pub(crate) fn fold_all(&mut self, collapse: bool) -> Task<Message> {
        self.fold_in(self.proj.active, |v| {
            if collapse {
                v.collapse_all();
            } else {
                v.expand_all();
            }
        })
    }

    /// Toggle "skim" for the active file: fold every function/method body down
    /// to its signature (which still shows its inline summary), so the file
    /// reads as an annotated table of contents. Uses the symbol index to fold
    /// only bodies, leaving impl/mod blocks open so every signature stays shown.
    pub(crate) fn skim_active_file(&mut self) -> Task<Message> {
        let Some(v) = self.active_viewer() else {
            return Task::none();
        };
        let functions = self.skim_lines(&v.abs);
        self.fold_in(self.proj.active, |v| v.skim_bodies(&functions))
    }

    /// What Skim finds in the file being read: `None` with nothing of it to
    /// fold — no function with a body, or a file not read as code (a
    /// notebook's cells, a document rendered, data) — else whether it is
    /// skimmed.
    pub(crate) fn skim_state(&self) -> Option<bool> {
        let v = self.active_viewer()?;
        if !v.shows_lines() {
            return None;
        }
        v.skim_state(&self.skim_lines(&v.abs))
    }

    /// Where `abs`'s functions and methods start and end (0-based; the end
    /// `usize::MAX` when not known): what Skim folds. From the file's own
    /// outline when it is open — which knows where each ends — else from
    /// the project's index, which knows where each starts. A document's: its
    /// proofs, and the text of its sections.
    pub(crate) fn skim_lines(&self, abs: &Path) -> Vec<(usize, usize)> {
        if highlight::is_document(abs) {
            let open = self.proj.panes.iter().flatten().find(|v| v.abs == abs);
            return open.map_or_else(Vec::new, |v| v.bodies.clone());
        }
        let open = self
            .proj
            .panes
            .iter()
            .flatten()
            .find(|v| v.abs == abs && !v.symbols.is_empty());
        if let Some(v) = open {
            return v
                .symbols
                .iter()
                .filter(|s| matches!(s.kind.as_str(), "function" | "method"))
                .map(|s| (s.line.saturating_sub(1), s.end_line.saturating_sub(1)))
                .collect();
        }
        self.proj
            .symbol_index_by_file
            .get(abs)
            .map(|syms| {
                syms.iter()
                    .filter(|s| matches!(s.kind.as_str(), "function" | "method"))
                    .map(|s| (s.line.saturating_sub(1), usize::MAX)) // 1-based → 0-based
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(crate) fn on_find_opened(&mut self) -> Task<Message> {
        if self.active_viewer().is_none() {
            return Task::none();
        }
        // Not over a view that stands in the code's place — a past
        // revision, the diff: its bar is not drawn there, and it opened
        // unseen, searched the code behind and unfolded it.
        if ui::time_travel_pane(self).is_some() || ui::diff_on_screen(self) {
            return Task::none();
        }
        self.proj.find.open = true;
        self.code_focused = false; // the find input takes focus
        // Reveal everything so matches inside collapsed folds are shown.
        if let Some(v) = self.active_viewer_mut() {
            v.expand_all();
        }
        self.recompute_find();
        Task::batch([
            operation::focus(ui::find_input_id()),
            operation::select_all(ui::find_input_id()),
        ])
    }

    /// The document the active pane is showing right now, as the identity a
    /// find-match list is stamped with. `None` when no pane holds a file.
    pub(crate) fn active_find_doc(&self) -> Option<find::DocId> {
        self.active_viewer().map(|v| {
            let read = match v.shows_data() {
                Some(data) => data.generation(),
                None => v.lines_generation(),
            };
            (v.abs.clone(), read)
        })
    }

    /// Recompute the find matches over the active pane's current document.
    pub(crate) fn recompute_find(&mut self) {
        let Some(doc) = self.active_find_doc() else {
            // Nothing on screen to match against, so nothing may be painted:
            // keeping the previous file's triples here is what let them be
            // drawn over the next document that arrives.
            self.proj.find.matches.clear();
            self.proj.find.current = 0;
            self.proj.find.doc = None;
            return;
        };
        let Some(v) = self.active_viewer() else {
            return;
        };
        if let Some(data) = v.shows_data() {
            let (matches, invalid) = self.data_matches(data);
            self.proj.find.take(doc, matches, invalid);
            return;
        }
        let lines = v.lines.clone();
        self.proj.find.recompute(doc, &lines);
    }

    /// Keep the find matches describing the document actually on screen.
    ///
    /// `find.matches` are raw (line, col0, col1) triples in ONE document's
    /// coordinates, and every consumer — the painted highlight rectangles, the
    /// `n/m` counter, the caret jump — uses them without re-checking which
    /// file that was. Opening another file into the pane, reloading the same
    /// file after an on-disk change, and clicking into the other half of a
    /// split all leave the bar open with the previous document's triples, so
    /// the highlights land on unrelated substrings and Enter parks the caret
    /// where the query does not occur. Recompute (rather than clear) so the
    /// user's query survives the move and `current` re-anchors near the same
    /// line. Called once per update, so a new way to swap a pane's document
    /// cannot forget it — the identity stamp makes the check a no-op when
    /// nothing changed.
    pub(crate) fn sync_find_matches(&mut self) {
        if !self.proj.find.open {
            return;
        }
        if self.proj.find.doc == self.active_find_doc() {
            return;
        }
        self.recompute_find();
    }

    /// Move the cursor to the current find match and scroll it into view.
    pub(crate) fn jump_to_find_match(&mut self) -> Task<Message> {
        let Some(found @ (line, col, _)) = self.proj.find.current_match() else {
            return Task::none();
        };
        if ui::data_on_screen(self).is_some() {
            return self.data_go_to_match(found);
        }
        self.caret_to(line, col)
    }

    /// Put the caret of the file being read on `line`, column `col` (both
    /// 0-based), and scroll it into view.
    pub(crate) fn caret_to(&mut self, line: usize, col: usize) -> Task<Message> {
        let pane = self.proj.active;
        let line_height = self.line_height();
        let seen_h = self.code_seen_h(pane);
        let Some(v) = self.active_viewer_mut() else {
            return Task::none();
        };
        v.caret = Some((line, col));
        v.extend_visual();
        // The block a match is in, marked — or the source, which has what
        // the page has not.
        if v.shows_page().is_some() {
            v.target_line = Some(line + 1);
            v.page_to(Some(line + 1));
        }
        if let Some(doc) = v.shows_cells().cloned() {
            // Notebook: the view can't paint per-match highlights, so point at
            // the owning cell instead — scrolled to, with the target ring.
            v.target_line = Some(line + 1);
            v.page.at_caret = true;
            v.scroll_y =
                Self::estimate_notebook_offset(&doc, &v.nb_expanded, line + 1, line_height);
        } else {
            // Center-ish the match line (display rows account for folds),
            // unless it is in view already — clear of the Ask pill.
            let top = v.row_of(line) as f32 * line_height;
            if top < v.scroll_y || top + line_height > v.scroll_y + seen_h {
                v.scroll_y = (top - v.viewport_h / 3.0).max(0.0);
            }
        }
        let y = v.scroll_y;
        self.reader_moved_caret(pane);
        let x = self.across_to_caret(pane);
        let scroll = self.scroll_to_line(pane, AbsoluteOffset { x, y }, Some(line + 1));
        self.follow_caret(scroll)
    }

    /// Extra span highlights for the code view of `pane`: find matches, or
    /// (when not finding) the occurrences of the identifier under the cursor
    /// and the matching bracket.
    pub fn code_highlights(&self, pane: usize, v: &Viewer) -> Vec<codeview::Hl> {
        use codeview::{Hl, HlKind};
        let mut out = Vec::new();
        if pane != self.proj.active {
            // The word its PDF beside it is read at.
            out.extend(self.word_beside(pane).map(|(line, (col0, col1))| Hl {
                line,
                col0,
                col1,
                kind: HlKind::Beside,
            }));
            return out;
        }

        // Diagnostic underlines (always shown, from the language's servers),
        // read from this update's snapshots rather than a locked copy per
        // view.
        if let Some(lang) = v.lsp_lang()
            && let Some(diagnostics) = self.file_diagnostics(lang, &v.lsp_path())
        {
            for (d, encoding) in diagnostics {
                let kind = match d.severity {
                    1 => HlKind::DiagError,
                    2 => HlKind::DiagWarn,
                    _ => HlKind::DiagHint,
                };
                // Every line of its range: one that spans several was
                // marked under its first character alone.
                let marked = crate::app::problems::marked(v, d, encoding);
                out.extend(marked.into_iter().map(|(line, c0, c1)| Hl {
                    line,
                    col0: c0.into(),
                    col1: c1.into(),
                    kind,
                }));
            }
        }

        // While finding, the matches themselves are painted by the code view
        // straight from `self.find` (`CodeView::find_matches`); copying every
        // match in here cost O(matches) per view for a one-letter query.
        if self.proj.find.open {
            return out;
        }

        // Cursor-derived aids, only while reading (code has focus).
        if !self.code_focused {
            return out;
        }
        let Some((line, col)) = v.caret else {
            return out;
        };

        // Occurrences of the identifier under the cursor (2+ to be useful) —
        // one of the code's, not a word in a string or a comment.
        if let Some(word) = analyze::code_word_at(&v.lines, line, col) {
            let occ = v.occurrences(&word, 500);
            if occ.len() > 1 {
                for (l, c0, c1) in occ {
                    out.push(Hl {
                        line: l,
                        col0: c0,
                        col1: c1,
                        kind: HlKind::Occurrence,
                    });
                }
            }
        }

        // Matching bracket pair.
        if let Some((ml, mc)) = v.matching_bracket(line, col) {
            out.push(Hl {
                line,
                col0: col,
                col1: col + 1,
                kind: HlKind::Bracket,
            });
            out.push(Hl {
                line: ml,
                col0: mc,
                col1: mc + 1,
                kind: HlKind::Bracket,
            });
        }
        out
    }

    /// Inline blame annotation for the caret line: `author, when · summary`.
    pub fn blame_annotation(&self, v: &Viewer) -> Option<(usize, String)> {
        let git = v.git.as_ref()?;
        let (line, _) = v.caret?;
        let Some(b) = git.blame_for(line) else {
            // A file git knows as new, none of it committed: no line of it
            // has a commit to name, and each is a change not committed. It
            // said nothing, as though the switch were off.
            return (git.blame.is_empty() && git.status_for(line).is_some())
                .then(|| (line, tr!("Uncommitted change").to_string()));
        };
        if b.commit.is_empty() {
            return None;
        }
        let text = if b.uncommitted {
            tr!("Uncommitted change").to_string()
        } else {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(b.time);
            let mut summary = b.summary.clone();
            if summary.chars().count() > 60 {
                summary = summary.chars().take(59).collect::<String>() + "…";
            }
            // What the commit said, then who and when.
            format!(
                "{summary} ({}, {})",
                b.author,
                crate::i18n::ago(b.time, now)
            )
        };
        Some((line, text))
    }

    /// Sticky-scroll header lines for a viewer at its current scroll position.
    pub fn sticky_headers(&self, v: &Viewer) -> Vec<usize> {
        let row = (v.scroll_y / self.line_height()) as usize;
        // Read enclosing headers off the precomputed fold ranges — cheap enough
        // to recompute each frame, so sticky scroll stays smooth in huge files.
        v.sticky_at_row(row)
    }

    pub(crate) fn rel_of(&self, abs: &Path) -> String {
        self.proj
            .project
            .as_ref()
            .and_then(|p| abs.strip_prefix(&p.root).ok())
            .map(|r| r.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|| abs.display().to_string())
    }

    /// Whether a pane shows the project's file `rel`.
    pub(crate) fn shows_rel(&self, rel: &str) -> bool {
        let Some(root) = self.proj.project.as_ref().map(|p| &p.root) else {
            return false;
        };
        let abs = root.join(rel);
        self.proj.panes.iter().flatten().any(|v| v.abs == abs)
    }
}

impl App {
    /// Handle a [`EditorMsg`]: this feature's share of what `dispatch` routes
    /// (after its one ownership check and the menu bookkeeping).
    pub(crate) fn update_editor(&mut self, message: EditorMsg) -> Task<Message> {
        match message {
            EditorMsg::OpenRel { rel, line } => self.on_open_rel(rel, line),
            EditorMsg::OpenAbs { abs, line, push } => self.open_file(abs, line, push),
            EditorMsg::OpenHit { abs, line, at } => self.open_search_hit(abs, line, at),
            EditorMsg::FileLoaded {
                req,
                pane,
                abs,
                target,
                result,
                ..
            } => self.on_file_loaded(req, pane, abs, target, result),
            EditorMsg::HeldOpenFailed { said, .. } => {
                self.status = said;
                Task::none()
            }
            EditorMsg::Highlighted {
                abs,
                src_hash,
                lines,
                symbols,
                docs,
                inactive,
                target,
                facts,
                ..
            } => self.on_highlighted(abs, src_hash, lines, symbols, docs, inactive, target, facts),
            EditorMsg::GitInfoLoaded { abs, req, info, .. } => {
                self.on_git_info_loaded(abs, req, info)
            }
            EditorMsg::Scrolled(pane, viewport) => {
                let line_height = self.line_height();
                // The peek the keys asked for stands where its word was: the
                // code scrolled from under it, it goes. (The pointer's is the
                // code view's to move with the word.)
                let offset = viewport.absolute_offset();
                let moved = self
                    .proj
                    .panes
                    .get(pane)
                    .and_then(Option::as_ref)
                    .is_some_and(|v| (v.scroll_x, v.scroll_y) != (offset.x, offset.y));
                let keyed = [self.proj.hover_keyed, self.proj.hover_alt]
                    .contains(&Some(self.proj.hover_gen));
                if moved && keyed && self.proj.hover.is_some() && !self.proj.hover_pinned {
                    self.invalidate_hover();
                }
                if let Some(v) = self.proj.panes.get_mut(pane).and_then(Option::as_mut) {
                    // A PDF sent to another place of it is not where it was,
                    // though its view says so once more on the way.
                    let past = v.media.as_mut().is_some_and(|m| m.is_past(offset.y));
                    if past {
                        return Task::none();
                    }
                    // The height last measured, not `viewport_h`: a resize
                    // raises that to the window's height, a guess, and the
                    // real one after it read as the view shrinking.
                    let was = v.bounds_h;
                    v.scroll_y = viewport.absolute_offset().y;
                    v.scroll_x = viewport.absolute_offset().x;
                    v.viewport_h = viewport.bounds().height;
                    v.viewport_measured = true;
                    // No lines to keep in sight: a PDF's pages come into
                    // view, and are drawn as they do.
                    if v.shows_data().is_some() {
                        return Task::none();
                    }
                    if v.media.is_some() {
                        return self.draw_pdf_pages();
                    }
                    if let Some(y) = v
                        .measured(viewport.bounds().height, line_height)
                        .or_else(|| kept_in_sight(v, was, line_height))
                    {
                        v.scroll_y = y;
                        return operation::scroll_to(
                            ui::code_scroll_id(pane),
                            AbsoluteOffset { x: v.scroll_x, y },
                        );
                    }
                }
                Task::none()
            }
            EditorMsg::ViewMeasured { pane, height } => {
                let line_height = self.line_height();
                if let Some(v) = self.proj.panes.get_mut(pane).and_then(Option::as_mut) {
                    // As for a scroll: the height last measured.
                    let was = v.bounds_h;
                    v.viewport_h = height;
                    v.viewport_measured = true;
                    if let Some(y) = v
                        .measured(height, line_height)
                        .or_else(|| kept_in_sight(v, was, line_height))
                    {
                        v.scroll_y = y;
                        return operation::scroll_to(
                            ui::code_scroll_id(pane),
                            AbsoluteOffset { x: v.scroll_x, y },
                        );
                    }
                }
                Task::none()
            }
            EditorMsg::PaneFocused(pane) => {
                if pane == 0 || self.proj.split {
                    self.proj.active = pane;
                }
                // The keys scroll a page, pressed beside its blocks too, and
                // a PDF's.
                if self.pages_on_screen().is_some() {
                    self.code_focused = true;
                }
                Task::none()
            }
            EditorMsg::PaneKeys(pane) => {
                if pane == 0 || self.proj.split {
                    self.proj.active = pane;
                }
                // From whichever field, the tree or the terminal had them.
                self.code_focused = true;
                operation::focus(crate::app::keys::nowhere())
            }
            EditorMsg::PictureDecoded { id, picture } => {
                self.on_picture_decoded(id, picture);
                Task::none()
            }
            EditorMsg::PdfOpened { id, bytes, pages } => self.on_pdf_opened(id, bytes, pages),
            EditorMsg::PdfPageDrawn {
                id,
                page,
                pixels,
                drawn,
            } => {
                self.on_pdf_page_drawn(id, page, pixels, drawn);
                Task::none()
            }
            EditorMsg::MediaRoom { pane, room } => self.on_media_room(pane, room),
            EditorMsg::Sync(msg) => self.on_sync(msg),
            EditorMsg::LookedUp { answer, .. } => self.on_looked_up(*answer),
            EditorMsg::Data(pane, msg) => self.on_data(pane, msg),
            EditorMsg::DataRead { id, data } => self.on_data_read(id, data),
            EditorMsg::TextRead { abs, source, data } => self.on_text_read(&abs, &source, data),
            EditorMsg::PictureZoom(pane) => self.on_picture_zoom(pane),
            EditorMsg::RevealFile(abs) => {
                if let Err(why) = crate::app::content::reveal_in_file_manager(&abs) {
                    self.status = why;
                }
                Task::none()
            }
            EditorMsg::OpenInApp(abs) => {
                // A remote project's file is not on this computer.
                if !self.connection.is_remote()
                    && let Err(why) = crate::app::content::open_in_default_app(&abs)
                {
                    self.status = why;
                }
                Task::none()
            }
            EditorMsg::ToggleSplit => self.on_toggle_split(),
            EditorMsg::ClosePane(pane) => self.on_close_pane(pane),
            EditorMsg::SelectStart { pane, line, col } => self.on_select_start(pane, line, col),
            EditorMsg::SelectDrag { pane, line, col } => self.on_select_drag(pane, line, col),
            EditorMsg::DragScrolled { pane, by } => self.on_drag_scrolled(pane, by),
            EditorMsg::SelectEnd => {
                self.selecting = false;
                Task::none()
            }
            EditorMsg::FoldToggle { pane, line } => self.fold_in(pane, |v| v.toggle_fold(line)),
            EditorMsg::MinimapScrolled { pane, fraction } => {
                self.on_minimap_scrolled(pane, fraction)
            }
            EditorMsg::ReaderScrolled(pane) => {
                self.on_reader_scrolled(pane);
                Task::none()
            }
            EditorMsg::SelectAll => self.on_select_all(),
            EditorMsg::CopySelection => self.on_copy_selection(),
            EditorMsg::ToggleDiff => self.on_toggle_diff(),
            EditorMsg::DiffLoaded {
                req,
                abs,
                rel,
                result,
                ..
            } => self.on_diff_loaded(req, abs, rel, result),
            EditorMsg::OutlineJump(line) => self.on_outline_jump(line),
            EditorMsg::FontSizeDelta(delta) => {
                let old = self.line_height();
                // Never below the smallest text the UI draws anywhere.
                self.font_size =
                    (self.font_size + delta).clamp(theme::MIN_TEXT_SIZE, MAX_FONT_SIZE);
                self.keep_code_size();
                self.rescale_scroll(old)
            }
            EditorMsg::FontSizeReset => {
                let old = self.line_height();
                self.font_size = DEFAULT_FONT_SIZE;
                self.keep_code_size();
                self.rescale_scroll(old)
            }
            EditorMsg::KeyPressed(key, modifiers) => self.handle_key(key, modifiers),
            // A menu click (or a chord the menu owns): the same table the key
            // handler runs, behind the same modal states (`on_menu_action`).
            EditorMsg::RunAction(action) => self.on_menu_action(action),
            // A modifier pressed or let go leaves the code info as it is —
            // let go of ⌥, it stays to be read; ⌥ pressed over a word shows
            // its info at once (`on_alt_changed`).
            EditorMsg::ModifiersChanged(modifiers) => {
                let alt = (self.modifiers.alt(), modifiers.alt());
                self.modifiers = modifiers;
                match alt {
                    // ⌥ alone. With ⌘ or ⇧ down already it is a chord's
                    // next key, and no word is asked about.
                    (false, true) if modifiers == iced::keyboard::Modifiers::ALT => {
                        self.on_alt_changed(true)
                    }
                    _ => Task::none(),
                }
            }
            EditorMsg::FindOpened => {
                self.proj.find.from_caret = None;
                self.on_find_opened()
            }
            EditorMsg::FindQueryChanged(q) => {
                self.proj.find.query = q;
                if std::mem::take(&mut self.proj.find.word_by_star) {
                    self.proj.find.whole_word = false;
                }
                self.recompute_find();
                // Opened with `/`: the first match from the caret on, as
                // vim looks — round to the file's first, with none after.
                let find = &mut self.proj.find;
                if let Some(from) = find.from_caret {
                    find.current = find
                        .matches
                        .iter()
                        .position(|&(line, col, _)| (line, col) >= from)
                        .unwrap_or(0);
                }
                self.jump_to_find_match()
            }
            EditorMsg::FindToggle(opt) => {
                let find = &mut self.proj.find;
                // Set by hand, whole words is the reader's own choice.
                if matches!(opt, crate::SearchOpt::WholeWord) {
                    find.word_by_star = false;
                }
                let on = match opt {
                    crate::SearchOpt::Case => &mut find.case_sensitive,
                    crate::SearchOpt::WholeWord => &mut find.whole_word,
                    crate::SearchOpt::Regex => &mut find.regex,
                };
                *on = !*on;
                self.recompute_find();
                self.jump_to_find_match()
            }
            EditorMsg::FindStep(delta) => {
                self.proj.find.step(delta);
                self.jump_to_find_match()
            }
            EditorMsg::FindSubmitted => {
                // Opened with `/`: the match found is where the reader
                // goes on from — the keys are the code's again, the bar
                // left showing what `n` and `N` step through.
                if self.proj.find.from_caret.take().is_some() && !self.code_focused {
                    self.code_focused = true;
                    let keys = operation::focus(crate::app::keys::nowhere());
                    return Task::batch([self.jump_to_find_match(), keys]);
                }
                self.proj.find.step(1);
                self.jump_to_find_match()
            }
            EditorMsg::FindClosed => {
                self.proj.find.open = false;
                self.proj.find.from_caret = None;
                self.code_focused = true;
                Task::none()
            }
            EditorMsg::SkimFile => {
                // Nothing of it to fold: nothing is done. It put the
                // file's other views away all the same, and folded nothing.
                let Some(skimmed) = self.skim_state() else {
                    return Task::none();
                };
                // Skimming puts the file's other views away; unskimming
                // leaves them be.
                let others = if skimmed {
                    Task::none()
                } else {
                    self.one_file_view(FileView::Skim)
                };
                let fold = self.skim_active_file();
                Task::batch([others, fold])
            }
            EditorMsg::ScrollPages(pages) => self.scroll_pages(pages),
            EditorMsg::ScrollLines(lines) => self.scroll_rows(i64::from(lines)),
            EditorMsg::MoveCaret(motion) => self.move_cursor(motion),
            EditorMsg::FoldAll(collapse) => self.fold_all(collapse),
            EditorMsg::FoldHere => self.fold_toggle_at_cursor(),
            EditorMsg::GotoLineNumber(line) => {
                if self.pdf_on_screen().is_some() {
                    return self.go_to_pdf_page(line);
                }
                let Some(v) = self.active_viewer() else {
                    return Task::none();
                };
                let line = line.clamp(1, v.lines.len().max(1));
                let abs = v.abs.clone();
                self.open_file(abs, Some(line), true)
            }
            EditorMsg::NbToggleOutputs { pane, cell } => {
                if let Some(v) = self.proj.panes.get_mut(pane).and_then(Option::as_mut)
                    && !v.nb_expanded.remove(&cell)
                {
                    v.nb_expanded.insert(cell);
                }
                Task::none()
            }
            EditorMsg::NbExpandAll { pane, expand } => {
                // Batch writes to the same per-cell set the individual toggles
                // use, so the two compose without extra mode state.
                if let Some(v) = self.proj.panes.get_mut(pane).and_then(Option::as_mut) {
                    if !expand {
                        v.nb_expanded.clear();
                    } else if let Some(doc) = &v.notebook {
                        v.nb_expanded = doc
                            .cells
                            .iter()
                            .enumerate()
                            .filter(|(_, c)| !c.outputs.is_empty())
                            .map(|(i, _)| i)
                            .collect();
                    }
                }
                Task::none()
            }
            EditorMsg::PageMade { abs, of, page } => self.on_page_made(&abs, &of, &page),
            // (What shows where it is read is drawn again.)
            EditorMsg::PageRead(_) => Task::none(),
            EditorMsg::PagePressed { pane, item } => self.on_page_pressed(pane, item),
            EditorMsg::PageBeside(pane) => {
                // The wash on what a jump landed on goes at a press
                // anywhere on the page, as it does at one on a block: it
                // stayed through every press in the page's margins and
                // between its blocks, and read as a thing chosen.
                self.page_pressed_at(pane);
                self.update(Message::Editor(EditorMsg::PaneFocused(pane)))
            }
            EditorMsg::PageLink { pane, url } => self.on_page_link(pane, url),
            EditorMsg::PageFold { pane, key } => self.on_page_fold(pane, key),
            EditorMsg::PageCopy { pane, code } => {
                self.page_pressed_at(pane);
                self.update(Message::Content(ContentMsg::Copy(code)))
            }
            EditorMsg::ToggleMarkdownSource(pane) => {
                let line_height = self.line_height();
                let Some(v) = self.proj.panes.get_mut(pane).and_then(Option::as_mut) else {
                    return Task::none();
                };
                if v.notebook.is_none() {
                    return self.turn_page(pane);
                }
                v.show_source = !v.show_source;
                // A notebook's cells and its script are one text: the other
                // view opens where this one was read — the cell at the top
                // of the cells is the script's top line, and back.
                if let Some(doc) = v.notebook.clone() {
                    let y = if v.show_source {
                        let mut top = 0.0;
                        let cell = doc
                            .cells
                            .iter()
                            .enumerate()
                            .find(|(i, c)| {
                                top += Self::estimate_nb_cell_height(
                                    c,
                                    v.nb_expanded.contains(i),
                                    line_height,
                                );
                                top > v.scroll_y
                            })
                            .map(|(_, c)| c)
                            .or_else(|| doc.cells.last());
                        // The cell's `# %%` line, above its first.
                        let line = cell.map_or(1, |c| c.proj_line.saturating_sub(1).max(1));
                        (v.row_of(line - 1) as f32 * line_height).min(v.most_scroll(line_height))
                    } else {
                        let line = (v.scroll_y / line_height) as usize + 1;
                        Self::estimate_notebook_offset(&doc, &v.nb_expanded, line, line_height)
                    };
                    v.scroll_x = 0.0;
                    v.scroll_y = y;
                    // Read as its script, its code is its language
                    // server's: started (or sent the script) now, not for
                    // a notebook only looked at as cells.
                    let lsp = match (v.show_source, v.script_lang) {
                        (true, Some(lang)) => self.ensure_lsp(lang),
                        _ => Task::none(),
                    };
                    return Task::batch([
                        operation::scroll_to(
                            ui::code_scroll_id(pane),
                            AbsoluteOffset { x: 0.0, y },
                        ),
                        lsp,
                    ]);
                }
                Task::none()
            }
        }
    }
}

/// The column a jump to `line0` of `v`'s file lands on: the name a
/// definition or symbol jumped to there (`landing`), else the line's start.
fn landing_col(
    landing: &Option<(PathBuf, usize, crate::app::state::LandingAt)>,
    v: &Viewer,
    line0: usize,
) -> usize {
    use crate::app::state::LandingAt;
    use crate::viewer::{Col, PositionEncoding};
    let Some((abs, line, at)) = landing else {
        return 0;
    };
    if *abs != v.abs || *line != line0 {
        return 0;
    }
    let Some(raw) = v.source_line(line0) else {
        return 0;
    };
    match at {
        LandingAt::Char(character, encoding) => Col::from_offset(raw, *character, *encoding).0,
        LandingAt::Name(name) => {
            word_at(raw, name).map_or(0, |at| Col::from_offset(raw, at, PositionEncoding::Utf8).0)
        }
        LandingAt::Match(matcher) => matcher.ranges(raw).first().map_or(0, |&(at, _)| {
            Col::from_offset(raw, at, PositionEncoding::Utf8).0
        }),
    }
}

/// Where `raw` first spells `name` as a whole word, in bytes.
fn word_at(raw: &str, name: &str) -> Option<usize> {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    raw.match_indices(name).map(|(at, _)| at).find(|&at| {
        !word(raw[..at].chars().next_back()) && !word(raw[at + name.len()..].chars().next())
    })
}

/// One way of showing the file on the sheet, of the ones that exclude each
/// other (see [`App::one_file_view`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FileView {
    Skim,
    Diff,
    TimeTravel,
}

/// The diff of a file git does not track yet: its every line added, under
/// the one hunk a new file's diff has.
fn untracked_diff(source: &str) -> Vec<git::DiffLine> {
    let n = source.lines().count();
    let mut lines = vec![git::DiffLine {
        kind: git::DiffKind::Hunk,
        text: format!("@@ -0,0 +1,{n} @@"),
    }];
    // Each with git's own `+`, which the view takes off: a line of its own
    // beginning with a space, `-` or `+` lost that character.
    lines.extend(source.lines().map(|line| git::DiffLine {
        kind: git::DiffKind::Add,
        text: format!("+{line}"),
    }));
    lines
}

/// The code seen shrunk from `was` to the viewer's height now — a panel
/// opened under it, the window made shorter: where to scroll to keep the
/// cursor's line, seen before, in sight, with a couple of lines under it.
/// The bottom panel opening for a fake run hid the very function it was
/// run on, and the margin's card with it.
///
/// `was` is the height measured before (`Viewer::bounds_h`), none before
/// the first measure: nothing was seen in a view never measured.
fn kept_in_sight(v: &Viewer, was: f32, line_height: f32) -> Option<f32> {
    let now = v.viewport_h;
    if was <= 0.0 || now >= was {
        return None;
    }
    let (line, _) = v.caret?;
    let top = v.row_of(line) as f32 * line_height;
    let bottom = top + line_height;
    let seen_before = top >= v.scroll_y && bottom <= v.scroll_y + was;
    (seen_before && bottom > v.scroll_y + now)
        .then(|| (bottom + 2.0 * line_height - now).min(top).max(0.0))
}
