//! The update loop. [`App::update`] runs every message through `dispatch` —
//! the one ownership check every async result and transport event passes
//! (their `Stamp` / transport instance, see `Message::origin`), then the hand-
//! off of each feature's sub-enum to that feature's `update_<feature>` in its
//! own module — and afterwards the post-update hooks that re-derive what the
//! view reads, and the explicit release of a server nothing needs any more.

use crate::app::prelude::*;
use crate::*;

impl App {
    pub(crate) fn update(&mut self, message: Message) -> Task<Message> {
        // Whether the server subscription runs as this message arrives, and
        // over which transport instance (see the end of this function).
        let (served, conn) = (self.wants_server(), self.conn_gen);
        // The pane the time-travel session is drawn in as this message
        // arrives, if any (see the end of this function).
        let time_travel = ui::time_travel_pane(self);
        // The overlay that left the keyboard where it was, as this message
        // arrives (see below).
        let left_focus = ui::active_overlay(self).and_then(|o| o.leaves_focus());
        self.picked_elsewhere(&message);
        // Whether the sidebar shows Search as this message arrives (see
        // below).
        let was_searching = self.sidebar == SidebarTab::Search;
        let task = self.dispatch(message);
        // The roadmap shown is of the project as it is now.
        self.keep_road_fresh();
        self.drop_stale_tree_menu();
        self.drop_stale_data_menu();
        self.drop_stale_page_menu();
        self.drop_stale_picker();
        // What this window's own model calls spent since: counted where it
        // is shown (the server's are counted as their `Usage` comes).
        self.take_local_spent();
        // One such come up — opened by a chord from inside a field, or a
        // question arriving while the user types — takes the keyboard from
        // what is under it: the Ask input left focused under a graph took
        // its Enter, a paid question asked from behind the modal, and the
        // Find box under Settings moved the code to each letter typed.
        // Focusing an id no widget has unfocuses every one.
        let task = match ui::active_overlay(self).and_then(|o| o.leaves_focus()) {
            Some(kind) if left_focus != Some(kind) => Task::batch([
                task,
                operation::focus(iced::widget::Id::new("overlay-holds-no-focus")),
            ]),
            _ => task,
        };
        // Derived from the active pane's document, so it is re-anchored HERE
        // rather than at each of the many handlers that can replace what a
        // pane shows (open, server content, watcher reload, notebook rebuild,
        // split, pane focus). Stamped with the document's identity, so this is
        // a comparison and nothing else when the pane did not change.
        self.sync_find_matches();
        self.sync_trail_collapsed();
        self.sync_lsp_snapshots();
        // A walkthrough step waiting for its file's own symbols (see
        // `settle_walk_anchor`), whichever path this message landed them by.
        let task = match self.settle_walk_anchor() {
            Some(jump) => Task::batch([task, jump]),
            None => task,
        };
        // Things asked one after another, the next waiting on the file the
        // last one opened (see `said_next`).
        let task = match self.said_next() {
            Some(next) => Task::batch([task, next]),
            None => task,
        };
        // And the rest of the commands the agent asked for in one call.
        let task = match self.window_commands_next() {
            Some(next) => Task::batch([task, next]),
            None => task,
        };
        // The first-run question about updates, once nothing else asks.
        let task = match self.ask_update_consent() {
            Some(ask) => Task::batch([task, ask]),
            None => task,
        };
        // A search's count is said on the status line for the Search view
        // it counts: the view left, it goes, and the line says what is
        // open again, whichever message changed the view.
        if was_searching
            && self.sidebar != SidebarTab::Search
            && self
                .proj
                .search
                .said
                .as_deref()
                .is_some_and(|said| self.status == said)
        {
            self.status.clear();
        }
        // A notice on the status line is timed from when it was first said,
        // whichever message said it.
        self.note_status();
        // The question's field holds the question, however it was set.
        self.sync_ask_editor();
        // Ask's menu of sessions is put away when something comes up over
        // the window: drawn over everything, it stayed above the palette or a
        // question, took its clicks — and, open, held that question's Allow.
        // As it comes up, not while it is: the tour lets the card be used,
        // and its toggle opened and shut the menu in one go. Closed, its
        // search goes too.
        let covered = self.tutorial.is_some()
            || ui::active_overlay(self).is_some_and(|o| !matches!(o, ui::ActiveOverlay::Hover(_)));
        if covered && !self.ask_menu_covered && self.ask_sessions_menu {
            self.ask_sessions_menu = false;
            self.ask_sessions_query.clear();
        }
        self.ask_menu_covered = covered;
        // The margin's Goals follow the cursor in a Lean file.
        let task = match self.sync_lean_goals() {
            Some(goals) => Task::batch([task, goals]),
            None => task,
        };
        // And what the declaration there states, read from the file.
        let task = match self.sync_lean_statement() {
            Some(statement) => Task::batch([task, statement]),
            None => task,
        };
        // A doc page's comments with mathematics in them: typeset.
        let task = match self.sync_doc_math() {
            Some(math) => Task::batch([task, math]),
            None => task,
        };
        // And a markdown file's formulas.
        let task = match self.sync_markdown_math() {
            Some(math) => Task::batch([task, math]),
            None => task,
        };
        // The pages read, made, and scrolled to where they are to be.
        let task = match self.sync_pages() {
            Some(pages) => Task::batch([task, pages]),
            None => task,
        };
        // Typst's server told which file the one being read is a part of.
        let task = match self.sync_typst_main() {
            Some(told) => Task::batch([task, told]),
            None => task,
        };
        // A document's source and its PDF, each where the other is.
        let task = match self.sync_pdf() {
            Some(synced) => Task::batch([task, synced]),
            None => task,
        };
        // The margin's History lists the commits of the file being read.
        // Batched only when it asks: a batch is a task even of none, and an
        // update that asks for nothing returns none.
        let task = match self.sync_margin_history() {
            Some(history) => Task::batch([task, history]),
            None => task,
        };
        // The margin's note says what is explained of it now.
        let task = match self.sync_shown_note() {
            Some(note) => Task::batch([task, note]),
            None => task,
        };
        // The Imports view is of the file being read.
        self.sync_import_tree();
        // The Call hierarchy is of the function being read.
        let task = match self.sync_call_hierarchy() {
            Some(trace) => Task::batch([task, trace]),
            None => task,
        };
        // What a page shows of the project's files is read again when
        // they change under it.
        let task = match self.sync_read_pages() {
            Some(read) => Task::batch([task, read]),
            None => task,
        };
        // What was pressed on a plugin's page is wanted while it is there.
        self.sync_presses();
        // A plugin's view in the sidebar is of the project's files and
        // its plugin's copy as they are.
        let task = match self.sync_side_view() {
            Some(built) => Task::batch([task, built]),
            None => task,
        };
        // A value trace whose code changed is made again.
        let task = match self.sync_flow() {
            Some(trace) => Task::batch([task, trace]),
            None => task,
        };
        // The Files view shows where the file being read is, and what the
        // working tree changes.
        let task = match self.sync_tree_reveal() {
            Some(reveal) => Task::batch([task, reveal]),
            None => task,
        };
        // And, asked for, what each open folder has that the project
        // leaves out.
        let task = match self.sync_left_out() {
            Some(read) => Task::batch([task, read]),
            None => task,
        };
        // The Outline, where the reader is in the file.
        let task = match self.sync_outline() {
            Some(kept) => Task::batch([task, kept]),
            None => task,
        };
        let task = match self.sync_git_status() {
            Some(read) => Task::batch([task, read]),
            None => task,
        };
        // The tree's keyboard does not outlast the tree on screen.
        self.sync_tree_focus();
        // A menu gone: its ring with it, and the keys back where they were.
        let task = match self.sync_menu_keys() {
            Some(back) => Task::batch([task, back]),
            None => task,
        };
        // The pictures on the web of the documents on screen, downloaded.
        self.sync_overview_flow();
        let task = match self.sync_web_pictures() {
            Some(download) => Task::batch([task, download]),
            None => task,
        };
        // The pictures of the people whose commits the history lists.
        let task = match self.sync_faces() {
            Some(asked) => Task::batch([task, asked]),
            None => task,
        };
        // The status bar names the branch checked out.
        let task = match self.sync_head() {
            Some(read) => Task::batch([task, read]),
            None => task,
        };
        // The history read anew when the project's newest commit moved.
        let task = match self.sync_repo_tip() {
            Some(read) => Task::batch([task, read]),
            None => task,
        };
        // The History view reads what it shows once it shows and has not
        // asked: a new project, the sidebar back on it, a tutorial's sample
        // put away. It stayed on "Reading the history…".
        let task = if self.history_unread() {
            Task::batch([task, self.sync_history()])
        } else {
            task
        };
        // A page put away from over the code: the code where it was.
        let task = match self.sync_panes_uncovered() {
            Some(scroll) => Task::batch([task, scroll]),
            None => task,
        };
        // An answer that came with Ask put away is read once its card is
        // open, whichever way it was opened.
        if self.ask_view.is_open() {
            self.proj.ask_unread = false;
        }
        // A question queued while an answer came in is asked once nothing is
        // answering, whichever message ended the answer.
        let task = match self.send_next_queued() {
            Some(ask) => Task::batch([task, ask]),
            None => task,
        };
        // A call-graph refinement holding files — or a full pass held — for
        // a language server starting or loading the project (see
        // `settle_refine_wait`), whichever message readied it.
        let task = match self.settle_refine_wait() {
            Some(refine) => Task::batch([task, refine]),
            None => task,
        };
        // The Call Graph's calls, checked with the language servers once
        // they can be, whichever message made it so.
        let task = match self.check_calls_unasked() {
            Some(check) => Task::batch([task, check]),
            None => task,
        };
        // The server's lifetime, made explicit. The subscription runs only
        // while `wants_server` holds; when this message made it stop holding —
        // on the same transport instance (a message that switched or dropped
        // the transport has already torn it down and moved `conn_gen` on) —
        // iced drops the stream after this update, and a dropped stream sends
        // nothing: no `ServerMsg::Disconnected` would ever arrive, and the link
        // would keep naming a writer that is gone. So the app emits that
        // disconnect itself, through the one handler every disconnect takes.
        let task = if served && !self.wants_server() && self.conn_gen == conn {
            let released = self.dispatch(Message::Server(ServerMsg::Disconnected {
                conn,
                reason: Some(crate::app::server::SERVER_RELEASED.into()),
            }));
            Task::batch([task, released])
        } else {
            task
        };
        // Moving the time-travel session to another pane, off the screen or
        // back onto it — which a focus switch, a page over the panes or the
        // split can do, whatever the message — rebuilds the views it swaps
        // at the top. Here, once, rather than at each of those handlers:
        // they are put back where their readers left them.
        let task = match self.reseat_time_travel(time_travel) {
            Some(reseat) => Task::batch([task, reseat]),
            None => task,
        };
        // The question within reach, whatever brought it there: one asked,
        // replaced, or uncovered — by an answer to the modal over it, the
        // tour ending, the window coming back.
        match self.track_question() {
            Some(enable) => Task::batch([task, enable]),
            None => task,
        }
    }

