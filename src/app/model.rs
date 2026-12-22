//! The shared app model: the domain types the GUI and its handlers pass
//! around, and the payloads carried by off-thread results. The RPC client the
//! AI and git flows go through (`AiClient`, `GitSource`) lives in `app::rpc`,
//! the async task bodies and LLM-input builders in `app::tasks`. Re-exported
//! from the crate root so `crate::<Type>` holds.

use clew_core::statefile::StoreError;

use crate::app::prelude::*;
use crate::*;

/// One modified source file of a watcher batch, parsed on the blocking pool
/// (see `WatchMsg::FilesIndexed`).
#[derive(Debug, Clone)]
pub struct IndexedFile {
    pub path: PathBuf,
    /// The content hash of the bytes that were parsed — the compare-and-swap
    /// key against the registry when the result is applied.
    pub hash: incremental::Version,
    /// The file's symbol-index entries.
    pub symbols: Vec<SymbolEntry>,
    /// The file's raw (unresolved) imports.
    pub imports: Vec<imports::RawImport>,
    /// The file's call sites, read off the same parse (`None`: a language
    /// without a call model) — see `ProjectSession::calls_by_file`.
    pub calls: Option<Arc<projectcalls::FileCalls>>,
}

/// Where the language server for a language would come from, as the Language
/// Servers panel shows it. Computed off the UI thread (it probes the store on
/// disk) and cached until the panel's next refresh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocatedKind {
    /// Installed (or a project command), ready to start.
    Ready,
    NeedsDownload,
    NeedsInstall,
    Unsupported(String),
    /// No server is configured or known for the language.
    NoServer,
}

/// The result of staging a repository-named language-server command off the
/// UI thread (a `Clone` + `Debug` mirror of `clew_core::trust::StagedCommand`,
/// plus the configuration the staging was computed for).
#[derive(Debug, Clone)]
pub struct LspStagedCommand {
    /// The fingerprint the user approves (command bytes + args + options).
    pub fingerprint: String,
    /// The repository path — for the consent modal ONLY; never spawned.
    pub source: PathBuf,
    /// clew's private copy of the approved bytes, the only thing that may run.
    /// `None` = not approved yet.
    pub exec_path: Option<PathBuf>,
    /// The resolved server the staging hashed. The handler re-resolves
    /// `lsp.toml` and refuses a result computed for a configuration that has
    /// changed since.
    pub server: lsp::config::EffectiveServer,
}

/// A project's persisted state, read off the UI thread when the project opens
/// (see `ProjectMsg::StateLoaded`). The per-project user stores are
/// `None` for a REMOTE project, whose `.clew/` lives on the other host and
/// arrives over the protocol instead. A store that exists but cannot be read
/// or understood is an `Err` naming why — shown to the user, never mistaken
/// for an empty store (which the next save would have written over it).
pub struct LoadedProjectState {
    pub history: Option<Result<History, StoreError>>,
    /// The files the trail read that are no longer there: left out of it
    /// from the start, not only once one is gone to again.
    pub gone: Vec<PathBuf>,
    pub bookmarks: Option<Result<Vec<Bookmark>, StoreError>>,
    pub notes: Option<Result<Vec<notes::Note>, StoreError>>,
    /// `Err` = a malformed `lsp.toml`, surfaced rather than replaced by
    /// defaults (which could resolve a different server than configured).
    pub lsp_config: Option<Result<lsp::config::ProjectLspConfig, String>>,
    pub reading_target: Option<Result<Option<inactive::Target>, StoreError>>,
    pub walk_library: Option<Result<Vec<walkthrough::Walkthrough>, StoreError>>,
    /// The derived caches, from clew's own data dir (local AND remote). Of
    /// the explanations, the file that is not used is named too: there are
    /// two (`explain::load_checked`).
    pub explain: Result<explain::Cache, (PathBuf, StoreError)>,
    pub overview: Result<Option<overview::Cached>, StoreError>,
    pub stats: Option<stats::StatsReport>,
    pub embed: embed::Index,
    /// Why a stored semantic index that EXISTS was not used — shown with the
    /// other stores' problems. Without it, a refused index was rebuilt (and
    /// re-billed) at every open with nothing but a stderr line to say why.
    pub embed_unused: Option<embed::Unused>,
    /// The read itself failed (it panicked), so nothing above was read — as
    /// opposed to stores that are simply absent. Reported, and the wholesale
    /// trail write stays off for the session (`InFlight::state_unread`): what
    /// is in memory is not the stored trail, and the file is still there.
    pub unread: Option<String>,
}

/// Whether `file`, of the project at `root` on this machine, is gone: not
/// there, while the project is — not on a drive unplugged or a share
/// offline, whose files all went with it, nor one that could not be looked
/// at (no leave to read).
pub(crate) fn gone(root: &Path, file: &Path) -> bool {
    matches!(file.try_exists(), Ok(false)) && root.is_dir()
}

impl LoadedProjectState {
    /// The state of a read that failed as a whole (`why`): no store was read.
    pub(crate) fn unread(why: String) -> Self {
        LoadedProjectState {
            history: None,
            gone: Vec::new(),
            bookmarks: None,
            notes: None,
            lsp_config: None,
            reading_target: None,
            walk_library: None,
            explain: Ok(explain::Cache::new()),
            overview: Ok(None),
            stats: None,
            embed: embed::Index::default(),
            embed_unused: None,
            unread: Some(why),
        }
    }

    /// Read everything a project open needs from disk. Blocking: runs on the
    /// blocking pool (and directly in tests, to mirror that job exactly).
    pub(crate) fn read(root: &Path, store: Option<&Path>, local: bool) -> Self {
        let (embed, embed_unused) = store
            .map(|s| embed::load_checked(s, root))
            .unwrap_or_default();
        let history = local.then(|| history::load_checked(root));
        let gone = match &history {
            Some(Ok(trail)) => {
                let mut seen = std::collections::HashSet::new();
                trail
                    .flatten()
                    .into_iter()
                    .map(|v| v.loc.path)
                    .filter(|path| seen.insert(path.clone()) && gone(root, path))
                    .collect()
            }
            _ => Vec::new(),
        };
        LoadedProjectState {
            history,
            gone,
            bookmarks: local.then(|| bookmarks::load_checked(root)),
            notes: local.then(|| notes::load_checked(root)),
            lsp_config: local.then(|| lsp::config::ProjectLspConfig::load(root)),
            reading_target: local.then(|| reading::load_target_checked(root)),
            walk_library: local.then(|| walkthrough::load_library_checked(root)),
            explain: store.map_or(Ok(explain::Cache::new()), |s| {
                explain::load_checked(s, root)
            }),
            overview: store.map_or(Ok(None), overview::load),
            stats: store.and_then(stats::load).map(|c| c.report),
            embed,
            embed_unused,
            unread: None,
        }
    }
}

/// Lookup tables for turning `path:line` citations in LLM prose into links: the
/// project's file rels, and each basename mapped to its rel (`None` when
/// several files share it, so an ambiguous name stays a code chip).
#[derive(Debug)]
pub struct CitationIndex {
    /// The file list these were built from. Identity (`Arc::ptr_eq`) is the
    /// freshness test: a rescan or project switch installs a new list.
    pub files: Arc<Vec<FileEntry>>,
    pub rels: HashSet<String>,
    pub by_name: HashMap<String, Option<String>>,
}

impl CitationIndex {
    pub(crate) fn build(files: Arc<Vec<FileEntry>>) -> Self {
        let rels = files.iter().map(|f| f.rel.clone()).collect();
        let mut by_name: HashMap<String, Option<String>> = HashMap::new();
        for f in files.iter() {
            let name = f.rel.rsplit('/').next().unwrap_or(&f.rel).to_string();
            by_name
                .entry(name)
                .and_modify(|e| *e = None)
                .or_insert_with(|| Some(f.rel.clone()));
        }
        Self {
            files,
            rels,
            by_name,
        }
    }

    /// The project rel a cited `path` names: an exact rel, or a basename that
    /// is unique in the project.
    pub(crate) fn resolve(&self, path: &str) -> Option<String> {
        if self.rels.contains(path) {
            return Some(path.to_string());
        }
        self.by_name.get(path).cloned().flatten()
    }
}

/// The reading panel's views (the margin beside the code): notes on what is
/// read, the calls around the function the caret is in, and its history —
/// the file's — and, in a Lean file, the proof's goals where the cursor is.
/// Ask is the whole project's: it floats in the window's corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MarginTab {
    #[default]
    Notes,
    Calls,
    History,
    /// The Lean server's goals at the cursor and its messages there, kept
    /// up as the cursor moves — Lean's infoview. Lean files only: beside
    /// another, the margin shows the notes.
    Goals,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SidebarTab {
    Files,
    /// What is in the file being read (`app::outline`).
    Outline,
    Search,
    /// Semantic search over the embedding index.
    Semantic,
    /// The navigation history tree (reading trail).
    Trail,
    /// Call hierarchy for the symbol `gc` was invoked on.
    Calls,
    /// The value trace: where the traced identifier is set, passed, returned.
    Flow,
    /// Import graph rooted at the active file.
    Imports,
    /// The guided walkthrough: an ordered, code-anchored tour.
    Walk,
    /// The reader's notes, on symbols and on lines.
    Notes,
    /// What the reader has ticked as understood: the open file's outline,
    /// and every file begun.
    Progress,
    /// What the language servers say is wrong (`app::problems`).
    Problems,
    /// The project's API documentation surface.
    Docs,
    /// The project's commits (`app::history`).
    History,
    /// A view a plugin adds (`app::plugins::side`): which one, the window
    /// keeps beside this (`App::side_plugin`).
    Plugin,
}

/// What the WALK tab's top input does: search the saved library, or generate a
/// new tour from a scope prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WalkMode {
    Search,
    Walk,
}

/// Where the Ask window is. It floats over the code rather than taking a
/// panel's room from it: put away (a launcher in the corner), a card in the
/// bottom-right corner, or large and centred over the dimmed window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AskView {
    /// Hidden to the pill in the bottom-right corner, the conversation kept.
    /// Closed too: the pill is how Ask is found again. Put away with nothing
    /// in the corner, a click on the card's × left no way back to it but a
    /// shortcut, and Ask seemed to have gone.
    #[default]
    Hidden,
    /// A card in the bottom-right corner, over the margin's corner: the code
    /// above and beside it stays in view.
    Compact,
    /// Large and centred, the window dimmed behind it.
    Expanded,
}

impl AskView {
    /// Whether the conversation is on screen.
    pub fn is_open(self) -> bool {
        matches!(self, AskView::Compact | AskView::Expanded)
    }
}

/// How often the project's files changed over the recent history — the
/// change-frequency overlay's data, built from a `GitOp::Churn` answer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Churn {
    /// Per file (absolute path): its commits among those scanned, and the
    /// time of its latest.
    pub by_file: HashMap<PathBuf, (u32, i64)>,
    /// The files, most changed first (git's answer, already capped).
    pub top: Vec<clew_protocol::FileChurn>,
    /// The largest commit count, the heat scale's top; 0 when nothing changed.
    pub max: u32,
    /// How many commits back the scan looked.
    pub commits: usize,
}

impl Churn {
    /// From git's answer, with the files keyed by their absolute paths under
    /// `root`, as the graphs name them.
    pub fn from_files(root: &Path, files: Vec<clew_protocol::FileChurn>, commits: usize) -> Churn {
        let by_file = files
            .iter()
            .map(|f| (root.join(&f.rel), (f.commits, f.last)))
            .collect();
        let max = files.iter().map(|f| f.commits).max().unwrap_or(0);
        Churn {
            by_file,
            top: files,
            max,
            commits,
        }
    }

    /// The file's commits among those scanned; 0 for a file none touched.
    pub fn commits_of(&self, file: &Path) -> u32 {
        self.by_file.get(file).map_or(0, |c| c.0)
    }

    /// Where the file sits on the heat scale, 0 (unchanged) to 1 (the most
    /// changed file), on a log scale so one hot file does not flatten the
    /// rest.
    pub fn heat_of(&self, file: &Path) -> f32 {
        let commits = self.commits_of(file);
        if commits == 0 || self.max == 0 {
            return 0.0;
        }
        let t = ((1.0 + commits as f32).ln() / (1.0 + self.max as f32).ln()).clamp(0.0, 1.0);
        if t.is_finite() { t } else { 0.0 }
    }
}

