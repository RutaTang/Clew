//! The App model: the window-level [`App`], the [`ProjectSession`] that holds
//! everything scoped to the open project (replaced whole when the project is
//! left or the transport switches) with its per-transport [`ProjectLink`],
//! and the per-domain state sub-structs they are made of.

use clew_core::statefile::StoreError;

use crate::app::prelude::*;
use crate::*;

/// Work the app layer has in flight for the CURRENT project, beyond the busy
/// flags the views read. Part of the [`ProjectSession`], so it goes with the
/// project, and the task handles it holds are abort-on-drop: leaving a
/// project cancels every task named here by construction — there is no
/// hand-maintained list of what to stop, and a field added here is dropped
/// (and its task aborted) without anyone having to remember a teardown site.
/// Where on its line a jump lands (`landing`).
#[derive(Debug, Clone)]
pub enum LandingAt {
    /// The character a language server named, in its position encoding.
    Char(usize, crate::viewer::PositionEncoding),
    /// The first place the line spells this name as a word.
    Name(String),
    /// Where the search first matched the line: a result opened at the
    /// line's start, lighting whatever word stood there, and the reader
    /// had to find the match along the line again.
    Match(clew_core::search::PreviewMatcher),
}

#[derive(Default, Debug)]
pub struct InFlight {
    /// The Ask answer streaming from the provider on THIS machine (the client
    /// AI endpoint): its stream id and an abort-on-drop handle to its pump.
    /// Aborting drops the pump's receiver, which is what the blocking
    /// provider call polls to stop (`llm::complete_chat_stream`'s cancel
    /// check), so the answer stops being generated — and billed.
    pub ask_local: Option<(u64, iced::task::Handle)>,
    /// A retrieval-mode question whose embedding is being computed: the stream
    /// id minted for it at submit (`AskMsg::Retrieved::stream`), and the
    /// guard its embeddings request polls. Retiring the question — Stop, Ask
    /// Clear, the project left — drops the guard, which gives the request up
    /// then and there, its connection with it.
    pub ask_retrieval: Option<(u64, RaiseOnDrop)>,
    /// The semantic search whose query is being embedded: the guard its
    /// request polls. A newer search takes its place, and leaving the
    /// project drops it — either way the request is given up, rather than
    /// waited out for an answer nobody will read.
    pub semantic_search: Option<RaiseOnDrop>,
    /// The semantic-index build running: an abort-on-drop handle to its task.
    /// Leaving the project aborts it, and the embeddings requests with it
    /// (`AiClient::embed`), instead of embedding — and billing — the rest of
    /// a project the window has left.
    pub embed_build: Option<iced::task::Handle>,
    /// A retrieval-mode question whose context is being assembled off the UI
    /// thread (`AskMsg::ContextReady` starts its stream).
    pub ask_context: Option<PendingAsk>,
    /// Per language, the repository command a background staging approved
    /// and staged, with the configuration it was staged for — so the start
    /// that follows need not hash the command file a second time on the UI
    /// thread (see `App::approved_init_options`).
    pub lsp_staged: HashMap<String, (lsp::config::EffectiveServer, PathBuf)>,
    /// The project's persisted state is being read (`ProjectMsg::StateLoaded` not
    /// applied yet). While set, the stores it will fill must not be written
    /// wholesale from their empty placeholders.
    pub state_loading: bool,
    /// The project's persisted state could not be read at all (the read
    /// failed as a whole): the wholesale trail write stays off for the
    /// session, since the trail in memory is not the stored one.
    pub state_unread: bool,
    /// Per-project stores (by `.clew/` rel) the user changed while that load
    /// was in flight: their in-memory copy is newer than what the load read,
    /// so the load leaves them alone.
    pub state_touched: HashSet<&'static str>,
    /// The files read as the project was opened that were left alone: said
    /// with those that load finds.
    pub unused: Unused,
    /// Languages whose language server was asked for before `lsp.toml` had
    /// loaded, or before the user's choices for the project had; started
    /// once both have, against the project's real config.
    pub deferred_lsp: Vec<String>,
    /// The user's choices for the project's languages are being read
    /// (`App::load_language_choices`): no language server starts before
    /// they are known, as the one started would not have them.
    pub choices_loading: bool,
    /// A question waiting for its MCP servers' tools before its agent turn
    /// starts: the token minted for it (`AskMsg::McpGathered::token`). Stop
    /// and Ask Clear drop it, and the gathered tools then start nothing.
    pub ask_gather: Option<u64>,
    /// The MCP tool calls running for agent turns, by `(stream, call)`:
    /// abort-on-drop handles, so a Stop — or the project left — drops the
    /// call, which cancels it on the server.
    pub mcp_calls: HashMap<(u64, u64), iced::task::Handle>,
}

/// The files of the project's saved state this clew leaves alone, and why
/// (`clew_core::kept`): said together, in the status line.
#[derive(Default, Debug)]
pub struct Unused {
    /// Those of a later clew, by their names.
    newer: Vec<String>,
    /// Those that cannot be read: which, and why.
    unread: Vec<String>,
}

impl Unused {
    /// `file`, by its path, is left alone for `why`.
    pub(crate) fn add(&mut self, file: &Path, why: &StoreError) {
        match why {
            StoreError::NewerSchema { .. } => {
                let name = file.file_name().unwrap_or(file.as_os_str());
                self.newer.push(name.to_string_lossy().into_owned());
            }
            why => self.add_unread(crate::i18n::message(&why.at(file))),
        }
    }

    /// One more that cannot be read, which and why said in `problem`.
    pub(crate) fn add_unread(&mut self, problem: String) {
        self.unread.push(problem);
    }

    /// These, and then `more`.
    pub(crate) fn and(mut self, more: Unused) -> Unused {
        self.newer.extend(more.newer);
        self.unread.extend(more.unread);
        self
    }

    /// Of clew's own files, not a project's. Read as none, they were as good
    /// as lost — no folders to go back to, no hosts, no plugins — and
    /// nothing said they are still there.
    pub(crate) fn at_start() -> Unused {
        let mut unused = Unused::default();
        let Some(data) = clew_core::lsp::store::data_root() else {
            return unused;
        };
        if let Err(settings) = clew_core::globalconfig::read() {
            unused.add_unread(crate::i18n::message(&settings));
        }
        let found = [
            crate::app::recent::store().and_then(|at| crate::app::recent::load_checked(&at).err()),
            crate::connect::load_checked().err(),
            clew_core::trust::Trust::load_checked().err(),
            lsp::choices::unused(),
            clew_core::mcp::oauth::unused(),
            clew_plugin::store::Store::load_checked(&data).err(),
            clew_plugin::tokens::unused(&data),
        ];
        for (file, why) in found.into_iter().flatten() {
            unused.add(&file, &why);
        }
        unused
    }

    /// What the status line says of them: nothing where there is none.
    pub(crate) fn said(&self) -> Option<String> {
        let newer = (!self.newer.is_empty()).then(|| {
            tr!(
                "Some saved state is from a newer Clew and was left as is ({files}). Update Clew to use it.",
                files = self.newer.join(", ")
            )
        });
        let unread = (!self.unread.is_empty()).then(|| {
            tr!(
                "Some saved state could not be read and was left as is ({problems}). Fix or remove the file to use it.",
                problems = self.unread.join("; ")
            )
        });
        match (newer, unread) {
            (Some(newer), Some(unread)) => Some(crate::i18n::sentences(&newer, &unread)),
            (newer, unread) => newer.or(unread),
        }
    }
}

/// The explanation cache, shared copy-on-write. A project's cache runs to
/// thousands of entries, and background work (an explain pass's reuse
/// baseline, a merge into the derived store) needs a snapshot of it: cloning
/// this is O(1), where cloning the map on the UI thread stalled every window.
/// Reading goes through `Deref`; a change goes through `DerefMut`, which
/// copies the map only while a snapshot is still held elsewhere.
#[derive(Default, Clone, Debug)]
pub struct SharedCache(Arc<explain::Cache>);

impl std::ops::Deref for SharedCache {
    type Target = explain::Cache;
    fn deref(&self) -> &explain::Cache {
        &self.0
    }
}

impl std::ops::DerefMut for SharedCache {
    fn deref_mut(&mut self) -> &mut explain::Cache {
        Arc::make_mut(&mut self.0)
    }
}

impl From<explain::Cache> for SharedCache {
    fn from(cache: explain::Cache) -> Self {
        SharedCache(Arc::new(cache))
    }
}

impl<'a> IntoIterator for &'a SharedCache {
    type Item = (&'a explain::Node, &'a explain::Cached);
    type IntoIter = std::collections::hash_map::Iter<'a, explain::Node, explain::Cached>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

/// A window's saves of its explanation cache, shared between the window and
/// the task that runs them one at a time (`App::persist_explain`). The saves
/// are the task's: a save asked for while it runs joins its queue, and runs
/// after the one out — whatever becomes of the window meanwhile.
#[derive(Debug, Clone, Default)]
pub struct SaveChain(Arc<std::sync::Mutex<SaveQueue>>);

impl SaveChain {
    /// A chain whose task has not finished: it takes more saves.
    pub(crate) fn open() -> SaveChain {
        SaveChain(Arc::new(std::sync::Mutex::new(SaveQueue {
            open: true,
            ..SaveQueue::default()
        })))
    }

    /// The queue. A panic elsewhere while it was held leaves it whole: each
    /// change to it is a single assignment.
    pub(crate) fn lock(&self) -> std::sync::MutexGuard<'_, SaveQueue> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether `other` is this very chain.
    pub(crate) fn is(&self, other: &SaveChain) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// What a [`SaveChain`] holds.
#[derive(Debug, Default)]
pub struct SaveQueue {
    /// Whether the task still takes saves. Once it has finished, a save asked
    /// for starts a task of its own.
    pub(crate) open: bool,
    /// The save asked for while one was out, which runs next.
    pub(crate) next: Option<QueuedSave>,
    /// What a save that failed carried and no later save took: handed back to
    /// the window when the chain's end lands (`ExplainMsg::Persisted`), or
    /// carried by the next save the window starts before that.
    pub(crate) left: explain::Unsaved,
}

/// A save that waits for the one out: every change asked to be saved since,
/// and the window's cache and its sequence number as they were when last
/// asked.
#[derive(Debug)]
pub struct QueuedSave {
    pub(crate) changes: explain::Unsaved,
    pub(crate) mine: SharedCache,
    pub(crate) seq: u64,
}

/// A retrieval-mode Ask question waiting for its context (see
/// `InFlight::ask_context`).
#[derive(Debug)]
pub struct PendingAsk {
    pub stream: u64,
    pub question: String,
    pub sources: Vec<(explain::Node, f32)>,
    /// The question was said aloud: its answer is read aloud.
    pub spoken: bool,
}

/// The debugger (DAP client): the active session, plus the breakpoints and
/// watch expressions that persist independently of any running session.
#[derive(Default)]
pub struct DebugState {
    /// The active debug session (DAP), if any.
    pub session: Option<DebugSession>,
    /// Each page run's own web server, by its run's tab: it serves the page
    /// while the run goes on, and stops as the run ends.
    pub page_servers: HashMap<u64, clew_core::pageserver::PageServer>,
    /// The session ended by the reader's Stop, not by itself: its output
    /// says it was stopped, not that the program printed nothing.
    pub stopped_by_reader: bool,
    /// The session was started by Run, not Debug: the program runs
    /// without the debugger — the adapter is told `noDebug`, and no
    /// breakpoint is set in it, there at the start or added later.
    pub no_debug: bool,
    /// How the run was asked for beyond its program: a Rust program Cargo
    /// builds first, one test (Run Test) — what Run Again runs again, and
    /// what its end is said as ("Test adds passed"). `None` for a run of
    /// the launch file's program or a script as it is.
    pub plan: Option<crate::app::runplan::RunPlan>,
    /// What the run was asked for from Run's menu, or by Run with nothing
    /// chosen: its row and what the reader gave it — what Run Again asks
    /// for again, and what its header's settings are of. `None` for a run
    /// asked for another way (a test, a margin ▶).
    pub ran: Option<crate::app::runchoice::Asked>,
    /// What is being asked for while a run starts ([`App::run_choice`]):
    /// read as it starts, and kept as its [`Self::ran`]. Not a run's own:
    /// it stays as the run on screen is put aside for the new one.
    pub asking: Option<crate::app::runchoice::Asked>,
    /// The test Run Test or Debug Test was asked for (its 1-based line, and
    /// whether to run it without the debugger) while the project's
    /// dependencies were being installed: asked for again once they are.
    pub retry_test: Option<(usize, bool)>,
    /// The last run's stops, in order (see [`TraceStop`]): what the program
    /// actually did, kept after the session ends so a walkthrough can be
    /// made of it; cleared when the next run starts.
    pub trace: Vec<TraceStop>,
    /// Bumped with every change to `trace`: what views derived from it are
    /// keyed by.
    pub trace_rev: u64,
    /// The trace hit [`MAX_TRACE_STOPS`] and stopped recording.
    pub trace_cut: bool,
    /// The program the trace is of, by its file name, for labels.
    pub trace_program: Option<String>,
    /// Why the program last stopped (the adapter's reason), for the stop
    /// the trace records once its stack arrives.
    pub pending_reason: String,
    /// Where the Step Over in flight started: a step that stops further
    /// along the same line of the same frame steps on (see
    /// [`crate::app::model::StepFrom`]).
    pub step_from: Option<crate::app::model::StepFrom>,
    /// The file whose breakpoint on the stopped line the step in flight
    /// was taken from, to be given back at the next stop (see
    /// `App::debug_control`, rdbg's steps).
    pub lifted_bp: Option<std::path::PathBuf>,
    /// What the debugger last put on the status line about the run —
    /// "Debugger running…", "Paused: breakpoint" — taken down when the run
    /// ends: it went on saying "Debugger running…" over a program that had
    /// exited.
    pub said: Option<String>,
    /// The file being read when Run picked another program to run for it
    /// ("pricing.py" when main.py ran): said in the run's panel for as long
    /// as the run is there. Said only on the status line, it was gone in
    /// under half a second, and the reader took it that pricing.py ran.
    pub ran_for: Option<String>,
    /// The page over the code as the run was started, by the names it goes
    /// by: what a document's run makes is shown to a reader who is still
    /// there, and to one who is not it is not (`App::show_made_pdf`).
    pub ran_over: Option<&'static [&'static str]>,
    /// Watch expressions (persist across stops/sessions).
    pub watches: Vec<String>,
    /// The add-watch input box.
    pub watch_input: String,
    /// What is being typed for the running program's input (see
    /// [`DebugSession::takes_input`]).
    pub program_input: String,
    /// The functions this run has stopped in, by file and name: entering
    /// one for the first time records one reading-trail entry — not one per
    /// line step, nor one each time it is entered again (stepping between
    /// two functions filled the trail with them in turn).
    pub trail_fns: std::collections::HashSet<(std::path::PathBuf, String)>,
    /// Breakpoints per file (absolute path → 1-based line → breakpoint),
    /// independent of a running session so they can be set before and persist
    /// across runs.
    pub breakpoints: HashMap<PathBuf, std::collections::BTreeMap<usize, Bp>>,
    /// The running adapter advertised `supportsEvaluateForHovers` in its
    /// `initialize` answer — the DAP spec's promise that an evaluate for a
    /// data hover has no side effects. Reset whenever the session ends.
    pub hover_safe: bool,
    /// The run a js-debug child session has started in
    /// (`DebugMsg::DapChildStarted`). Keyed by the run, so a later run starts
    /// with none. Until one has, a child that fails to start was the run's
    /// real target, and the run fails with it (`App::on_debug_child_failed`).
    pub child_started: Option<u64>,
    /// The run's sessions beyond its own (see [`DebugChildren`]).
    pub children: DebugChildren,
    /// Bumped by every breakpoint change pushed to the adapter. What a
    /// session is configured with at `Initialized` is a snapshot, sent one
    /// file after another: a change pushed meanwhile could land first and be
    /// overwritten by the snapshot's older list. A configuration answered at
    /// an older revision is followed by the current breakpoints.
    pub bp_rev: u64,
    /// The run whose adapter rides the clew-server transport
    /// (`DebugMsg::DapStarted::proxied`): the one a lost transport ends.
    pub proxied_run: Option<u64>,
    /// The variables open in the panel at the current stop, by their
    /// `variablesReference`, and the children each was read to have. A
    /// reference names a value only while the program stays where it
    /// stopped, so both go with the stop (`App::bump_debug_stop`).
    pub open_vars: std::collections::HashSet<i64>,
    pub var_children: HashMap<i64, Vec<crate::dap::Variable>>,
    /// The tab of the bottom panel the session here is ([`RunTab::Real`]);
    /// 0 while there is none.
    pub tab: u64,
    /// The tabs whose run ended with Cargo unable to build its program
    /// (`DebugMsg::BuildFailed`): said "build failed", marked failed —
    /// not "finished", as a program that ran and ended. A run that takes
    /// the tab again takes the mark off.
    pub build_failed: std::collections::HashSet<u64>,
    /// The tabs whose program was built, and whose test was then not found
    /// in it: said "not run" — "build failed" said of a build that worked.
    pub not_run: std::collections::HashSet<u64>,
    /// The debugger of this computer's own programs (lldb-dap) crashed
    /// before the program it was given had started: a plain Run runs its
    /// program by itself from then on ([`App::on_debug_failed`]).
    pub native_debugger_crashed: bool,
    /// What the adapter said of a breakpoint (`breakpoint` events) before
    /// its answer gave the handle it is known by — sent while it was being
    /// configured (Clew's Erlang adapter, setting an Elixir test file's as
    /// it compiles): applied when the answer comes, not dropped.
    pub early_bp_changes: HashMap<i64, (bool, Option<usize>, Option<String>)>,
}

/// A tab of the bottom panel: a run of the program (Run or Debug), or one
/// the model works out (Fake Run or Fake Debug). By an id of its own, from
/// one counter for both kinds, so the tabs stand in the order they were
/// opened; a run that takes an ended one's place keeps its id, and so its
/// place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RunTab {
    Real(u64),
    Fake(u64),
}

impl RunTab {
    /// Its id, which orders the tabs.
    pub fn id(self) -> u64 {
        match self {
            RunTab::Real(id) | RunTab::Fake(id) => id,
        }
    }
}

/// What a view of the reader's own record lists — the Notes view, the
/// Progress view: the open file's, or the whole project's. Each has its
/// own, switched at its head.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReadLevel {
    File,
    Project,
}

/// Which of a Progress list's symbols show: all of them, those still to
/// tick, or those ticked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReadFilter {
    All,
    ToDo,
    Done,
}

/// What the bottom panel holds, and shows one of at a time: its runs (of
/// the program, and worked out by the model), its terminals — each with
/// tabs of its own — or the step of the walkthrough being walked, read
/// under the code it is about. The head's selector picks between them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PanelKind {
    #[default]
    Runs,
    Terminals,
    /// The open tour's step, as wide as the panel (`App::walk_in_panel`):
    /// in the sidebar a figure is too small to read, and in a dialog over
    /// the window the code the step is about could not be read beside it.
    Walk,
}

/// A run of the program in a tab not on screen: all [`DebugState`] and the
/// [`App`] hold of the one on screen that is a run's own — its session,
/// its children, its trace, its run and stop counters and the token that
/// cancels it — kept aside, and swapped back in to be shown, or for a
/// message of its own to be handled as the one on screen's is
/// (`App::with_parked_debug`). The breakpoints and the watch expressions
/// are every run's, and stay.
pub struct ParkedDebug {
    pub tab: u64,
    pub run: u64,
    pub live: std::sync::Arc<std::sync::atomic::AtomicU64>,
    pub stop: u64,
    pub session: Option<DebugSession>,
    pub no_debug: bool,
    pub plan: Option<crate::app::runplan::RunPlan>,
    pub ran: Option<crate::app::runchoice::Asked>,
    pub trace: Vec<TraceStop>,
    pub trace_cut: bool,
    pub trace_program: Option<String>,
    pub pending_reason: String,
    pub step_from: Option<crate::app::model::StepFrom>,
    pub lifted_bp: Option<std::path::PathBuf>,
    pub said: Option<String>,
    pub ran_for: Option<String>,
    pub ran_over: Option<&'static [&'static str]>,
    pub trail_fns: std::collections::HashSet<(std::path::PathBuf, String)>,
    pub hover_safe: bool,
    pub child_started: Option<u64>,
    pub children: DebugChildren,
    pub proxied_run: Option<u64>,
    pub open_vars: std::collections::HashSet<i64>,
    pub var_children: HashMap<i64, Vec<crate::dap::Variable>>,
}

/// The session a DAP event, an answer or a client belongs to: the run's own
/// ([`OWN_SESSION`]), or one of its js-debug children, by id.
pub type DebugSessionId = u64;

/// The run's own session: the adapter the run started.
pub const OWN_SESSION: DebugSessionId = 0;

/// js-debug opens a child session per target — the program, and each worker
/// or child process it starts — on the adapter the run started, and each one
/// is a DAP session of its own: its own stops, threads, stack and breakpoint
/// handles. Which one an event came from decides what it is about; mixed, a
/// stop of the program was inspected — and continued — on whichever child
/// started last, which answered with nothing, and a forked child's exit ended
/// the whole run.
///
/// Keyed by the run it belongs to ([`Self::run`]), like `child_started`: a
/// later run starts with none.
#[derive(Default)]
pub struct DebugChildren {
    pub run: u64,
    /// The run's own session's client, kept when a child takes over
    /// `DebugSession::client`, with its `initialize` promise about hovers.
    pub own: Option<(dap::DapClient, bool)>,
    /// What the run's own session said, as each child keeps it
    /// ([`DebugChild::said`]).
    pub own_said: SessionSaid,
    /// The children alive, oldest first.
    pub live: Vec<DebugChild>,
    /// Children asked for (`StartDebugging`) whose session has neither
    /// started nor failed yet. The run is not over while one is coming: a
    /// program that forks and exits leaves its child to connect.
    pub starting: Vec<DebugSessionId>,
    /// Which session `DebugSession::client` is: the one the panel shows and
    /// the controls drive — the one that stopped last, else the newest child.
    /// A child that starts while the one on screen is paused waits its turn.
    pub active: DebugSessionId,
    /// The last child id handed out.
    pub last_id: DebugSessionId,
    /// The session a Continue or step was sent to that has not answered. It
    /// keeps its stop while another session takes the screen: its answer may
    /// be a refusal, which leaves it paused — forgotten, with nothing to
    /// bring it back.
    pub controlling: Option<DebugSessionId>,
}

/// One live js-debug child session.
pub struct DebugChild {
    pub id: DebugSessionId,
    pub client: dap::DapClient,
    /// Its own `supportsEvaluateForHovers` promise.
    pub hover_safe: bool,
    /// What it said that the panel shows only for the session on screen.
    pub said: SessionSaid,
}

/// What one session of a run said that the panel shows only for the session
/// on screen, kept so that showing it again shows its own state, not the last
/// one's.
#[derive(Default)]
pub struct SessionSaid {
    /// Where it is paused, while another session is on screen. The one on
    /// screen keeps its stop in `DebugSession` itself. Switched back to, a
    /// paused session is shown paused, and driven, again: left as it was, it
    /// stayed paused for good with nothing addressing it.
    pub paused: Option<dap::proto::Stopped>,
    /// Its answers about the user's breakpoints, by file and requested line.
    /// Handles are per session, so each one's are its own; the gutter shows
    /// the active session's.
    pub verdicts: HashMap<PathBuf, std::collections::BTreeMap<usize, Verdict>>,
}