    /// The question whose Allow the user can reach now (see
    /// [`crate::app::model::Asking`]): the overlay on top, with no tour over
    /// it, in the window that has the focus.
    pub(crate) fn question_on_screen(&self) -> Option<crate::app::model::Question> {
        // A widget's own overlay — a picker's menu, a tooltip — is drawn
        // over everything, modals and the tour included, and may hide any
        // question: none is within reach until it goes, and each waits anew.
        // (Not a question's own tooltip where the pointer rests on it: see
        // `ui::placed::watch_overlays`.)
        if self.tutorial.is_some() || !self.window_focused || self.overlay_open {
            return None;
        }
        self.question_shown()
    }

    /// The question the window shows — within the user's reach or not
    /// ([`App::question_on_screen`]): the overlay on top, or the approval
    /// card in the Ask panel.
    pub(crate) fn question_shown(&self) -> Option<crate::app::model::Question> {
        use crate::app::model::Question;
        use crate::ui::ActiveOverlay as O;
        match ui::active_overlay(self) {
            Some(O::Consent(root)) => Some(Question::Project(root.to_path_buf())),
            Some(O::LspCommand(_, number, _)) => Some(Question::LspCommand(number)),
            Some(O::LspConsent(_, number, _)) => Some(Question::LspConsent(number)),
            Some(O::PluginInstall(_, number, _)) => Some(Question::Plugin(number)),
            Some(O::Connect) => self.connect_question(),
            // Nothing over the window: the approval card pinned in the Ask
            // panel, while the panel shows. A hover's peek counts as over
            // it — one opened over the panel hides it, and Esc took it away
            // from under a pointer resting on an Allow — and its delay
            // starts when the peek goes. The cards are answered in turn, so
            // the next one coming up where the last was answered waits too.
            None => self
                .ask_view
                .is_open()
                .then(|| self.first_approval())
                .flatten()
                .map(|(turn, approval)| Question::Approval {
                    stream: turn.stream,
                    key: approval.key,
                }),
            Some(_) => None,
        }
    }