/// A full-screen modal showing a project-wide graph overview.
// The shared prefix is the point: each names the project-wide graph it shows.
#[allow(clippy::enum_variant_names)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overlay {
    /// The project's types and how they relate (the type map).
    ProjectTypes,
    /// The whole-project call graph (tree-sitter, name-resolved).
    ProjectCalls,
    /// The whole-project import graph.
    ProjectImports,
    /// The project's maps: its schema, routes, supervision trees and the
    /// like (`clew_core::maps`).
    ProjectMaps,
}

/// One function's block-detail inputs: what it is asked about as (a theorem,
/// a passage of a document), its signature, full body, and `(callee_name,
/// summary)` context for the functions it calls.
pub(crate) type FnDetailInput = (
    clew_core::explain::AskedAs,
    String,
    String,
    Vec<(String, String)>,
);

/// A mermaid diagram rendered to an SVG, ready to place in the modal at a
/// fixed logical size.
#[derive(Debug, Clone)]
pub struct ExplainSvg {
    pub handle: iced::widget::svg::Handle,
    pub width: f32,
    pub height: f32,
    /// Its width before it was held to the side panel's
    /// (`richmd::PreparedSvg::full_width`).
    pub full_width: f32,
}

/// One explanation segment prepared for display: markdown is pre-parsed once (not
/// per frame), a diagram carries the cache key of its rendered [`ExplainSvg`]
/// AND its source, which is what shows whenever the SVG is not available
/// (still rendering, or the renderer could not draw it) — never a placeholder
/// that can outlive the render it stands for.
#[derive(Debug)]
pub enum PreparedSeg {
    /// Markdown, each formula in it the word that stands for it
    /// (`crate::formula`).
    Markdown(Vec<iced::widget::markdown::Item>),
    /// A mermaid diagram: its render key and its source.
    Mermaid(u64, String),
    /// A fenced code block, highlighted with clew's own tree-sitter pipeline
    /// (per-line styled spans, same palette as the editor).
    Code(Vec<crate::highlight::HlLine>),
}

/// A Jupyter notebook prepared for the native cell view.
pub struct NotebookDoc {
    /// Language key from the notebook's kernel metadata (e.g. "python").
    pub language: String,
    pub cells: Vec<NbCell>,
}

impl NotebookDoc {
    /// The cell `line` (from 1) of its script is in, by its number.
    pub fn cell_at(&self, line: usize) -> usize {
        let cell = self.cells.iter().rposition(|c| c.proj_line <= line);
        cell.unwrap_or(0)
    }
}

// The viewer derives Debug; prepared segments (markdown items, svg keys) have
// no useful debug form, so summarize.
impl std::fmt::Debug for NotebookDoc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "NotebookDoc({} cells)", self.cells.len())
    }
}

/// One notebook cell, render-ready: markdown as prepared segments (math and
/// mermaid included), code as highlighted lines, outputs as widgets-to-be.
pub struct NbCell {
    /// "markdown" | "code" | "raw".
    pub kind: String,
    /// Raw cell source (markdown text / code), kept for copy and heuristics.
    pub source: String,
    /// Prepared segments for markdown/raw cells (empty for code cells).
    pub segs: Vec<PreparedSeg>,
    /// Highlighted lines for code cells (empty otherwise).
    pub lines: Vec<crate::highlight::HlLine>,
    /// 1-based first line of the cell in the script projection.
    pub proj_line: usize,
    pub outputs: Vec<NbOutput>,
    pub execution_count: Option<u64>,
}

/// A code-cell output with its display resources already built.
pub enum NbOutput {
    /// `(run, ansi_color)` spans; color indexes the 16-color ANSI palette.
    Text {
        spans: Vec<(String, Option<u8>)>,
        stderr: bool,
    },
    /// A picture of pixels, and how large its file says it is: none where it
    /// does not say.
    Image(iced::widget::image::Handle, Option<iced::Size>),
    Svg(iced::widget::svg::Handle),
    /// Not natively renderable (interactive widgets / HTML-only).
    Placeholder(String),
}

/// One turn in the "Ask clew" conversation.
#[derive(Debug, Default)]
pub struct AskTurn {
    /// The stream this turn's tokens arrive on. Deltas and steps route to the
    /// turn with THIS id, never to "the last streaming turn": two turns can be
    /// open at once (an agent turn and its retrieval fallback), and a stream
    /// started in a project we have left must never feed a turn in the new
    /// one. Minted from `next_req_id`, which is never reset, so the id is
    /// unique for the App's whole lifetime.
    pub stream: u64,
    pub question: String,
    /// The question was said, not typed: marked "Spoken" over it.
    pub spoken: bool,
    /// Raw markdown answer, replayed to the LLM as history so follow-ups have
    /// the prior exchange in context. Accumulates token-by-token while streaming.
    pub answer_md: String,
    /// The answer rendered as ordered display segments. While it streams,
    /// what of it is settled — its whole paragraphs, lists, code blocks and
    /// formulas, `answer_md[..settled]` — is here, drawn as it will stay, and
    /// the block still being written is in `writing`. It was all plain text
    /// until the end — `##`, backticks and `-` as typed — and then redrawn at
    /// once, the answer jumping as it changed.
    pub answer: Vec<PreparedSeg>,
    /// How much of `answer_md` is in `answer`, in bytes (see there).
    pub settled: usize,
    /// The block still being written, as far as it goes, prepared anew with
    /// every word that comes ([`crate::richmd::under_way`]). Empty for one too
    /// long for that, shown as its text.
    pub writing: Vec<PreparedSeg>,
    /// Where the text an agent step is writing began in `answer_md`, while
    /// it is not known yet whether it is the answer or a remark before tool
    /// calls (`AskMsg::Draft`): a remark is taken back out from here.
    pub draft_from: Option<usize>,
    /// The retrieved nodes (with similarity scores) that grounded this answer,
    /// shown beneath it as clickable source chips.
    pub sources: Vec<(explain::Node, f32)>,
    /// The agent's exploration steps (tool calls), shown as chips above the
    /// answer. Empty for retrieval-mode turns.
    pub steps: Vec<AgentStep>,
    /// True while the answer is still streaming in.
    pub streaming: bool,
    /// What an MCP tool call or an ACP agent added to the turn.
    pub extras: TurnExtras,
}

/// The parts of a turn only some answers have: the ACP agent that answered,
/// its reasoning and plan, and the approvals waiting on the user (an MCP
/// tool call, an ACP permission request).
#[derive(Debug, Default)]
pub struct TurnExtras {
    /// The ACP agent answering, by display name (`None`: clew's own agent).
    pub agent: Option<String>,
    /// The agent's reasoning so far (its tail only), shown while it works.
    pub thought: String,
    /// The agent's plan, whole, as it last sent it.
    pub plan: Vec<clew_core::acp::PlanEntry>,
    /// Approvals the user has yet to give, in the order they were asked.
    pub approvals: Vec<Approval>,
    /// Which step chip a tool call is: an ACP tool call by its id, an MCP
    /// call as `mcp:<call>`.
    pub step_ids: HashMap<String, usize>,
    /// The answer failed before a word of it came: the turn says why, with
    /// a way to ask again, and lists no sources for an answer that never
    /// came.
    pub failed: bool,
    /// The setting the failure is about, where one is: the card's way to
    /// it, beside Try again — its words said "check the base URL in
    /// Settings", and nothing led there.
    pub fix: Option<crate::app::state::LlmField>,
    /// How the answer ended short of one of its own, with the words that
    /// said so in it: said again in the language spoken now when that
    /// changes — "Couldn't answer: …" stood in English above "Impossible
    /// de répondre : …" in one conversation.
    pub ended: Option<(TurnEnd, String)>,
    /// The window did all that was asked, and the turn ended there
    /// (`done` on a window tool's call, `app::windowtools`): nothing was
    /// written, and nothing is said or marked as an answer to read.
    pub window_did: bool,
}

/// How an answer ended short of one: stopped before a word of it, stopped
/// part-way, or failed with `raw` (said plainly where an ACP agent, not
/// Clew's own model, failed: `own` false).
#[derive(Debug, Clone, PartialEq)]
pub enum TurnEnd {
    Stopped,
    StoppedHere,
    Failed {
        raw: String,
        own: bool,
    },
    /// Failed part-way, after some of the answer came.
    FailedHere {
        raw: String,
        own: bool,
    },
}

/// What an approval card answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ApprovalKey {
    /// The agent turn's call `call` of an MCP tool.
    Mcp { call: u64 },
    /// The ACP agent's permission request `id`.
    Acp { id: u64 },
    /// The agent turn's call `call` of a window command that costs
    /// something (`app::windowtools`).
    Window { call: u64 },
}

/// A question to the user before a tool runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Approval {
    pub key: ApprovalKey,
    /// The mark its card carries, when not its kind's own: what a window
    /// command does (the debugger's bug for starting it).
    pub mark: Option<crate::glyph::Glyph>,
    /// Who wants to do what, in a line.
    pub title: String,
    /// The arguments, or what the agent said the call does.
    pub detail: String,
    /// The answers offered, in order: `(id, label, allows)`.
    pub options: Vec<ApprovalOption>,
}

/// One answer an approval card offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalOption {
    pub id: String,
    pub label: String,
    /// Whether it lets the call run (the primary styling).
    pub allows: bool,
    /// Whether it answers every such call from now on ("Always allow…"),
    /// not this one: never what a bare "yes" or "no" said answers.
    pub always: bool,
}

/// How a step chip's tool call stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StepState {
    /// Finished (every step of clew's own agent arrives finished).
    #[default]
    Done,
    /// Running, or about to.
    Running,
    /// Waiting for the user's approval.
    Waiting,
    /// Failed, or declined.
    Failed,
}

/// One write of a reading trail: the project's root and the trail as
/// `history::to_text` encoded it (`None` removes the file).
pub type TrailWrite = (PathBuf, Option<String>);

/// The reading trail's writer (see `App::save_history`): one write at a time,
/// on the blocking pool, and — while one runs — only the NEWEST trail of each
/// project waits behind it, since writing an older one would only be
/// overwritten. Window-level, not per project: the trail of a project just
/// left still reaches its disk.
#[derive(Debug, Default)]
pub struct TrailWriter {
    busy: bool,
    queued: std::collections::VecDeque<TrailWrite>,
}

impl TrailWriter {
    /// Submit `write`: the write to start now, or `None` when one is running
    /// (it then waits, replacing any older one of the same project).
    pub fn submit(&mut self, write: TrailWrite) -> Option<TrailWrite> {
        if !self.busy {
            self.busy = true;
            return Some(write);
        }
        match self.queued.iter_mut().find(|(root, _)| *root == write.0) {
            Some(waiting) => *waiting = write,
            None => self.queued.push_back(write),
        }
        None
    }

    /// The running write finished: the next one to start, if any waits.
    pub fn finished(&mut self) -> Option<TrailWrite> {
        let next = self.queued.pop_front();
        self.busy = next.is_some();
        next
    }

    /// The writes still waiting, taken: the window is closing, and they go
    /// with its teardown (`App::on_window_closed`).
    pub fn take_queued(&mut self) -> Vec<TrailWrite> {
        self.queued.drain(..).collect()
    }

    /// Whether a write is running (tests).
    #[cfg(test)]
    pub fn busy(&self) -> bool {
        self.busy
    }
}

/// A correlated request to send again should the server refuse it as not
/// ready yet (see `ProjectLink::not_ready_retry`).
#[derive(Debug, Clone)]
pub struct NotReadyRetry {
    pub request: clew_protocol::Request,
    /// How many times it was already re-sent.
    pub attempt: u32,
}

/// One piece of a streaming chat answer, routed from the server's `ChatDelta` /
/// `ChatStreamDone` notifications (or a local stream) to the Ask flow.
pub enum ChatStreamPiece {
    Delta(String),
    /// The stream ended, and how: finished, stopped on request, or failed —
    /// typed end to end, so a Stop can never be read as a failure because of
    /// how some layer spelled it.
    Done(clew_protocol::StreamOutcome),
}