impl SessionSaid {
    /// Record a `setBreakpoints` answer: it is the session's whole list for
    /// the file, so it replaces what the file had.
    pub fn record(&mut self, path: &Path, list: &[dap::Breakpoint]) {
        let verdicts = list
            .iter()
            .map(|bp| {
                (
                    bp.requested_line,
                    Verdict {
                        verified: bp.verified,
                        bound_line: bp.relocated_to(),
                        adapter_id: bp.id,
                    },
                )
            })
            .collect();
        self.verdicts.insert(path.to_path_buf(), verdicts);
    }

    /// Apply a `breakpoint` event, matched by the session's handle as
    /// `App::on_breakpoint_changed` matches it.
    pub fn revise(&mut self, id: i64, verified: bool, line: Option<usize>) {
        for file in self.verdicts.values_mut() {
            for (requested, v) in file.iter_mut() {
                if v.adapter_id == Some(id) {
                    v.verified = verified;
                    v.bound_line = line.filter(|l| verified && l != requested);
                    return;
                }
            }
        }
    }
}

/// A session's answer about one breakpoint: the adapter's half of [`Bp`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Verdict {
    pub verified: bool,
    pub bound_line: Option<usize>,
    pub adapter_id: Option<i64>,
}

/// The whole-project symbol call graph (tree-sitter name-resolved, optionally
/// LSP-refined to exact edges) plus its build / incremental-refine state.
#[derive(Default, Debug)]
pub struct ProjectCallsState {
    /// Whole-project symbol call graph (tree-sitter, name-resolved), built lazily
    /// when its overlay opens; drives the project call-graph overlay. Installed
    /// only by `App::set_project_calls_graph`, which hands back the graph it
    /// replaces — a node per function of the project — to be freed off the UI
    /// thread. Shared (`Arc`): the map's layout reads it on the blocking pool
    /// without a copy (`App::refresh_graph_layout`), and a graph is freed
    /// wherever its last holder lets it go.
    pub graph: Arc<projectcalls::ProjectCallGraph>,
    /// A build — or an LSP refine — landed: `graph` is its result for the
    /// revisions below. Empty is a result too (a project without callable
    /// definitions), never "not built yet", which read as stale forever and
    /// rebuilt it in a loop.
    pub built: bool,
    /// Registry revision the graph was last built (or refined) at, to rebuild
    /// it only when files actually changed since.
    pub rev: u64,
    /// The symbol-index revision it read (`ProjectSession::symbol_index_rev`):
    /// the index supplies the definitions and call sites a local build links,
    /// and lands after the files are registered, so a graph built before it
    /// read none of it.
    pub index_rev: u64,
    /// The import scope it was built against (`ProjectSession::import_scope_rev`):
    /// a graph linked before the import job landed resolved cross-file calls
    /// by name alone, and must not pass for current once the scope is in.
    pub scope_rev: u64,
    /// The registry and symbol-index revisions the LSP refine pass running,
    /// or the last one that landed, read when it started: what a refined
    /// graph is current for (it is stamped with them when it lands).
    pub refine_read: (u64, u64),
    /// True while the graph is being (re)built off-thread.
    pub building: bool,
    /// True when `graph` is the exact LSP-resolved graph rather than the
    /// tree-sitter name-based approximation.
    pub precise: bool,
    /// Generation counter for LSP-refine runs, so a late result from a superseded
    /// run (new project, re-refine, or a dropped refinement) is dropped.
    pub generation: u64,
    /// LSP-refine progress `(done, total)` while a refine is running.
    pub refine_progress: Option<(usize, usize)>,
    /// Abort handle for the running LSP refine. The pass holds CLONES of the
    /// project's language-server clients, so dropping `ProjectLink::lsp` does not
    /// stop it — it keeps querying servers for a project we have left.
    pub refine_abort: Option<iced::task::Handle>,
    /// The precise edge set, symbol-keyed, kept while `precise` so a file change
    /// can patch only the affected functions. Lent to the incremental pass in
    /// flight (`RefinePass::Incremental`) rather than copied — it patches the
    /// set on the blocking pool and hands it back when it lands — so it is
    /// empty meanwhile; no second pass starts before then.
    pub precise_edges: projectcalls::SymEdges,
    /// Source files changed since the refined graph was computed — noted
    /// whenever the refine owns the graph (`App::note_refine_change`) —
    /// awaiting an incremental refine: one runs at a time, and folds in what
    /// was noted meanwhile when it lands.
    pub precise_pending: HashSet<PathBuf>,
    /// The languages the refinement covers: those a ready call-hierarchy
    /// server answered for when its full pass started. Its graph holds their
    /// functions, and only theirs — a server ready later adds none, unrefined
    /// — and follows a change only to their files, each through its
    /// language's server: while that one starts, they wait for it; with it
    /// down, the refinement is handed back (`App::fold_refine_pending`).
    pub refined_langs: HashSet<String>,
    /// The spawn generation (`App::lsp_gen`) of each server the pass running
    /// queries, by language — `None` for one started without a generation
    /// minted: one restarted while the pass ran answered through the client
    /// it replaced (`App::on_project_calls_refined`).
    pub refine_gens: HashMap<String, Option<u64>>,
    /// The files the incremental pass running refines: those of a language
    /// whose server restarted meanwhile are refined again, through the new
    /// one.
    pub refine_changed: HashSet<PathBuf>,
    /// The wait for a starting server that changed files are held for
    /// (`App::fold_refine_pending`), while one is armed.
    pub refine_wait: Option<RefineWait>,
    /// The wait of a full pass held for its servers to load the project
    /// (`App::refine_project_calls`): started once none of
    /// them is loading. Apart from `refine_wait`, which the refinement on
    /// screen holds its changed files under, and which a name-based build
    /// landing drops.
    pub refine_full_wait: Option<RefineWait>,
    /// Waits armed so far: the number of the last one.
    pub refine_waits: u64,
    /// The files of the functions a pass failed in a way that may pass —
    /// the file changed under the query, the server cancelled it or did not
    /// answer in time (`RefineDone::retry`): refined again with the next pass
    /// that runs (`App::fold_refine_pending`), never in a pass of their own,
    /// which a wedged server would answer the same, in a loop.
    pub refine_retry: HashSet<PathBuf>,
    /// Bumped on every change to `graph` (see `App::set_project_calls_graph`):
    /// the generation the overlay's derived rankings are memoized by.
    pub graph_rev: u64,
    /// The Call Graph was opened and its calls have yet to be checked with
    /// the language servers (`App::check_calls_unasked`): once per opening,
    /// as soon as servers that cover the project are ready.
    pub check_due: bool,
    /// The graph (`graph_rev`) and the ready servers' languages a check was
    /// last weighed for and not started: weighed again only when either
    /// has changed, not at every message.
    pub check_weighed: Option<(u64, std::collections::BTreeSet<String>)>,
    /// The functions of the refined graph its passes could not refine — the
    /// server answered them with an error, or not in time, even asked again
    /// — each with why (`RefineDone::unrefined`): calls into them may be
    /// missing from it, and it says so. Kept while it is refined: a full
    /// pass replaces them, and a pass over changed files re-queries theirs.
    pub unrefined: HashMap<projectcalls::SymKey, String>,
    /// Those of `unrefined` a pass over changed files failed: it dropped
    /// every edge of their files, and the calls out of them — which a full
    /// pass reads off the callees' own answers — are missing too.
    pub unrefined_out: HashSet<projectcalls::SymKey>,
}

/// A wait of the call-graph refine for language servers that are starting,
/// or loading the project (`App::fold_refine_pending`).
#[derive(Debug, Clone)]
pub struct RefineWait {
    /// Its number, which the timer bounding it carries
    /// (`GraphMsg::RefineWaitOver`); a renewed wait takes a new one.
    pub id: u64,
    /// When it was first armed: a server that keeps reporting its loading
    /// is waited for up to `graph::REFINE_LOAD_LIMIT` from then.
    pub since: std::time::Instant,
    /// The reports each server it waits for had made
    /// (`lsp::client::Snapshot::reports`) when it was armed or last renewed:
    /// one that has made none since has gone silent.
    pub heard: HashMap<String, u64>,
}

/// The architecture-overview "home": the generated prose, its native module
/// map, and the generation/freshness bookkeeping.
#[derive(Default, Debug)]
pub struct OverviewState {
    /// The overview as written and checked (`overview::parse`): what the
    /// project does, why it exists, how it works, and its walkthroughs.
    pub content: Option<Arc<crate::overview::Overview>>,
    /// Generate was asked for while the call graph was being read: it
    /// starts when the graph lands, its paths from the entry points in the
    /// prompt (`on_project_calls_built`).
    pub awaiting_calls: bool,
    /// Generate was asked for before the project was explained: the
    /// overview is written once an Explain All pass completes, as asked.
    pub after_explain: bool,
    /// The menu of what to regenerate: whether it is open, what it has
    /// ticked and the language it writes in.
    pub regen: RegenChoice,
    /// The language Explain All was last asked for, where it was another than
    /// the explanations were in: the overview written after it is in it too.
    pub next_language: Option<String>,
    /// What the generation asked for last writes, and in what language:
    /// what its answer is read for and merged by.
    pub asked: Asked,
    /// The project's architecture, drawn on the overview above its prose
    /// (`architecture::read`): its packages or its source's parts, what each
    /// is and uses — read from the files, the import graph, the manifests
    /// and the folders' summaries while the overview is shown, and let go
    /// while it is not, to be read afresh on Show.
    pub architecture: Option<Arc<crate::architecture::Architecture>>,
    /// What `architecture` was read from: kept for the architecture page's
    /// levels, each read from a component's files alone.
    pub arch_facts: Option<Arc<crate::archlevel::Facts>>,
    /// The revision of `architecture` (`ui::next_layout_rev`), bumped where
    /// it is read: what tells the diagram's layout and hover it is stale.
    pub arch_rev: u64,
    /// The overview's prose prepared for display (markdown + math/mermaid
    /// SVG segments): what it does, why it exists, how it works.
    pub prose: OverviewProse,
    /// True while the overview is being generated.
    pub generating: bool,
    /// Why the last generation failed, in words for the reader
    /// (`tasks::ai_reason`): said where the overview will be until one is
    /// asked for again. It went to the status line alone, and the page
    /// read as if nothing had happened.
    pub failed: Option<String>,
    /// True when the main area shows the overview "home" (vs. code / empty).
    pub showing: bool,
    /// Prompt hash of the cached overview, so a re-explain regenerates it only
    /// when its inputs actually changed (avoids a needless overview LLM call).
    pub prompt_hash: Option<incremental::Version>,
    /// Mints generation requests; `OverviewMsg::Done` carries the value its request
    /// was minted with and only the newest may land or clear `generating`.
    pub seq: u64,
}

/// The regenerate menu: open or not, and the language it writes in
/// (`None`: the overview's own, else the interface's). It regenerates the
/// whole overview: a part ticked alone was a choice nobody needed.
#[derive(Debug, Clone, Default)]
pub struct RegenChoice {
    pub open: bool,
    pub language: Option<String>,
}

/// What a generation writes and in what language (`None`: the
/// interface's).
#[derive(Debug, Clone)]
pub struct Asked {
    pub parts: crate::overview::Parts,
    pub language: Option<String>,
}

impl Default for Asked {
    fn default() -> Self {
        Asked {
            parts: crate::overview::Parts::ALL,
            language: None,
        }
    }
}

/// The overview's prose, each part prepared for display under its heading.
#[derive(Default, Debug)]
pub struct OverviewProse {
    pub what: Vec<PreparedSeg>,
    pub why: Vec<PreparedSeg>,
    pub how: Vec<PreparedSeg>,
    /// Its main flow's names, each where the symbol index finds it defined
    /// (`App::sync_overview_flow`).
    pub flow: Vec<FlowStop>,
    /// The overview and the symbol index's revision `flow` was found for.
    pub flow_for: Option<(usize, u64)>,
}

/// A name the overview's main flow passes through, and the file and line
/// (1-based) it is defined at, where the symbol index finds one place.
#[derive(Debug, Clone, PartialEq)]
pub struct FlowStop {
    pub name: String,
    pub at: Option<(String, usize)>,
}

/// How far the architecture page's diagram is zoomed: 1 is the size it is
/// laid out to the page at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArchZoom {
    pub zoom: f32,
    /// The point on the diagram's frame the last zoom was about, kept where
    /// it was: the pointer's, for the wheel; `None`, the frame's middle,
    /// for the buttons and the keys.
    pub about: Option<iced::Point>,
    /// Zoomed to fit the frame, as a level opens: `zoom` is then not what
    /// is drawn — the frame decides ([`crate::ui::arch_shown_zoom`]).
    pub fit: bool,
}

impl Default for ArchZoom {
    fn default() -> Self {
        ArchZoom {
            zoom: 1.0,
            about: None,
            fit: true,
        }
    }
}

/// The Stats "home": the per-language code statistics and its freshness.
#[derive(Debug)]
pub struct StatsState {
    /// Code statistics (lines by language) shown in the Stats full-pane view.
    pub report: Option<stats::StatsReport>,
    /// True when the main area shows the Stats "home" (vs. code / overview).
    pub showing: bool,
    /// True while a stats computation is running (single-flight guard).
    pub building: bool,
    /// Registry revision the stats were last computed at; a newer revision
    /// (a created / deleted / edited file) marks them stale. `u64::MAX` on
    /// project load forces one background refresh over the warm disk cache.
    pub rev: u64,
    /// The languages past the colours' series listed one by one, not folded
    /// into the one row of "N more" the bar's grey stretch stands for.
    pub all_langs: bool,
}

impl Default for StatsState {
    fn default() -> Self {
        Self {
            report: None,
            showing: false,
            building: false,
            rev: u64::MAX,
            all_langs: false,
        }
    }
}

/// The Walkthroughs feature: the per-project library of saved tours plus the
/// state that drives reading one and generating a new one in the WALK tab
/// (the tab's own controls are the window's: see [`WalkUi`]).
#[derive(Default, Debug)]
pub struct WalkState {
    /// The per-project library of saved walkthroughs (persisted with the project).
    pub library: Vec<walkthrough::Walkthrough>,
    /// The SCOPE of the tour being read (the key tours are upserted on), or
    /// `None` while browsing the library list. Not an index into `library`:
    /// the list is re-read from disk (another window's save) and re-adopted
    /// from the server (another client's), and an index computed against the
    /// old order silently switched the reader into somebody else's tour.
    pub open: Option<String>,
    pub step: usize,
    /// The stops of the open tour the reader has walked, in the order they
    /// were walked: Back goes along them, not to the stop before in the
    /// list — after a fork, the stop before is on the other way.
    pub trail: Vec<usize>,
    /// Where the open step actually landed, when that is not where it meant to
    /// (its symbol is missing: shown at its own line, or at the top of the
    /// file). Kept WITH the step and said on its file's name in the WALK
    /// panel (`ui::sidebar::step_file`): the status line that used to carry
    /// it is overwritten by the very file load the step starts.
    pub anchor_note: Option<String>,
    /// A step whose file was opened before that file's own symbols were known
    /// (the index had not reached it, or skipped it), to resolve again — and
    /// jump if the answer differs, unless the reader has moved since — once
    /// the opened viewer's symbols land (`App::settle_walk_anchor`).
    pub pending_anchor: Option<PendingAnchor>,
    /// The scope currently being (re)generated, or `None` when idle. Lets the UI
    /// mark just that one row as busy while the rest of the library stays usable.
    pub generating: Option<String>,
    /// The request `generating` belongs to (see `WalkMsg::Done::seq`).
    pub pending: Option<u64>,
    /// Stops that request (`WalkMsg::Cancel`): while a tour was "Generating…"
    /// its row had no control at all, and nothing could stop it.
    pub abort: Option<iced::task::Handle>,
    /// The request last stopped: its answer, if it was on its way already,
    /// is not kept — Stop said "nothing it would have brought is kept", and
    /// it was saved, "finished in the background".
    pub cancelled: Option<u64>,
    /// Mints generation requests.
    pub seq: u64,
    /// True while a walkthrough generation is on its one automatic retry (the LLM
    /// occasionally emits malformed JSON); prevents an endless retry loop.
    pub retried: bool,
    /// The scope whose generation failed last, and why: kept in the list
    /// where it was asked for, with a way to try again, until it is asked
    /// for again. The row said "Generating…" and then was simply gone.
    pub failed: Option<(String, String)>,
    /// The current step's narration, prepared for rich display (markdown, plus
    /// mermaid diagrams and math rendered as inline SVGs — same pipeline as the
    /// overview and explanations).
    pub prepared: Vec<PreparedSeg>,
    /// What was walked of the open tour is not saved yet where the project
    /// is remote: an earlier change to the library still waits for the
    /// host, and this one is sent once the tour is stepped again or put
    /// away (`App::keep_walk_record`).
    pub record_waits: bool,
}

/// A walkthrough step waiting for its file's own symbols (see
/// `WalkState::pending_anchor`). Bound to the one load of its file it waits
/// for: once that load is no longer the pane's pending one and the pane
/// shows another file, the reader has moved on, and the step must not reach
/// back later and move a cursor the reader put somewhere else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingAnchor {
    /// The step's file.
    pub abs: PathBuf,
    /// The step's index in the open tour.
    pub step: usize,
    /// The pane the step opened its file in.
    pub pane: usize,
    /// The load it waits for in `pane` (`ProjectLink::pane_pending`): the one
    /// the step started, or the one of a jump into the same file that
    /// superseded it there (`App::open_file`) — or `None` when the file was
    /// already on screen, waiting only for symbols.
    pub load: Option<u64>,
    /// The reader has moved since the step opened its file — a click, a
    /// motion or a scroll in it, going into its history, or any jump
    /// (`App::reader_moved_caret`, `App::open_file`). Their move stands: the
    /// step moves nothing once the symbols land. It still waits for them to
    /// learn where it would have landed, when that is not where it meant to
    /// (`WalkState::anchor_note`) — which is the step's to say whatever the
    /// reader did meanwhile.
    pub superseded: bool,
}

impl WalkState {
    /// The tour being read.
    pub fn open_tour(&self) -> Option<&walkthrough::Walkthrough> {
        let scope = self.open.as_deref()?;
        self.library.iter().find(|w| w.scope == scope)
    }

    /// Whether a step waits to settle in `abs` that the reader's own move
    /// there would still supersede (`reader_moved_in`).
    pub fn waits_in(&self, abs: &std::path::Path) -> bool {
        self.pending_anchor
            .as_ref()
            .is_some_and(|anchor| !anchor.superseded && anchor.abs == abs)
    }

    /// The reader moved in `abs` themselves: a step still waiting to settle
    /// there moves nothing once its symbols land (`PendingAnchor::superseded`).
    pub fn reader_moved_in(&mut self, abs: &std::path::Path) {
        if let Some(anchor) = self.pending_anchor.as_mut()
            && anchor.abs == abs
        {
            anchor.superseded = true;
        }
    }

    /// After the library was replaced or shrunk: a tour no longer in it is no
    /// longer open, and its narration (and step note) goes with it.
    pub fn forget_vanished_tour(&mut self) {
        if self.open.is_some() && self.open_tour().is_none() {
            self.open = None;
        }
        if self.open.is_none() {
            self.prepared = Vec::new();
            self.anchor_note = None;
            self.pending_anchor = None;
        }
    }
}

/// The WALK tab's own controls. They belong to the window, not to a project:
/// what the reader typed and the layout they chose stay put when another
/// project opens.
pub struct WalkUi {
    /// The shared top input: a search query in `Search` mode, a scope prompt in
    /// `Walk` mode.
    pub input: String,
    /// Whether the top input searches the library or generates a new tour.
    pub mode: WalkMode,
    /// Height of the narration block in the WALK tab, once the reader set
    /// it by the divider between it and the steps list above; until then
    /// it is as much of the room as leaves the list its steps
    /// (`ui::sidebar::narration_room`).
    pub narration_height: Option<f32>,
}

impl Default for WalkUi {
    fn default() -> Self {
        Self {
            input: String::new(),
            mode: WalkMode::Search,
            narration_height: None,
        }
    }
}