    /// The question waiting on the user's answer, shown or not — under
    /// Settings or a menu, behind a tour, in an Ask panel put away: what a
    /// "yes" said now may be meant for, and must never be sent on to Ask
    /// as a question. The one shown ([`App::question_shown`]), else the
    /// first of [`App::questions_waiting`].
    pub(crate) fn question_pending(&self) -> Option<crate::app::model::Question> {
        self.question_shown()
            .or_else(|| self.questions_waiting().into_iter().next())
    }

    /// Every question waiting on the user's answer, shown or not, in the
    /// order they are put: the project's sheet, a language server's command,
    /// then its download or build, a plugin's install, the connect sheet's,
    /// then the agent's tool call — each queue's first, the one it asks now.
    pub(crate) fn questions_waiting(&self) -> Vec<crate::app::model::Question> {
        use crate::app::model::Question;
        let mut waiting = Vec::new();
        waiting.extend(self.pending_consent.clone().map(Question::Project));
        waiting.extend(
            self.proj
                .pending_lsp_command
                .asked()
                .map(Question::LspCommand),
        );
        waiting.extend(
            self.proj
                .pending_lsp_consent
                .asked()
                .map(Question::LspConsent),
        );
        waiting.extend(self.plugins.install.asked().map(Question::Plugin));
        waiting.extend(self.connect_question());
        waiting.extend(
            self.first_approval()
                .map(|(turn, approval)| Question::Approval {
                    stream: turn.stream,
                    key: approval.key,
                }),
        );
        waiting
    }