/// One tool call an agent turn made, rendered as a step chip in the Ask panel.
#[derive(Debug, Clone)]
pub struct AgentStep {
    /// Tool name, driving the chip icon ("search", "read", "outline", …).
    pub tool: String,
    /// Human-readable one-liner, e.g. `search "scroll_offset" → 6`.
    pub title: String,
    /// Code locations the step touched; the first is the chip's click target.
    pub refs: Vec<(String, Option<usize>)>,
    /// How the step's call stands (see [`StepState`]).
    pub state: StepState,
}

/// One piece of an agent turn, routed from the server's `AgentStep` /
/// `AgentToolCall` / `AgentDelta` / `AgentDone` notifications into the Ask
/// flow.
pub enum AgentPiece {
    Step(AgentStep),
    /// The turn asks for one of the client's MCP tools.
    ToolCall {
        call: u64,
        tool: String,
        args: serde_json::Value,
    },
    Delta(String),
    /// Text a step is writing, as it comes (`Event::AgentDraft`).
    Draft(String),
    /// That text was the answer (`kept`), or a remark before tool calls —
    /// or is taken back as its step is asked `again`.
    DraftEnd {
        kept: bool,
        again: bool,
    },
    /// The turn ended, and how (see [`ChatStreamPiece::Done`]).
    Done(clew_protocol::StreamOutcome),
}

/// A code selection pinned as extra context for the conversation (added by the
/// code view's "Add to Ask"; shown as a removable, clickable chip above the
/// input). Pins persist across turns until removed, and several can be attached
/// at once so distinct snippets can be asked about together.
#[derive(Debug, Clone)]
pub struct AskPin {
    pub rel: String,
    pub file: PathBuf,
    pub line: usize,
    pub code: String,
}

impl AskPin {
    /// This pin's identity for the messages its chip sends: a hash of what it
    /// pins (file, line, code). Pins are de-duplicated on exactly those three
    /// at insertion (`on_ask_about_selection`), so equal keys are the same
    /// pin — unlike an index into the list, which the removal of an earlier
    /// chip shifts.
    pub fn key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        self.file.hash(&mut h);
        self.line.hash(&mut h);
        self.code.hash(&mut h);
        h.finish()
    }
}

/// Where a debug session is in its lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DebugStatus {
    /// Adapter starting / launching the program.
    Launching,
    /// The debuggee is running (not paused).
    Running,
    /// Paused at a breakpoint / step / exception.
    Stopped,
    /// The debuggee exited or the session ended.
    Terminated,
}

/// One scope of the stopped frame, with its variables loaded.
#[derive(Debug, Clone)]
pub struct DebugScope {
    pub name: String,
    pub vars: Vec<dap::Variable>,
}

/// A breakpoint on a line: unconditional, or stopping only when `condition`
/// (an expression the adapter evaluates in scope) is true.
#[derive(Debug, Clone, Default)]
pub struct Bp {
    pub condition: Option<String>,
    /// What the adapter said about this line, or `None` when it has not
    /// answered: no session, the request still in flight, or an adapter that
    /// returned fewer entries than we sent lines. `None` and `Some(false)` must
    /// not be drawn alike — one means "not known yet", the other means "this
    /// breakpoint will never fire", and showing a solid dot for the second is
    /// the gutter telling the user their breakpoint is live when it is not.
    pub verified: Option<bool>,
    /// Where the adapter actually bound it, when that is not the map key.
    /// Adapters slide a breakpoint forward to the next line that has code.
    pub bound_line: Option<usize>,
    /// The adapter's handle for this breakpoint. Kept so a later `breakpoint`
    /// event — the channel adapters use to bind lazily, long after
    /// `setBreakpoints` answered — can be matched back to this line.
    pub adapter_id: Option<i64>,
}

/// A file's breakpoints as `(line, optional condition)` pairs — the shape the
/// DAP adapter's `setBreakpoints` takes.
pub(crate) type BpList = Vec<(usize, Option<String>)>;

/// Which stepping action to send the adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DebugCmd {
    Continue,
    StepOver,
    StepIn,
    StepOut,
}

/// Where a Step Over started: its frame (by name, file and depth), and the
/// line and column it stood at. A debugger that stops at each of a line's
/// positions (Dart's VM: `final sum = a + b;` twice) stops again further
/// along the same line, which is no step to the reader — Step Over goes on
/// until the line changes, `repeats` times at most. A loop on one line goes
/// back to an earlier column, and stops there each time round.
#[derive(Debug, Clone, PartialEq)]
pub struct StepFrom {
    pub name: String,
    pub path: Option<std::path::PathBuf>,
    pub line: usize,
    pub column: usize,
    pub depth: usize,
    pub repeats: u8,
}

impl StepFrom {
    /// The most times one Step Over steps on along its line.
    pub const MAX_REPEATS: u8 = 8;

    /// Where a step from the innermost of `frames` starts.
    pub fn of(frames: &[crate::dap::StackFrame]) -> Option<StepFrom> {
        let top = frames.first()?;
        Some(StepFrom {
            name: top.name.clone(),
            path: top.path.clone(),
            line: top.line,
            column: top.column,
            depth: frames.len(),
            repeats: 0,
        })
    }

    /// Whether a step that stopped at `frames` stopped further along this
    /// one's line, in its frame: no step to the reader, so it goes on.
    pub fn steps_on(&self, frames: &[crate::dap::StackFrame]) -> bool {
        let Some(top) = frames.first() else {
            return false;
        };
        self.repeats < Self::MAX_REPEATS
            && frames.len() == self.depth
            && top.name == self.name
            && top.path == self.path
            && top.line == self.line
            && top.column > self.column
    }
}

/// One stop of a debug run as the trace keeps it: why the program stopped
/// and the stack it stopped with, innermost frame first (see
/// `DebugState::trace`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceStop {
    pub reason: String,
    pub frames: Vec<TraceFrame>,
}

/// A frame of a [`TraceStop`]: the function, the file it is in (as the
/// adapter names it; `None` for a frame without source) and the line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceFrame {
    pub name: String,
    pub path: Option<PathBuf>,
    pub line: usize,
}

/// Stops a trace keeps at most: a run that stops more is recorded up to
/// here and marked as cut.
pub const MAX_TRACE_STOPS: usize = 500;

/// A live debug session: the adapter handle plus the state clew shows (stack,
/// scopes, output, the current stopped line).
pub struct DebugSession {
    /// The adapter handle (None between StartDebug and the adapter being ready).
    pub client: Option<dap::DapClient>,
    pub status: DebugStatus,
    /// The code the program exited with, once it has.
    pub exit_code: Option<i64>,
    pub thread_id: Option<i64>,
    /// The call stack at the current stop (top frame first).
    pub frames: Vec<dap::StackFrame>,
    pub scopes: Vec<DebugScope>,
    /// Watch expressions re-evaluated on each stop: (expression, value).
    pub watches: Vec<(String, String)>,
    /// Program/adapter output, as (category, text) chunks.
    pub output: Vec<(String, String)>,
    /// The current stopped location (absolute file, 1-based line).
    pub current: Option<(PathBuf, usize)>,
    /// Resolved launch config for this session.
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    /// The address a TCP adapter (js-debug, dlv) announced — where child
    /// sessions are opened. The whole address, not a port: the adapter may
    /// listen on `[::1]` as well as on `127.0.0.1`.
    pub addr: Option<std::net::SocketAddr>,
    /// The program runs with an input Clew holds (the adapter had Clew run
    /// it: debugpy's programs): what is typed in the run's input line is
    /// sent to it.
    pub takes_input: bool,
}

/// A parsed `.clew/launch.json`: what to run and (optionally) which adapter.
pub(crate) struct LaunchConfig {
    pub(crate) program: PathBuf,
    pub(crate) args: Vec<String>,
    pub(crate) cwd: PathBuf,
    /// Optional `"type"` hint (rust/python/go/dart/node) — else inferred.
    pub(crate) type_hint: Option<String>,
    /// What the file asks of a Python run beyond its program.
    pub(crate) extras: crate::app::tasks::LaunchExtras,
    /// What is said in the run's output about the file as it starts: an
    /// `envFile` not found, or not read for a remote project.
    pub(crate) notes: Vec<String>,
}

impl LaunchConfig {
    /// A script run as it is, with nothing a launch file asks.
    pub(crate) fn script(program: PathBuf, cwd: PathBuf) -> Self {
        LaunchConfig {
            program,
            args: Vec::new(),
            cwd,
            type_hint: None,
            extras: Default::default(),
            notes: Vec::new(),
        }
    }
}

/// The kind of LSP navigation request.
#[derive(Debug, Clone, Copy)]
pub enum GotoKind {
    Definition,
    References,
    Implementation,
    TypeDefinition,
}

/// An active hover tooltip.
#[derive(Debug)]
pub struct HoverState {
    pub line: usize,
    pub col: usize,
    /// The top left corner of its word, in the window: the peek hangs from
    /// the word, wherever on it the pointer is.
    pub x: f32,
    pub y: f32,
    pub text: Option<String>,
    /// The language server's answer, markdown, prepared as the insight
    /// popups' answers are — its signature and examples highlighted as code,
    /// its docs set as text — and shown in place of `text`. Shown raw, a
    /// fence and a `---` were read as code; asked for as plain text,
    /// rust-analyzer ran an example's code into its heading
    /// ("Exampleslet a = area(1.0);").
    pub prepared: Vec<PreparedSeg>,
    /// The cached one-line LLM summary of the hovered symbol, if it's an
    /// explained function/method. Set synchronously; shown above the LSP text.
    pub summary: Option<String>,
    /// The LSP diagnostic (error/warning) under the cursor, if any — so hovering
    /// a red-underlined symbol shows *what* the problem is, not just the squiggle.
    pub diagnostic: Option<ProblemSaid>,
    /// What of its file the peek is of, in a document: a whole reference, a
    /// formula of several lines. `None` is the word under the pointer.
    pub over: Option<crate::app::documents::pointed::Over>,
}

/// What a language server says is wrong at a place, as the peek says it:
/// how grave it is (LSP's severity: 1 an error, 2 a warning, 3 a note,
/// 4 a hint) and its words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProblemSaid {
    pub severity: u8,
    pub words: String,
}

impl HoverState {
    /// Whether the peek has anything to say. The server's answer and the
    /// local peek are `prepared`, not `text`: asked only of `text`, every
    /// language server's hover went unshown.
    pub fn says_something(&self) -> bool {
        self.diagnostic.is_some()
            || self.summary.is_some()
            || self.text.is_some()
            || !self.prepared.is_empty()
    }
}

/// The "Why is this here?" popup: an LLM explanation of why a line/selection
/// exists, grounded in the commit(s) that last touched it.
#[derive(Debug)]
pub struct BlameWhy {
    /// Identifies this request among all of them. A reply is applied only
    /// while the popup is still waiting for THIS one: asking about A, closing
    /// the popup, then asking about B used to let A's late answer overwrite
    /// B's — "the popup is open" is not the same question as "the popup is
    /// waiting for you".
    pub token: u64,
    /// e.g. "Why line 42 exists" / "Why lines 40–48 exist".
    pub title: String,
    /// The cited commits `(short sha, subject)`.
    pub commits: Vec<(String, String)>,
    /// True while the LLM answer is being generated.
    pub loading: bool,
    /// The rendered answer (empty while loading).
    pub prepared: Vec<PreparedSeg>,
    /// Where in the window it was asked from — the right-click on the line
    /// — for the popup to open there, under the line or over it; `None`,
    /// asked from no point, near the top. Pinned near the top, it opened
    /// far from the line it was about.
    pub anchor: Option<f32>,
    /// The setting its failure is about, where one is: the popup's way to
    /// it, beside Close.
    pub fix: Option<crate::app::state::LlmField>,
    /// What was asked — the file and its lines, 0-based inclusive — for a
    /// failure's Try again, asked again of the pane showing that file: by
    /// pane, it asked about whatever that pane showed since.
    pub asked: Option<(std::path::PathBuf, usize, usize)>,
    /// Its answer failed: the popup says why, with Try again.
    pub failed: bool,
}