/// The Explain feature's state: the incremental explanation cache plus the
/// currently-open explanation overlay and its render artifacts.
#[derive(Default, Debug)]
pub struct ExplainState {
    /// LLM explanations keyed by function/file/folder, kept fresh incrementally.
    /// Copy-on-write (see [`SharedCache`]); app code changes it through
    /// `App::explain_cache_mut` / `App::set_explain_cache`, which also bump
    /// `cache_seq`.
    pub cache: SharedCache,
    /// Bumped on every change to `cache`. A background merge carries the value
    /// it started from and is adopted only if nothing changed since (see
    /// `ExplainMsg::Persisted`).
    pub cache_seq: u64,
    /// The language chosen for this project's explanations, by its English
    /// name; `None` until one is (`App::explain_language`). Not kept past
    /// the session: each explanation records its own.
    pub language: Option<String>,
    /// True while the explain pass is running.
    pub running: bool,
    /// Explain progress `(done, total)` while a pass runs.
    pub progress: Option<(usize, usize)>,
    /// How many attempts in the current pass have errored (surfaced in the UI so
    /// a failing pass doesn't masquerade as success).
    pub failed: usize,
    /// Generation for explain passes, so a superseded result is dropped.
    pub generation: u64,
    /// Source files the watcher reported since a pass last took them (every
    /// pass does but a re-explain), plus the sources of what a finished pass
    /// could not explain (`explain::Tally::retry`) and of the files it could
    /// not read where it would have explained code without a summary. Only a
    /// hint: a pass finds changed code by the code itself (`explain::Basis`);
    /// this says where code that has no summary yet is to be explained — which
    /// the automatic refresh does, and elsewhere only for code added since the
    /// summaries around it were written (`explain::Reuse::ChangedSources`).
    pub changed_sources: HashSet<PathBuf>,
    /// The `changed_sources` the running pass took. Handed back when it does
    /// not complete (cancelled, stopped by the provider): code written there
    /// may still have no summary.
    pub pass_sources: HashSet<PathBuf>,
    /// The groups, by key, the passes of this session left waiting for a
    /// summary they quote (`explain::Tally::waiting`), until a pass writes
    /// them: they do not wait again, so a call that keeps failing freezes
    /// nothing above it (`explain::Pass::waited_before`).
    pub waited: HashSet<explain::Node>,
    /// Whether the running pass is the automatic refresh (see
    /// `ExplainMsg::Refresh`).
    pub pass_automatic: bool,
    /// The node the running pass re-explains (`ExplainMsg::ReexplainNode`).
    pub pass_target: Option<explain::Node>,
    /// That node had no explanation: the pass writes its first
    /// (`ExplainMsg::Explain`), said so when it is done.
    pub pass_target_new: bool,
    /// The node a pass was asked to explain on its own, and why that pass
    /// failed: said on its note, with a way to try again, until it is
    /// explained or asked for again. Said only on the status line, a
    /// failure was gone in seconds, and the card where Explain was pressed
    /// still said "Not explained." as if it had never been. With it,
    /// the Language model setting the failure is about, if one is: the
    /// card's way there.
    pub node_failed: Option<(explain::Node, SayAgain, Option<LlmField>)>,
    /// The functions whose blocks are being explained (`ExplainMsg::Blocks`)
    /// until the answer lands: asked again meanwhile, each click made one
    /// more paid call for the same answer.
    pub blocks_in_flight: HashSet<explain::Node>,
    /// The entries this window changed since it last saved, and what each
    /// replaced: all a save writes (`explain::merge_unsaved`). Taken by the
    /// save, handed back when it fails.
    pub unsaved: explain::Unsaved,
    /// The saves that are out: one runs at a time, in its own task, and a
    /// save asked for meanwhile joins it (`App::persist_explain`).
    pub save: Option<SaveChain>,
    /// Whether this session already said the stored cache is over its size
    /// cap (said once, not on every save).
    pub cap_reported: bool,
    /// Abort handle for the running explain pass: what stops it with its
    /// project (`App::drop_project_work`), taking what it holds with it.
    pub abort: Option<iced::task::Handle>,
    /// The word to the running pass that it is to stop, handing over what
    /// it has paid for: what the reader's Cancel sends
    /// (`App::on_cancel_explain`).
    pub stop: Option<crate::app::tasks::StopPass>,
    /// The reader stopped the pass whose end is still to come: said as
    /// that when it does, not as a failure, and nothing is built on it.
    pub cancel_asked: bool,
    /// The file/folder whose explanation overlay is open (Cmd+click a tree node).
    pub view: Option<explain::Node>,
    /// The open explanation's content, prepared as ordered segments (markdown
    /// pre-parsed; diagrams keyed to rendered SVGs) — either the node's
    /// summary or a function's block detail (see `showing_detail`).
    pub prepared: Vec<PreparedSeg>,
    /// Rendered mermaid SVGs, keyed by content hash — a session cache shared
    /// across every explanation, backed on disk by `svg/` in the project's
    /// derived-artifact directory (`clew_core::derived::dir`, in clew's own data
    /// directory — never inside the project).
    pub svgs: HashMap<u64, ExplainSvg>,
    /// Mermaid sources the renderer could not draw this session, keyed
    /// like `svgs`, with the reason. They show as their source text, and are
    /// not handed to the renderer again until the next session.
    pub svg_failed: HashMap<u64, String>,
    /// The Mermaid files' being drawn now ([`App::draw_mermaid`]).
    pub svg_drawing: HashSet<u64>,
    /// Generation for async SVG passes, so a superseded batch is dropped.
    pub svg_gen: u64,
    /// True when the overlay is showing a function's per-block detail rather than
    /// its summary (toggled by the `Explain blocks` / `Summary` button).
    pub showing_detail: bool,
    /// The cache generation (`cache_seq`) the note on screen was laid out
    /// at, and what it said then, hashed: the cache changed under it, the
    /// note is laid out again where it would say something else
    /// (`App::sync_shown_note`).
    pub shown_seq: u64,
    pub shown_said: u64,
    /// The blocks written of a function that has no summary to keep them
    /// with (`Cached::detail`), for this session: asked for again, they were
    /// paid for again. Dropped when their file changes.
    pub loose_blocks: HashMap<explain::Node, String>,
}

/// What the Language model page's Test connection found, for the fields as
/// An AI action's failure, standing on the status line
/// (`App::failure_notice`): what it says there, what tries it again, and
/// what it is of — what doing that again successfully takes it away.
#[derive(Debug, Clone)]
pub struct FailureNotice {
    /// What it said when it was said (and the status line with it).
    pub said: String,
    pub retry: Option<Message>,
    pub of: FailureOf,
    /// It, said again in the language spoken now: changed in Settings, the
    /// failure stood on in the language it was said in, beside "Réessayer"
    /// and "Réglages". `None`: `said` as it is.
    pub again: Option<SayAgain>,
    /// The Language model field it is about, where its Settings puts the
    /// keyboard: "check the base URL in Settings" opened the page and left
    /// the reader to find the field.
    pub about: Option<LlmField>,
    /// What failed, as its words name it ("TODO count: List TODOs"): what
    /// failed is cut after it, not at a ": " inside it.
    pub subject: Option<String>,
    /// Where in Settings → Plugins it is about: its Settings opens there.
    pub spot: Option<crate::app::plugins::SettingsSpot>,
    /// While the pointer is on the status line: whether something was said
    /// beside the failure when it came there. The failure is laid out as
    /// it was then until the pointer leaves, so its Try again, Settings
    /// and × do not move under it as messages come and go
    /// (`App::status_hovered`).
    pub held: Option<bool>,
}

/// A field of Settings' Language model page a failure can be about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LlmField {
    Key,
    Model,
    BaseUrl,
}

impl FailureNotice {
    /// Whether trying again asks first — Explain All's cost, a key, a fake
    /// run's inputs to look at — and is said so ("Try Again…"). Pressed,
    /// it leaves the failure standing until the work is started again:
    /// put away there, it was gone with nothing tried.
    pub fn asks_first(&self) -> bool {
        matches!(
            self.retry,
            Some(crate::Message::Project(crate::ProjectMsg::SetupShow(_)))
                | Some(crate::Message::Settings(crate::SettingsMsg::NeedKey))
                | Some(crate::Message::Fake(crate::FakeMsg::EditInputs))
        )
    }

    /// What it says now, in the language spoken now.
    pub fn shown(&self) -> String {
        self.again
            .as_ref()
            .map_or_else(|| self.said.clone(), |again| (again.0)())
    }
}

/// A failure's words, made again in the language spoken when they are
/// shown (`FailureNotice::again`).
#[derive(Clone)]
pub struct SayAgain(pub std::sync::Arc<dyn Fn() -> String + Send + Sync>);

impl std::fmt::Debug for SayAgain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SayAgain(..)")
    }
}

/// What a standing failure is of (`FailureNotice::of`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureOf {
    /// An Explain pass: a pass that completes takes it away.
    Explain,
    /// A walkthrough: one generated, or its row dismissed, takes it away.
    Walkthrough,
    /// A commit's "what & why": one summarized takes it away.
    Summary,
    /// A fake run: one that runs takes it away.
    FakeRun,
    /// Time Travel's story: one written, or the session left, takes it
    /// away.
    Story,
    /// An Ask answer, failed while Ask was put away to its pill: asked
    /// again, or answered, takes it away.
    Ask,
    /// A plugin's command: one that finishes takes it away. Its Settings
    /// is Settings → Plugins, where the plugin's log is.
    PluginRun,
    /// A plugin's install, failed after the user said Install: one
    /// installed takes it away. Its Settings is Settings → Plugins.
    PluginInstall,
    /// Plugins cannot be built here (the agent's build failed for want of
    /// Rust): Rust found ready takes it away. Its Settings is Settings →
    /// Plugins, where Rust is set up.
    PluginBuild,
}

impl FailureOf {
    /// The page of Settings a failure of it is about, where no Language
    /// model field is (`FailureNotice::about`).
    pub fn settings_page(self) -> SettingsPage {
        match self {
            FailureOf::PluginRun | FailureOf::PluginInstall | FailureOf::PluginBuild => {
                SettingsPage::Plugins
            }
            FailureOf::Explain
            | FailureOf::Walkthrough
            | FailureOf::Summary
            | FailureOf::FakeRun
            | FailureOf::Story
            | FailureOf::Ask => SettingsPage::LanguageModel,
        }
    }
}

/// they stood when it was asked.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum ConnectionTest {
    #[default]
    Untried,
    /// On its way; its number, so an answer for fields changed since is
    /// dropped.
    Testing(u64),
    /// The model named answered.
    Answered(String),
    /// Why it could not be reached: kept as what failed, said in the
    /// language spoken when it is shown.
    Failed(TestFailure),
}

/// The gutter line the pointer rests on (0-based, in pane `pane`), where
/// in the window its row begins, and whether it has rested long enough for its tip
/// (`shown`) — a breakpoint's condition, the reader's note: the dot and the
/// ribbon said neither, a condition was read only by opening its dialog again.
#[derive(Debug, Clone, PartialEq)]
pub struct GutterTip {
    pub pane: usize,
    pub line: usize,
    pub x: f32,
    pub y: f32,
    /// The pane's scroll (x, y) when the pointer came to rest: scrolled
    /// since, another line is under it, and the tip is not shown.
    pub scroll: (f32, f32),
    /// Bumped as the pointer moves to another line: a dwell for an older
    /// one shows nothing.
    pub generation: u64,
    pub shown: bool,
}

/// Why Test connection failed, kept as what failed and not as its words:
/// worded once, in the language spoken then, the tour's sheet kept its
/// English "Couldn't reach 127.0.0.1:9 …" among French words until it was
/// tested again.
#[derive(Debug, Clone, PartialEq)]
pub enum TestFailure {
    /// One of Clew's own sentences, in English (`i18n::message` says it).
    Said(String),
    /// The call failed: how, and the host it was made to.
    Call {
        failure: crate::app::tasks::ExplainFailure,
        host: String,
    },
}

impl TestFailure {
    /// In the language spoken now.
    pub fn said(&self) -> String {
        match self {
            TestFailure::Said(words) => crate::i18n::message(words),
            TestFailure::Call { failure, host } => {
                crate::app::settings::connection_failure_said(failure, host)
            }
        }
    }
}

/// The file tree's right-click menu: the file or folder it is of
/// (project-relative), and where in the window it opens. Of no row — a
/// right-click on the room under the rows, or in a view with none — `rel`
/// is empty, and the menu is the view's own alone ([`TreeAct::IgnoredFiles`]).
#[derive(Debug, Clone, PartialEq)]
pub struct TreeMenu {
    pub rel: String,
    pub dir: bool,
    /// Whether the system may be asked to open it in its own application
    /// (`content::opens_in_its_app`), as found when the menu opened.
    pub opens: bool,
    pub x: f32,
    pub y: f32,
}

/// What the file tree's menu does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeAct {
    Open,
    /// In the split view's other half, the split opened for it.
    OpenInSplit,
    /// In the application the system keeps for its kind.
    OpenInApp,
    CopyPath,
    CopyRelativePath,
    Reveal,
    /// What the tree leaves out — ignored files, the build's and the
    /// packages' folders — shown in it, or no longer (`app::leftout`): the
    /// view's own, in the menu of every row and of none.
    IgnoredFiles,
}

/// Test connection of the model as saved (the tour's sheet asks for it):
/// kept apart from Settings' form, whose test is of fields not yet saved and
/// is forgotten each time Settings opens — the sheet's "All set." went back
/// to "Check that it answers" on a visit to Settings for embeddings. Kept
/// with what it was of, so a change to the saved model makes it untried.
#[derive(Debug, Clone, Default)]
pub struct ModelCheck {
    pub result: ConnectionTest,
    /// The provider, model, endpoint and key the check was of.
    pub of: Option<(llm::Provider, String, String, String)>,
}

impl ModelCheck {
    /// What a check of `cfg` is known by: changed, the check is of
    /// something else.
    pub fn of_config(cfg: &llm::Config) -> (llm::Provider, String, String, String) {
        (
            cfg.provider,
            cfg.model.clone(),
            cfg.base_url.clone(),
            cfg.api_key.clone(),
        )
    }
}

/// The LLM settings modal: whether it's open, plus its draft chat / embedding
/// endpoint fields. Defaults to a closed modal with the Anthropic provider.
pub struct SettingsDraft {
    /// The Language model page's Test connection, for the fields as they
    /// stand; and the number of the last one asked.
    pub connection_test: ConnectionTest,
    pub connection_tests: u64,
    pub open: bool,
    pub provider: llm::Provider,
    pub key: String,
    pub model: String,
    pub base_url: String,
    pub embed_key: String,
    pub embed_model: String,
    pub embed_base_url: String,
    /// Embeddings made on this computer, not by the service the three
    /// fields above name — which are kept as they are, for a change back.
    pub embed_here: bool,
    /// `embed_here` as the modal pre-filled it (see `ai_snapshot`).
    pub embed_here_snapshot: bool,
    /// The key in effect came from the environment, so the field above is
    /// deliberately BLANK rather than pre-filled with it. Set in
    /// `on_open_settings`; the form uses it only to say which variable it is
    /// deferring to, so an empty field does not read as "your key is gone".
    ///
    /// Pre-filling the resolved key was a leak: an environment key is only
    /// allowed to reach its own provider's endpoint, but saving the form turns
    /// whatever is in the field into a STORED key, and a stored key follows
    /// `base_url` anywhere.
    pub key_from_env: bool,
    /// As `key_from_env`, for the embeddings endpoint (`OPENAI_API_KEY`).
    pub embed_key_from_env: bool,
    /// The two AI configs as the modal pre-filled them, so a save writes only
    /// the fields the user actually changed — and closing with none changed
    /// writes nothing.
    ///
    /// The form is read from storage when the modal OPENS and written back
    /// as it closes — so a window whose modal had been open since before
    /// another window stored an API key wrote its own stale blank over that
    /// key, and pushed `chat: None` to its server on top. Comparing against
    /// this snapshot inside the config lock (`llm::Config::save_from`) is
    /// what tells "the user cleared this field" apart from "the user never
    /// touched it".
    pub ai_snapshot: (llm::Config, embed::Config),
    /// The AI fields as the form was filled with them, as typed — what
    /// Discard changes puts back (`ai_snapshot` holds them as a config
    /// reads them: trimmed, a blank model filled in).
    pub ai_opened: Option<AiFields>,
    /// A save of the AI fields failed since Settings opened, its reason said
    /// in the status bar: the next Close closes, saved or not (see
    /// `App::close_settings`).
    pub save_failed: bool,
    /// The MCP servers and ACP agents section of the modal.
    pub integrations: crate::app::integrations::IntegrationsDraft,
    /// The page Settings shows: one feature's settings at a time.
    pub page: SettingsPage,
    /// Opened by an AI action asked with no key (`SettingsMsg::NeedKey`):
    /// the Language model page says so above its fields — it opened with
    /// no word of why. Cleared as Settings closes.
    pub key_asked: bool,
    /// What the Keyboard shortcuts page is narrowed to: some sixty rows,
    /// and no way to find one but to read them all. Cleared as the page
    /// or Settings closes.
    pub shortcuts_filter: String,
    /// The models the Language model page's key can call, as its provider
    /// lists them, to pick from: the model was a field to type a name into,
    /// with no way to learn the names but the provider's own pages.
    pub models: ModelList,
    /// The number of the last model list asked for.
    pub model_lists: u64,
    /// The list asked for opens as it comes: asked from its well, and
    /// nothing typed in the field since.
    pub models_open: bool,
}

/// The models a key can call ([`SettingsDraft::models`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub enum ModelList {
    /// Not asked for the fields as they stand.
    #[default]
    Unasked,
    /// Asked: the number of the asking.
    Listing(u64),
    Listed(Vec<String>),
    /// Why not, said.
    Failed(String),
}

/// The fields of Settings that are kept as it closes, not as they change —
/// the two AI pages' — as the form holds them.
#[derive(Debug, Clone, PartialEq)]
pub struct AiFields {
    pub provider: llm::Provider,
    pub key: String,
    pub model: String,
    pub base_url: String,
    pub embed_key: String,
    pub embed_model: String,
    pub embed_base_url: String,
    pub embed_here: bool,
}

impl AiFields {
    /// The fields as `draft` holds them now.
    pub fn of(draft: &SettingsDraft) -> AiFields {
        AiFields {
            provider: draft.provider,
            key: draft.key.clone(),
            model: draft.model.clone(),
            base_url: draft.base_url.clone(),
            embed_key: draft.embed_key.clone(),
            embed_model: draft.embed_model.clone(),
            embed_base_url: draft.embed_base_url.clone(),
            embed_here: draft.embed_here,
        }
    }

    /// Put these back into `draft`.
    pub fn put_back(self, draft: &mut SettingsDraft) {
        draft.provider = self.provider;
        draft.key = self.key;
        draft.model = self.model;
        draft.base_url = self.base_url;
        draft.embed_key = self.embed_key;
        draft.embed_model = self.embed_model;
        draft.embed_base_url = self.embed_base_url;
        draft.embed_here = self.embed_here;
    }
}

/// The pages of Settings, one for each feature, in the order its list shows
/// them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsPage {
    #[default]
    Appearance,
    LanguageModel,
    Embeddings,
    Voice,
    Integrations,
    Plugins,
    Languages,
    Shortcuts,
    Usage,
    Updates,
}

impl SettingsPage {
    /// In the order the Settings list shows them: what a reader sets up
    /// first, Clew's own updates last.
    pub const ALL: [SettingsPage; 10] = [
        SettingsPage::Appearance,
        SettingsPage::LanguageModel,
        SettingsPage::Embeddings,
        SettingsPage::Voice,
        SettingsPage::Integrations,
        SettingsPage::Plugins,
        SettingsPage::Languages,
        SettingsPage::Shortcuts,
        SettingsPage::Usage,
        SettingsPage::Updates,
    ];

    /// The page's title, in English: shown through `crate::i18n::lookup`.
    pub fn title(self) -> &'static str {
        match self {
            SettingsPage::Appearance => tr_noop!("Appearance"),
            SettingsPage::Updates => tr_noop!("Updates"),
            SettingsPage::LanguageModel => tr_noop!("Language Model"),
            SettingsPage::Embeddings => tr_noop!("Embeddings"),
            SettingsPage::Voice => tr_noop!("Voice"),
            SettingsPage::Integrations => tr_noop!("Integrations"),
            SettingsPage::Plugins => tr_noop!("Plugins"),
            SettingsPage::Languages => tr_noop!("Language Servers"),
            SettingsPage::Shortcuts => tr_noop!("Keyboard Shortcuts"),
            SettingsPage::Usage => tr_noop!("Usage and Cost"),
        }
    }
}

impl Default for SettingsDraft {
    fn default() -> Self {
        Self {
            connection_test: ConnectionTest::Untried,
            connection_tests: 0,
            open: false,
            provider: llm::Provider::Anthropic,
            key: String::new(),
            model: String::new(),
            base_url: String::new(),
            embed_key: String::new(),
            embed_model: String::new(),
            embed_base_url: String::new(),
            embed_here: false,
            embed_here_snapshot: false,
            key_from_env: false,
            embed_key_from_env: false,
            // Replaced with what was read from storage the moment the modal
            // opens; nothing saves from a modal that was never opened.
            ai_snapshot: (
                llm::Config::from_parts(
                    llm::Provider::Anthropic,
                    String::new(),
                    String::new(),
                    String::new(),
                ),
                embed::Config::from_parts(String::new(), String::new(), String::new()),
            ),
            ai_opened: None,
            save_failed: false,
            integrations: Default::default(),
            page: SettingsPage::Appearance,
            key_asked: false,
            shortcuts_filter: String::new(),
            models: ModelList::Unasked,
            model_lists: 0,
            models_open: false,
        }
    }
}

/// State for the DOCS tab — the project's API documentation view.
#[derive(Default, Debug)]
pub struct DocsState {
    /// The project's API documentation, per file (from the server's `BuildDocs`).
    pub files: Vec<clew_protocol::DocFile>,
    /// The change-registry revision the in-flight-or-loaded index was requested
    /// at — the freshness key `stats.rev` and `project_calls.rev` already use.
    /// A non-empty `files` is no evidence of freshness on its own: the only
    /// automatic rebuild fires while the DOCS tab is the VISIBLE one, so every
    /// edit made from another tab used to leave a pre-edit index that the
    /// tab-entry gate then accepted (stale signatures, and an "Open source"
    /// button pointing at a line the edit has since moved). Stamped by
    /// `request_docs`, compared by `App::docs_fresh`, and reset to
    /// [`crate::app::docs::DOCS_REV_STALE`] when a build is abandoned
    /// unanswered.
    pub rev: u64,
    /// Which files are expanded in the DOCS tree (keys are file rels).
    pub expanded: HashSet<String>,
    /// Filter text for the DOCS tree (matches item names).
    pub filter: String,
    /// Bumped whenever `files` is replaced (`App::apply_docs`, its one
    /// assignment site): the generation the DOCS tree's grouping is memoized
    /// by (`ui::ViewMemo::docs_groups`).
    pub generation: u64,
    /// The doc page rendered in the main pane, with the selected item's doc
    /// markdown pre-parsed (the markdown widget borrows it). `None` = no page.
    pub page: Option<DocPage>,
    /// Why the build asked for last gave no index, in the server's words,
    /// until one is asked for again: what the Type Graph, which is drawn
    /// from the index and asks for it by itself, says in place of a graph.
    pub failed: Option<String>,
}

/// The registry revision each page read from the project's files was last
/// read again at, unasked: once for a revision, so a reading that cannot be
/// had (no server, a pass that fails) is not asked for over and over.
#[derive(Debug, Default, Clone, Copy)]
pub struct Reread {
    pub docs: Option<u64>,
    pub stats: Option<u64>,
    pub weak: Option<u64>,
}

/// The DOCS tab's view options. The window's, not the project's: they shape
/// how any project's documentation is shown.
#[derive(Default)]
pub struct DocsView {
    /// Show all symbols vs. only the public API surface (default: public only).
    pub show_all: bool,
    /// Group the Docs tree by module/package instead of by file (default: file).
    pub by_module: bool,
}

/// Auto-update: what the background check found and how far an in-progress
/// download / install has got. Runtime-only, except `auto_check`, which mirrors
/// the persisted `config.toml` preference.
pub struct UpdateState {
    /// A newer release the user has been told about (drives the banner and the
    /// release-notes modal). `None` until a check finds one.
    pub available: Option<AvailableUpdate>,
    /// The release-notes modal is open.
    pub show_notes: bool,
    /// The stage an in-progress update is at.
    pub phase: UpdatePhase,
    /// Download progress: (bytes so far, total if the server sent a length).
    pub progress: Option<(u64, Option<u64>)>,
    /// Bumped per download so a superseded run's late messages are dropped.
    pub generation: u64,
    /// Stops the download in flight (see `updater::download_task`): on
    /// Cancel, and when this window closes. `None` while none is running.
    pub download: Option<iced::task::Handle>,
    /// A manual "Check for Updates" is running, so its result is announced even
    /// when already up to date.
    pub checking: bool,
    /// The first-run question about checking for updates waits for the
    /// window to settle — no setup sheet, no project still opening — so it
    /// is not put at the same moment as the sheet's.
    pub consent_waits: bool,
    /// Whether clew checks for updates automatically at startup (persisted).
    pub auto_check: bool,
    /// What the last check found, said under Settings' Version row: a check
    /// pressed there answered only on the status bar the Settings window
    /// covers, so pressing it seemed to do nothing. `None` until one ran.
    pub last_check: Option<CheckOutcome>,
}

/// What a check for updates found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckOutcome {
    /// This is the newest release.
    UpToDate,
    /// A newer one is on offer (`UpdateState::available`).
    Found,
    /// The check could not be made: why.
    Failed(String),
}

impl Default for UpdateState {
    fn default() -> Self {
        Self {
            available: None,
            show_notes: false,
            phase: UpdatePhase::Idle,
            progress: None,
            generation: 0,
            download: None,
            checking: false,
            consent_waits: false,
            auto_check: true,
            last_check: None,
        }
    }
}