    /// The question connecting asks, if it asks one: trust a new host, or
    /// forget a changed host key.
    pub(crate) fn connect_question(&self) -> Option<crate::app::model::Question> {
        use crate::app::model::Question;
        match self.connect.as_ref().map(|c| &c.stage) {
            Some(ConnectStage::TrustHost { key, .. }) => {
                Some(Question::TrustHost(key.fingerprint.clone()))
            }
            Some(ConnectStage::HostKeyChanged { forget_host, .. }) => {
                Some(Question::ForgetHostKey(forget_host.clone()))
            }
            _ => None,
        }
    }

    /// The tool call the Ask panel asks about — the first a running turn
    /// waits on (a turn that ended waits for no answer) — and its turn.
    pub(crate) fn first_approval(
        &self,
    ) -> Option<(&crate::app::model::AskTurn, &crate::app::model::Approval)> {
        self.proj
            .ask_turns
            .iter()
            .filter(|t| t.streaming)
            .find_map(|turn| Some((turn, turn.extras.approvals.first()?)))
    }

    /// Whether an Allow given to `question` counts: it is the question
    /// within reach, and has been for the delay, all of its answers in view
    /// where they are for as long (`ui::placed`).
    pub(crate) fn may_allow(&self, question: &crate::app::model::Question) -> bool {
        let asking = &self.asking;
        self.question_on_screen().as_ref() == Some(question)
            && (asking.delay.is_zero()
                || (asking.question.as_ref() == Some(question)
                    && asking.since.elapsed() >= asking.delay
                    && asking.places.iter().any(|p| {
                        &p.question == question
                            && p.place.is_some()
                            && p.since.elapsed() >= asking.delay
                    })))
    }