/// What is read under a past revision, between the code and the scrubber
/// that asks for it: nothing, the "what & why" of the commit on screen, or
/// the story of the block followed. One at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TimeReading {
    #[default]
    None,
    Why,
    Story,
}

/// What a story is kept under: the file, the block (its name, and which of
/// that name) and the newest commit it tells — one more commit makes it
/// another story.
pub type StoryKey = (PathBuf, String, usize, String);

/// A time-travel session: scrub the active file (or one function's line range)
/// through its git history, viewing each past revision read-only, with the lines
/// that revision changed highlighted in the gutter.
#[derive(Debug)]
pub struct TimeTravel {
    pub abs: PathBuf,
    pub rel: String,
    pub lang: Option<&'static str>,
    /// Whole file, or scoped to one function's line range (`git log -L`).
    pub scope: TimeScope,
    /// Commits that touched the scope, newest first.
    pub commits: Vec<git::HistCommit>,
    /// Current position in `commits` (0 = newest / most recent).
    pub idx: usize,
    /// The historical content for `commits[idx]`, built read-only.
    pub viewer: Option<viewer::Viewer>,
    /// Scroll offset of the historical view (drives its sticky headers).
    pub scroll_y: f32,
    /// The historical view's horizontal offset, carried across scrubs like
    /// `scroll_y` (a wide file read to the right stays read to the right).
    pub scroll_x: f32,
    /// Caret position, carried in from the live file and kept across revisions
    /// (and clicks) so the reader's place doesn't vanish on entry.
    pub caret: Option<(usize, usize)>,
    /// The line to bring into view (symbol scope: the function's line).
    pub focus_line: Option<usize>,
    /// Started at a commit asked for (the History view, the margin's
    /// History): its first revision lands on the first line that commit
    /// added — it opened at line 1, the change off screen.
    pub reveal_change: bool,
    pub loading: bool,
    /// Bumped on every enter/step so stale async results are dropped.
    pub generation: u64,
    /// This session's identity: the generation it was entered at, fixed for
    /// its whole life — a re-scope included, which re-reads its history in
    /// place and keeps its "what & why" summaries: each is of one commit's
    /// change to the file, whatever the scope. Their replies are keyed on it
    /// rather than on `generation`, which moves on every scrub — keying them
    /// on that dropped every reply the user scrubbed past and left its
    /// spinner up for good.
    pub session: u64,
    /// The generation its scope was set at: entered, or re-scoped. The story
    /// replies are keyed on it, not on `session`: a story tells the commits
    /// of the scope it was asked in, so one asked before a re-scope is
    /// dropped as it lands, not shown under the new scope's name.
    pub scoped: u64,
    /// LLM "what & why" summary per commit sha (cached across steps, and
    /// for the file past the session: `ProjectSession::time_why`) — or, where
    /// it failed, why: said under the code, where the answer would be read,
    /// with a way to try again. Said only on the status line, the failure
    /// was gone in ten seconds, as if never asked.
    pub why: HashMap<String, Result<String, String>>,
    /// Whether a "what & why" for the commit ON SCREEN is being generated
    /// (derived from `why_pending`; the view reads this).
    pub why_loading: bool,
    /// Commits whose "what & why" is being generated. Several can be in flight
    /// when the reader scrubs while one is running.
    pub why_pending: HashSet<String>,
    /// The "story of this function" narrative (symbol scope), prepared markdown.
    pub story: Option<Vec<PreparedSeg>>,
    pub story_loading: bool,
    /// Which of the two is read under the code. A story put away is kept
    /// (`story`), as an answer is (`why`): hiding one used to throw it away,
    /// to be paid for again.
    pub reading: TimeReading,
    /// The commit whose revision `viewer` holds — `idx` moves on as soon as
    /// another is asked for. Where a revision that could not be loaded
    /// leaves the session: the slider and the commit's band stood at one
    /// that never came, over the code of another.
    pub shown: Option<usize>,
}

impl TimeTravel {
    /// What a story of this session's scope is kept under
    /// ([`StoryKey`]); `None` in the whole file's scope, which has none.
    pub(crate) fn story_key(&self) -> Option<StoryKey> {
        let (name, ordinal) = self.scope.symbol_key()?;
        let newest = self.commits.first()?;
        Some((
            self.abs.clone(),
            name.to_string(),
            ordinal,
            newest.sha.clone(),
        ))
    }

    /// Re-derive `why_loading` for the commit now on screen.
    pub(crate) fn sync_why_loading(&mut self) {
        self.why_loading = self
            .commits
            .get(self.idx)
            .is_some_and(|c| self.why_pending.contains(&c.sha));
    }
}

/// Whether a time-travel session follows the whole file or one code block —
/// any outline symbol with a line range (function, struct, enum, class, trait,
/// interface, impl, …).
#[derive(Debug, Clone)]
pub enum TimeScope {
    File,
    Symbol {
        name: String,
        kind: String,
        /// The block's 1-based line range in the working copy.
        start: usize,
        end: usize,
        /// Which of the file's symbols named `name` it is (0 = the first):
        /// outline names are unqualified, so a file's second `new` or
        /// `__init__` is told from its first by this, in any revision.
        ordinal: usize,
    },
}

impl TimeScope {
    pub fn symbol_name(&self) -> Option<&str> {
        match self {
            TimeScope::Symbol { name, .. } => Some(name),
            TimeScope::File => None,
        }
    }

    /// The symbol's name and [ordinal](TimeScope::Symbol::ordinal).
    pub fn symbol_key(&self) -> Option<(&str, usize)> {
        match self {
            TimeScope::Symbol { name, ordinal, .. } => Some((name, *ordinal)),
            TimeScope::File => None,
        }
    }
}

/// Async-built content for one revision of a time-travel session.
#[derive(Debug, Clone)]
pub struct TimeStep {
    pub lines: Vec<highlight::HlLine>,
    pub content: String,
    pub symbols: Vec<outline::Symbol>,
    pub added: HashSet<usize>,
    pub focus_line: Option<usize>,
}

/// What Run Test runs from a line (see [`ContextMenu::test`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TestAt {
    /// The test the line is in.
    One,
    /// One case of a parametrized test, by pytest's name for it
    /// (`test_add[1-2]`).
    Case(String),
    /// A group's tests, by the group's name: a test class's (`TestCart`)
    /// or a test file's (`test_cart.py`).
    Group(String),
    /// A Rust doc comment's example, by what its run is called (`Doctest
    /// of add`): run, never debugged — rustdoc builds and runs it itself.
    Doctest(String),
}

/// An open right-click navigation menu.
#[derive(Clone, Debug)]
pub struct ContextMenu {
    pub pane: usize,
    pub line: usize,
    pub col: usize,
    pub x: f32,
    pub y: f32,
    /// The language's own action here, when its file's language has one
    /// ([`InsightKind::for_lang`]).
    pub insight: Option<InsightKind>,
    /// Whether the file's language server is ready: what only it can answer
    /// (the go-tos, the call hierarchy) waits for it, drawn so.
    pub served: bool,
    /// In a document, what there is an answer to at its place, with or
    /// without a server.
    pub document: Option<crate::app::documents::pointed::InDocument>,
    /// Opened by the pointer, at `x`, `y` — not the palette's stand-in at
    /// the caret, which has no place on the screen: a popup asked from it
    /// opens where one asked from the keyboard does.
    pub by_pointer: bool,
    /// Opened from the keys at the caret: the top of its line, in window
    /// coordinates. With no room below the line, the menu opens above it —
    /// flipped up from under it, it covered the line it was for.
    pub line_top: Option<f32>,
    /// What Run Test runs from the line, when it runs anything there: the
    /// test the line is in (a Rust or Python test), one case of a
    /// parametrized test, or a test class's or file's tests. The menu
    /// offers running and debugging it, by its name.
    pub test: Option<TestAt>,
    /// Opened from a line's ▶ in the gutter: it offers running what starts
    /// there, and the breakpoint the ▶ stands in for — no more.
    pub gutter: Option<GutterRun>,
}

/// What a gutter ▶'s menu runs, beside [`ContextMenu::test`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GutterRun {
    /// The program that starts on the line, by its name, where one does:
    /// a Rust `main`'s (`shapes`), a Python `__main__` block's file's, a
    /// Lean `main`'s file's, a LaTeX document's.
    pub main: Option<String>,
    /// Whether it can be debugged too: Lean's has no debugger to run in,
    /// nor has a document.
    pub debug: bool,
}

/// What a language can say about the code under the cursor that no other
/// does, asked from the context menu (or `ge`) and shown in a popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsightKind {
    /// A macro's expansion: rust-analyzer's for Rust, Clew's own reading
    /// of the `#define`s in effect for C and C++.
    ExpandMacro,
    /// The goals of a Lean proof there, or the type a term is expected to
    /// have, from the Lean server.
    GoalState,
    /// The type of a Haskell name, from haskell-language-server.
    TypeAtPoint,
    /// How a Rust type is laid out in memory — its size, alignment, each
    /// field's offset and the padding between — from rust-analyzer.
    MemoryLayout,
    /// The tests that exercise a Rust item, from rust-analyzer.
    RelatedTests,
}

impl InsightKind {
    /// The action a file in `lang_key` has.
    pub fn for_lang(lang_key: &str) -> Option<InsightKind> {
        Some(match lang_key {
            "rust" | "c" | "cpp" => InsightKind::ExpandMacro,
            "lean" => InsightKind::GoalState,
            "haskell" => InsightKind::TypeAtPoint,
            _ => return None,
        })
    }

    /// The language's other actions, past [`InsightKind::for_lang`]'s: in
    /// the context menu and the palette, with no key of their own.
    pub fn more_for_lang(lang_key: &str) -> &'static [InsightKind] {
        match lang_key {
            "rust" => &[InsightKind::MemoryLayout, InsightKind::RelatedTests],
            _ => &[],
        }
    }

    /// Its name, in English whatever the interface speaks: the command
    /// palette runs it by this title.
    pub fn name(self) -> &'static str {
        match self {
            InsightKind::ExpandMacro => tr_noop!("Expand Macro"),
            InsightKind::GoalState => tr_noop!("Show Goal"),
            InsightKind::TypeAtPoint => tr_noop!("Show Type"),
            InsightKind::MemoryLayout => tr_noop!("Memory Layout"),
            InsightKind::RelatedTests => tr_noop!("Related Tests"),
        }
    }

    /// Menu label, in the reader's language.
    pub fn label(self) -> &'static str {
        crate::i18n::lookup(self.name())
    }

    /// What the popup says when the language has nothing to say there.
    pub fn nothing(self) -> &'static str {
        match self {
            InsightKind::ExpandMacro => tr!("No macro here, and nothing on this line expands."),
            InsightKind::GoalState => tr!(
                "No goal here. The Lean server has no proof state or expected type at this point."
            ),
            InsightKind::TypeAtPoint => tr!("The language server has no type for this name."),
            InsightKind::MemoryLayout => {
                tr!(
                    "rust-analyzer has no layout for anything here. Put the cursor on a type's name."
                )
            }
            InsightKind::RelatedTests => {
                tr!("No test exercises this, as far as rust-analyzer can tell.")
            }
        }
    }
}

/// The language's answer, ready to show: markdown, and where it points (a
/// macro's definition, relative to the project, with its 1-based line).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InsightAnswer {
    pub markdown: String,
    pub defined: Option<(String, usize)>,
}

/// The popup of a language's answer ([`InsightKind`]).
#[derive(Debug)]
pub struct Insight {
    /// Which request it shows: a late answer to an earlier one is dropped.
    pub token: u64,
    pub kind: InsightKind,
    /// e.g. "Expansion of MAX".
    pub title: String,
    /// True until the answer lands.
    pub loading: bool,
    pub prepared: Vec<PreparedSeg>,
    /// Where the answer points, for its Open button.
    pub defined: Option<(String, usize)>,
    /// Where in the window it was asked from (the right-click), for the
    /// popup to open there; `None` near the top (see `BlameWhy::anchor`).
    pub anchor: Option<f32>,
}