/// A newer release, ready to present and install.
pub struct AvailableUpdate {
    pub version: clew_core::update::Version,
    /// The DMG download URL, if the release attached one (absent → manual only).
    pub dmg_url: Option<String>,
    /// Release notes, parsed once for the notes modal.
    pub notes: Vec<iced::widget::markdown::Item>,
}

/// The stage an in-progress update is at, so the UI can label it and lock the
/// action button. `Installing` covers verifying the download, swapping the
/// bundle, and launching the relauncher.
#[derive(Debug, Default, Clone, PartialEq)]
pub enum UpdatePhase {
    #[default]
    Idle,
    Downloading,
    Installing,
    Failed(String),
}

pub struct App {
    /// Everything scoped to the open project — and, in its `link`, to the
    /// transport it is open over. Leaving the project (opening another,
    /// switching transport) replaces it WHOLE, which is the reset: nothing
    /// project-scoped lives outside it, so there is no list of fields to
    /// clear by hand (see [`ProjectSession`]).
    pub proj: ProjectSession,
    /// The link to this window's clew-server: its request channel (handed out
    /// only while alive) and what awaits answers over it that no project owns.
    /// Replaced whole when the transport dies or is switched (see
    /// [`crate::app::server::ServerLink`]).
    pub server: crate::app::server::ServerLink,
    /// File to open automatically once the initial scan completes
    /// (set when the CLI argument is a file path).
    pub pending_open: Option<PathBuf>,
    /// The line (1-based) [`Self::pending_open`] opens at, when it is one
    /// to come back to.
    pub pending_open_line: Option<usize>,
    /// Project root awaiting the user's consent to create `.clew`.
    /// While `Some`, the setup sheet asks it (`setup`).
    pub pending_consent: Option<PathBuf>,
    /// The setup sheet on screen, if any (see `crate::app::setup`).
    pub setup: Option<crate::app::setup::ProjectSetup>,
    /// A sheet asked for over the open project, waiting off screen for its
    /// look at the project ([`crate::app::setup::SHEET_HOLD`]): on screen,
    /// as `setup`, once the look is in or the wait is up.
    pub setup_held: Option<crate::app::setup::ProjectSetup>,
    /// Which asking for the sheet is the latest: the wait of an earlier one,
    /// run out, puts nothing on screen.
    pub setup_seq: u64,
    /// When the sheet's estimate came in (`setup`'s census): Enter presses
    /// its Explain only once it has stood a moment to be read
    /// ([`crate::app::setup::SHEET_READ`]).
    pub setup_counted_at: Option<std::time::Instant>,
    /// What a first open's sheet asked for, waiting for the project to be
    /// open and its state loaded.
    pub pending_setup: Option<crate::app::setup::SetupIntent>,
    /// Workspace trust, loaded from clew's global data directory: which project
    /// roots may be opened, and which repo-specified language-server commands
    /// may run. Deliberately not stored in the project — see `trust`.
    pub trust: clew_core::trust::Trust,
    pub scanning: bool,
    pub sidebar: SidebarTab,
    /// The reading panel's view.
    pub margin_tab: MarginTab,
    /// Monotone counter minting call-tree identities. Each tree (and each
    /// `CallsMsg::Prepared` request) gets the next value; results carry it
    /// back, so children fetched for a tree that has since been replaced (a
    /// direction flip, a new hierarchy) can't graft onto the wrong nodes.
    pub call_token: u64,
    /// Identity of the latest value trace, so a stale answer is dropped.
    pub flow_token: u64,
    /// Monotone debug-run counter: bumped when a session starts or stops. Every
    /// DAP-side message carries the run it belongs to; a late event from a
    /// previous run (a final Terminated, a stop inspection) is dropped instead
    /// of landing on the next session.
    pub debug_run: u64,
    /// Live mirror of [`Self::debug_run`] shared with the adapter-startup stream:
    /// the stream re-checks it between its slow steps (spawn, initialize) so
    /// a Stop during `Launching` — when no client exists yet to disconnect —
    /// actually cancels the startup and kills what it already spawned,
    /// instead of a second adapter running invisibly. Kept in sync via
    /// `bump_debug_run`.
    pub debug_run_live: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// Monotone stop counter WITHIN a run: bumped on every stop and on every
    /// step/continue that leaves one. The run id alone cannot tell two stops
    /// of the same session apart, so a slow stack/scopes/watch reply for the
    /// first stop would land after the user continued (or after a second
    /// stop) and repaint the old frame, variables and highlight — feeding a
    /// stale location into `debug_context` and the reading trail. Results
    /// carry the value minted at their stop and are checked with
    /// `owns_debug_stop`.
    pub debug_stop: u64,
    /// The highest run id handed out: runs in tabs not on screen keep theirs
    /// ([`ParkedDebug::run`]), and a new one is above them all.
    pub debug_run_high: u64,
    /// The runs of the program in tabs not on screen, with all of each that
    /// is its own ([`ParkedDebug`]).
    pub debug_parked: Vec<ParkedDebug>,
    /// A parked run is swapped in to handle a message of its own, off
    /// screen: what it would show (the file it stopped in) is not shown.
    pub debug_off_screen: bool,
    /// The last tab id handed out ([`RunTab`]): one counter for real and fake
    /// runs, so the tabs stand in the order they were opened.
    pub run_tab_last: u64,
    /// The tab of the bottom panel on screen. The real run in it is the one
    /// in [`Self::debug`], the fake one the one in `proj.fake`: shown, a
    /// tab's run is swapped in.
    pub run_shown: Option<RunTab>,
    /// Which of the bottom panel's two kinds was picked last. What is
    /// drawn is [`App::panel_kind_shown`]: the terminals only while one is
    /// open.
    pub panel_kind: PanelKind,
    /// Persisted Imports/Importers direction preference across focus changes.
    pub import_dir: imports::Dir,
    /// The way the Call hierarchy reads, kept from one function to the
    /// next: every new tree opened on "Called By", whichever the reader had
    /// been reading.
    pub call_dir: callgraph::Direction,
    /// Writes the reading trail off the UI thread, one write at a time (see
    /// `App::save_history`). Window-level: the trail of a project just left
    /// still reaches its disk.
    pub trail_writer: TrailWriter,
    /// Where code is read from — local, or a remote host over SSH. This keys the
    /// server subscription: changing it restarts the transport against the new
    /// target, which is how an in-app Connect switches between local and remote.
    pub connection: connect::ConnTarget,
    /// The local project this window had open when it switched to a remote
    /// host: "Disconnect and Read Local Code" opens it again. Going remote
    /// closes it, and a connect that failed left the window empty, the
    /// project it was reading a folder pick away.
    pub left_local: Option<std::path::PathBuf>,
    /// Whether a page (Statistics, the Overview, a docs page…) covered the
    /// code panes when the window was last drawn: once it is put away, the
    /// code comes back scrolled where the reader left it.
    pub panes_covered: bool,
    /// A connect asked from the Connect form or its saved hosts, until the
    /// host answers (see [`Dial`]).
    pub dial: Option<Dial>,
    /// The Escape now reaching the key handler has done its work already —
    /// it cleared the Files filter (`WindowMsg::FileFilterEscaped`) — and is
    /// to do nothing more. Any key press consumes it.
    pub escape_taken: bool,
    /// Whether the user granted THIS remote connection the right to hold the
    /// AI API keys and run AI calls server-side (the per-host opt-in from the
    /// Connect form). Always reset to false on a transport switch; without
    /// it, AI calls stay on the client and no key ever crosses the SSH link.
    pub remote_ai_opt_in: bool,
    /// Remembered SSH hosts, shown in the Connect modal (from `connections.toml`).
    pub saved_connections: Vec<connect::SavedConnection>,
    /// The Connect modal's state (closed, editing a host, browsing a remote's
    /// folders). `None` when the modal is closed.
    pub connect: Option<ConnectUi>,
    /// Next request id for server calls that need a correlated reply.
    pub next_req_id: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// The first request id minted for the project open now: `next_req_id`
    /// as `App::forget_project_state` dropped the one before. An earlier id
    /// that nothing still waiting claims — the open's own requests, the
    /// handshake and a folder listing are claimed before this is looked at
    /// — was asked for a project since left, whose session, and every
    /// record of what it waited for, went whole: a refusal of one is
    /// nobody's, where it reached the status line as an error of this
    /// project's. Kept here, as the session a project starts with is every
    /// window's.
    pub session_first_req: u64,
    /// Root of an in-flight server `OpenProject`, so its `Tree` reply can build
    /// the project (abs paths resolve against it). Doubles as the identity
    /// check for the local-fallback `ScanDone`: a scan result for any other
    /// root is stale and dropped.
    pub pending_scan_root: Option<PathBuf>,
    /// The current transport instance number. Part of the subscription key
    /// (bumping it after a disconnect makes iced tear down the dead stream
    /// and start a fresh one — that is the reconnect mechanism), and bumped
    /// on every target switch too, so it alone identifies a transport:
    /// every transport message carries the value it was minted under, and a
    /// late message from a dead or replaced transport is recognized and
    /// dropped by comparing it.
    pub conn_gen: u64,
    /// Whether the next transport instance replaces one that died (delays
    /// the respawn briefly to stop crash hot-loops). Cleared on a
    /// user-initiated switch, which should connect immediately.
    pub conn_respawn: bool,
    /// Why the last clew-server refused our handshake (protocol version or
    /// build fingerprint), while that verdict still stands.
    ///
    /// Two jobs, both about a failure that RETRYING CANNOT FIX: it keeps the
    /// only actionable message ("rebuild the server") on screen, which the
    /// reconnect line used to overwrite milliseconds later, and it stops
    /// `on_server_disconnected` from re-keying the subscription — the same
    /// binary answers the same way every time, so the automatic reconnect
    /// spawned and reaped a server every 1.5 s for the rest of the session.
    /// A transport that merely DIED leaves this `None` and still reconnects.
    /// Cleared whenever a fresh transport comes up, so a user-initiated
    /// connect or project open gets a full verdict again.
    ///
    /// A local transport that gave up (`ServerMsg::Unavailable`: the binary
    /// would not start, or reconnecting stopped) latches it too: that stream
    /// has ended, so only a re-keyed subscription brings a server back, and
    /// the next project open is what re-keys it.
    pub handshake_failure: Option<String>,
    /// This window is closing, or the app quitting: it wants no clew-server
    /// any more (`wants_server`), so its transport is released — the server
    /// sees EOF and gets its teardown grace, which the quit waits for
    /// (`server::all_servers_reaped`) — and a transport that ends meanwhile
    /// is not restarted.
    pub quitting: bool,
    /// The current project instance. Bumped on every project install
    /// (`on_scan_done`) and every transport switch; async task results
    /// carry the value they were spawned under and are dropped when it no
    /// longer matches. A `root` comparison alone cannot do this: a local
    /// and a remote project can share the same absolute path while being
    /// different machines' code.
    pub project_epoch: u64,
    /// The `project_epoch` the connected server was last told about: set when
    /// its `Tree` reply installs the project, or when `sync_project_to_server`
    /// hands it a project opened by the local fallback. Server notifications
    /// name only a root, so they are applied only while this equals
    /// `project_epoch` (see `App::owns_server_event`): a same-rooted project
    /// the client re-opened on its own is not the one the server's watcher is
    /// still reporting on.
    pub server_epoch: u64,
    /// Next handle for a server-spawned process (language server / debug adapter).
    pub next_proc_id: u64,
    /// language -> spawn generation. Bumped every time a server (re)start or
    /// install begins for that language; a `LspMsg::StartResult` / `LspMsg::DownloadResult`
    /// carrying an older generation is from a superseded spawn (restart, project
    /// switch) and is dropped instead of installing a dead client as Ready.
    pub lsp_gen: std::collections::HashMap<String, u64>,
    /// Whether embeddings can be made with what is saved.
    pub embed_available: bool,
    /// While they cannot, why, as what to do (`App::refresh_embeddings`).
    pub embed_missing: String,
    /// Whether the collapsible bottom panel — the debugger's — is shown.
    pub show_bottom: bool,
    /// Where the floating Ask window is.
    pub ask_view: AskView,
    /// The menu of Ask's sessions, open under the card's title.
    pub ask_sessions_menu: bool,
    /// What the menu's search looks for; cleared as the menu closes.
    pub ask_sessions_query: String,
    /// Whether something was over the window at the last update — the
    /// tutorial, a dialog — so the sessions menu closes as one comes up.
    pub(crate) ask_menu_covered: bool,
    /// Voice: listening, the words heard, the speech models.
    pub(crate) voice: crate::app::voice::VoiceState,
    /// EmbeddingGemma's download, for embeddings made on this computer.
    pub(crate) local_embedding: crate::app::embedding::LocalEmbedding,
    /// The debugger (DAP): the active session plus breakpoints and watches that
    /// persist across sessions (see [`DebugState`]).
    pub debug: DebugState,
    /// Opt-in: while paused, hovering an identifier evaluates it in the
    /// debuggee. Off by default — an evaluation can run the program's own code
    /// (getters, `Debug`/`toString` impls) with side effects.
    pub debug_hover_eval: bool,
    /// Whether an LLM key is configured (gates the explain UI). Checked at
    /// startup / project open, not per frame.
    pub llm_available: bool,
    /// The chat-model config as last read (`None` inside = no key configured),
    /// so the dozen flows that need it do not each re-read `config.toml`.
    /// Dropped — and re-read on next use — when this window saves Settings,
    /// when a project opens, and when the window regains focus (another
    /// window may have saved Settings meanwhile). See `App::llm_config`.
    pub llm_config_cache: Option<Option<llm::Config>>,
    /// The pictures on the web the documents read show, by address: being
    /// downloaded, downloaded, or not (`app::webpics`). Kept for the run:
    /// a README opened again draws them at once.
    pub web_pictures: HashMap<String, crate::app::webpics::WebPicture>,
    /// Test connection of the saved model, as the tour's sheet asked for it.
    pub model_check: ModelCheck,
    /// Whether the toolbar's "More" overflow menu is open.
    pub show_tools_menu: bool,
    /// Whether the strip's Run menu is open: Run, Debug, Fake Run and Fake
    /// Debug, under the bug.
    pub show_run_menu: bool,
    /// The interactive tutorial: the current step index while a tour is running,
    /// `None` when idle (see `crate::app::tutorial`).
    pub tutorial: Option<usize>,
    /// The layout the running tour began from, given back when it ends.
    pub(crate) tutorial_layout: Option<crate::app::tutorial::TourLayout>,
    /// The sheet before the tour, while it is up.
    pub(crate) tour_prep: Option<crate::app::tutorial::TourPrep>,
    /// The sample this window's tour is on: set as the window opens it,
    /// for the tour to begin once it is open.
    pub(crate) tour_sample: Option<crate::app::tour_sample::Placed>,
    /// Folders opened on this machine before, newest first: offered on the
    /// welcome screen (`crate::app::recent`).
    pub(crate) recent_folders: Vec<PathBuf>,
    /// Where they are kept: clew's data directory, none for a test's app
    /// (one sets its own) — every test's data directory is the same, and
    /// hundreds of them opening folders at once wrote over each other's.
    pub(crate) recent_store: Option<PathBuf>,
    /// What the step on screen shows once the file it opened has loaded.
    pub(crate) tour_then: Option<(PathBuf, Vec<Message>)>,
    /// The status-bar `#[cfg]` target dropdown is open.
    pub show_target_menu: bool,
    /// The app menu of Windows and Linux (the ☰ in the top bar) is open.
    pub show_app_menu: bool,
    /// The reader's View menu (View ▾ among the file tools) is open.
    pub show_view_menu: bool,
    /// The sidebar's More views menu (the ⋯ after its views) is open.
    pub show_views_menu: bool,
    /// The drop-down open in the window (`ui::picker`), if one is.
    pub picker: Option<crate::app::pickers::Picker>,
    /// What the Files view is narrowed to; empty shows the whole tree.
    pub file_filter: String,
    /// Which plugin's view the sidebar shows as [`SidebarTab::Plugin`].
    pub side_plugin: Option<crate::app::plugins::SideRef>,
    /// What that view is narrowed to; empty shows all of it.
    pub side_search: String,
    /// Its search's placeholder, "Search {view}", in the reader's language.
    pub side_hint: String,
    /// Whether the Files view's tree has the keyboard (`ui::tree_keys`).
    pub tree_focused: bool,
    /// Whether the row the tree's keys rest on is ringed: once keys moved
    /// there or brought the keyboard in (an arrow, its code in jump mode,
    /// ↓ from the filter), not after a click — a ring round the folder just clicked,
    /// beside the open file's own mark, was a second "here" for nothing.
    pub tree_ring: bool,
    /// The customizable command keymap (loaded from the global config).
    pub keymap: keymap::Keymap,
    /// What is awaiting a new chord (capture mode), if anything: a command
    /// of Clew's own, or a plugin's.
    pub rebinding: Option<keymap::Rebind>,
    /// Transient message in the shortcuts modal (conflict / invalid key).
    pub keymap_notice: Option<String>,
    /// Show LSP inlay hints (inferred types, parameter names) inline.
    pub show_inlay_hints: bool,
    /// Have a document's source and the PDF made of it, side by side, each be
    /// where the other is (`app::documents::sync`).
    pub sync_pdf: bool,
    /// Math Notation: Lean's goals and statements drawn as mathematics
    /// (`app::leanmath`), not as Lean writes them.
    pub show_lean_math: bool,
    /// The formulas drawn for them so far.
    pub(crate) lean_math: crate::app::leanmath::LeanMath,
    /// The formulas in what is read, typeset (`app::formulas`).
    pub(crate) formulas: crate::app::formulas::Formulas,
    /// Show the code minimap on the right edge of the editor.
    pub show_minimap: bool,
    /// Show in the Files view what the project's tree leaves out — the
    /// files and folders an ignore rule hides, the build's and the
    /// packages' folders — dim, in their place (`app::leftout`).
    pub show_ignored: bool,
    /// How a data file of each kind was last shown: the next one opens so.
    pub data_forms: HashMap<crate::editor::data::Origin, crate::editor::data::Form>,
    /// The languages whose files were last read as their pages, not as
    /// their source (`app::pages`): the next one opens so.
    pub(crate) read_as_pages: HashSet<&'static str>,
    /// The caret line's blame past its end (the View menu's "Inline
    /// blame"). Off as the design has it: when a function last changed is
    /// the margin's note, and History's.
    pub show_inline_blame: bool,
    /// Lines down the code's indentation (the View menu's "Indent Guides").
    /// Off as the design has it.
    pub show_indent_guides: bool,
    /// Code info (the peek: a word's docs, type, diagnostic) shows when the
    /// pointer rests on a word (the View menu's "Info when the pointer
    /// rests"). Off as shipped: it shows when asked — the pointer on a word
    /// with ⌥ (Alt) held, or Show Info (⌘K, `K`) for the word at the caret —
    /// and a card the size of a crate's docs no longer opens over the code
    /// wherever the pointer pauses.
    pub peek_on_rest: bool,
    /// Explain again, by itself, the code a change on disk made new or
    /// different — a few AI calls at a time (Settings → Usage and cost).
    /// Off, the status bar says the explanations are out of date, and
    /// refreshing them asks first, with what it would cost.
    pub keep_explanations_fresh: bool,
    /// Whether Ask's "Try Asking" questions are written by the model for
    /// where the reader is (one small call a place), or templates.
    pub suggest_questions: bool,
    /// The LLM settings modal: whether it's open and its draft fields (see
    /// [`SettingsDraft`]).
    pub settings: SettingsDraft,
    /// Who answers the Ask panel: `None` for clew's own agent, else the name
    /// of a configured ACP agent (persisted as `ask_agent` in config.toml).
    pub ask_agent: Option<String>,
    /// The window draws an overlay of a widget's own — a picker's menu, a
    /// tooltip — over everything else, as last reported (`ui::placed::
    /// watch_overlays`): it may hide any question (see
    /// `App::question_on_screen`). A question's own tooltip, shown where
    /// the pointer rests on one of its controls, is not one.
    pub overlay_open: bool,
    /// The window system tells the window nothing of where it is on the
    /// screen (Wayland): a window moved under a resting pointer is seen
    /// only as the pointer moving over what is in it, so a question's delay
    /// counts from that too (`ui::placed`).
    pub arm_on_enter: bool,
    /// The ACP agents configured, as last read (the Ask panel's picker).
    pub acp_agents: Vec<clew_core::acp::AgentConfig>,
    /// Light/Dark/System appearance preference (persisted; drives the palette).
    pub theme_pref: theme::ThemePref,
    /// Auto-update state: the available release plus any in-progress download /
    /// install (see [`UpdateState`]).
    pub update: UpdateState,
    /// What the AI key spends: the ledger as last read, the balance, the
    /// prices being typed (`app::usage`).
    pub usage: crate::app::usage::UsageState,
    /// The plugins installed, the one running, the install asked about
    /// (`app::plugins`).
    pub plugins: crate::app::plugins::Plugins,
    /// Overlay view: `true` shows the node-link map, `false` the list.
    pub graph_mode: bool,
    /// Map projection: `true` renders the force graph in 3D (orbit + depth),
    /// `false` flattens it to a plain 2D plane. Applies to every graph map.
    pub graph_3d: bool,
    /// Whether the 3D map auto-spins (idle rotation). Toggled from the map header.
    pub graph_spin: bool,
    /// Heat: the map colours nodes by how often their file changed over the
    /// recent history ([`ProjectSession::churn`]) instead of by language.
    /// Toggled from the map header; applies to every graph map.
    pub graph_heat: bool,
    /// Bumped to put the map's camera back where it starts (`GraphMsg::FitView`).
    pub graph_fit_rev: u64,
    /// What the map's search field holds (`GraphMsg::Search`).
    pub graph_search: String,
    /// Which of the search's matches the camera is on, counted from 0.
    pub graph_found: usize,
    /// Bumped to send the map's camera to the match it is on, or back over
    /// the whole map once the search is cleared.
    pub graph_focus_rev: u64,
    /// Whether the left sidebar (files / search / marks / calls / imports) is shown.
    pub show_left_sidebar: bool,
    /// Whether the right sidebar (Outline / Explain tabs) is shown.
    pub show_right_panel: bool,
    /// Monotonic LSP document version, bumped on every `didChange`.
    pub lsp_doc_rev: i64,
    /// Mints [`BlameWhy::token`]. Monotonic for the window's lifetime, so a
    /// token can never be reused by a later request.
    pub blame_why_seq: u64,
    /// Mints [`crate::app::model::Insight::token`], like `blame_why_seq`.
    pub insight_seq: u64,
    /// Mints [`crate::app::proof::ProofWalk::token`], likewise.
    pub proof_seq: u64,
    /// Mints [`crate::app::proof::LeanGoals::token`], likewise.
    pub lean_goals_seq: u64,
    /// The margin has been turned to the Lean goals once, for the first
    /// Lean file read: after that, the tab is the reader's to choose.
    pub lean_goals_offered: bool,
    /// The command palette's list, as last built (see `app::palette`).
    pub(crate) palette: Vec<crate::app::palette::PaletteCommand>,
    /// The palette commands run last, most recent first.
    pub(crate) palette_recent: Vec<crate::app::palette::Recent>,
    /// The command bar's suggestions, as last built: what it offers with
    /// nothing typed (see `app::palette`).
    pub(crate) palette_home: Vec<crate::app::palette::Suggestion>,
    /// What the window offered a click when the command bar opened
    /// (`ui::heard::gather`): each control the bar lists by its name, for
    /// the reader to run (`App::run_from_bar`) — never the agent.
    pub(crate) palette_screen: Vec<crate::ui::heard::Target>,
    /// Bumped whenever inlay hints are turned off, invalidating every request
    /// still in flight (see [`crate::app::message::LspMsg::InlayHintsLoaded`]).
    pub inlay_gen: u64,
    /// Whether the "Language Servers" management panel is open.
    pub server_panel: bool,
    /// Installed servers listed in the management panel (name, version, bytes).
    pub installed_servers: Vec<lsp::store::InstalledServer>,
    /// Per language, where its server would come from (the panel's row
    /// status), as the last background listing found it. Probing the store
    /// is filesystem work, so the view reads this instead of probing per
    /// frame.
    pub lsp_located: HashMap<String, LocatedKind>,
    /// Mints server-panel listings (see `LspMsg::PanelListed::seq`).
    pub server_panel_seq: u64,
    /// True while a mouse drag-selection is in progress.
    pub selecting: bool,
    /// True when the code view (not a text input/finder) has keyboard focus,
    /// so Vim-style motion keys move the cursor instead of typing.
    pub code_focused: bool,
    /// Jump mode (⌘J): what has been typed of a control's code while the
    /// codes are up (`ui::jump`); `None` while they are not.
    pub jump: Option<String>,
    /// The keyboard's ring, on a row of the menu that is up: where it is
    /// asked to be (`ui::ring`); `None` while it is not up.
    pub(crate) ring: Option<crate::ui::RingAsk>,
    /// Whether the code held the keys when the ring came up — or was given
    /// them since, by the row the ring pressed: they go back to it when the
    /// ring is put away by a key, or once the dialog its row opened is gone.
    pub ring_code: bool,
    /// What the ring last said in the status bar (the name of the row it
    /// is on): taken away with the ring, unless something else has been
    /// said there since.
    pub(crate) ring_said: String,
    /// Whether a menu was up as the last message was handled, and whether
    /// the tree held the keys as it came up: they are the tree's again as
    /// it goes (`App::sync_menu_keys`).
    pub(crate) menu_up: bool,
    pub(crate) menu_tree_keys: bool,
    /// Pending `g` prefix for two-key motions (gg / gd / gr / gi / gy).
    pub pending_g: bool,
    /// Pending `z` prefix for fold commands (za / zR / zM) and for placing
    /// the caret's line in the view (zz / zt / zb).
    pub pending_z: bool,
    /// Pending `y`: a second one copies the caret's line (yy).
    pub pending_y: bool,
    /// A number typed before a reading key (`5j`, `30G`): how many times
    /// it is done, or the line it goes to.
    pub pending_count: Option<usize>,
    /// The jump labels over the code (`s`): where each goes, and what has
    /// been typed of one (`app::readkeys`). `None` while they are not up.
    pub(crate) code_jump: Option<crate::app::readkeys::CodeJump>,
    pub modifiers: keyboard::Modifiers,
    /// The files it started without that are not said yet
    /// (`App::say_unused_at_start`).
    pub(crate) unused: Unused,
    pub status: String,
    /// What the status line said as the last message was handled, and since
    /// when (`App::note_status`): a notice goes once it has been read
    /// (`STATUS_LIFETIME`), so "Copied 3 lines" does not stand over the
    /// counts all afternoon. `None` for the words the window opened with,
    /// and for an empty line.
    pub status_seen: String,
    pub status_since: Option<std::time::Instant>,
    /// The language the status line's words were last said in: a notice
    /// said before the language changed stays in the old one ("调试器已停止"
    /// on an English screen) — it goes when the language does.
    pub status_lang: crate::i18n::Lang,
    /// An AI action that failed, as the status line says it: it stands, in
    /// a place of its own — in the danger colour, with a way to try again
    /// and a way to the settings — beside whatever else is said, until it
    /// is dismissed, tried again, or done again successfully. A failure
    /// said with the other notices went with them: missed by anyone who
    /// looked away for ten seconds, or said over by the next message.
    pub failure_notice: Option<FailureNotice>,
    /// What the status line said last, in the wait a close or a quit is in,
    /// of the window waiting for its host (`App::show_waiting`): said once,
    /// it is not said again over what the line says since, unless that is
    /// taken back (`App::update_waiting`). The line still says it while it
    /// holds these words, in whatever language they were said. Cleared as
    /// the wait ends.
    pub waiting_said: Option<String>,
    /// The main window's id, set once it is opened (daemon mode opens windows
    /// explicitly). Used to target window operations at the right window.
    pub main_window: Option<iced::window::Id>,
    /// Logical window size (from resize events), drives responsive layout and
    /// clamps the draggable panel sizes below.
    pub window_width: f32,
    pub window_height: f32,
    /// Whether the window is in fullscreen (toggled by the green control).
    pub fullscreen: bool,
    /// The window fills the screen's work area (Windows and Linux, whose
    /// maximize button then shows "restore").
    pub maximized: bool,
    /// The window's size as the system gives it; [`Self::window_width`] and
    /// [`Self::window_height`] are what is inside its frame.
    pub window_outer: iced::Size,
    /// The width of the frame Clew draws round its borderless window (the
    /// design's 1 px border), `0` where there is none: on macOS, whose
    /// window keeps the system's, and while the window fills the screen.
    pub window_frame: f32,
    /// The radius Clew rounds its window's corners to (the design's 12),
    /// `0` where it leaves them square: on macOS, which rounds the window
    /// itself; and on Linux and Windows while the window fills the screen,
    /// or where its corners cannot be left clear (see [`Self::composited`]
    /// and [`Self::software_renderer`]; Windows 11 rounds such a window).
    pub window_radius: f32,
    /// Whether the window system composites the window over the desktop,
    /// so a corner left clear shows what is under it: always on Wayland;
    /// on X while a compositing manager runs; on Windows when the window
    /// presents through a visual (`app::corners`).
    pub composited: bool,
    /// Whether iced draws the window with its software renderer, whose
    /// surface has no alpha to leave a corner clear with (Wayland's), or
    /// does not present through a visual (Windows').
    pub software_renderer: bool,
    /// Whether the window has keyboard focus. The custom traffic-light controls
    /// grey out when it doesn't, like native macOS.
    pub window_focused: bool,
    /// The question whose Allow is within reach, and since when (see
    /// [`crate::app::model::Asking`]).
    pub asking: crate::app::model::Asking,
    /// Whether the pointer is over the traffic-light cluster, so the icons show
    /// on all three (native behaviour), not just the hovered one.
    pub controls_hovered: bool,
    /// Whether the pointer is on the status line's words and chips: a
    /// failure standing there holds still meanwhile (`FailureNotice::held`).
    pub status_hovered: bool,
    /// User-draggable panel sizes (px): left sidebar width, right context-panel
    /// width, and the bottom debug/ask panel height. See [`resize::Divider`].
    pub sidebar_width: f32,
    pub right_width: f32,
    pub bottom_height: f32,
    /// Whether the reader set the bottom panel's height (dragged its
    /// divider): until then it takes no more than a share of a short
    /// window ([`App::bottom_shown_height`]).
    pub bottom_sized: bool,
    pub font_size: f32,
    /// How many asynchronous messages `dispatch` dropped at its one ownership
    /// check (see `Message::origin`). Test instrumentation: it is how a test
    /// shows that a stale message was stopped THERE, before any handler.
    #[cfg(test)]
    pub stale_dropped: usize,
    /// The WALK tab's own controls (they outlive a project: see [`WalkUi`]).
    pub walk_ui: WalkUi,
    /// The DOCS tab's view options (they outlive a project: see [`DocsView`]).
    pub docs_view: DocsView,
}