    /// Whether `question`'s Allow is drawn — and felt, under the pointer —
    /// as a button to press, counting yet or not ([`App::may_allow`]). The
    /// gate's waits are not drawn: a question come up, its window raised,
    /// dragged or resized, a menu or the tour gone from over it — each
    /// holds its answers for a moment, and each faded them and brought
    /// them back, which read as something gone wrong with the buttons. A
    /// press made in such a moment goes nowhere, as it did, and the next
    /// one answers. Two things do show, since they last and a press would
    /// keep going nowhere: not all of its answers in view, for as long as
    /// a wait is; and the pointer moving over it where the window cannot
    /// tell it moved, where a press at once is the usual one.
    pub(crate) fn looks_ready(&self, question: &crate::app::model::Question) -> bool {
        let asking = &self.asking;
        let cut = asking.places.iter().any(|p| {
            &p.question == question && p.place.is_none() && p.since.elapsed() >= asking.delay
        });
        let armed = asking
            .armed
            .as_ref()
            .is_some_and(|(q, at)| q == question && at.elapsed() < asking.delay);
        !cut && !armed
    }

    /// What `question`'s view needs of the gate ([`crate::ui::placed::Asked`]).
    pub(crate) fn asked(&self, question: crate::app::model::Question) -> crate::ui::placed::Asked {
        let known = self
            .asking
            .places
            .iter()
            .find(|p| p.question == question)
            .map(|p| p.place);
        crate::ui::placed::Asked {
            ready: self.may_allow(&question),
            lit: self.looks_ready(&question),
            report: Some((question, known)),
            arm: self.arm_on_enter,
        }
    }

    /// The pointer moved over `question` where nothing tells the window it
    /// moved (`App::arm_on_enter`): its delay counts from now, as a move's
    /// would, and the redraw that enables its Allow once it is over is
    /// returned.
    fn on_armed(&mut self, question: crate::app::model::Question) -> Task<Message> {
        let Some(placement) = self
            .asking
            .places
            .iter_mut()
            .find(|p| p.question == question)
        else {
            return Task::none();
        };
        let now = std::time::Instant::now();
        placement.since = now;
        self.asking.armed = Some((question, now));
        let delay = self.asking.delay;
        if delay.is_zero() {
            return Task::none();
        }
        self.wake_after(delay)
    }

    /// The approval card's answers turned to `page`: others are under the
    /// pointer now, in a card perhaps of another height. It is placed anew,
    /// as one come up is: read from where the next view reports it, and —
    /// that report the page's first — the bottom panel opened to fit it if
    /// it does not (`on_placed`).
    pub(crate) fn on_answers_page(
        &mut self,
        stream: u64,
        key: crate::app::model::ApprovalKey,
        page: usize,
    ) -> Task<Message> {
        let question = crate::app::model::Question::Approval { stream, key };
        self.asking.places.retain(|p| p.question != question);
        if self.asking.raised_for.as_ref() == Some(&question) {
            self.asking.raised_for = None;
        }
        self.asking.answers_page = Some((question, page));
        Task::none()
    }

    /// The redraw that enables an Allow once its delay is over, `delay`
    /// from now — one waiting at a time: asked for again before it comes, it
    /// comes when the latest asked (`on_question_wake`), so a stream of
    /// pointer moves wakes the window once, not once each.
    fn wake_after(&mut self, delay: std::time::Duration) -> Task<Message> {
        self.asking.wake_due = Some(std::time::Instant::now() + delay);
        if self.asking.wake_waiting {
            return Task::none();
        }
        self.asking.wake_waiting = true;
        Task::perform(async move { tokio::time::sleep(delay).await }, |()| {
            Message::QuestionWake
        })
    }