impl GotoKind {
    /// Its name, in English whatever the interface speaks: the command
    /// palette runs it by this title.
    pub fn name(self) -> &'static str {
        match self {
            GotoKind::Definition => tr_noop!("Go to Definition"),
            GotoKind::References => tr_noop!("Find References"),
            GotoKind::Implementation => tr_noop!("Go to Implementation"),
            GotoKind::TypeDefinition => tr_noop!("Go to Type Definition"),
        }
    }

    /// Menu label for this navigation action, in the reader's language.
    pub fn label(self) -> &'static str {
        crate::i18n::lookup(self.name())
    }

    pub(crate) fn method(self) -> &'static str {
        match self {
            GotoKind::Definition => "textDocument/definition",
            GotoKind::References => "textDocument/references",
            GotoKind::Implementation => "textDocument/implementation",
            GotoKind::TypeDefinition => "textDocument/typeDefinition",
        }
    }
    pub(crate) fn verb(self) -> &'static str {
        match self {
            GotoKind::Definition => tr!("Looking up definition"),
            GotoKind::References => tr!("Finding references"),
            GotoKind::Implementation => tr!("Finding implementations"),
            GotoKind::TypeDefinition => tr!("Looking up type definition"),
        }
    }
}

#[derive(Debug)]
pub struct Project {
    pub root: PathBuf,
    pub tree: DirNode,
    pub files: Arc<Vec<FileEntry>>,
    pub truncated: bool,
}

#[derive(Default, Debug)]
pub struct SearchState {
    pub query: String,
    /// Bumped by every edit of the query or its globs: the search a pause
    /// in typing starts is run only if nothing was typed since
    /// (`NavMsg::SearchSettled`).
    pub typed: u64,
    /// The status line the last search's results wrote ("6 matches"), taken
    /// back down when those results go.
    pub said: Option<String>,
    /// What `hits` are when they are not this search's: a language
    /// server's list ("(references)") shown in its place. It used to be
    /// written into the query, so the search box read "(references)" — and
    /// an option toggled, or a glob typed, searched the project for that.
    pub listing: Option<String>,
    /// What each preview marks: the search's query as it matched, or for a
    /// reference list the symbol's name. `None` marks nothing.
    pub matcher: Option<clew_core::search::PreviewMatcher>,
    /// Each hit's preview in its language's colours, by hit, once
    /// [`NavMsg::PreviewsStyled`] has brought them; until then (and for a
    /// preview changed since) the preview is drawn plain.
    pub styled: Vec<Vec<(String, Option<u8>)>>,
    /// Where each hit's preview marks what matched, found in its whole line
    /// (`search::preview_marks`) and brought with the colours; `None` where
    /// the line could not be had (a remote file not open here), whose
    /// preview is marked as matched in itself.
    pub marks: Vec<Option<Vec<(usize, usize)>>>,
    /// Where each hit of a language server's list is on its line, as the
    /// server said it: a click lands there, not on the name's first use on
    /// the line. Empty for a text search, whose hit lands on what matched.
    pub at: Vec<(usize, crate::viewer::PositionEncoding)>,
    /// Bumped as the previews are given out to be coloured: only the last
    /// colouring asked for is taken.
    pub styled_gen: u64,
    pub running: bool,
    pub ran: bool,
    pub hits: Vec<SearchHit>,
    /// Last search's error (bad regex/glob), shown under the input.
    pub error: Option<String>,
    /// Files the last search could not read (too large, not a plain file, an
    /// I/O error) — reported, so a search that covered less than the project
    /// says so. A remote search lists a bounded few.
    pub skipped: Vec<search::SkippedFile>,
    /// Match options (regex/case/whole-word) and include/exclude globs.
    pub regex: bool,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub include: String,
    pub exclude: String,
}

/// A toggleable match option in the search sidebar.
#[derive(Debug, Clone, Copy)]
pub enum SearchOpt {
    Regex,
    Case,
    WholeWord,
}

/// The active pane's diff-vs-HEAD, shown in place of the code when set —
/// prepared for the view ONCE, when the diff arrives ([`DiffState::new`]):
/// the view used to re-join every run and re-measure up to 8000 lines on
/// every repaint.
#[derive(Debug)]
pub struct DiffState {
    pub abs: PathBuf,
    pub rel: String,
    pub lines: Vec<git::DiffLine>,
    /// The drawn lines, as runs of one kind each (one text block per run),
    /// tabs expanded — at most `ui::MAX_DIFF_ROWS` lines.
    pub runs: Vec<DiffRun>,
    /// Display columns of the widest drawn line, which sizes every run so
    /// the tints span the content and long lines scroll into reach.
    pub max_cols: usize,
    /// The last line of the file as it is now that the diff shows.
    pub last_new: usize,
    /// How many lines the file has now, where it is known: lines after
    /// [`last_new`](Self::last_new) are hidden, and a `⋯` says so.
    pub total_new: Option<usize>,
    /// What the row after the last change says: how many lines follow it.
    pub tail_said: Option<String>,
}

/// The node of a map the reader clicked: what it is called, the file it is
/// in, and the message that opens it. A click picks a node — its place said
/// over the map, an Open beside it — and a click on the one picked opens
/// it: a first click closed the map on a node the reader may only have
/// wanted to look at.
///
/// A node defined in no file (a trait of another crate, a route's path)
/// is picked as any other, and opens nothing: what it is linked with is
/// what there is to read of it, and it could not be clicked at all.
#[derive(Debug, Clone)]
pub struct GraphPick {
    /// The node's index in the layout it was picked on: lit there while it
    /// still names this node (see [`crate::ui::GraphCanvas::with_pick`]).
    pub node: usize,
    pub label: String,
    pub file: PathBuf,
    pub open: Option<Box<crate::Message>>,
}

impl GraphPick {
    /// Whether `other` is this node: the same name in the same file, at
    /// the same place in the layout.
    pub fn is(&self, other: &GraphPick) -> bool {
        self.node == other.node && self.label == other.label && self.file == other.file
    }
}

/// The nodes the reader went through on a map, in the order they were
/// shown, and which of them is shown now: Back and Forward step along
/// them, as they do along the files read. A node picked after going back
/// drops the ones ahead of it.
#[derive(Debug, Clone, Default)]
pub struct PickTrail {
    /// Each with whether the search found it: the matches a search passes
    /// through as it is typed, or stepped along, are one stop — the last.
    nodes: Vec<(GraphPick, bool)>,
    at: usize,
}

impl PickTrail {
    /// The most nodes kept: the oldest goes first.
    const MOST: usize = 200;

    /// `pick` is shown now, found by the search (`searched`) or picked by
    /// hand.
    pub fn show(&mut self, pick: &GraphPick, searched: bool) {
        match self.nodes.get_mut(self.at) {
            Some((now, _)) if now.is(pick) => return,
            Some((now, by_search)) if searched && *by_search => *now = pick.clone(),
            Some(_) => {
                self.nodes.truncate(self.at + 1);
                self.nodes.push((pick.clone(), searched));
                self.at += 1;
            }
            None => {
                self.nodes.push((pick.clone(), searched));
                self.at = self.nodes.len() - 1;
            }
        }
        self.nodes.truncate(self.at + 1);
        // The search came round to the node it set out from.
        if self.at > 0 && self.nodes[self.at - 1].0.is(pick) {
            self.nodes.pop();
            self.at -= 1;
        }
        if self.nodes.len() > Self::MOST {
            self.nodes.remove(0);
            self.at -= 1;
        }
    }

    pub fn can_back(&self) -> bool {
        self.at > 0
    }

    pub fn can_forward(&self) -> bool {
        self.at + 1 < self.nodes.len()
    }

    /// One node back, or on: the node now shown, where there was one that
    /// way.
    pub fn step(&mut self, forward: bool) -> Option<&GraphPick> {
        if forward && self.can_forward() {
            self.at += 1;
        } else if !forward && self.can_back() {
            self.at -= 1;
        } else {
            return None;
        }
        self.nodes.get(self.at).map(|(pick, _)| pick)
    }

    /// The node just stepped to is on the map no more: it is left out, and
    /// the trail stands at the one stepped from.
    pub fn forget(&mut self, forward: bool) {
        if self.at < self.nodes.len() {
            self.nodes.remove(self.at);
            if forward {
                self.at = self.at.saturating_sub(1);
            }
        }
        self.at = self.at.min(self.nodes.len().saturating_sub(1));
    }

    /// The node shown is at another place in the layout now.
    pub fn relaid(&mut self, pick: &GraphPick) {
        if let Some((now, _)) = self.nodes.get_mut(self.at) {
            *now = pick.clone();
        }
    }

    pub fn clear(&mut self) {
        self.nodes.clear();
        self.at = 0;
    }
}

/// One run of same-kind diff lines as the diff view draws it: its code
/// coloured as the editor colours it, its lines' numbers beside it — before
/// and after — and the mark of what happened to them. A hunk is a run of
/// its own: a quiet line naming where it is (`fn main()`), not git's
/// `@@ -12,7 +12,9 @@`. Git's own headers (`diff --git`, `index`, `---`,
/// `+++`) are not drawn: the view's header names the file.
#[derive(Debug, Clone)]
pub struct DiffRun {
    pub kind: git::DiffKind,
    /// The run's code as drawn (`ui::diff_display_text`), its lines joined,
    /// without the `+`/`-`/` ` git marks them with.
    pub text: String,
    /// The numbers of its lines, before and after, one line each.
    pub gutter: String,
    /// What happened to each of its lines (`+`, `−`), one line each.
    pub marks: String,
    /// The run's code, coloured: `(words, style)`, a `\n` span between lines.
    pub spans: Vec<(String, Option<u8>)>,
}