/// One entry or TOML-key change to a remote mergeable store, kept until the server
/// acknowledges it (see `ProjectSession::remote_edits`).
#[derive(Debug, Clone)]
pub struct RemoteEdit {
    /// The store, under `.clew/`.
    pub rel: String,
    /// The idempotency key (`Request::EditState::edit_id`): the same for
    /// every sending of this change, so the server applies it once.
    pub id: String,
    pub merge: clew_protocol::StateMerge,
    /// The request carrying it over the CURRENT transport; `None` until it
    /// has been sent on it (and again once that transport died).
    pub request: Option<u64>,
    /// A host may have applied it, or may yet: it is on the wire, or it was
    /// when a transport died ([`Self::adrift`]). Such an edit is sent again,
    /// never left out. `false` until it is first sent, and again once the
    /// host answers that it could not apply it (`Failed`) — unless it is
    /// adrift: a later change to its entry may then take its place
    /// (`App::drop_superseded`).
    pub may_have_landed: bool,
    /// It was on the wire when a transport died, unanswered: the host that
    /// took it may apply it at any time — its worker slow, the last frames
    /// read after the next transport replayed the edit — whatever a later
    /// host answers of its replay. Left out once the next host had failed
    /// the replay, it landed after the edit that took its place, over it: a
    /// note ended as its first save. Set for good.
    ///
    /// What this does NOT close: an adrift edit the next host fails
    /// [`crate::app::remote_state::EDIT_ATTEMPTS`] times is given up, said
    /// to be lost, and the edits after it go; the host it went down with
    /// may still apply it after them. That takes that host's worker holding
    /// the frame through every pause of the retries — seconds — and the
    /// next host failing the store each time; the ledger that de-duplicates
    /// replays cannot order a writer it never hears from again.
    pub adrift: bool,
    /// Transient failures so far: the server could not write it (an I/O
    /// error, a lock, a panic). This client's request queue being full is
    /// none: the edit goes with the next tick, or answer, that finds room
    /// (`App::send_remote_edits_due`).
    pub failures: u32,
    /// Held back until then after such a failure — or due at once, after a
    /// full queue; the tick sends it again.
    pub retry_at: Option<std::time::Instant>,
}

/// The journaled edits given up while a window closes, kept to be named in
/// its questions (see `ProjectSession::remote_edits_lost`).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LostEdits {
    /// The first [`crate::app::remote_state::LOST_KEPT`] of them: each by
    /// its id (`RemoteEdit::id`), with the entry it changed as the user
    /// knows it (`remote_state::entry_name`) — not the edit itself, which
    /// for a walkthrough carries the whole tour.
    pub kept: Vec<(String, String)>,
    /// The ones given up past those: by their ids alone, which the user's
    /// agreement to lose them names (`crate::shell`), while a question says
    /// only how many they are. Counted without their ids, one given up after
    /// a question was asked went unasked about.
    pub unnamed: Vec<String>,
}

/// Mints edit ids for one project session: a random prefix drawn at the
/// first edit, then a counter — unique across windows, sessions and
/// machines editing the same remote store, since the server keeps the ids it
/// applied per store (`clew_core::statefile::merge_file`).
#[derive(Debug, Default)]
pub struct EditIds {
    prefix: Option<String>,
    next: u64,
}

impl EditIds {
    /// The next id: `<32 random hex digits>-<n>`.
    pub fn mint(&mut self) -> String {
        let prefix = self.prefix.get_or_insert_with(random_hex_128);
        self.next += 1;
        format!("{prefix}-{}", self.next)
    }
}