    /// The redraw [`App::wake_after`] asked for: there, or asked for later
    /// since — then waited for again, for what is left.
    pub(crate) fn on_question_wake(&mut self) -> Task<Message> {
        self.asking.wake_waiting = false;
        let Some(due) = self.asking.wake_due else {
            return Task::none();
        };
        let left = due.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            self.asking.wake_due = None;
            return Task::none();
        }
        self.asking.wake_waiting = true;
        Task::perform(async move { tokio::time::sleep(left).await }, |()| {
            Message::QuestionWake
        })
    }

    /// `question`'s answers laid out at `place` now: a move counts its
    /// delay from now, and the redraw that enables its Allow once the delay
    /// is over is returned.
    fn on_placed(
        &mut self,
        question: crate::app::model::Question,
        place: Option<iced::Rectangle>,
    ) -> Task<Message> {
        use crate::app::model::{MAX_PLACEMENTS, Placement};
        if self
            .asking
            .places
            .iter()
            .any(|p| p.question == question && p.place == place)
        {
            return Task::none();
        }
        // An approval card first drawn in an Ask card too low to show all
        // of it — its answers out of reach, in a short window — opens the
        // Ask window large, where it fits. Its first report only: one the
        // user makes small again once opened stays small.
        if matches!(question, crate::app::model::Question::Approval { .. })
            && self.asking.raised_for.as_ref() != Some(&question)
        {
            self.asking.raised_for = Some(question.clone());
            if place.is_none() && self.ask_view == AskView::Compact {
                self.ask_view = AskView::Expanded;
            }
        }
        let places = &mut self.asking.places;
        places.retain(|p| p.question != question);
        places.push(Placement {
            question,
            place,
            since: std::time::Instant::now(),
        });
        // The oldest go: only the few drawn now report, and one gone that
        // is drawn again reports anew.
        if places.len() > MAX_PLACEMENTS {
            places.remove(0);
        }
        // The redraw once the delay is over: its Allow counting where it
        // is in view, drawn as out of reach where it still is not
        // (`App::looks_ready`).
        let delay = self.asking.delay;
        if delay.is_zero() {
            return Task::none();
        }
        Task::perform(async move { tokio::time::sleep(delay).await }, |()| {
            Message::Noop
        })
    }

    /// Note the question within reach now: one that was not counts its delay
    /// from now, and the redraw that enables its Allow once the delay is over
    /// is returned.
    fn track_question(&mut self) -> Option<Task<Message>> {
        let on_screen = self.question_on_screen();
        if on_screen == self.asking.question {
            return None;
        }
        self.asking.question = on_screen;
        self.asking.since = std::time::Instant::now();
        let delay = self.asking.delay;
        (self.asking.question.is_some() && !delay.is_zero()).then(|| {
            // Built inside the future: a timer needs the runtime, which the
            // update loop is not running on.
            Task::perform(async move { tokio::time::sleep(delay).await }, |()| {
                Message::Noop
            })
        })
    }

    fn dispatch(&mut self, message: Message) -> Task<Message> {
        // The ONE ownership check every asynchronous message passes before
        // any handler sees it: an async result from a project instance (or,
        // when transport-bound, a transport) this window has since left, or a
        // transport event from a dead or replaced transport, is dropped here
        // (see `Stamp`). A late Connected would install the old host's request
        // channel, a late Disconnected would tear down a healthy transport,
        // and a late result would apply another project's state — the
        // handlers below keep only their feature-local sequence checks.
        if let Some(origin) = message.origin()
            && !self.owns_origin(origin)
        {
            #[cfg(test)]
            {
                self.stale_dropped += 1;
            }
            return Task::none();
        }
        // Any action picked from the toolbar "More" menu dismisses it — every
        // row's action, from the one list of what the rows emit (see
        // `tutorial::closes_tools_menu`), not a partial whitelist here.
        if self.show_tools_menu && crate::app::tutorial::closes_tools_menu(&message) {
            self.show_tools_menu = false;
        }
        // And from the Run menu: each of its rows.
        if self.show_run_menu && crate::ui::closes_run_menu(&message) {
            self.show_run_menu = false;
        }
        // So does a pick from the app menu. The View menu's rows are
        // switches, and stay up as they are flipped, several in a row: it
        // goes as a click away from it, or Escape, puts it away.
        if self.show_app_menu && crate::ui::closes_app_menu(&message) {
            self.show_app_menu = false;
        }
        self.settle_terminal_keys();
        self.settle_walk_panel();
        match message {
            Message::Server(message) => self.update_server(message),
            Message::Connect(message) => self.update_connect(message),
            Message::Project(message) => self.update_project(message),
            Message::Watch(message) => self.update_watch(message),
            Message::Editor(message) => self.update_editor(message),
            Message::Hover(message) => self.update_hover(message),
            Message::Nav(message) => self.update_nav(message),
            Message::Reading(message) => self.update_reading(message),
            Message::Calls(message) => self.update_calls(message),
            Message::History(message) => self.update_history(message),
            Message::Flow(message) => self.update_flow(message),
            Message::Graph(message) => self.update_graph(message),
            Message::Explain(message) => self.update_explain(message),
            Message::Content(message) => self.update_content(message),
            Message::Overview(message) => self.update_overview(message),
            Message::Walk(message) => self.update_walk(message),
            Message::Semantic(message) => self.update_semantic(message),
            Message::Ask(message) => self.update_ask(message),
            Message::Integrations(message) => self.update_integrations(message),
            Message::Languages(message) => self.update_languages(message),
            Message::TimeTravel(message) => self.update_time_travel(message),
            Message::Debug(message) => self.update_debug(message),
            Message::Lsp(message) => self.update_lsp(message),
            Message::Docs(message) => self.update_docs(message),
            Message::Glossary(message) => self.update_glossary(message),
            Message::Settings(message) => self.update_settings(message),
            Message::Updater(message) => self.update_updater(message),
            Message::Usage(message) => self.update_usage(message),
            Message::Window(message) => self.update_window(message),
            Message::Tutorial(message) => self.update_tutorial(message),
            Message::Voice(message) => self.update_voice(message),
            Message::Fake(message) => self.update_fake(message),
            Message::Plugin(message) => self.update_plugins(message),
            Message::Proof(message) => self.update_proof(message),
            Message::Weak(message) => self.update_weak(message),
            Message::Arch(message) => self.update_arch(message),
            Message::Road(message) => self.update_road(message),
            Message::Terminal(message) => self.update_terminal(message),
            Message::Picker(message) => self.update_picker(message),
            Message::Tick => self.on_tick(),
            Message::Noop => Task::none(),
            Message::Placed { question, place } => self.on_placed(question, place),
            Message::Armed(question) => self.on_armed(question),
            Message::QuestionWake => self.on_question_wake(),
            Message::OverlayOpen(open) => {
                self.overlay_open = open;
                Task::none()
            }
        }
    }
}