impl DiffState {
    pub fn new(abs: PathBuf, rel: String, lines: Vec<git::DiffLine>) -> Self {
        use git::DiffKind;
        let shown = &lines[..lines.len().min(crate::ui::MAX_DIFF_ROWS)];
        // A line's code: git's mark off.
        let code = |l: &git::DiffLine| -> String {
            let t = l.text.as_str();
            match l.kind {
                DiffKind::Add | DiffKind::Remove | DiffKind::Context => t
                    .get(1..)
                    .filter(|_| t.starts_with(['+', '-', ' ']))
                    .unwrap_or(t),
                DiffKind::Hunk | DiffKind::Header => t,
            }
            .to_string()
        };
        // Coloured as the file's language, each side as it reads: the lines
        // after (context and added) together, and the lines before (context
        // and removed) — a string or a comment over several lines coloured as
        // one. A very long diff is drawn plain.
        let lang = crate::highlight::detect(&abs);
        // Git's "\ No newline at end of file" is no line of the file: drawn
        // as one, numbered, every line after it was numbered one too high.
        let marker = |l: &git::DiffLine| l.text.starts_with('\\');
        let side = |keep: fn(DiffKind) -> bool| -> Vec<crate::highlight::HlLine> {
            let src: Vec<String> = shown
                .iter()
                .filter(|l| keep(l.kind) && !marker(l))
                .map(code)
                .collect();
            let src = src.join("\n");
            if shown.len() > DIFF_HIGHLIGHT_MAX {
                crate::highlight::plain_lines(&src)
            } else {
                crate::highlight::highlight_lines(&src, lang)
            }
        };
        let after = side(|k| matches!(k, DiffKind::Context | DiffKind::Add));
        let before = side(|k| matches!(k, DiffKind::Context | DiffKind::Remove));
        let (mut a, mut b) = (0usize, 0usize);
        // Line numbers, from each hunk's header.
        let (mut old_no, mut new_no) = (0usize, 0usize);
        struct Row {
            kind: DiffKind,
            text: String,
            gutter: (Option<usize>, Option<usize>),
            spans: Vec<(String, Option<u8>)>,
        }
        let mut rows: Vec<Row> = Vec::new();
        let mut last_new = 0usize;
        for l in shown {
            if marker(l) {
                continue;
            }
            let text = crate::ui::diff_display_text(&code(l));
            let plain = || vec![(text.clone(), None)];
            let row = match l.kind {
                DiffKind::Header => continue,
                DiffKind::Hunk => {
                    let (old, new, new_count, place) = hunk_header(&l.text);
                    (old_no, new_no) = (old, new);
                    // A hunk from the first line hides nothing above it: its
                    // `⋯` sat over line 1. Kept where git names its place.
                    if old <= 1 && new <= 1 && place.is_none() {
                        continue;
                    }
                    // How many lines it hides, said: a bare `⋯` said nothing
                    // of it, and the place git names is where the next change
                    // is, not what is hidden.
                    // "+N,0" (nothing of the file now in it) sits after line
                    // N: lines up to N are what it hides.
                    let hides = if new_count == 0 {
                        let hides = new.saturating_sub(last_new);
                        last_new = last_new.max(new);
                        hides
                    } else {
                        new.saturating_sub(last_new + 1)
                    };
                    let place = match (hides, place) {
                        (0, Some(place)) => place,
                        (0, None) => HIDDEN.to_string(),
                        (n, None) => hidden_said(n),
                        (n, Some(place)) => format!("{}   {place}", hidden_said(n)),
                    };
                    Row {
                        kind: DiffKind::Hunk,
                        text: place.clone(),
                        gutter: (None, None),
                        spans: vec![(place, None)],
                    }
                }
                DiffKind::Context => {
                    let spans = after.get(a).map(|h| h.spans.clone());
                    a += 1;
                    b += 1;
                    let row = Row {
                        kind: l.kind,
                        spans: spans.filter(|s| !s.is_empty()).unwrap_or_else(plain),
                        text,
                        gutter: (Some(old_no), Some(new_no)),
                    };
                    last_new = new_no;
                    old_no += 1;
                    new_no += 1;
                    row
                }
                DiffKind::Add => {
                    let spans = after.get(a).map(|h| h.spans.clone());
                    a += 1;
                    let row = Row {
                        kind: l.kind,
                        spans: spans.filter(|s| !s.is_empty()).unwrap_or_else(plain),
                        text,
                        gutter: (None, Some(new_no)),
                    };
                    last_new = new_no;
                    new_no += 1;
                    row
                }
                DiffKind::Remove => {
                    let spans = before.get(b).map(|h| h.spans.clone());
                    b += 1;
                    let row = Row {
                        kind: l.kind,
                        spans: spans.filter(|s| !s.is_empty()).unwrap_or_else(plain),
                        text,
                        gutter: (Some(old_no), None),
                    };
                    old_no += 1;
                    row
                }
            };
            rows.push(row);
        }
        // Of what is drawn (`ui::diff_display_text`): a direction control
        // is drawn as U+FFFD, a column where it took none, and a `\r` not
        // at all.
        let max_cols = rows
            .iter()
            .map(|r| crate::ui::display_cols(&crate::highlight::line_in_order(&r.text)))
            .max()
            .unwrap_or(0);
        let widest_no = rows
            .iter()
            .flat_map(|r| [r.gutter.0, r.gutter.1])
            .flatten()
            .max()
            .unwrap_or(0)
            .to_string()
            .len();
        let number = |n: Option<usize>| match n {
            Some(n) => format!("{n:>widest_no$}"),
            None => " ".repeat(widest_no),
        };
        let runs =
            rows.chunk_by(|x, y| x.kind == y.kind)
                .map(|run| DiffRun {
                    kind: run[0].kind,
                    text: run
                        .iter()
                        .map(|r| r.text.as_str())
                        .collect::<Vec<_>>()
                        .join("\n"),
                    gutter: run
                        .iter()
                        .map(|r| format!("{} {}", number(r.gutter.0), number(r.gutter.1)))
                        .collect::<Vec<_>>()
                        .join("\n"),
                    marks: vec![
                        match run[0].kind {
                            DiffKind::Add => "+",
                            DiffKind::Remove => "−",
                            _ => " ",
                        };
                        run.len()
                    ]
                    .join("\n"),
                    spans: run
                        .iter()
                        .enumerate()
                        .flat_map(|(i, r)| {
                            let tabs = r.spans.iter().map(|(t, s)| {
                                (t.replace('\t', &" ".repeat(crate::ui::TAB_COLS)), *s)
                            });
                            let gap = (i > 0).then(|| ("\n".to_string(), None));
                            gap.into_iter().chain(tabs)
                        })
                        .collect(),
                })
                .collect();
        DiffState {
            abs,
            rel,
            lines,
            runs,
            max_cols,
            last_new,
            total_new: None,
            tail_said: None,
        }
    }

    /// With the file's own length: what follows the last change is marked
    /// as hidden.
    pub fn of_file(mut self, source: &str) -> Self {
        let total = source.lines().count();
        self.total_new = Some(total);
        self.tail_said = self
            .hides_tail()
            .then(|| hidden_said(total - self.last_new));
        self
    }

    /// Whether lines of the file follow the last one shown.
    pub fn hides_tail(&self) -> bool {
        self.last_new > 0 && self.total_new.is_some_and(|n| n > self.last_new)
    }
}

/// What a hunk's row says where git names no place: lines are hidden here.
pub(crate) const HIDDEN: &str = "⋯";

/// Past this many lines a diff is drawn without colouring it: preparing it
/// is done as it arrives, on the window's own thread.
const DIFF_HIGHLIGHT_MAX: usize = 3000;

/// What a hunk's header says: where its first line is before and after, and
/// the place it is in (`fn main()`) — `⋯` when git names none.
/// "⋯ 14 unchanged lines": what a hidden stretch of a diff says.
fn hidden_said(n: usize) -> String {
    format!(
        "{HIDDEN} {}",
        trn!("1 unchanged line", "{n} unchanged lines", n)
    )
}

/// A hunk header's old start, new start, new line count, and the place git
/// names for it.
fn hunk_header(header: &str) -> (usize, usize, usize, Option<String>) {
    let mut parts = header.splitn(3, "@@");
    let _ = parts.next();
    let ranges = parts.next().unwrap_or("");
    let place = parts.next().unwrap_or("").trim();
    let start = |sign: char| {
        ranges
            .split_whitespace()
            .find_map(|r| r.strip_prefix(sign))
            .and_then(|r| r.split(',').next())
            .and_then(|n| n.parse::<usize>().ok())
            .unwrap_or(1)
    };
    let place = (!place.is_empty()).then(|| place.to_string());
    // "+12,4": four lines; "+12" alone: one.
    let new_count = ranges
        .split_whitespace()
        .find_map(|r| r.strip_prefix('+'))
        .map_or(1, |r| {
            r.split_once(',')
                .and_then(|(_, n)| n.parse::<usize>().ok())
                .unwrap_or(1)
        });
    (start('-'), start('+'), new_count, place)
}

/// State of the language server for one language.
#[derive(Debug)]
pub enum LspSlot {
    Starting,
    Ready(lsp::client::LspClient),
    Failed(String),
    /// No server can be had for the language, and why: in English — the
    /// words of clew-core or of the host, or a key of clew's own catalog —
    /// said in the reader's language where it is shown, so a change of
    /// language reaches it too.
    Unsupported(String),
    /// The user said no to what starting it needs — a download, leave to
    /// build the project, the project's own command — and why, in English
    /// as `Unsupported`'s is. Not asked again on its own; the server panel
    /// offers to ask again.
    Declined(String),
    /// Awaiting the user's answer about what starting it needs (see
    /// `LspConsent`, `PendingLspCommand`), or, remotely, the host's word on
    /// what that is (`LspResolve`).
    AwaitingConsent,
}

/// One slot per language — with the invariant that a Ready client leaving
/// the map is STOPPED: replaced, removed, cleared, or dropped with the link
/// that holds it (a disconnect, leaving the project). Stopping sends the
/// server `shutdown`/`exit` and kills a local child with its process group.
/// Dropping the slot's handle alone did not end the session while anything
/// still held a clone — a hover, a goto, a call-hierarchy request in flight —
/// so a restarted or abandoned server (and, for rust-analyzer, the cargo
/// processes it runs) could outlive the window's interest in it.
///
/// Reads go through [`LspSlots::get`] and friends; every mutation goes
/// through the methods here, so no path can drop a client unstopped.
#[derive(Debug, Default)]
pub struct LspSlots(HashMap<String, LspSlot>);

impl LspSlots {
    pub fn get(&self, language: &str) -> Option<&LspSlot> {
        self.0.get(language)
    }

    pub fn contains_key(&self, language: &str) -> bool {
        self.0.contains_key(language)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &LspSlot)> {
        self.0.iter()
    }

    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.0.keys()
    }

    /// Set `language`'s slot, stopping the client it replaces (if Ready).
    pub fn insert(&mut self, language: String, slot: LspSlot) {
        if let Some(old) = self.0.insert(language, slot) {
            old.stop();
        }
    }

    /// Empty `language`'s slot, stopping its client (if Ready).
    pub fn remove(&mut self, language: &str) {
        if let Some(old) = self.0.remove(language) {
            old.stop();
        }
    }

    /// Empty every slot, stopping every Ready client.
    pub fn clear(&mut self) {
        for (_, slot) in self.0.drain() {
            slot.stop();
        }
    }
}

impl Drop for LspSlots {
    fn drop(&mut self) {
        self.clear();
    }
}

/// A flag raised when this guard is dropped — the cancellation seam between
/// whoever owns a piece of blocking work and the work itself: the work polls
/// [`RaiseOnDrop::flag`], and dropping the guard (its task aborted, the
/// project or the transport it belongs to left) raises it. Raised on a
/// normal finish too, by which time nothing polls it any more.
#[derive(Debug, Default)]
pub struct RaiseOnDrop(Arc<std::sync::atomic::AtomicBool>);

impl RaiseOnDrop {
    /// The flag the work polls.
    pub fn flag(&self) -> Arc<std::sync::atomic::AtomicBool> {
        self.0.clone()
    }
}

impl Drop for RaiseOnDrop {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The newest lines of one language server's log, as the Language Servers
/// panel shows them — copied from the server only when its log moved (see
/// `App::sync_lsp_log`).
#[derive(Debug, Clone)]
pub struct LspLogTail {
    pub language: String,
    /// The log's version the lines were copied at (`Snapshot::log_version`).
    pub version: u64,
    /// `Err` when the server's state is unreadable (see `StatePoisoned`).
    pub lines: Result<Vec<String>, lsp::client::StatePoisoned>,
}

/// One ready server's state as the current update read it (see
/// `App::sync_lsp_snapshots`): `Err` when its state lock is poisoned.
pub type LspSnapshot = Result<lsp::client::Snapshot, lsp::client::StatePoisoned>;

impl LspSlot {
    /// End a Ready client's session (see [`LspSlots`]); nothing for any other
    /// state.
    fn stop(&self) {
        if let LspSlot::Ready(client) = self {
            client.stop();
        }
    }

    /// The status text for this slot. A ready server is described from its
    /// `snapshot` — the reading `App::sync_lsp_snapshots` took for this
    /// update — rather than by locking its state again for every widget.
    pub fn label(&self, snapshot: Option<&LspSnapshot>) -> String {
        match self {
            LspSlot::Starting => tr!("starting…").into(),
            // A ready server that surfaced an error (e.g. rust-analyzer couldn't
            // load the workspace) shows it — otherwise it reads "ready" while
            // every go-to-def silently returns nothing. Else: live progress
            // (indexing) when active, else "ready". A state that cannot be
            // read at all (a poisoned lock) says so: it is not a quiet server.
            LspSlot::Ready(_) => match snapshot {
                Some(Ok(s)) => match &s.error {
                    Some(e) => format!("⚠ {}", lsp_error_summary(e)),
                    None => s
                        .progress
                        .clone()
                        .or_else(|| checking_label(s))
                        .unwrap_or_else(|| tr!("ready").into()),
                },
                Some(Err(_)) => tr!("⚠ internal error (restart this language server)").into(),
                None => tr!("ready").into(),
            },
            LspSlot::Failed(e) => tr!("error: {error}", error = e),
            LspSlot::Unsupported(e) | LspSlot::Declined(e) => crate::i18n::message(e),
            // What the answer is about is the App's to say
            // (`App::lsp_awaiting`); the slot knows only that one is due.
            LspSlot::AwaitingConsent => tr!("waiting for your answer").into(),
        }
    }
}

/// What a server still checking files says of them on the status bar
/// (Lean's `$/lean/fileProgress`): "checking Basic.lean", "checking
/// Basic.lean and 2 more" — the first by path, so the name holds still.
/// One Lean stopped checking, and checks no more until it is restarted:
/// "stopped checking Basic.lean" — said as ready, it was not.
fn checking_label(s: &lsp::client::Snapshot) -> Option<String> {
    let mut files: Vec<&std::path::Path> = s.checking_files().collect();
    files.sort();
    if files.is_empty() {
        let mut stopped: Vec<&std::path::Path> = s.stopped_files().collect();
        stopped.sort();
        let name = stopped.first()?.file_name()?.to_string_lossy();
        return Some(tr!("stopped checking {file}", file = name));
    }
    let name = files.first()?.file_name()?.to_string_lossy();
    Some(match files.len() - 1 {
        0 => tr!("checking {file}", file = name),
        more => tr!("checking {file} and {n} more", file = name, n = more),
    })
}

/// What a language's [`LspSlot::AwaitingConsent`] slot waits on
/// (`App::lsp_awaiting`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Awaiting {
    /// The user's leave to download or install the server.
    Download,
    /// The user's leave to let the server build the project.
    Build,
    /// The user's approval of the project's own command or options.
    Approval,
    /// The remote host's answer about what starting the server needs.
    Host,
    /// Nothing: no question is waiting for it.
    Nothing,
    /// The remote host installing the server, as the user allowed.
    Installing,
}