/// 128 random bits as 32 hex digits: from the OS (`/dev/urandom`), or — only
/// if that cannot be read — from std's randomly keyed hasher over the time,
/// the process id and a counter.
fn random_hex_128() -> String {
    use std::io::Read;
    let mut bytes = [0u8; 16];
    let from_os = std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut bytes));
    if from_os.is_err() {
        use std::hash::{BuildHasher, Hasher};
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        for half in bytes.chunks_mut(8) {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u64(N.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
            h.write_u32(std::process::id());
            h.write_u128(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or_default(),
            );
            half.copy_from_slice(&h.finish().to_le_bytes());
        }
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The import graph's queue of changes and its single off-thread job (see
/// `App::schedule_imports`).
#[derive(Debug, Default)]
pub struct ImportWork {
    /// Changes not yet handed to a job, merged per file.
    pub pending: imports::ImportBatch,
    /// A job is running. One at a time: it applies its batch to a copy of the
    /// graph the window shows, and a second job alongside it would compute
    /// from a graph without the first one's changes.
    pub running: bool,
    /// The batch the running job applies, held until it lands (the job
    /// reads it here): a job that fails hands nothing back, and its changes
    /// run once more (`retry`) instead of being lost.
    pub in_flight: Option<Arc<imports::ImportBatch>>,
    /// The batch of a job that failed, to run once more before anything
    /// queued since — which changes the same files again, so it applies
    /// after it (`ImportBatch::retry_before`). A second failure drops it:
    /// requeued for good, a batch that failed every time failed every job
    /// after it, and the graph froze.
    pub retry: Option<imports::ImportBatch>,
    /// The running job is that second run.
    pub retrying: bool,
    /// The resolver the last job built, reused by the next unless its batch
    /// asks for a new one — which everything that can change what a resolver
    /// is built from does (`ImportBatch::reresolve`).
    pub resolver: Option<Arc<imports::Resolver>>,
    /// Lay the overview's module map out again when the next job lands.
    pub refresh_overview: bool,
    /// How many jobs have started: the number of the one running, or of the
    /// last one that ran — single flight, so a job that lands is always the
    /// last one started.
    pub started: u64,
    /// The call graph is due a refresh once the import graph has caught up:
    /// files it is linked from were parsed (`App::on_files_indexed`),
    /// deleted, or published by a remote host (`Event::ProjectSymbols`), and
    /// their imports — the scope it links through — resolve in a job still
    /// to land. Built at once, against the scope from before, it was stale
    /// the moment that job moved the scope, and built a second time — on a
    /// remote project, a second whole-project `ProjectCalls` on the host.
    ///
    /// The number of the job whose landing refreshes it: the first to carry
    /// a change it waits on (`App::refresh_deferred_calls`). Not "when no job
    /// is left running": a steady stream of edits keeps one running, and the
    /// refresh never came.
    pub refresh_calls: Option<u64>,
}

/// A map from each of the project's files to what the index holds for it —
/// its symbol-index entries, its call sites — kept as ONE shared map, so the
/// work the window hands off (an incremental LSP refine pass, a call-graph
/// build) takes all of it as a single `Arc` clone, however many files the
/// project has. Handed one `Arc` per file instead, each such pass cost the
/// window a step that grew with the project, once per watcher batch.
///
/// It is written in place (`Arc::make_mut`) while nothing else holds it, so
/// a batch costs what it changes. A write while something still does copies
/// the whole map first — which is why what it is handed to lets its share go
/// as soon as it has read what it needs.
#[derive(Debug)]
pub struct PerFile<V>(Arc<HashMap<PathBuf, V>>);

impl<V> PerFile<V> {
    /// Remove every entry. A map something else still holds is let go, not
    /// copied to be emptied.
    pub fn clear(&mut self) {
        match Arc::get_mut(&mut self.0) {
            Some(map) => map.clear(),
            None => self.0 = Arc::default(),
        }
    }

    /// How many hold the map: the window, and each pass handed it that has
    /// not let its share go yet.
    #[cfg(test)]
    pub(crate) fn holders(&self) -> usize {
        Arc::strong_count(&self.0)
    }

    /// A handle to the map that is no share of it, which still tells how
    /// many hold it (`Weak::strong_count`).
    #[cfg(test)]
    pub(crate) fn downgrade(&self) -> std::sync::Weak<HashMap<PathBuf, V>> {
        Arc::downgrade(&self.0)
    }
}

impl<V: Clone> PerFile<V> {
    /// Set `path`'s entry, returning the one it replaces.
    pub fn insert(&mut self, path: PathBuf, value: V) -> Option<V> {
        Arc::make_mut(&mut self.0).insert(path, value)
    }

    /// Remove `path`'s entry, returning it. A path without one leaves the map
    /// as it is: shared, it is not copied for nothing.
    pub fn remove(&mut self, path: &Path) -> Option<V> {
        if !self.0.contains_key(path) {
            return None;
        }
        Arc::make_mut(&mut self.0).remove(path)
    }
}

impl<V> Clone for PerFile<V> {
    /// Another share of the same map: one `Arc` clone, whatever its size.
    fn clone(&self) -> Self {
        PerFile(Arc::clone(&self.0))
    }
}

impl<V> Default for PerFile<V> {
    fn default() -> Self {
        PerFile(Arc::default())
    }
}

impl<V> From<HashMap<PathBuf, V>> for PerFile<V> {
    fn from(map: HashMap<PathBuf, V>) -> Self {
        PerFile(Arc::new(map))
    }
}

impl<V> std::ops::Deref for PerFile<V> {
    type Target = HashMap<PathBuf, V>;

    fn deref(&self) -> &HashMap<PathBuf, V> {
        &self.0
    }
}

/// A file's commits as git read them (newest first), or why it could not.
pub type FileHistory = Result<Vec<crate::git::HistCommit>, String>;

/// Everything the window holds for the OPEN project: the project itself, what
/// was derived from it, what the reader built up in it, the surfaces that
/// show it, and the work in flight for it.
///
/// `App::proj` is replaced whole — never reset field by field — when the
/// project is left (another one is installed, or the transport switches:
/// see `App::forget_project_state`), and [`ProjectLink`] likewise when the
/// transport under it dies. A field added here is therefore reset by
/// construction; the reset lists that used to live in `on_scan_done`,
/// `drop_project_work`, `drop_connection_state` and `connect_to` (and that
/// kept missing fields: time travel, the diff and blame popups, note
/// editors, caches) are gone. What leaving still does explicitly is STOP
/// work that runs elsewhere (a pass on the blocking pool, an agent turn on
/// the server, a debuggee) — see `App::drop_project_work` — and say what the
/// user loses (an unsaved draft, unsent remote state).
///
/// Its request sequences (`search_seq`, `explain.generation`, …) start over
/// with it: every async result carries a [`crate::Stamp`] of the project
/// instance it was spawned for and is dropped in `dispatch` once that
/// instance is gone, so a sequence only has to order work WITHIN one
/// session.
#[derive(Debug)]
pub struct ProjectSession {
    /// The scripts of the project's packages, read when the command bar
    /// opens (`App::refresh_package_scripts`): each package's folder (the
    /// root's empty), the package manager it uses, and its scripts' names.
    pub package_scripts: Vec<(String, &'static str, Vec<String>)>,
    // -- The project and its index -----------------------------------------------
    /// The open project: its root, tree and file list (`None` while none is).
    pub project: Option<Project>,
    /// This project's derived-artifact directory (`clew_core::derived::dir`),
    /// inside clew's own data dir — never inside the project, whose contents
    /// the repository controls. `None` when there is no data directory, in
    /// which case every derived cache runs in memory for the session.
    pub derived_dir: Option<PathBuf>,
    /// Languages actually present in the project that clew can serve.
    pub project_languages: Vec<String>,
    /// Of those, the ones the project's own code is written in
    /// (`setup::setup_languages`): not a lone script in a vendored folder,
    /// nor its JSON. What Settings → Language servers lists, with any
    /// language whose server was asked for.
    pub code_languages: Vec<String>,
    /// What the last look found its language servers still take to set up
    /// (`App::look_for_missing_setup`), and which look that was: a look
    /// begun before the latest one saw less.
    pub setup_missing: Vec<crate::app::setup::SetupServer>,
    pub setup_look: u64,
    /// The languages a one-click Set up is fetching servers for: while any
    /// is on its way, the status bar says it is setting up.
    pub setting_up: Vec<String>,
    /// Every language present in the project, served or not — the ones a
    /// server program of the user's can be chosen for.
    pub file_languages: Vec<String>,
    /// Whole-project content-hash oracle: the authority on what changed, so the
    /// watcher's noisy events collapse to real byte changes.
    pub registry: incremental::Registry,
    /// The flattened view of `symbol_index_by_file` the symbol finder
    /// consumes (its results are indices into it). Flattening copies every
    /// symbol of the project, so it is NOT redone per change: a change marks
    /// it stale (`symbol_index_stale`) and it is rebuilt when the finder needs
    /// it — at once while the finder shows symbols, else when it next does
    /// (`App::fresh_symbol_index`).
    pub symbol_index: Arc<Vec<SymbolEntry>>,
    /// `symbol_index` no longer reflects `symbol_index_by_file`.
    pub symbol_index_stale: bool,
    /// Symbol index kept per file so a single file can be re-indexed in place;
    /// `symbol_index` is the flattened view the finder consumes. One shared
    /// map ([`PerFile`]): an incremental refine pass and a call-graph build
    /// take it whole, as one `Arc`.
    pub symbol_index_by_file: PerFile<Arc<Vec<SymbolEntry>>>,
    /// Per file, the call sites the symbol index read off the same parse
    /// (`index::FileFacts::calls`) — what the local project call graph is
    /// built from (`ProjectCallGraph::build_from_calls`), so that build
    /// parses nothing a second time. Kept in step with
    /// `symbol_index_by_file`: the index build, each watcher batch and each
    /// deletion update both. Only files that contribute (non-empty calls).
    /// Shared the same way ([`PerFile`]).
    pub calls_by_file: PerFile<Arc<projectcalls::FileCalls>>,
    /// Bumped by every `App::rebuild_symbol_index` — every change to the
    /// index goes through it — so view work derived from the index (the
    /// project-calls overlay's test filter) can be memoized by it.
    pub symbol_index_rev: u64,
    /// The whole-project symbol index is being built (warm start).
    pub indexing: bool,
    /// What the last symbol-index build left out (its file / size caps), so
    /// the trees and the finder can say the index is incomplete instead of
    /// silently missing files.
    pub index_cap_note: Option<String>,
    /// The files that build left out for their size, by their path in the
    /// project, with it ([`crate::graph::index::Indexed::too_large`]).
    pub index_too_large: Vec<(String, u64)>,
    /// Project-wide Rust type relations (traits implemented / implementors),
    /// built off-thread after indexing and rebuilt as Rust files change; feeds
    /// the hover structure peek.
    pub structure: structure::StructureIndex,
    /// The registry revision the live `structure` was read at, so a build that
    /// started earlier and finished later cannot put the pre-edit relations
    /// back (the same freshness key `stats.rev` and `project_calls.rev` use).
    pub structure_rev: u64,
    /// A structure build is in flight. It re-reads and re-parses every Rust
    /// file in the project, so it is single-flight: an edit burst must not
    /// stack one whole-project parse per save.
    pub structure_building: bool,
    /// Rust files changed while that build was running, so its result is
    /// already behind. One rebuild is spawned when it lands, rather than one
    /// per event while it ran.
    pub structure_dirty: bool,
    /// Whole-project file→file import graph, derived from tree-sitter and kept
    /// incrementally fresh; the Imports sidebar tab is a view onto it. Written
    /// only by the import-graph job (`App::queue_imports`), off the UI thread:
    /// the window queues changes and swaps each result in.
    pub import_graph: Arc<imports::ImportGraph>,
    /// Bumped whenever a job changes `import_graph`'s edges, so view work
    /// derived from them is memoized by it.
    pub import_graph_rev: u64,
    /// The project's documents as the index and the import graph have them,
    /// with what was read of them (`App::documents`).
    pub documents: std::cell::RefCell<Option<crate::app::documents::around::Kept>>,
    /// Bumped whenever a job changes which project files some file imports:
    /// what `ImportGraph::scope_map` gives the call graph
    /// (`imports::Applied::scope_changed`). External and unresolved imports,
    /// edge kinds and lines moving do not count.
    pub import_scope_rev: u64,
    /// The import graph's queued changes and its single job (see [`ImportWork`]).
    pub import_work: ImportWork,
    /// The import tree currently shown, rooted at the active file.
    pub import_tree: Option<imports::ImportTree>,
    /// The identity of `import_tree`, minted (`App::mint_request_id`) every
    /// time a tree is installed: its rows' clicks carry it
    /// (`GraphMsg::ImportExpand`), so a click drawn from a replaced tree is
    /// recognized and dropped.
    pub import_tree_token: u64,
    /// The reader as the Imports view last saw them, and where its rows
    /// sent them (see [`crate::graph::tree::Follow`]).
    pub import_follow: crate::graph::tree::Follow,
    /// Import cycles in the project, recomputed when the graph changes (cached so
    /// the sidebar banner doesn't re-run cycle detection every frame).
    pub import_cycles: Vec<Vec<PathBuf>>,
    /// The notes under the Imports tab's header the reader opened (its
    /// import cycles, the files the index left out): each a row that shows
    /// what it is about under it once pressed.
    pub import_notes_open: Vec<crate::app::message::ImportNote>,
    /// How often each file changed over the recent history, for the graphs'
    /// change-frequency overlay: loaded when a graph overlay opens
    /// (`App::ensure_churn`), kept for a while (`churn_at`), `None` for a
    /// project without git or before the first load.
    pub churn: Option<Arc<Churn>>,
    /// When `churn` was last loaded, or last failed to.
    pub churn_at: Option<std::time::Instant>,
    /// Bumped with every new `churn`: what the map's paint is keyed by.
    pub churn_rev: u64,
    /// A churn load is in flight.
    pub churn_loading: bool,
    /// The project's types and their relations (the type map), built from
    /// the Docs index and the structure index (`App::rebuild_type_graph`).
    pub type_graph: Arc<typegraph::TypeGraph>,
    /// The `(docs generation, structure revision)` `type_graph` was built
    /// from; another pair means it is stale.
    pub type_graph_key: Option<(u64, u64)>,
    /// The project's maps (`clew_core::maps`): its schema, routes,
    /// supervision trees — read from its files, here or on its host.
    pub maps: Arc<Vec<clew_protocol::ProjectMap>>,
    /// The file registry's revision the maps were read at; another means
    /// they are stale. `None` before the first read.
    pub maps_rev: Option<u64>,
    /// A read of the maps is in flight.
    pub maps_building: bool,
    /// Why the last read failed, shown in the overlay.
    pub maps_error: Option<String>,
    /// The id of the map shown (`ProjectMap::id`), kept across rebuilds.
    pub maps_selected: Option<String>,
    /// The project's own maps as last read; `maps` is these, then the
    /// graphs the plugins add (`App::compose_maps`).
    pub core_maps: Arc<Vec<clew_protocol::ProjectMap>>,
    /// What each plugin graph built to, by its map id
    /// (`plugins::map_id`).
    pub plugin_maps: HashMap<String, crate::app::plugins::PluginMap>,
    /// What each plugin's sidebar view built to (`app::plugins::side`).
    pub side_views: HashMap<crate::app::plugins::SideRef, crate::app::plugins::SideView>,
    /// The Imports overlay's counts and rankings, computed by the import job
    /// (off the UI thread) whenever the graph's structure changed.
    pub(crate) import_ranks: crate::ui::ImportRanks,
    /// The languages the import graph's map draws files of, the one with
    /// the most first — found by the import job with the rankings
    /// (`ui::import_languages`): what the Import Graph's filter lists.
    pub(crate) import_languages: Vec<&'static str>,
    /// The same counts and rankings of the part of the import graph the
    /// languages ticked make, worked out with that part's layout
    /// (`App::import_ranks_shown`); `None` with none ticked.
    pub(crate) imports_narrowed: Option<crate::ui::ImportsOf>,
    /// The languages ticked in the project's graphs' filter, sorted: what
    /// they are narrowed to (`App::graph_only`). Empty for all of them.
    pub(crate) graph_languages: Vec<&'static str>,
    /// Import-resolution metadata (go.mod module, pubspec package name) from
    /// the server's project snapshot — a remote project's resolver must not
    /// read those files off the local disk. `None` until a full snapshot
    /// arrives.
    pub remote_import_meta: Option<(Option<String>, Option<String>)>,
    /// What a remote project's package manifests say of where its sources
    /// are (`composer.json`'s PSR-4 maps, Haskell's source directories), from
    /// the server's project snapshot, for the same reason.
    pub remote_manifests: clew_protocol::SourceManifests,
    /// A remote project's tsconfig/jsconfig path mappings, fetched from the
    /// host (`imports::load_remote_ts_configs`) — a remote resolver cannot
    /// read them off the local disk. Shared with every import job's
    /// resolver, not copied into it.
    pub remote_ts_configs: Option<Arc<imports::TsConfigs>>,
    /// Bumped by every fetch of `remote_ts_configs` and every drop of them:
    /// only the result of the latest fetch applies (`RemoteTsConfigsLoaded`),
    /// so an older one still in flight cannot bring back what a later change
    /// removed.
    pub remote_ts_configs_gen: u64,
    /// The generation of the fetch that retries one that failed: failing
    /// too, it is not tried again (`App::on_remote_ts_configs_loaded`).
    pub remote_ts_configs_retry: Option<u64>,
    /// What the tsconfig/jsconfig caps left out of alias resolution, as last
    /// said in the status line (`imports::TsConfigs::cap_note`): said again
    /// only when it changes, not for every resolver built.
    pub ts_cap_note: Option<String>,
    /// The whole-project symbol call graph and its LSP-refine state (see
    /// [`ProjectCallsState`]).
    pub project_calls: ProjectCallsState,
    // -- The reader's surfaces ---------------------------------------------------
    /// Code panes; pane 1 exists only in split view.
    pub panes: [Option<Viewer>; 2],
    pub split: bool,
    pub active: usize,
    pub expanded: HashSet<String>,
    /// In-file find (Cmd+F), applied to the active pane.
    pub find: find::FindState,
    /// Active hover tooltip (Cmd-hover): position + content.
    pub hover: Option<HoverState>,
    /// Bumped on every hover-token change; a dwell task only shows the peek if its
    /// captured `gen` still matches (i.e. the cursor hasn't moved on).
    pub hover_gen: u64,
    /// The cursor is inside the hover tooltip — keep it open (so you can move into
    /// it and scroll it) and ignore code-view hover events until it leaves.
    pub hover_pinned: bool,
    /// The peek Show Info asked for, by its `hover_gen`: the caret's word's,
    /// which goes when the caret leaves the word or the code scrolls from
    /// under it, and says so when there is nothing to show. The pointer's is
    /// the code view's own to move and put away.
    pub hover_keyed: Option<u64>,
    /// The peek ⌥ pressed over a word asked for, by its `hover_gen`: a key
    /// pressed with ⌥ still down makes it a chord, and the peek goes.
    pub hover_alt: Option<u64>,
    /// The pointer has left the open peek's word for elsewhere in the code:
    /// the peek goes once [`HoverMsg::Left`] says the grace is over, unless
    /// the pointer is back on the word (or in the peek) by then.
    ///
    /// [`HoverMsg::Left`]: crate::app::message::HoverMsg::Left
    pub hover_leaving: bool,
    /// Bumped each time the pointer leaves the open peek's word: a
    /// [`HoverMsg::Left`] of an earlier leaving does not cut a later one's
    /// grace short.
    ///
    /// [`HoverMsg::Left`]: crate::app::message::HoverMsg::Left
    pub hover_leave: u64,
    /// When a peek was last showing, as the pointer moved on from it: the
    /// next peek within [`HOVER_WARM`] of it is reading along, and waits
    /// less ([`App::peek_delay`]).
    ///
    /// [`HOVER_WARM`]: crate::app::hover::HOVER_WARM
    /// [`App::peek_delay`]: crate::App::peek_delay
    pub hover_seen: Option<std::time::Instant>,
    /// Where the pointer last was over the code — pane, line, column, and
    /// its point in the window — while nothing was shown for it: ⌥ pressed
    /// there shows its peek at once.
    pub hover_point: Option<(usize, usize, usize, f32, f32)>,
    /// Rust's own sources for the project's toolchain, as rust-analyzer
    /// wants them ([`crate::app::RustSrc`]).
    pub rust_src: crate::app::RustSrc,
    /// The gutter line the pointer rests on, and whether its tip is due:
    /// what a breakpoint or a note there says (`ui::gutter_tip`).
    pub gutter_tip: Option<GutterTip>,
    /// Counts the gutter lines rested on, for [`GutterTip::generation`]:
    /// kept apart from the tip, which leaving the gutter takes away.
    pub gutter_seq: u64,
    /// The tree's menu asked for from the keys (⇧F10, the Menu key), not
    /// by a right-click: it opens with its first row chosen.
    pub tree_menu_keys: bool,
    /// An open right-click navigation menu: (pane, line, col, window x, y).
    pub context_menu: Option<ContextMenu>,
    /// The file tree's right-click: the row it was on — said before where
    /// it was (`ui::right_press`) — and the menu then open. Right-click did
    /// nothing in the tree: no Copy path, no Open to the side.
    pub tree_menu_for: Option<(String, bool)>,
    pub tree_menu: Option<TreeMenu>,
    /// The menu a right-click in a data file opened.
    pub data_menu: Option<crate::app::data::DataMenu>,
    /// The documents in the panes, with the PDFs made of them.
    pub sync: crate::app::documents::sync::Sync,
    /// When set, the active pane shows this file's diff against `HEAD`.
    pub diff: Option<DiffState>,
    /// The diff load in flight: its request stamp and the file. A second
    /// toggle while it loads cancels it (clears this), so its reply is
    /// dropped instead of opening the view the user just turned off.
    pub diff_pending: Option<(u64, PathBuf)>,
    /// A diff on screen being recomputed because its file changed on disk:
    /// the request's stamp. Kept apart from `diff_pending`, so a press of
    /// Diff meanwhile still closes the view rather than cancelling a load
    /// the reader never asked for.
    pub diff_refresh: Option<u64>,
    /// Per file, the newest blame request (local `git::try_info` pass or
    /// server `GitInfo`, one id space). A `GitInfoLoaded` paints only when it is
    /// still the newest request for its file.
    pub git_latest: HashMap<PathBuf, u64>,
    /// The "Why is this here?" popup, when open.
    pub blame_why: Option<BlameWhy>,
    /// The language's answer about the code under the cursor (a macro's
    /// expansion, a Lean goal, a Haskell type), when open.
    pub insight: Option<Insight>,
    /// The active git time-travel session, if any.
    pub time_travel: Option<TimeTravel>,
    /// The commit the next Time Travel session lands on (the margin's
    /// History, a commit picked), and not the newest.
    pub time_travel_at: Option<String>,
    /// The "what & why" each commit of a file was given, by the file: kept
    /// past the session that asked, so leaving Time Travel and coming back
    /// asks (and pays for) none of them again.
    pub time_why: HashMap<PathBuf, HashMap<String, String>>,
    /// The file of each "what & why" being written, by the session and the
    /// commit it was asked of: its answer is kept for the file even where
    /// the session is gone as it lands.
    pub time_why_asked: HashMap<(u64, String), PathBuf>,
    /// The stories told, by block and newest commit
    /// ([`crate::StoryKey`]): a scope left and taken up again, or Time
    /// Travel left and entered again, has its story still.
    pub time_stories: HashMap<crate::StoryKey, String>,
    /// What each story being written is of, by the scope it was asked in
    /// (`TimeTravel::scoped`).
    pub time_story_asked: HashMap<u64, crate::StoryKey>,
    /// A file asked for from the History view, opened to be read as a
    /// commit left it: Time Travel starts at that commit once it opens.
    pub time_travel_after_open: Option<(PathBuf, String)>,
    /// A changed file asked for from the History view: its Diff shown once
    /// it opens.
    pub diff_after_open: Option<PathBuf>,
    /// The History view: the project's commits (`crate::app::history`).
    pub git_log: crate::app::history::HistoryView,
    /// What the repository's names point at, as last read (`GitOp::Tip`):
    /// when it changes (a commit, a checkout, a pull, a fetch, a branch
    /// made elsewhere), what was read of the history — the gutter's blame,
    /// the margin's History, the History view — is read anew.
    pub repo_tip: Option<String>,
    /// Whether it may have moved since: a new project, the window back in
    /// front, a file changed, the History view shown or on screen a while.
    pub repo_tip_stale: bool,
    /// A read of it on its way.
    pub repo_tip_loading: bool,
    /// The commits that touched the file being read, for the margin's
    /// History: its file, and them once they come.
    pub margin_history: Option<(PathBuf, Option<FileHistory>)>,
    /// They are to be read again when the margin's History next shows: a
    /// commit may have come while it did not. Kept meanwhile, and shown
    /// until the new ones come: dropped, the tab blinked empty each time it
    /// was picked, and its rows came in under the pointer.
    pub margin_history_stale: bool,
    /// The pictures of the people whose commits the history lists
    /// (`app::faces`).
    pub faces: crate::app::faces::Faces,
    /// The file the Files view's tree was last opened and scrolled to, so
    /// it is revealed once a file, as it comes on the sheet.
    pub tree_revealed: Option<String>,
    /// Where the Files view's tree is scrolled, and how much of it shows;
    /// `None` until it has been scrolled.
    pub tree_scroll: Option<(f32, f32)>,
    /// What the working tree changes against HEAD, by root-relative path:
    /// the letter the Files view marks each with (`GitOp::WorkingStatus`).
    pub git_status: HashMap<String, char>,
    /// The row of the Files view the keyboard rests on, while its tree has
    /// the keyboard (`ui::tree_keys`); `None` rests it on the file being
    /// read, or the first row.
    pub tree_cursor: Option<String>,
    /// Whether the working tree may have changed since `git_status` was
    /// read: a new project, a file changed, the window back in front (a
    /// commit made elsewhere).
    pub git_status_stale: bool,
    /// A read of it on its way.
    pub git_status_loading: bool,
    /// What HEAD is — the branch the status bar names — as last read
    /// (`GitOp::Head`); `None` outside a repository.
    pub head: Option<clew_protocol::HeadName>,
    /// Whether HEAD may have moved since `head` was read: a new project,
    /// the window back in front (a checkout made elsewhere), a file changed.
    pub head_stale: bool,
    /// A read of it on its way.
    pub head_loading: bool,
    /// Numbers the time-travel requests — each start (`time_start`), each
    /// revision a session asks for (`TimeTravel::generation`) — so no two
    /// share one. A reply applies only while its own request is still the
    /// one awaited: a number minted since, for another request, leaves it
    /// be. (Checked against this counter's latest value instead, a start's
    /// history was dropped by any step or exit made while it loaded.)
    pub time_gen: u64,
    /// The start whose history is still loading, if any: the one
    /// `TimeTravelMsg::Ready` that applies. Given up — its history dropped
    /// as it lands, what it held back settled at once — by a newer start,
    /// or a newer request its landing would undo
    /// (`App::give_up_time_travel_start`): a jump it would undo
    /// (`App::jump_gives_up_time_start`); a step, a selection or a story
    /// made of the session it would replace, or a summary unless it only
    /// re-scopes that session, which keeps its summaries
    /// (`App::time_travel_start_gives_way`); leaving that session while its
    /// own file's history loads; the split closing under it
    /// (`App::on_toggle_split`).
    pub time_start: Option<TimeStart>,
    /// The active project-graph modal overlay, if any.
    pub overlay: Option<Overlay>,
    /// The node of the map the reader picked (see [`GraphPick`]).
    pub graph_pick: Option<crate::app::model::GraphPick>,
    /// The nodes picked on the map one after another: Back and Forward
    /// step along them while the map's dialog is open.
    pub graph_trail: crate::app::model::PickTrail,
    /// Precomputed force-directed layout for the current overlay's map.
    pub graph_layout: Option<graphlayout::Layout>,
    /// The overlay `graph_layout` was laid out for: shown again when that
    /// overlay reopens, until a fresh one lands — never under another.
    pub graph_layout_for: Option<Overlay>,
    /// The revision of `graph_layout`'s content (`ui::next_layout_rev`),
    /// bumped wherever it is installed or edited in place — what tells the
    /// map's cached drawing it is stale.
    pub graph_layout_rev: u64,
    /// The number of the layout requested last (`App::refresh_graph_layout`):
    /// only the one that lands with it applies (`GraphMsg::GraphLaidOut`) —
    /// one laid out for a graph since replaced, or an overlay since left, is
    /// dropped.
    pub graph_layout_seq: u64,
    /// A layout is being computed, off the UI thread: the map says so while
    /// it has none to show.
    pub graph_layout_pending: bool,
    /// Lookup tables for turning `path:line` citations in LLM prose into
    /// links, built once per project file list rather than on every
    /// `prepare_segments` call (see `ProjectSession::citation_index`).
    pub citation_index: Option<CitationIndex>,
    /// The view's memos: whole-collection view work kept per generation of
    /// its data instead of redone on every repaint (see `ui::ViewMemo`).
    pub view_memo: crate::ui::ViewMemo,
    // -- The reading session -----------------------------------------------------
    pub history: History,
    /// The function each trail stop was in, by its file and line, as it was
    /// when the stop was made — with its file open, its functions' ends
    /// known. Once the reader left the file, "main():23" became
    /// "main.py:23": the name was looked up in a file no longer open.
    pub trail_fn: HashMap<(PathBuf, usize), String>,
    /// Trail nodes whose subtree is collapsed in the TRAIL view.
    pub trail_collapsed: std::collections::HashSet<usize>,
    /// The trail as it was when it was last cleared, to be brought back
    /// while no new one has begun (`ReadingMsg::HistoryRestore`).
    pub trail_cleared: Option<crate::history::History>,
    /// Files gone to and found no longer there: the trail leaves them out.
    /// A deleted file stayed in it, and a press on it said only an error
    /// of the system's ("cannot resolve path: No such file or directory").
    pub gone_files: std::collections::HashSet<PathBuf>,
    /// The `History::renumbering` stamp `trail_collapsed` was recorded under:
    /// when the history's node ids change meaning (an eviction renumbers the
    /// survivors, a clear empties the tree) the marks are dropped (see
    /// `App::sync_trail_collapsed`).
    pub trail_renumbering: u64,
    /// The reader's notes on lines (`bookmarks.json`: a note on a line was
    /// a bookmark's, and the store keeps the name).
    pub bookmarks: Vec<Bookmark>,
    /// Editing a line's note: (rel path, 1-based line, draft note text).
    pub note_edit: Option<(String, usize, String)>,
    /// The reader's notes on symbols, and what is ticked as understood,
    /// each kept by (rel, symbol name).
    pub notes: Vec<notes::Note>,
    /// Editing a symbol's note: (rel path, symbol name, draft note text).
    pub reading_note_edit: Option<(String, String, String)>,
    /// What is typed in the Notes view's search: the notes it finds are
    /// listed in the list's place.
    pub notes_query: String,
    /// Whether the Notes view lists the open file's notes or the project's.
    pub notes_level: ReadLevel,
    /// The Outline view, as the reader has it.
    pub outline: crate::app::outline::OutlineView,
    /// What is typed in the Reading trail's search, of its stops.
    pub trail_query: String,
    /// Whether the Progress view shows the open file's outline or every
    /// file's.
    pub progress_level: ReadLevel,
    /// What is typed in the Progress view's search, of its symbols.
    pub progress_query: String,
    /// Which of the Progress view's symbols show: all, those to tick, or
    /// those ticked.
    pub progress_filter: ReadFilter,
    /// Whether the Problems view lists the open file's problems or the
    /// project's, what is typed in its search, and which of them show.
    pub problems_level: ReadLevel,
    pub problems_query: String,
    pub problems_filter: crate::ProblemFilter,
    /// How far down the Progress view's list of the project is scrolled:
    /// only its rows in view are built.
    pub progress_scroll: f32,
    /// Target the `#[cfg]` dimming is evaluated against (host, or one the reader
    /// picks to study another platform's branches). Persisted per project.
    pub reading_target: inactive::Target,
    /// Editing a breakpoint condition: (file, 1-based line, draft expression).
    /// Anchored to a file of this project, so it goes with it (the
    /// breakpoints themselves persist, in `DebugState`).
    pub bp_cond_edit: Option<(PathBuf, usize, String)>,
    /// What the reader set for this project's runs: what a row of Run's
    /// menu is given, and the configurations added beside one
    /// ([`crate::app::runchoice`]). Kept with the project, read as it opens.
    pub run_kept: Vec<crate::app::runchoice::Kept>,
    /// Run's menu, or Debug's, while it is up: what there is to run.
    pub run_chooser: Option<crate::app::runchoice::RunChooser>,
    /// The sheet setting what a row of it is given, while it is open.
    pub run_edit: Option<crate::app::runchoice::RunEdit>,
    // -- Navigation --------------------------------------------------------------
    pub finder: Finder,
    pub search: SearchState,
    /// Monotone search-submission counter. Local `SearchDone` / LSP
    /// `ReferencesResult` carry the value minted at their request; only the
    /// latest submission may paint the Search sidebar.
    pub search_seq: u64,
    /// Monotone go-to-definition counter, same pattern as `search_seq`: a
    /// `DefinitionResult` from a superseded request must not jump the editor.
    pub goto_seq: u64,
    /// The position encoding of the server a go-to-definition was last
    /// asked of: the one its answer's character is counted in.
    pub goto_encoding: crate::viewer::PositionEncoding,
    /// The same for the last references request: the encoding its
    /// locations' characters are counted in.
    pub refs_encoding: crate::viewer::PositionEncoding,
    /// The name the list of places shown in Search marks in each line
    /// (`SearchState::matcher`): its request's [`Self::refs_term`] or
    /// [`Self::goto_term`], taken when its answer is shown.
    pub nav_term: Option<String>,
    /// The word under the caret the last references request asked about.
    /// Kept apart from [`Self::goto_term`]: a definition asked for while
    /// references are on their way marked their list with its own word.
    pub refs_term: Option<String>,
    /// The same for the last definition or implementation request; `None`
    /// for a type's definition, whose places spell the type, not the word.
    pub goto_term: Option<String>,
    /// Where the schema says the word of the last definition request is
    /// made (a table named in a line of SQL): gone to when the language
    /// server finds no definition of it.
    pub goto_schema: Option<(PathBuf, usize)>,
    /// Where the jump being made lands on its line: the file, its 0-based
    /// line, and the place there — the caret goes on the name, not the
    /// line's first column. Set for each jump from [`Self::landing_next`]:
    /// a later jump to the same line (a search hit, Back) lands at its
    /// start, as any jump not to a name does.
    pub landing: Option<(PathBuf, usize, LandingAt)>,
    /// The landing a jump to a definition or a symbol asks for, taken by
    /// the open it makes next (`open_file`).
    pub landing_next: Option<(PathBuf, usize, LandingAt)>,
    /// The heading a link names of the file it opens, by the name it goes
    /// by there: gone to once the file is open.
    pub heading_next: Option<(PathBuf, String)>,
    /// The jump being made brings its place to the middle of the view
    /// ([`crate::viewer::Viewer::scroll_offset_centring`]) — "center the
    /// view on parse_config", said — not near its top, as a jump does:
    /// `Some`, with the 1-based line what is gone to ends on, as the
    /// symbol index has it — 0 where it is a line, or not known, and what
    /// folds from the line is taken for it. Set for each jump from
    /// [`Self::centred_next`], as [`Self::landing`] is.
    pub centred: Option<usize>,
    /// What the next jump (`open_file`, a line gone to) takes for
    /// [`Self::centred`].
    pub centred_next: Option<usize>,
    /// Where each file was being read as it left its pane, for when it is
    /// shown again (`app::places`).
    pub left: HashMap<PathBuf, crate::app::places::Left>,
    /// What the open each pane's load answers to says of the trail, for
    /// when its file is shown there ([`crate::app::places::Leaving`]). One
    /// to a pane: two loads can be on their way at once, and each took
    /// the word of whichever open was made last.
    pub leaving: [crate::app::places::Leaving; 2],
    /// The stop that Back, Forward or a row of the trail goes from, taken
    /// by the open it makes next (`open_file`): `Some` marks that open as
    /// the trail's own.
    pub trail_from_next: Option<Option<Loc>>,
    /// The call hierarchy shown in the Calls sidebar tab, if any.
    pub call_graph: Option<callgraph::CallTree>,
    /// The token of the `CallsMsg::Prepared` currently awaited, if any.
    pub call_pending: Option<u64>,
    /// The reader as the Calls view last saw them, and where its rows sent
    /// them (see [`crate::graph::tree::Follow`]).
    pub call_follow: crate::graph::tree::Follow,
    /// The function the caret was in when the tree was asked for — the one
    /// it is of, when it followed the caret there. The caret moving on
    /// inside it changes nothing.
    pub call_for: Option<explain::Node>,
    /// Why there is no tree for that function, when there is none.
    pub call_why: Option<callgraph::NoTree>,
    /// The call graph ([`ProjectCallsState::graph_rev`]) a document's tree
    /// was read from, or was not found in.
    pub call_rev: u64,
    /// The rows open in the tree being traced again, for the one that
    /// replaces it ([`callgraph::CallTree::reopen`]).
    pub call_reopen: Vec<Vec<callgraph::Key>>,
    /// The wait after a change to the tree's code, before it is traced
    /// again ([`CallsMsg::Settled`]): the latest one's token.
    pub call_settle: Option<u64>,
    /// How many times in a row tracing it again got no answer.
    pub call_retries: u8,
    /// The function one of the tree's rows last sent the reader into: the
    /// tree stays while the caret stays in it.
    pub call_held: Option<explain::Node>,
    /// The wait after the caret went into another function, before that
    /// one's tree is asked for ([`CallsMsg::Rested`]): its token.
    pub call_due: Option<u64>,
    /// The value trace shown in the FLOW sidebar tab, if any.
    pub flow: Option<crate::app::flow::FlowTree>,
    /// The token of the `FlowMsg::Found` currently awaited, if any.
    pub flow_pending: Option<u64>,
    /// The trace shown being made anew after its code changed: its
    /// successor, empty until found, when it takes `flow`'s place.
    pub flow_next: Option<crate::app::flow::FlowTree>,
    /// The wait after a change to a traced file, before the trace is made
    /// again ([`FlowMsg::Settled`]): its token.
    pub flow_settle: Option<u64>,
    /// What is typed in the Value Flow view's search, of its places.
    pub flow_query: String,
    // -- Generated understanding -------------------------------------------------
    /// The Explain feature's state — the explanation cache and the open
    /// explanation overlay (see [`ExplainState`]).
    pub explain: ExplainState,
    /// The architecture-overview "home" view's state (see [`OverviewState`]).
    pub overview: OverviewState,
    /// The Stats "home" view's state (see [`StatsState`]).
    pub stats: StatsState,
    /// The Walkthroughs feature — the saved-tour library and the reader/composer
    /// state for the WALK tab (see [`WalkState`]).
    pub walk: WalkState,
    /// Fake run and fake debug (`app::fakerun`).
    pub fake: crate::app::fakerun::FakeRun,
    /// A Lean proof being stepped through (`app::proof`).
    pub proof: Option<crate::app::proof::ProofWalk>,
    /// The bottom panel's terminals (`app::terminal`): their shells go
    /// with the project.
    pub terminals: crate::app::terminal::Terminals,
    /// The Lean goals at the cursor, the margin's Goals tab
    /// (`app::proof`).
    pub lean_goals: Option<crate::app::proof::LeanGoals>,
    /// Where the cursor was when the Goals tab last started Lean's server
    /// for want of one (`App::sync_lean_goals`): not started twice for one
    /// place.
    pub lean_started_at: Option<(PathBuf, usize, usize)>,
    /// What the declaration at the cursor states, read from the file
    /// (`app::leanmath`), and the one read since whose formulas are still
    /// being drawn.
    pub(crate) lean_statement: Option<crate::app::leanmath::ShownStatement>,
    pub(crate) lean_statement_next: Option<crate::app::leanmath::ShownStatement>,
    /// Mathlib's build cache for the Lake project of the Lean file read,
    /// wanted or being got (`app::proof`).
    pub mathlib: crate::app::proof::MathlibCache,
    /// The Lake project [`Self::mathlib`] is for: a repository's proofs in
    /// `verification/` are their own Lake project, with their own Mathlib.
    pub mathlib_root: Option<PathBuf>,
    /// The Lake project of the Lean file last asked about: worked out once
    /// per file, not with a look at the disk on every message.
    pub lean_lake: Option<(PathBuf, Option<PathBuf>)>,
    /// The Lake project the opened folder is in, above it, where the folder
    /// has no lakefile of its own (`clew_core::lake_project_above`): looked
    /// for once, the first time a Lean file of it is read. `Some(None)`
    /// once looked for and none is.
    pub lean_outer: Option<Option<PathBuf>>,
    /// Restart File was asked for this file at this diagnostics version:
    /// until Lean says more of it, the Goals tab says it is checking the
    /// imports again, and offers no second restart.
    pub lean_restarting: Option<(PathBuf, u64)>,
    /// The weak spots page (`app::weakspots`).
    pub weak: crate::app::weakspots::WeakSpots,
    /// The revision of the project's files each page read from them was
    /// last read again at unasked (see `App::sync_read_pages`).
    pub reread: Reread,
    /// The architecture page (`app::archpage`).
    pub arch: crate::app::archpage::ArchPage,
    /// The roadmap page (`app::roadpage`).
    pub road: crate::app::roadpage::RoadPage,
    /// The API documentation view's state (see [`DocsState`]).
    pub docs: DocsState,
    /// The Glossary page (`app::glossary`).
    pub glossary: crate::app::glossary::GlossaryState,
    /// The page a plugin's command showed over the code
    /// (`app::plugins`).
    pub plugin_page: Option<crate::app::plugins::PluginPage>,
    /// The plugin's page put away by opening one of its rows, to go back
    /// to: put away for good, the next row meant running the command
    /// again (`PluginMsg::BackToPage`).
    pub last_plugin_page: Option<crate::app::plugins::PluginPage>,
    /// The plugin pages gone through to the one shown.
    pub page_trail: crate::app::plugins::PageTrail,
    /// Auto-refresh throttle: when the last refresh pass began (`None` until the
    /// first). A watched-file change starts a pass only once the cooldown has
    /// lifted; a manual refresh ignores it. Runtime-only (not persisted).
    pub last_auto_refresh: Option<std::time::Instant>,
    /// A source file changed during the cooldown — refresh when the window lifts
    /// (picked up by `Tick`), so no change is dropped.
    pub refresh_pending: bool,
    /// Semantic search: the embedding index over explanation summaries.
    ///
    /// Its vectors belong to the embedding space (`embed::Space`) that was live
    /// when the project opened or when the last build ran — and the config can
    /// move under a session, from this window's Settings, another window's, or
    /// a hand edit of `config.toml`. Nothing about the vectors themselves says
    /// so, and cosine keeps answering confidently across two spaces, so every
    /// path that USES this drops it first when the live config disowns it
    /// (`App::drop_foreign_embed_index`) and `on_settings_saved` drops it when
    /// it writes a space change of its own. Keeping it is the silent failure,
    /// not losing it.
    pub embed_index: embed::Index,
    /// True while the embedding index is being (re)built.
    pub building_embeddings: bool,
    /// A build asked for while one was running: it goes out once that one
    /// lands (see `App::on_build_embeddings`).
    pub embed_build_pending: bool,
    /// How many entries the running build took with the index it holds:
    /// what the view goes on saying is indexed while the slot is empty.
    pub embed_held: usize,
    /// Why the last build of the index failed, until one is started again:
    /// with no index to show for it, the view says so.
    pub embed_build_error: Option<String>,
    /// The Semantic-tab query box and its ranked results.
    pub semantic_query: String,
    pub semantic_results: Vec<(explain::Node, f32)>,
    /// The query `semantic_results` answer — with none listed, nothing
    /// matched it — until it is searched for again or the results go.
    pub semantic_ran: Option<String>,
    /// Why the last semantic search failed, for the view to say in the
    /// results' place: it was said in the status bar alone, for a moment.
    pub semantic_error: Option<String>,
    /// True while a semantic query is being embedded/searched.
    pub searching_semantic: bool,
    /// A search asked for while the index was being built, which holds it:
    /// run once the build lands.
    pub semantic_waiting: bool,
    /// Mints semantic-search submissions (see `SemanticMsg::Results::seq`).
    pub semantic_seq: u64,
    // -- Ask ---------------------------------------------------------------------
    /// "Ask clew" Q&A: input, conversation, state.
    pub ask_input: String,
    /// The question as its field holds it: lines that wrap and grow
    /// (`ask_input` is its text, and what the rest of the app reads and
    /// sets — `App::sync_ask_editor` keeps the two one).
    pub ask_editor: iced::widget::text_editor::Content,
    /// Questions asked while an answer was coming in, each with whether it
    /// was said aloud: asked in turn, once nothing is answering
    /// (`App::send_next_queued`).
    pub ask_queue: Vec<(String, bool)>,
    /// A Stop holds the queue: what is queued waits for its Send now, or
    /// for the next question asked.
    pub ask_queue_held: bool,
    /// What is in the input was said (voice put it there), not typed: the
    /// turn it becomes is marked so. Typing in the input makes it typed.
    pub ask_spoken: bool,
    /// An answer came while Ask was put away to its pill (a question said
    /// aloud is answered so): the pill marks it until the card is opened.
    pub ask_unread: bool,
    /// Why the last question could not be asked, said in the card where it
    /// was (and on the status line): cleared by the next.
    pub ask_notice: Option<String>,
    /// That notice is that no embeddings can be made: the card has Settings
    /// beside it, to the Embeddings page. Known when it is said — worked
    /// out in the view, the config was read on every redraw, and compared
    /// with words in the language spoken then.
    pub ask_notice_embeddings: bool,
    /// The model's questions for "Try Asking", by where they were written
    /// for (`app::suggest`): a reply for a place the reader has left is
    /// kept for it, not put in place of the questions for where they are.
    pub suggestions: std::collections::HashMap<crate::app::suggest::SuggestKey, Vec<String>>,
    /// Where questions were last asked for, while the request is out.
    pub suggest_asked: Option<crate::app::suggest::SuggestKey>,
    /// This session's draw of which of them are offered.
    pub suggest_draw: u64,
    pub ask_turns: Vec<AskTurn>,
    /// The project's Ask sessions, newest first, kept in its derived
    /// directory (`app::ask_sessions`).
    pub ask_sessions: Vec<crate::app::ask_sessions::AskSession>,
    /// The session on screen, once something has been asked in it.
    pub ask_session: Option<u64>,
    pub asking: bool,
    /// Code selections pinned as context, shown as chips above the input. They
    /// persist across turns until removed.
    pub ask_pins: Vec<AskPin>,
    /// The ACP agent this project's questions go to, once one was asked
    /// (see [`crate::app::integrations::AcpLink`]). Leaving the project drops it, which ends the
    /// agent's process.
    pub acp: Option<crate::app::integrations::AcpLink>,
    // -- Language servers: configuration and consent (the running servers are in `link`) ----
    /// Per-project LSP config from `.clew/lsp.toml`.
    pub lsp_config: lsp::config::ProjectLspConfig,
    /// What the user chose for this project's languages in Settings — its
    /// Python interpreter, Rust features and target, Go tags and platform,
    /// C/C++ compilation, server programs — kept in clew's own data
    /// directory (`lsp::choices`), and sent with every language server and
    /// debugger set up for it.
    pub lang_choices: clew_protocol::LanguageChoices,
    /// What there is to choose from for the project's languages, as last
    /// listed for the Settings view (`None` until listed, `Err` when the
    /// listing failed).
    pub lang_options: Option<Result<clew_protocol::LanguageOptions, String>>,
    /// What is typed into the Settings view's language fields.
    pub lang_drafts: LanguageDrafts,
    /// What the project's build leaves out with those choices — its Cargo
    /// features, Go tags, C macros — read where the project is
    /// (`App::refresh_build_facts`), for the dimming of code the build does
    /// not compile. Replaced whole, so a highlight pass can tell whether it
    /// ran against the current one (`Arc::ptr_eq`).
    pub build_facts: Arc<clew_protocol::BuildFacts>,
    /// Per-language `init_options` a remote clew-server sent with
    /// `LspResolved` — the LSP handshake runs client-side even for a remote
    /// server, but the options belong to the host that owns the lsp.toml.
    pub remote_lsp_init: std::collections::HashMap<String, serde_json::Value>,
    /// The language-server (and debug-adapter) provisionings awaiting the
    /// user's consent, asked one at a time (see [`ConsentQueue`]).
    pub pending_lsp_consent: ConsentQueue,
    /// The project was opened without setting its language servers up
    /// (the setup sheet's servers unticked, or Open without setup): a
    /// server that would need a download, an install or the leave to build
    /// is left "not set up" instead of asking, and the status bar offers to
    /// set it up. Cleared by any set-up the user asks for.
    pub servers_not_now: bool,
    /// The languages whose server the reader has asked for since ("Ask
    /// again"): asked about as ever, the others still left for later.
    pub servers_asked: std::collections::HashSet<String>,
    /// Files git TRACKS that the ignore rules (or a build-directory name)
    /// would have hidden, listed anyway by the scan — a local one's report,
    /// or the server's `Event::Tree` — marked in the file tree (see
    /// `fs_scan::ScanReport::tracked_ignored`).
    pub tracked_ignored: HashSet<String>,
    /// What the Files view shows of what the tree leaves out, while it is
    /// asked for ([`App::show_ignored`]).
    pub left_out: crate::app::leftout::LeftOutRows,
    /// The local tree rescans started (`App::rescan_tree`), and the one whose
    /// tree is on screen. Each spawns at once, so two can overlap and land in
    /// either order; one that started before the tree on screen saw less of
    /// the disk than it did, and is dropped — the order the server's
    /// `Tree::seq` gives its own rescans.
    pub tree_rescans: (u64, u64),
    /// Raised when this project is left (the session is dropped whole): the
    /// debug-adapter install it consented to stops between chunks instead of
    /// downloading on for a project that is gone.
    pub adapter_install_cancel: RaiseOnDrop,
    /// Repo-specified language servers awaiting the user's approval, with the
    /// exact command lines to show them, the front one on screen.
    pub pending_lsp_command: CommandQueue,
    // -- The remote `.clew/` state -----------------------------------------------
    /// Remote `.clew/` state files whose content has not arrived yet. Until it
    /// does, what this client holds for them is the empty baseline every
    /// remote project starts from — writing that back would replace the
    /// remote file, or delete it (an empty list serializes to `None`).
    pub remote_state_pending: HashSet<String>,
    /// Whether a remote project's stored trail (`history.json`) has reached
    /// this session yet. Until it has, the trail in memory is only the visits
    /// made since the open, which the first read is merged with rather than
    /// written over it.
    pub remote_trail_loaded: bool,
    /// Remote state files whose latest change is not known to be on the
    /// remote's disk: either it could not be sent yet (its load is still
    /// outstanding, or there is no transport), or it was sent and has not been
    /// acknowledged. A re-read keeps the user's version over the remote's for
    /// anything listed here, and the change is sent again once it can be — a
    /// mergeable store's edits one by one from [`Self::remote_edits`], a
    /// wholesale store's file whole.
    pub remote_state_dirty: HashSet<String>,
    /// The subset of [`Self::remote_state_dirty`] whose change the server
    /// demonstrably never received: the transport carrying it died before
    /// acknowledging it (or there was none to carry it).
    ///
    /// Kept apart because the dirty mark alone cannot say WHICH change it
    /// stands for. A second edit of the same file, made in the reconnect
    /// window, puts that rel back in flight — and the guards that read the
    /// mark then took the in-flight edit for the whole story: the re-read's
    /// flush was skipped as "the merge is on its way", and the merged file
    /// that arrived — computed without the change the dead transport ate —
    /// was adopted over this window's copy. The earlier change disappeared
    /// from the remote file and from this window's list at once, with no
    /// message, after the user had been told it was saved.
    ///
    /// Filled by `drop_connection_state` from whatever is dirty at that
    /// moment, and cleared only with the mark it qualifies. Only the stores
    /// written WHOLESALE (`history.json`) gets here: a change
    /// to a mergeable one waits in [`Self::remote_edits`] instead.
    pub remote_state_unsent: HashSet<String>,
    /// Entry or TOML-key changes to the REMOTE project's mergeable stores
    /// (bookmarks, notes, reading preferences, the walkthrough library) the server has not
    /// acknowledged, oldest first — see [`RemoteEdit`]. A change leaves only
    /// when its `StateEdited` (or a refusal) arrives; one whose transport
    /// died is sent again, under the same id, over the next, and the server
    /// applies each id once. So what a dead link ate costs neither this
    /// window's change nor another client's (the whole-list write this
    /// replaced overwrote whatever the other client had saved since).
    pub remote_edits: Vec<RemoteEdit>,
    /// Mints the ids of [`Self::remote_edits`] (see [`EditIds`]).
    pub remote_edit_ids: EditIds,
    /// The edits of [`Self::remote_edits`] given up — the server refused
    /// them, or they ran out of tries — since the window began to close:
    /// every question its close, or a quit, asks names them, until the
    /// window is in use again. `None` while it is — until it begins to
    /// close, and again once the user keeps it open, or cancels the quit,
    /// and no close or quit still under way may close it — when the status
    /// line says what was lost, in a window the user is in.
    pub remote_edits_lost: Option<LostEdits>,
    /// The journaled edit the status line says is tried again, by id, with
    /// the words it says (`remote_state::retrying_status`): taken back when
    /// that edit leaves the journal — saved, or left out after all — and by
    /// that edit alone, as two walkthroughs' names, cut to fit a status line,
    /// can read the same; handed on, while another edit of its entry is still
    /// tried again, to that one, which the same words speak for
    /// (`App::take_back_retrying`).
    pub remote_edit_retrying: Option<(String, String)>,
    /// The words the status line said last of a journaled edit lost
    /// (`remote_state::lost_status`): it still says so while it holds them,
    /// in whatever language they were said.
    pub remote_edit_lost_said: Option<String>,
    // -- Work in flight ----------------------------------------------------------
    /// Work in flight for this project, beyond the busy flags the views read
    /// (see [`InFlight`]).
    pub inflight: InFlight,
    // -- Over the current transport ---------------------------------------------
    /// What the project holds over the current transport, dropped whole
    /// when that transport dies (see [`ProjectLink`]).
    pub link: ProjectLink,
}

impl Default for ProjectSession {
    /// The session of a window with no project open — and of every project at
    /// the moment it is installed, before anything was derived from it.
    fn default() -> Self {
        ProjectSession {
            project: None,
            derived_dir: Default::default(),
            project_languages: Default::default(),
            package_scripts: Vec::new(),
            code_languages: Default::default(),
            setup_missing: Vec::new(),
            setup_look: 0,
            setting_up: Vec::new(),
            file_languages: Default::default(),
            registry: Default::default(),
            symbol_index: Default::default(),
            symbol_index_stale: Default::default(),
            symbol_index_by_file: Default::default(),
            calls_by_file: Default::default(),
            symbol_index_rev: Default::default(),
            indexing: Default::default(),
            index_cap_note: Default::default(),
            index_too_large: Vec::new(),
            structure: Default::default(),
            structure_rev: Default::default(),
            structure_building: Default::default(),
            structure_dirty: Default::default(),
            import_graph: Default::default(),
            import_graph_rev: Default::default(),
            documents: Default::default(),
            import_scope_rev: Default::default(),
            import_work: Default::default(),
            import_tree: Default::default(),
            import_tree_token: Default::default(),
            import_follow: Default::default(),
            import_cycles: Default::default(),
            import_notes_open: Vec::new(),
            churn: None,
            churn_at: None,
            churn_rev: 0,
            churn_loading: false,
            type_graph: Default::default(),
            type_graph_key: None,
            maps: Arc::default(),
            maps_rev: None,
            maps_building: false,
            maps_error: None,
            maps_selected: None,
            core_maps: Arc::default(),
            plugin_maps: HashMap::new(),
            side_views: HashMap::new(),
            import_ranks: Default::default(),
            import_languages: Vec::new(),
            imports_narrowed: None,
            graph_languages: Vec::new(),
            remote_import_meta: Default::default(),
            remote_manifests: Default::default(),
            remote_ts_configs: Default::default(),
            remote_ts_configs_gen: Default::default(),
            remote_ts_configs_retry: None,
            ts_cap_note: None,
            project_calls: Default::default(),
            panes: Default::default(),
            split: Default::default(),
            active: Default::default(),
            expanded: Default::default(),
            find: Default::default(),
            hover: Default::default(),
            hover_gen: Default::default(),
            hover_pinned: Default::default(),
            hover_keyed: None,
            hover_alt: None,
            hover_leaving: Default::default(),
            hover_leave: Default::default(),
            hover_seen: None,
            hover_point: None,
            rust_src: Default::default(),
            gutter_tip: None,
            gutter_seq: 0,
            context_menu: Default::default(),
            tree_menu_keys: false,
            tree_menu_for: None,
            tree_menu: None,
            data_menu: None,
            sync: Default::default(),
            diff: Default::default(),
            diff_pending: Default::default(),
            diff_refresh: None,
            git_latest: Default::default(),
            blame_why: Default::default(),
            insight: Default::default(),
            time_travel: Default::default(),
            time_travel_at: None,
            time_why: Default::default(),
            time_why_asked: Default::default(),
            time_stories: Default::default(),
            time_story_asked: Default::default(),
            time_travel_after_open: None,
            diff_after_open: None,
            git_log: Default::default(),
            repo_tip: None,
            repo_tip_stale: true,
            repo_tip_loading: false,
            margin_history: None,
            margin_history_stale: false,
            faces: Default::default(),
            tree_revealed: None,
            tree_scroll: None,
            git_status: HashMap::new(),
            git_status_stale: true,
            git_status_loading: false,
            tree_cursor: None,
            head: None,
            head_stale: true,
            head_loading: false,
            time_gen: Default::default(),
            time_start: Default::default(),
            overlay: Default::default(),
            graph_pick: None,
            graph_trail: Default::default(),
            graph_layout: Default::default(),
            graph_layout_for: Default::default(),
            graph_layout_rev: Default::default(),
            graph_layout_seq: Default::default(),
            graph_layout_pending: Default::default(),
            citation_index: Default::default(),
            view_memo: Default::default(),
            history: Default::default(),
            trail_fn: Default::default(),
            trail_collapsed: Default::default(),
            trail_cleared: None,
            gone_files: Default::default(),
            trail_renumbering: Default::default(),
            bookmarks: Default::default(),
            note_edit: Default::default(),
            notes: Default::default(),
            reading_note_edit: Default::default(),
            notes_query: Default::default(),
            // Every note there is, until the reader narrows them: a file's
            // own already show beside its code. The outline to tick through
            // is the open file's.
            notes_level: ReadLevel::Project,
            outline: Default::default(),
            trail_query: Default::default(),
            progress_level: ReadLevel::File,
            progress_query: Default::default(),
            progress_filter: ReadFilter::All,
            // The file being read first: what its underlines are about.
            problems_level: ReadLevel::File,
            problems_query: Default::default(),
            problems_filter: crate::ProblemFilter::All,
            progress_scroll: 0.0,
            reading_target: inactive::Target::host(),
            bp_cond_edit: Default::default(),
            run_kept: Vec::new(),
            run_chooser: None,
            run_edit: None,
            finder: Default::default(),
            search: Default::default(),
            search_seq: Default::default(),
            goto_seq: Default::default(),
            goto_encoding: crate::viewer::PositionEncoding::Utf16,
            refs_encoding: crate::viewer::PositionEncoding::Utf16,
            nav_term: None,
            refs_term: None,
            goto_term: None,
            goto_schema: None,
            landing: None,
            landing_next: None,
            heading_next: None,
            centred: None,
            centred_next: None,
            left: HashMap::new(),
            leaving: Default::default(),
            trail_from_next: None,
            call_graph: Default::default(),
            call_pending: Default::default(),
            call_follow: Default::default(),
            call_for: Default::default(),
            call_why: Default::default(),
            call_rev: 0,
            call_reopen: Default::default(),
            call_settle: Default::default(),
            call_retries: Default::default(),
            call_held: None,
            call_due: None,
            flow: None,
            flow_pending: None,
            flow_next: None,
            flow_settle: None,
            flow_query: String::new(),
            explain: Default::default(),
            overview: Default::default(),
            stats: Default::default(),
            walk: Default::default(),
            fake: Default::default(),
            proof: None,
            terminals: Default::default(),
            lean_goals: None,
            lean_started_at: None,
            lean_statement: None,
            lean_statement_next: None,
            mathlib: Default::default(),
            mathlib_root: None,
            lean_lake: None,
            lean_outer: None,
            lean_restarting: None,
            weak: Default::default(),
            reread: Default::default(),
            arch: Default::default(),
            road: Default::default(),
            docs: Default::default(),
            glossary: Default::default(),
            plugin_page: None,
            last_plugin_page: None,
            page_trail: Default::default(),
            last_auto_refresh: Default::default(),
            refresh_pending: Default::default(),
            embed_index: Default::default(),
            building_embeddings: Default::default(),
            embed_build_pending: Default::default(),
            embed_held: Default::default(),
            embed_build_error: Default::default(),
            semantic_query: Default::default(),
            semantic_results: Default::default(),
            semantic_ran: Default::default(),
            semantic_error: Default::default(),
            searching_semantic: Default::default(),
            semantic_waiting: Default::default(),
            semantic_seq: Default::default(),
            ask_input: Default::default(),
            ask_editor: Default::default(),
            ask_queue: Vec::new(),
            ask_queue_held: false,
            ask_spoken: false,
            ask_unread: false,
            ask_notice: None,
            ask_notice_embeddings: false,
            suggestions: Default::default(),
            suggest_asked: None,
            suggest_draw: 0,
            ask_turns: Default::default(),
            ask_sessions: Default::default(),
            ask_session: None,
            asking: Default::default(),
            ask_pins: Default::default(),
            acp: Default::default(),
            lsp_config: Default::default(),
            lang_choices: Default::default(),
            lang_options: Default::default(),
            lang_drafts: Default::default(),
            build_facts: Default::default(),
            remote_lsp_init: Default::default(),
            pending_lsp_consent: Default::default(),
            servers_not_now: false,
            servers_asked: Default::default(),
            tracked_ignored: Default::default(),
            left_out: Default::default(),
            tree_rescans: (0, 0),
            adapter_install_cancel: Default::default(),
            pending_lsp_command: Default::default(),
            remote_state_pending: Default::default(),
            remote_trail_loaded: false,
            remote_state_dirty: Default::default(),
            remote_state_unsent: Default::default(),
            remote_edits: Default::default(),
            remote_edit_ids: Default::default(),
            remote_edits_lost: Default::default(),
            remote_edit_retrying: Default::default(),
            remote_edit_lost_said: Default::default(),
            inflight: Default::default(),
            link: Default::default(),
        }
    }
}

/// What a pushed tree gained and lost against the one before it.
#[derive(Default, Debug)]
pub struct TreeDelta {
    pub created: HashSet<String>,
    pub removed: HashSet<String>,
}

/// What the open project holds over the CURRENT transport: requests awaiting
/// their replies, the server's publication counters, the Ask streams, and the
/// language servers (proxied through it, or — sharing their fate — spawned
/// locally). A transport that dies takes all of it along: `App::proj.link`
/// is replaced whole on a disconnect (`App::drop_connection_state`), and goes
/// with its [`ProjectSession`] when the project is left.
#[derive(Default, Debug)]
pub struct ProjectLink {
    /// In-flight `ReadFile` requests: id -> why it was asked, so the reply is
    /// applied correctly (open-and-jump vs reload-in-place).
    pub pending_reads: std::collections::HashMap<u64, ReadKind>,
    /// Per-pane: the request id of the file-open this pane is waiting for.
    /// A `FileContent` / `FileLoaded` result is applied only while its id is
    /// still the one the pane expects — a slower earlier open must not
    /// overwrite a faster later one, a load issued before a project switch or
    /// a split-close must not resurrect, and one issued before the reader went
    /// into the history of the file on screen must not land over it
    /// (`App::on_time_travel_start`; see `superseded_open`).
    pub pane_pending: [Option<u64>; 2],
    /// What each pane's pending open is opening, kept so that going into the
    /// history of the file on screen, which supersedes that open, can carry
    /// it out after all (`superseded_open`), and so that going back to the
    /// file on screen, which cancels it, takes back its "Loading…"
    /// (`App::open_file_at`). Stale once its request is no longer the pane's
    /// pending one.
    pub pane_opening: [Option<PaneOpen>; 2],
    /// The open the time-travel start still loading superseded
    /// (`ProjectSession::time_start`), until its history lands or the start
    /// is given up — its load's failure with it, should the file turn out
    /// not to be readable meanwhile (`SupersededOpen::failed`).
    pub superseded_open: Option<SupersededOpen>,
    /// In-flight `GitInfo` requests: id -> the file the blame was asked for.
    /// The reply paints THAT path, rather than re-deriving one from the
    /// current root and the reply's rel — which, after a project switch,
    /// resolves to a different project's file of the same name.
    pub pending_git: std::collections::HashMap<u64, PathBuf>,
    /// `GitInfo` requests retired while in flight (a newer one for the same
    /// file, or the file changed under it): their late replies — a refusal
    /// included — are nobody's answer any more and are dropped quietly,
    /// rather than reaching the status bar as an error about nothing the
    /// reader asked for. Each id leaves when its reply arrives.
    pub retired_git: HashSet<u64>,
    /// Request id of the in-flight server-side search, if any; its
    /// `SearchResults` reply is applied only while it is still the latest.
    pub pending_search: Option<u64>,
    /// The correlated requests the server may refuse as not ready yet
    /// (`ErrorCode::NotReady`, its scan window) — the Search and the
    /// `BuildDocs` this window waits on: request id -> the request to send
    /// again, and how many times it already was (see `App::send_retrying`).
    /// Each reply retires its entry.
    pub not_ready_retry: HashMap<u64, NotReadyRetry>,
    /// Request id of the in-flight `BuildDocs`, if any. Its reply — the
    /// `Docs` index, or an `Error` (e.g. the server's not-ready refusal) that
    /// stops the Docs spinner — is applied only while it is this one.
    pub pending_docs: Option<u64>,
    /// A symbol name whose doc page to open once that build's index arrives
    /// (set by "View docs" when the docs aren't built yet). It rides on the
    /// build request, so it dies with it: a refused build clears it, and a
    /// dead transport drops it with the link — left parked, it was aimed at
    /// the next SUCCESSFUL build, long after the reader moved on.
    pub pending_docs_view: Option<String>,
    /// The languages whose server the host is installing, by the id of the
    /// `LspInstall` sent (its `LspResolved` not back): nothing to ask about
    /// meanwhile. Dropped with the link, whose reply can no longer come, and
    /// on the install's refusal.
    pub remote_installs: HashMap<String, u64>,
    /// The `LspInstall`s the host stopped on its own — it stops them all
    /// when asked to open a project — whose answer ("cancelled") is no
    /// answer to what is asked since; and their languages, asked about again
    /// should the project stay (the open failed).
    pub abandoned_installs: HashSet<u64>,
    pub interrupted_languages: Vec<String>,
    /// Set while the `OpenProject` a (re)connect re-sent for an ALREADY-open
    /// project is in flight, so its `Tree` reply is recognized as a resync and
    /// spliced into the open project. It is deliberately not `scanning`: that
    /// flag means "opening", and reusing it would blank the panes and the file
    /// tree behind a "Scanning…" placeholder and then run `on_scan_done`,
    /// which closes every pane and drops the Ask history — over a transport
    /// hiccup. Without the splice the reply was dropped outright, and files
    /// created while the link was down stayed invisible until the next
    /// structural change (the watcher only reports what happens AFTER it).
    pub pending_tree_resync: bool,
    /// The last `ProjectSymbols.seq` applied. The server stamps every
    /// publication (full or partial) in send order; anything at or below
    /// this is stale — most importantly a full snapshot that was still
    /// building while the watcher already sent fresher partial updates.
    /// Starts at 0 with every link: the counter is server-lifetime, and a new
    /// link is a new server (or a new project on it, whose publications
    /// always exceed 0).
    pub remote_index_seq: u64,
    /// The last server `Tree.seq` applied (the reply to `OpenProject`, or a
    /// watcher rescan). Trees are stamped when their scan STARTS, so one at or
    /// below this saw less than the tree on screen and is dropped. Starts at
    /// 0 with every link, like `remote_index_seq` (the counter is
    /// server-lifetime).
    pub server_tree_seq: u64,
    /// Request id -> rel for `WriteState`s (the stores written wholesale)
    /// awaiting their `StateWritten`. The mergeable stores' edits are tracked
    /// by `ProjectSession::remote_edits`, which outlives this link.
    ///
    /// A queued frame is NOT a durable write: a transport that has died
    /// without being detected accepts frames into a pipe that goes nowhere.
    /// Clearing the dirty mark on send therefore lost every trail entry saved
    /// in that window, and the reconnect's re-read then replaced them with the
    /// stale remote copy. The mark is cleared only when the server says the
    /// bytes reached the disk.
    pub remote_state_inflight: HashMap<u64, String>,
    /// Request id -> rel for the WHOLESALE writes that carry a change the
    /// server never received ([`ProjectSession::remote_state_unsent`]) — the
    /// rescue flushes, tracked apart from [`Self::remote_state_inflight`]
    /// because they answer a different question.
    ///
    /// `remote_state_inflight` answers "which change owns the dirty mark", so
    /// a newer write supersedes an older one there. The unsent mark is not
    /// about the newest change at all: it says one specific earlier change is
    /// missing from the remote file, and ONLY the flush that carries it can
    /// retire it. Superseding that id along with the dirty ownership left both
    /// marks set forever.
    ///
    /// An entry is safe to honour whenever it is acknowledged, because every
    /// `write_remote_state` caller serializes THIS WINDOW'S current copy,
    /// which by definition holds the unsent change.
    pub remote_state_rescue: HashMap<u64, String>,
    /// In-flight streaming chat answers: stream id -> the channel feeding the Ask
    /// flow. `ChatDelta` / `ChatStreamDone` notifications are routed here. Only
    /// ever touched on the UI thread, so a plain map (no lock).
    pub chat_streams: HashMap<u64, tokio::sync::mpsc::UnboundedSender<ChatStreamPiece>>,
    /// In-flight agent turns: stream id -> the channel feeding the Ask flow.
    /// `AgentStep` / `AgentDelta` / `AgentDone` notifications are routed here.
    /// UI-thread only, like `chat_streams`.
    pub agent_streams: HashMap<u64, tokio::sync::mpsc::UnboundedSender<AgentPiece>>,
    /// The stream id of the agent turn currently answering, for Stop.
    pub agent_stream: Option<u64>,
    /// Per agent turn (by stream id), the MCP tools it was offered, by the
    /// name the model knows each by — what an `AgentToolCall` names.
    pub agent_tools: HashMap<u64, Arc<crate::app::integrations::ToolMap>>,
    /// MCP tool calls waiting for the user's approval, by `(stream, call)`.
    pub mcp_pending: HashMap<(u64, u64), crate::app::integrations::PendingCall>,
    /// Window commands the agent asked to run, waiting for the user's
    /// approval, by `(stream, call)` (`app::windowtools`).
    pub window_pending: HashMap<(u64, u64), crate::app::windowtools::PendingCommand>,
    /// What is left of a window call's commands, waiting on what the one
    /// before them set going — a file on its way to the pane
    /// (`app::windowtools`).
    pub window_waiting: Option<crate::app::windowtools::WaitingCommands>,
    /// Stream id of the in-flight server-side `ChatStream`, if any. Abandoning
    /// the answer (project switch, Ask Clear) must tell the SERVER to stop:
    /// dropping the client-side pump leaves the provider call running on the
    /// meter with nobody listening.
    pub chat_stream: Option<u64>,
    /// One server slot per language; a Ready client leaving it — this link
    /// dropped included — is stopped (see [`LspSlots`]).
    pub lsp: LspSlots,
    /// Per language, the cancel guard of its server download or toolchain
    /// install in flight: a newer install for the language, a restart
    /// (`App::reset_lsp`), or this link going (a disconnect, leaving the
    /// project) drops it, which stops the install instead of letting it run
    /// to its half-hour deadline for a result that would be dropped anyway.
    pub lsp_installs: HashMap<String, RaiseOnDrop>,
    /// Each READY server's state as read once per update (see
    /// `App::sync_lsp_snapshots`); the view takes diagnostics, progress and
    /// errors from here instead of locking the server's state per widget.
    pub lsp_snapshots: std::collections::HashMap<String, LspSnapshot>,
    /// The Language Servers panel's log of the active file's server, copied
    /// only when that log moved (see `App::sync_lsp_log`): the panel used to
    /// copy the whole log — up to a megabyte — on every repaint while open.
    pub lsp_log: Option<LspLogTail>,
    /// Documents already sent to a server via didOpen.
    pub lsp_opened: HashSet<PathBuf>,
    /// The main file Typst's server was last told of (`App::sync_typst_main`).
    pub typst_main: Option<crate::app::documents::whole::Told>,
    /// Documents already sent to the server run beside their language's
    /// main one (`python.also`, see [`crate::app::lsp::ALSO`]).
    pub lsp_opened_also: HashSet<PathBuf>,
    /// The Lake project the Lean server was started in
    /// ([`clew_core::lake_root`]): a Lean file of another has it started
    /// again there.
    pub lean_root: Option<PathBuf>,
    /// The folders each server reads that the project's own watch does not
    /// see, as last read: what appears or goes there it is told
    /// (`App::look_outside`).
    pub outside: std::collections::HashMap<String, clew_core::lsp::folders::Outside>,
    /// When the environments the project keeps for Python were made
    /// ([`clew_core::lsp::folders::python_env_stamp`]): as Python's server
    /// started, and as last looked at. One made or removed since has the
    /// server started again.
    pub python_env: Option<(
        clew_core::lsp::folders::EnvStamp,
        clew_core::lsp::folders::EnvStamp,
    )>,
    /// What the tree last pushed from another machine gained and lost: the
    /// notice of changed files that follows it cannot ask that disk what
    /// happened to each (`App::tell_servers_of_files`).
    pub tree_delta: TreeDelta,
    /// Last diagnostics version seen per language, to gate refresh ticks.
    pub seen_diag_version: std::collections::HashMap<String, u64>,
    /// Last inlay-hint refresh epoch seen per language, so a server-requested
    /// refresh re-fetches hints exactly once.
    pub seen_inlay_epoch: std::collections::HashMap<String, u64>,
}

/// What a pane's pending open is opening (`ProjectLink::pane_opening`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneOpen {
    /// Its load: the pane's pending request while it is this one
    /// (`ProjectLink::pane_pending`).
    pub req: u64,
    /// The file, and the 1-based line to show.
    pub abs: PathBuf,
    pub target: Option<usize>,
    /// What the status line said of it ("Loading {file}…"): taken back with
    /// the load while the line still says it, in whatever language it was
    /// said.
    pub said: String,
}

/// An open that going into the history of the file on screen superseded in
/// its pane (`App::on_time_travel_start`), kept until that history lands.
/// Superseded for good if a session starts; carried out after all if none
/// does — git failed, or the file has no history — since the reader's later
/// request then came to nothing (`App::on_time_travel_ready`). So too if the
/// start is given up (`App::give_up_time_travel_start`), unless what gave it
/// up is newer in this pane. Carried out, an open whose load failed while
/// it was held says why, rather than asking for the file again
/// (`failed`, `App::carry_out_superseded`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupersededOpen {
    /// The time-travel start that superseded it (`TimeStart::generation`).
    pub generation: u64,
    pub pane: usize,
    pub open: PaneOpen,
    /// What its load's failure says, when the file could not be read while
    /// the open was held (`App::fail_superseded_open`): kept quiet until the
    /// open is carried out — "Loading history…" stays up meanwhile — and
    /// said then in place of a second read, which would only be refused
    /// again. Dropped with the open if a session starts.
    pub failed: Option<String>,
}

/// A time-travel start whose history is still loading
/// (`ProjectSession::time_start`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeStart {
    /// Its request (`ProjectSession::time_gen`), which the `Ready` bringing
    /// its history names.
    pub generation: u64,
    /// The file whose history it asked for.
    pub abs: PathBuf,
    /// The pane it was asked in, which shows that file until the history
    /// lands: the start holds back any other open there
    /// (`App::on_time_travel_start`), a jump there gives the start up, and
    /// closing the split moves it to the pane left, or gives it up
    /// (`App::jump_gives_up_time_start`, `App::on_toggle_split`).
    pub pane: usize,
    /// It re-scopes the session on screen: its history takes that
    /// session's place, and keeps where it was, as it lands
    /// (`App::on_time_travel_ready`). Any other start's history starts a
    /// session of its own, from its live file.
    pub rescope: bool,
    /// What the status line said as it began ("Loading history…"): taken
    /// back as the start ends while the line still says it, in whatever
    /// language it was said.
    pub said: String,
}