impl App {
    /// A data file's menu, put away once the file is no longer what is
    /// shown, or another overlay has come up over it.
    fn drop_stale_data_menu(&mut self) {
        let Some(menu) = self.proj.data_menu else {
            return;
        };
        let on_top = matches!(
            ui::active_overlay(self),
            Some(ui::ActiveOverlay::DataMenu(_))
        );
        if !on_top || self.proj.active != menu.pane || ui::data_on_screen(self).is_none() {
            self.proj.data_menu = None;
        }
    }

    /// The same of a PDF's page.
    fn drop_stale_page_menu(&mut self) {
        let Some(menu) = self.proj.sync.menu else {
            return;
        };
        let on_top = matches!(
            ui::active_overlay(self),
            Some(ui::ActiveOverlay::PageMenu(_))
        );
        let shown = self.active_viewer().is_some_and(|v| v.media.is_some());
        if !on_top || self.proj.active != menu.pane || !shown {
            self.proj.sync.menu = None;
        }
    }

    /// The file tree's menu, put away once what it was opened over is
    /// gone — the Files view hidden or left — or another overlay has come
    /// up over it: it stayed, came back when that one closed, and acted on
    /// a row no longer shown.
    fn drop_stale_tree_menu(&mut self) {
        if self.proj.tree_menu.is_none() {
            return;
        }
        let files_shown = self.show_left_sidebar && self.sidebar == crate::SidebarTab::Files;
        let on_top = matches!(
            ui::active_overlay(self),
            Some(ui::ActiveOverlay::TreeMenu(_))
        );
        if !files_shown || !on_top {
            self.proj.tree_menu = None;
            self.proj.tree_menu_for = None;
        }
    }
}