impl std::fmt::Display for Awaiting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Awaiting::Download => tr!("download needed"),
            Awaiting::Build => tr!("waiting for permission to build the project"),
            Awaiting::Approval => tr!("waiting for approval of the project's settings"),
            Awaiting::Host => tr!("checking with the host…"),
            Awaiting::Nothing => tr!("not started"),
            Awaiting::Installing => tr!("installing on the host…"),
        })
    }
}

/// How a pending, consent-gated provisioning will obtain the server.
#[derive(Clone, Debug)]
pub enum LspProvision {
    Download(lsp::registry::Download),
    Install(lsp::registry::Install),
    /// Installed by the connected clew-server on ITS host (a remote). The
    /// consent is carried by the `LspInstall` request this turns into; the
    /// description came with the server's `LspResolved` reply, and `consent`
    /// is that reply's digest of the install, handed back verbatim so the
    /// server runs only the install described here.
    Remote {
        describe: String,
        consent: String,
    },
    /// A debug adapter the Debug button needs (debugpy, vscode-js-debug),
    /// installed on this machine once approved; `stamp` names the project
    /// instance whose debug session then starts.
    DebugAdapter {
        install: dap::AdapterInstall,
        stamp: Stamp,
    },
    /// Nothing to install: the server is there, but it builds the project to
    /// understand it — runs `runs`, the repository's own code — and may start
    /// only once the user lets it build THIS project
    /// (`clew_core::trust::Trust::trust_build`). `root` and `host` are the
    /// project the question is about, captured when it was asked, so an
    /// answer can never be recorded for another one.
    Build {
        runs: String,
        root: PathBuf,
        host: Option<String>,
    },
}

/// Questions asked one at a time in arrival order, the front one on screen,
/// each under a number of its own: an answer names the question it was given
/// to ([`Question`]), and counts for that one only.
#[derive(Debug)]
pub struct Questions<T> {
    waiting: std::collections::VecDeque<(u64, T)>,
}

impl<T> Default for Questions<T> {
    fn default() -> Self {
        Questions {
            waiting: Default::default(),
        }
    }
}

/// The number the last question asked was given, by any queue of any
/// project: numbered per project, the next project's first question had the
/// last one's number, and with it the time that one had been on screen.
static LAST_QUESTION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl<T> Questions<T> {
    /// Ask `question`, in place of the waiting one it is the `same` question
    /// as, if any — under a number of its own either way: a question replaced
    /// asks about what would run now, and is read again before it is
    /// answered. The one replaced, given back: whoever asked it is owed an
    /// answer.
    fn ask(&mut self, question: T, same: impl Fn(&T, &T) -> bool) -> Option<T> {
        let number = LAST_QUESTION.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        match self.waiting.iter().position(|(_, q)| same(q, &question)) {
            Some(at) => Some(std::mem::replace(&mut self.waiting[at], (number, question)).1),
            None => {
                self.waiting.push_back((number, question));
                None
            }
        }
    }

    /// The question on screen.
    pub fn front(&self) -> Option<&T> {
        self.waiting.front().map(|(_, q)| q)
    }

    /// The number of the question on screen.
    pub fn asked(&self) -> Option<u64> {
        self.waiting.front().map(|&(number, _)| number)
    }

    /// The question on screen, with its number.
    pub fn on_screen(&self) -> Option<(u64, &T)> {
        self.waiting.front().map(|(number, q)| (*number, q))
    }

    /// Answer question `number`: it leaves the queue, if it is the one on
    /// screen. An answer to one no longer there answers nothing — least of
    /// all the question that took its place.
    pub fn answer(&mut self, number: u64) -> Option<T> {
        if self.asked() != Some(number) {
            return None;
        }
        self.waiting.pop_front().map(|(_, q)| q)
    }

    pub fn len(&self) -> usize {
        self.waiting.len()
    }

    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.waiting.iter().map(|(_, q)| q)
    }

    /// Ask again each question `change` gives a new form of — under a new
    /// number, so what changed on it is read again before it can be
    /// answered.
    pub fn renew(&mut self, mut change: impl FnMut(&T) -> Option<T>) {
        for (number, question) in self.waiting.iter_mut() {
            if let Some(new) = change(question) {
                *number = LAST_QUESTION.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                *question = new;
            }
        }
    }

    /// Take the questions no longer to be asked (`gone`) away, and give
    /// them back: whoever asked one is owed nothing more, or an answer.
    pub fn withdraw(&mut self, gone: impl Fn(&T) -> bool) -> Vec<T> {
        let (out, kept) = std::mem::take(&mut self.waiting)
            .into_iter()
            .partition(|(_, q)| gone(q));
        self.waiting = kept;
        out.into_iter().map(|(_, q)| q).collect()
    }
}

/// The provisionings awaiting the user's consent, asked one at a time in
/// arrival order (the modal shows the front). Two needs that arrive together
/// — a language server and the debug adapter, two languages at once — used to
/// share one slot, and the later silently replaced the earlier: its language
/// sat "awaiting consent" with no question left on screen to answer.
pub type ConsentQueue = Questions<LspConsent>;

/// The project's language-server commands and options awaiting the user's
/// approval, asked one at a time in arrival order, like [`ConsentQueue`]'s:
/// held in one slot, a second language's question replaced the first, whose
/// language then waited for an answer to a question no longer asked.
pub type CommandQueue = Questions<PendingLspCommand>;

impl CommandQueue {
    /// Queue `pending`. A newer question for a language already waiting
    /// replaces that one in place: it asks about what would run now.
    pub fn offer(&mut self, pending: PendingLspCommand) {
        let _ = self.ask(pending, |waiting, new| waiting.language == new.language);
    }
}

impl Questions<crate::app::plugins::PendingInstall> {
    /// Queue `pending`. A newer build of a plugin already waiting replaces
    /// that one in place: the question asks about what would be installed.
    /// The one replaced is given back, for its asker to be told.
    pub(crate) fn offer(
        &mut self,
        pending: crate::app::plugins::PendingInstall,
    ) -> Option<crate::app::plugins::PendingInstall> {
        self.ask(pending, |waiting, new| {
            waiting.inspected.manifest.plugin.id == new.inspected.manifest.plugin.id
        })
    }
}

impl ConsentQueue {
    /// Queue `consent`. A request for what is already waiting — the same
    /// language, the same kind of provisioning, the same server — replaces
    /// that entry in place rather than asking twice: a re-resolve carries the
    /// newer description (and, for a remote install, the newer digest the
    /// server will check), a new debug run the newer session.
    pub fn offer(&mut self, consent: LspConsent) {
        let _ = self.ask(consent, LspConsent::same_request);
    }
}

/// How long a question must have been within the user's reach before its
/// Allow counts. The wait is not drawn (`App::looks_ready`): a button that
/// faded and came back as its window was raised, dragged or resized, or as
/// a menu closed, read as something gone wrong with it, and a press made
/// in that moment goes nowhere either way. Asked one after another, the next
/// question comes up where the last one was answered: a double-click on
/// Allow answered it too, unread, and its Allow runs a program, or trusts a
/// host. The usual guard of a permission prompt (a browser's is a second).
pub const ANSWER_DELAY: std::time::Duration = if cfg!(test) {
    std::time::Duration::ZERO
} else {
    std::time::Duration::from_millis(500)
};

/// A question whose Allow runs or trusts something on the user's word, as
/// the screen asks it — what an answer names, so that it counts for the
/// question it was given to, and no other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Question {
    /// Creating `.clew` in this folder (`App::pending_consent`).
    Project(PathBuf),
    /// The language-server command question with this number
    /// ([`CommandQueue`]).
    LspCommand(u64),
    /// The install or build question with this number ([`ConsentQueue`]).
    LspConsent(u64),
    /// Trusting the unknown host key with this fingerprint.
    TrustHost(String),
    /// Forgetting the changed host key clew recorded for this host.
    ForgetHostKey(String),
    /// Letting the agent turn `stream` run the tool call `key` asks for (an
    /// approval card in the Ask panel).
    Approval { stream: u64, key: ApprovalKey },
    /// Installing the plugin asked about under this number
    /// (`app::plugins::PendingInstall`).
    Plugin(u64),
}

/// The question within the user's reach, and since when: on top of every
/// other overlay, with no tour over it, in a window that has the focus. A
/// question that came up — or came out from under another modal, the tour,
/// another window — under the pointer counts [`Asking::delay`] from then;
/// and its answers, all of them in view, count it from where they were last
/// laid out ([`Asking::places`]): moved by the window or the panel resized,
/// they were not read where they are.
#[derive(Debug)]
pub struct Asking {
    pub question: Option<Question>,
    pub since: std::time::Instant,
    /// The question the pointer last moved over where nothing tells the
    /// window it moved (`App::arm_on_enter`), and when: the one wait that
    /// is drawn (`App::looks_ready`).
    pub armed: Option<(Question, std::time::Instant)>,
    /// Where the questions drawn lately have their answers laid out, and
    /// since when (`ui::placed`), the latest last.
    pub places: Vec<Placement>,
    /// The approval card last drawn for the first time, whose first report
    /// decided whether the Ask window opened large to fit it
    /// (`App::on_placed`).
    pub raised_for: Option<Question>,
    /// When the redraw `App::wake_after` asked for is due, and whether one
    /// is waiting.
    pub wake_due: Option<std::time::Instant>,
    pub wake_waiting: bool,
    /// The page of its answers the approval card `.0` shows, when turned
    /// from its first (`ui::panels::shown_answers`).
    pub answers_page: Option<(Question, usize)>,
    /// [`ANSWER_DELAY`]; tests set their own.
    pub delay: std::time::Duration,
}

/// Where a question's answers are laid out (see [`Asking::places`]).
#[derive(Debug, Clone)]
pub struct Placement {
    pub question: Question,
    /// `None`: drawn, but not all of them in view.
    pub place: Option<iced::Rectangle>,
    pub since: std::time::Instant,
}

/// Most placements kept: a few questions are drawn at a time.
pub const MAX_PLACEMENTS: usize = 16;

impl Default for Asking {
    fn default() -> Self {
        Asking {
            question: None,
            armed: None,
            places: Vec::new(),
            raised_for: None,
            wake_due: None,
            wake_waiting: false,
            answers_page: None,
            since: std::time::Instant::now(),
            delay: ANSWER_DELAY,
        }
    }
}

/// A pending language-server provisioning the user must approve.
#[derive(Clone, Debug)]
pub struct LspConsent {
    pub language: String,
    pub server_name: String,
    pub version: String,
    pub provision: LspProvision,
    pub dest_dir: PathBuf,
    /// The server's own program on this computer's `PATH` (an absolute
    /// directory of it), for a download or install asked here: what the
    /// reader may run instead of fetching Clew's copy. Asked to download
    /// rust-analyzer with one in hand, there was no saying so.
    pub on_path: Option<PathBuf>,
}