pub const DEFAULT_FONT_SIZE: f32 = 13.0;
/// The largest the zoom keys and Settings → Appearance set the code's text.
pub const MAX_FONT_SIZE: f32 = 22.0;
/// Where the code's text size is kept between launches (`config.toml`).
pub const CODE_SIZE_KEY: &str = "code_text_size";

/// What is typed into the Settings view's language fields, until used.
#[derive(Debug, Default, Clone)]
pub struct LanguageDrafts {
    pub python_path: String,
    pub rust_target: String,
    pub go_tag: String,
    pub c_database: String,
    pub c_flags: String,
    pub typescript_path: String,
    pub zig_path: String,
    pub java_home: String,
    pub php_version: String,
    pub csharp_solution: String,
    /// The language a server program is being chosen for; `None` until
    /// one is picked.
    pub server_language: Option<String>,
    /// Whether the program is to run beside the language's main server
    /// (a linter such as ruff beside pyright) rather than in its place.
    pub server_beside: bool,
    pub server_command: String,
    pub server_args: String,
}

impl LanguageDrafts {
    /// The text of `field`.
    pub fn field(&self, field: crate::LangField) -> &str {
        match field {
            crate::LangField::PythonPath => &self.python_path,
            crate::LangField::RustTarget => &self.rust_target,
            crate::LangField::GoTag => &self.go_tag,
            crate::LangField::CDatabase => &self.c_database,
            crate::LangField::CFlags => &self.c_flags,
            crate::LangField::TypeScriptPath => &self.typescript_path,
            crate::LangField::ZigPath => &self.zig_path,
            crate::LangField::JavaHome => &self.java_home,
            crate::LangField::PhpVersion => &self.php_version,
            crate::LangField::CSharpSolution => &self.csharp_solution,
            crate::LangField::ServerCommand => &self.server_command,
            crate::LangField::ServerArgs => &self.server_args,
        }
    }