impl LspConsent {
    /// Whether `other` asks for the same thing: the same language, the same
    /// kind of provisioning and the same server (see [`ConsentQueue::offer`]).
    fn same_request(&self, other: &LspConsent) -> bool {
        self.language == other.language
            && self.server_name == other.server_name
            && std::mem::discriminant(&self.provision) == std::mem::discriminant(&other.provision)
    }

    /// One line describing what running the provisioning will do. What a
    /// remote host said is cut to a length a dialog can show.
    pub fn describe(&self) -> String {
        match &self.provision {
            LspProvision::Download(d) => d
                .url
                .rsplit('/')
                .next()
                .map(|f| tr!("Download {file}", file = f))
                .unwrap_or_else(|| tr!("Download a binary").into()),
            LspProvision::Install(i) => tr!(
                "{install} (requires {tool} on PATH)",
                install = i.describe,
                tool = i.tool
            ),
            LspProvision::Remote { describe, .. } => {
                // The host's server says a download as `download <url>`, in
                // English: said here as one is said for this computer — its
                // file, in the window's language — rather than half in one
                // language, the URL whole.
                let install = describe
                    .strip_prefix("download ")
                    .or_else(|| describe.strip_prefix("Download "))
                    .filter(|url| url.starts_with("https://") && !url.contains(char::is_whitespace))
                    .and_then(|url| url.rsplit('/').next())
                    .filter(|file| !file.is_empty())
                    .map(|file| tr!("Download {file}", file = file).to_string())
                    .unwrap_or_else(|| shown(describe).into_owned());
                tr!("{install} (on the remote host)", install = install)
            }
            LspProvision::DebugAdapter { install, .. } => install.describe(),
            // The question says it runs the project's own code; where is
            // the one thing left to say.
            LspProvision::Build { host, .. } => match host {
                Some(_) => tr!("On the remote host.").into(),
                None => String::new(),
            },
        }
    }
}

/// `text` cut to what a consent dialog shows of another host's words.
pub(crate) fn shown(text: &str) -> std::borrow::Cow<'_, str> {
    const MOST: usize = 400;
    match text.char_indices().nth(MOST) {
        None => std::borrow::Cow::Borrowed(text),
        Some((cut, _)) => std::borrow::Cow::Owned(format!("{}…", &text[..cut])),
    }
}

/// What the project's own `lsp.toml` asks clew to do for a language, awaiting
/// the user's approval: run a command, send `init_options` to the server, or
/// both. The project file is attacker-controlled when the repository is
/// untrusted, so whatever it names must be shown in full and confirmed before
/// it takes effect — approval is recorded against a fingerprint, so an edited
/// `lsp.toml` has to be confirmed again.
#[derive(Clone, Debug)]
pub struct PendingLspCommand {
    /// The project the command belongs to, captured when the modal was
    /// raised. Approval must record against THIS root — the current project
    /// may have changed while the modal sat open, and approving must never
    /// grant the old command to the new project.
    pub root: PathBuf,
    /// The host the command would run on (`None` = this machine), captured
    /// with `root` for the same reason: the approval key includes it.
    pub host: Option<String>,
    pub language: String,
    /// The program `lsp.toml` names, when it names one. `None` when the config
    /// sets only `init_options`: what runs is then clew's own store-installed
    /// server, already covered by the install consent, and the question put to
    /// the user is about the options alone.
    pub command: Option<PathBuf>,
    pub args: Vec<String>,
    pub server_name: String,
    pub version: String,
    pub fingerprint: String,
    /// The `init_options` this approval covers, pretty-printed for display.
    /// Always shown when present: they are inside the fingerprint either way,
    /// and several servers treat them as a place to name programs to run, so
    /// approving them unseen would be approving the payload blind.
    pub init_options: Option<String>,
}

impl PendingLspCommand {
    /// The exact command line that would run, for the confirmation dialog, or
    /// `None` when the config names no command.
    pub fn command_line(&self) -> Option<String> {
        let mut out = self.command.as_ref()?.to_string_lossy().into_owned();
        for a in &self.args {
            out.push(' ');
            out.push_str(a);
        }
        Some(out)
    }
}

/// Why a `ReadFile` was requested, so its `FileContent` reply is applied right.
#[derive(Debug)]
pub enum ReadKind {
    /// Opening the file: jump to `target` (1-based) in `pane`.
    Open { pane: usize, target: Option<usize> },
    /// Live refresh after an on-disk change: reload every pane showing the file
    /// in place, preserving scroll / caret / folds.
    ///
    /// Carries the `rel` so a newer refresh can retire the older ones for the
    /// same file. The server answers reads off its request loop, so two
    /// refreshes for one file complete in either order, and an untagged older
    /// reply rolled the pane — and the content hash the change detector
    /// compares against — back to the previous bytes.
    Refresh { rel: String },
    /// A refresh a newer one of the same file retired while in flight
    /// (`App::request_file_refresh`): its answer, content or refusal, is
    /// nobody's, and is dropped quietly as it lands. Kept rather than
    /// forgotten, so that a refusal is known for one: forgotten, it reached
    /// the status line as an error about nothing the reader asked for.
    Retired,
}

/// One rendered entry on a doc page: a symbol with its signature and its doc
/// comment parsed to markdown items (which the markdown widget borrows).
#[derive(Debug, Clone)]
pub struct DocEntryView {
    pub name: String,
    pub kind: String,
    pub signature: String,
    pub line: usize,
    /// Nesting depth for indenting members under their type (0 = the top item).
    pub depth: usize,
    pub doc_items: Vec<iced::widget::markdown::Item>,
    /// The doc comment with its mathematics typeset — `$…$`, as Mathlib's
    /// doc comments write it: drawn in `doc_items`' place. Empty for a
    /// comment with none, and until it is prepared.
    pub doc_rich: std::rc::Rc<Vec<PreparedSeg>>,
    /// The comment's own text, while its mathematics waits to be prepared
    /// ([`crate::App::sync_doc_math`]).
    pub doc_math: Option<String>,
}

/// The doc page shown in the main pane: the selected item followed by its
/// public members (like a rustdoc type page), all in one file.
#[derive(Debug, Clone)]
pub struct DocPage {
    pub rel: String,
    pub entries: Vec<DocEntryView>,
}

/// The Connect modal's editable form + where it is in the flow. One modal walks
/// from picking a host, to waiting on the transport, to browsing the remote's
/// folders for the one to open.
pub struct ConnectUi {
    // New-connection form fields (strings so the text inputs bind directly;
    // `port` is parsed on submit).
    pub name: String,
    pub host: String,
    pub user: String,
    pub port: String,
    pub identity: String,
    /// Per-host opt-in: let this host's clew-server hold the AI API keys and
    /// run AI calls. Off by default; see `App::remote_ai_opt_in`.
    pub send_ai_keys: bool,
    pub stage: ConnectStage,
    /// The fields what the form says is wrong is about, marked until each
    /// is edited.
    pub marked: Vec<ConnectField>,
}

impl Default for ConnectUi {
    fn default() -> Self {
        ConnectUi {
            name: String::new(),
            host: String::new(),
            user: String::new(),
            port: "22".to_string(),
            identity: String::new(),
            send_ai_keys: false,
            stage: ConnectStage::Picking,
            marked: Vec::new(),
        }
    }
}

/// Which field of the new-connection form an edit targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectField {
    Name,
    Host,
    User,
    Port,
    Identity,
}

/// Where the Connect modal is in its flow.
pub enum ConnectStage {
    /// Choosing a saved host or filling in a new one.
    Picking,
    /// The SSH transport is coming up (bootstrapping the remote server).
    Connecting { label: String },
    /// Connected: browse the remote filesystem to pick a folder to open.
    Browsing(RemoteBrowser),
    /// The connection failed; show why, with the form still available.
    Error(String),
    /// `target` presented a host key clew does not know: show its fingerprint
    /// with Trust / Cancel. `reason` is the refusal, shown again on Cancel.
    TrustHost {
        target: connect::ConnTarget,
        reason: String,
        key: connect::ScannedHostKey,
    },
    /// `target` presented a CHANGED key, and the key on record is one trusted
    /// in clew (under `forget_host` in clew's own known_hosts): show the
    /// refusal with Forget / Cancel. Forgetting only clears the old key — the
    /// reconnect then shows the new one as unknown, to be checked and trusted.
    HostKeyChanged {
        target: connect::ConnTarget,
        reason: String,
        forget_host: String,
    },
}

/// The remote folder picker's state: the directory in view and its children.
pub struct RemoteBrowser {
    /// Absolute path of the directory being shown (as the server resolved it).
    pub cwd: String,
    /// Parent directory for the "up" control, `None` at the filesystem root.
    pub parent: Option<String>,
    pub entries: Vec<clew_protocol::DirEntry>,
    /// Entries of `cwd` left out of `entries` past the server's listing cap
    /// (0 = the listing is complete), so the view can say it is partial.
    pub omitted: usize,
    /// True while a `ListDir` is in flight, so the view can show it is loading.
    pub loading: bool,
}

#[cfg(test)]
mod tests {
    use super::Questions;

    /// A file is gone only while its project is there: one under a root
    /// out of reach for now — a drive unplugged, a share offline — is not
    /// called deleted, nor left out of the trail; nor is one still there.
    #[test]
    fn a_file_is_gone_only_while_its_project_is_there() {
        let dir = clew_core::testutil::TempDir::new("gone-root");
        let root = dir.path().join("project");
        std::fs::create_dir_all(&root).unwrap();
        let kept = root.join("kept.rs");
        std::fs::write(&kept, "fn main() {}\n").unwrap();
        let deleted = root.join("deleted.rs");
        assert!(!super::gone(&root, &kept), "still there");
        assert!(super::gone(&root, &deleted), "deleted");
        let away = dir.path().join("unplugged");
        assert!(
            !super::gone(&away, &away.join("deleted.rs")),
            "its whole drive away"
        );
    }

    /// Each question asked is answered by its own number only: a question
    /// replaced in place is a new one, and an answer to one no longer on
    /// screen answers nothing.
    #[test]
    fn an_answer_counts_for_the_question_it_names() {
        let mut questions = Questions::default();
        let _ = questions.ask("a", |_, _| false);
        let _ = questions.ask("b", |_, _| false);
        let a = questions.asked().unwrap();
        // "a" asked again, about something else: under a new number, the
        // one replaced given back for its asker to be told.
        assert_eq!(questions.ask("a2", |q, _| q.starts_with('a')), Some("a"));
        let a2 = questions.asked().unwrap();
        assert_ne!(a, a2);
        assert_eq!(questions.answer(a), None, "an answer to the replaced one");
        assert_eq!(questions.front(), Some(&"a2"));
        assert_eq!(questions.answer(a2), Some("a2"));
        let b = questions.asked().unwrap();
        assert_eq!(questions.answer(a2), None, "answered twice");
        assert_eq!(questions.answer(b), Some("b"));
        assert!(questions.is_empty() && questions.asked().is_none());
    }

    /// A question whose subject changed while it waited is asked again in
    /// its new form, under a new number, where it stood: an answer given to
    /// what it said before answers nothing. One that did not change keeps
    /// its number.
    #[test]
    fn a_question_renewed_is_asked_again() {
        let mut questions = Questions::default();
        let _ = questions.ask("update a", |_, _| false);
        let _ = questions.ask("install b", |_, _| false);
        let first = questions.asked().unwrap();
        questions.renew(|q| (*q == "install b").then_some("update b"));
        assert_eq!(questions.asked(), Some(first), "unchanged, same number");
        assert_eq!(
            questions.iter().copied().collect::<Vec<_>>(),
            ["update a", "update b"],
            "in its place"
        );
        questions.renew(|q| (*q == "update a").then_some("install a"));
        let renewed = questions.asked().unwrap();
        assert_ne!(renewed, first);
        assert_eq!(questions.answer(first), None, "answered as it was");
        assert_eq!(questions.answer(renewed), Some("install a"));
        assert_eq!(questions.front(), Some(&"update b"));
    }
}