    /// The text of `field`, to change.
    pub fn field_mut(&mut self, field: crate::LangField) -> &mut String {
        match field {
            crate::LangField::PythonPath => &mut self.python_path,
            crate::LangField::RustTarget => &mut self.rust_target,
            crate::LangField::GoTag => &mut self.go_tag,
            crate::LangField::CDatabase => &mut self.c_database,
            crate::LangField::CFlags => &mut self.c_flags,
            crate::LangField::TypeScriptPath => &mut self.typescript_path,
            crate::LangField::ZigPath => &mut self.zig_path,
            crate::LangField::JavaHome => &mut self.java_home,
            crate::LangField::PhpVersion => &mut self.php_version,
            crate::LangField::CSharpSolution => &mut self.csharp_solution,
            crate::LangField::ServerCommand => &mut self.server_command,
            crate::LangField::ServerArgs => &mut self.server_args,
        }
    }
}

/// A connect asked from the Connect form or its saved hosts, from the moment
/// it is asked until the host answers (`on_server_ready`): what to save once
/// it does, and where the reader was, to go back to if it never does
/// (`back_home_after_failed_connect`). A connect clew makes on its own — at
/// startup, or again after a link that came up and dropped — is not one: it
/// has nowhere else to go back to.
#[derive(Debug, Clone)]
pub struct Dial {
    /// The host dialled.
    pub to: connect::ConnTarget,
    /// The form's host, kept among the saved hosts once it answers — not
    /// before: a typo that never connected was listed for good. `None` for
    /// a host already saved.
    pub save: Option<connect::SavedConnection>,
    /// Where the window was: this machine, or the host it was on.
    pub from: connect::ConnTarget,
    /// The project it was reading there, and the file and line (1-based) it
    /// was at — or the ones a project on its way back was to reopen at.
    pub root: Option<PathBuf>,
    pub at: Option<ReadAt>,
}

/// A file read, and the line (1-based) the caret was on in it.
pub type ReadAt = (PathBuf, Option<usize>);
