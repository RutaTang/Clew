//! The Message enum — every event the update loop handles — nested by
//! feature: each variant of [`Message`] wraps one feature's sub-enum
//! ([`AskMsg`], [`DebugMsg`], …), which `App::update` hands to that feature's
//! `update_<feature>` in its own module. Every async result carries a
//! [`Stamp`], checked once in `dispatch` (see [`Message::origin`]).

use crate::app::prelude::*;
use crate::*;

#[derive(Debug, Clone)]
pub enum Message {
    /// The clew-server transport: its lifecycle and what it delivers. Handled in `app::server`
    /// (`App::update_server`).
    Server(ServerMsg),
    /// The Connect modal: the host form, saved hosts, the remote folder browser. Handled in
    /// `app::connect` (`App::update_connect`).
    Connect(ConnectMsg),
    /// Opening a project: the folder picker, consent, scanning, its persisted state. Handled in
    /// `app::project` (`App::update_project`).
    Project(ProjectMsg),
    /// Keeping the index current: watcher batches, the symbol and structure indexes. Handled in
    /// `app::watch` (`App::update_watch`).
    Watch(WatchMsg),
    /// The code panes: opening files, highlighting, selection, scrolling, folding, find, the
    /// diff and the keyboard. Handled in `app::editor` (`App::update_editor`).
    Editor(EditorMsg),
    /// The Cmd-hover peek and the right-click context menu. Handled in `app::hover`
    /// (`App::update_hover`).
    Hover(HoverMsg),
    /// Getting around: search, the finder, go-to-definition and references. Handled in
    /// `app::navigation` (`App::update_nav`).
    Nav(NavMsg),
    /// The reading session: bookmarks, notes, the trail, the reading target. Handled in
    /// `app::reading` (`App::update_reading`).
    Reading(ReadingMsg),
    /// The Calls tab's call hierarchy. Handled in `app::calls` (`App::update_calls`).
    Calls(CallsMsg),
    /// The History view: the project's commits. Handled in `app::history`
    /// (`App::update_history`).
    History(HistoryMsg),
    /// The FLOW tab's value trace. Handled in `app::flow` (`App::update_flow`).
    Flow(FlowMsg),
    /// The project graphs and their overlays: imports and the call graph. Handled in
    /// `app::graph` (`App::update_graph`).
    Graph(GraphMsg),
    /// Explanations: the explain pass and the explanation overlay. Handled in `app::explain`
    /// (`App::update_explain`).
    Explain(ExplainMsg),
    /// Rich content: rendered math and diagrams, and links clicked in it. Handled in
    /// `app::content` (`App::update_content`).
    Content(ContentMsg),
    /// The overview and stats homes. Handled in `app::overview` (`App::update_overview`).
    Overview(OverviewMsg),
    /// Walkthroughs: generating, saving and reading tours. Handled in `app::walkthrough`
    /// (`App::update_walk`).
    Walk(WalkMsg),
    /// Semantic search and its embedding index. Handled in `app::semantic`
    /// (`App::update_semantic`).
    Semantic(SemanticMsg),
    /// The Ask panel: questions, answers streaming in, pinned selections. Handled in `app::ask`
    /// (`App::update_ask`).
    Ask(AskMsg),
    /// The settings' MCP servers and ACP agents. Handled in `app::integrations`
    /// (`App::update_integrations`).
    Integrations(IntegrationsMsg),
    /// The settings' languages of the open project: what its servers are
    /// given, and the Python interpreter the user picks. Handled in
    /// `app::languages` (`App::update_languages`).
    Languages(LanguagesMsg),
    /// Git history in the reader: time travel and "Why is this here?". Handled in
    /// `app::timetravel` (`App::update_time_travel`).
    TimeTravel(TimeTravelMsg),
    /// The debugger: sessions, adapter events, breakpoints and watches. Handled in `app::debug`
    /// (`App::update_debug`).
    Debug(DebugMsg),
    /// Language servers: starting and provisioning them, inlay hints, the Language Servers
    /// panel. Handled in `app::lsp` (`App::update_lsp`).
    Lsp(LspMsg),
    /// The DOCS tab. Handled in `app::docs` (`App::update_docs`).
    Docs(DocsMsg),
    /// The Glossary page. Handled in `app::glossary` (`App::update_glossary`).
    Glossary(GlossaryMsg),
    /// The settings modal and the appearance. Handled in `app::settings`
    /// (`App::update_settings`).
    Settings(SettingsMsg),
    /// Auto-update: checking, downloading and installing a release. Handled in `app::updater`
    /// (`App::update_updater`).
    Updater(UpdaterMsg),
    /// What the AI key spends: the Usage page, its ledger and balance.
    /// Handled in `app::usage` (`App::update_usage`).
    Usage(UsageMsg),
    /// The window and its chrome: controls, layout, panels, menus, the shortcuts modal. Handled
    /// in `app::runtime` (`App::update_window`).
    Window(WindowMsg),
    /// The guided tour. Handled in `app::tutorial` (`App::update_tutorial`).
    Tutorial(TutorialMsg),
    /// Talking to the window: listening, the words heard, the speech
    /// models. Handled in `app::voice` (`App::update_voice`).
    Voice(crate::VoiceMsg),
    /// Fake run and fake debug: the inputs sheet, the run the model works
    /// out, the trace stepped through. Handled in `app::fakerun`
    /// (`App::update_fake`).
    Fake(FakeMsg),
    /// Step Through Proof (Lean): a tactic proof walked one tactic at a
    /// time. Handled in `app::proof` (`App::update_proof`).
    Proof(ProofMsg),
    /// The weak spots page. Handled in `app::weakspots`
    /// (`App::update_weak`).
    Weak(WeakMsg),
    /// The architecture page. Handled in `app::archpage`
    /// (`App::update_arch`).
    Arch(ArchMsg),
    /// The roadmap page. Handled in `app::roadpage`
    /// (`App::update_road`).
    Road(RoadMsg),
    /// The bottom panel's terminals. Handled in `app::terminal`
    /// (`App::update_terminal`).
    Terminal(TerminalMsg),
    /// Plugins: running their commands, the pages they show, installing
    /// them, their tools in agent turns. Handled in `app::plugins`
    /// (`App::update_plugins`).
    Plugin(crate::app::plugins::PluginMsg),
    /// The drop-down open in the window. Handled in `app::pickers`
    /// (`App::update_picker`).
    Picker(crate::app::pickers::PickerMsg),
    /// The refresh tick, while something is changing (see
    /// `App::window_subscription`): language servers starting or indexing,
    /// the server panel, an auto-refresh waiting out its cooldown.
    Tick,
    /// A no-op sink for fire-and-forget async debug commands.
    Noop,
    /// Whether the window draws a widget's own overlay now — a picker's
    /// menu, a tooltip (`ui::placed::watch_overlays`).
    OverlayOpen(bool),
    /// The pointer moved over a question, where nothing tells the window it
    /// moved (`App::arm_on_enter`).
    Armed(crate::app::model::Question),
    /// The redraw `App::wake_after` asked for.
    QuestionWake,
    /// Where a question's answers are laid out now (`ui::placed`): `None`
    /// when not all of them are in view.
    Placed {
        question: crate::app::model::Question,
        place: Option<iced::Rectangle>,
    },
}

/// The clew-server transport: its lifecycle and what it delivers.
#[derive(Debug, Clone)]
pub enum ServerMsg {
    /// The clew-server started and handed us its request channel. `conn` is
    /// the transport instance (`conn_gen`) this came from: a late message
    /// from a dead or replaced transport (its subscription dropped, but its
    /// channel already held messages) must be recognized and ignored, or an
    /// A→B host switch could install A's channel — or A's events — under B.
    Connected { conn: u64, tx: server::RequestTx },
    /// The clew-server could not be started or reached — or automatic
    /// reconnecting gave up — so fall back to local work. `reason` names what
    /// went wrong (an unknown or changed host key, refused credentials, a
    /// failed deploy, …) for the Connect modal and the status bar.
    Unavailable { conn: u64, reason: String },
    /// The host refused as unknown presented `key`, which the transport
    /// scanned and fingerprinted. Handled like `ServerMsg::Unavailable`, and the
    /// Connect modal then offers to trust exactly that key (see
    /// `ConnectStage::TrustHost`).
    HostKeyUnknown {
        conn: u64,
        reason: String,
        key: connect::ScannedHostKey,
    },
    /// The host presented a different key than the one on record, and the
    /// key on record is one trusted in clew (it is in clew's own
    /// known_hosts, under `forget_host`). Handled like `ServerMsg::Unavailable`,
    /// and the Connect modal then offers to forget that key and connect
    /// again — whose new key is then shown to be checked before it is
    /// trusted (see `ConnectStage::HostKeyChanged`).
    HostKeyChanged {
        conn: u64,
        reason: String,
        forget_host: String,
    },
    /// A proxied process (spawned from a background stream, e.g. the debug
    /// adapter) registers where its `ProcessOutput` should be routed.
    RegisterProcFeed {
        stamp: Stamp,
        proc: u64,
        feed: ProcFeed,
    },
    /// An event (reply or notification) from the clew-server.
    Event {
        conn: u64,
        msg: clew_protocol::ServerMessage,
    },
    /// The backoff after the server refused correlated request `id` (a
    /// Search, a `BuildDocs`) as not ready yet — its scan window — ran out:
    /// send `request` again as retry number `attempt`, if this window is
    /// still waiting on `id` (see `App::send_retrying`). Transport-stamped:
    /// a retry must not reach another project or another server.
    ResendNotReady {
        stamp: Stamp,
        id: u64,
        request: Box<clew_protocol::Request>,
        attempt: u32,
    },
    /// The server transport died mid-session (process exit, SSH drop). All
    /// in-flight server work is void; bumping `conn_gen` restarts the
    /// subscription, which is the reconnect.
    Disconnected {
        conn: u64,
        /// Why, when the transport knows more than "it closed": a frame that
        /// did not decode — every reply decodes WITH its frame, typed payloads
        /// included, so a malformed one ends the stream right there — or a
        /// server that never answered.
        reason: Option<String>,
    },
}

/// The Connect modal: the host form, saved hosts, the remote folder browser.
#[derive(Debug, Clone)]
pub enum ConnectMsg {
    /// Open the Connect modal (from the empty state, menu, or status bar).
    Open,
    /// Close the Connect modal without changing the connection.
    Close,
    /// Edit a field of the new-connection form.
    Field(ConnectField, String),
    /// Pick a private-key file for the form via the native file dialog.
    PickIdentity,
    IdentityPicked(Option<PathBuf>),
    /// Tick / untick the form's "send my AI API keys to this host" opt-in. It
    /// only records the intent for the host being CONFIGURED in the form; it
    /// never changes what the live connection holds (see
    /// [`ConnectMsg::RevokeAiKeys`] for that).
    ToggleAiKeys(bool),
    /// Withdraw the AI API keys from the host this window is connected to right
    /// now: the server is told to forget them, and the saved host's opt-in is
    /// turned off so the next connect does not re-grant them.
    RevokeAiKeys,
    /// Connect to the host currently in the form (saving it for next time).
    Submit,
    /// Trust the unknown host key the Connect modal shows — named by its
    /// fingerprint, so a click can only ever record the key it was drawn
    /// for — then connect again.
    TrustHost {
        fingerprint: String,
    },
    /// Decline the host-key question on offer (trust an unknown key, forget
    /// a changed one): back to the form, with the reason.
    TrustCancel,
    /// Forget the changed host key clew recorded under `host` in its own
    /// known_hosts (`connect::forget_host_key`), then connect again, so the
    /// new key is shown to be checked before it is trusted. Named by the host
    /// field the prompt was drawn for, so a click can only ever forget the
    /// key it showed the refusal of.
    ForgetHostKey {
        host: String,
    },
    /// Connect to the saved host with this identity (`user@host` + port —
    /// the key the store de-duplicates on). An identity, not an index: the
    /// list is re-merged from disk whenever any window saves, so a row's
    /// index can name another host by the time its click lands.
    ToSaved {
        user_host: String,
        port: u16,
    },
    /// Forget the saved host with this identity (see `ConnectMsg::ToSaved`).
    RemoveSaved {
        user_host: String,
        port: u16,
    },
    /// Switch back to reading local code (tears down the SSH transport).
    Disconnect,
    /// In the remote folder picker: list a directory (a child, or the parent
    /// the view resolved for "up").
    BrowseTo(String),
    /// Open the directory currently in view as the project.
    OpenHere,
}

/// Opening a project: the folder picker, consent, scanning, its persisted state.
#[derive(Debug, Clone)]
pub enum ProjectMsg {
    OpenFolderPressed,
    /// A folder picked to open — in the dialog, from the folders opened
    /// before — or none. Which window opens it is the shell's to say
    /// (`Clew::place_folder`): this one when it has no folder open.
    FolderPicked(Option<PathBuf>),
    /// Open this folder in the place of the one open here: the folder that
    /// should have been opened (a Lake project's root, above the one that
    /// was). In this window, whatever is open in it.
    OpenInstead(PathBuf),
    /// Allow creating `.clew` in the folder the consent modal names (see
    /// `crate::app::model::Question`).
    ConsentAllowed(PathBuf),
    /// The first open's Not now: the project opens, and nothing on the
    /// setup sheet is done — each server asks as ever when it is needed.
    OpenWithoutSetup(PathBuf),
    ConsentDenied(PathBuf),
    /// Show the setup sheet over the open project: what to set up, or
    /// Explain All asking first.
    SetupShow(crate::app::setup::SetupMode),
    /// The look at the project the sheet is for is in: the look begun for
    /// the sheet asked for last (`seq`) — one begun for a sheet since put
    /// away is not this sheet's, and filled it, and put it on screen, with
    /// what was counted before.
    SetupCounted {
        seq: u64,
        root: PathBuf,
        census: crate::app::setup::Census,
    },
    /// A sheet has waited for its look as long as it does
    /// ([`crate::app::setup::SHEET_HOLD`]): on screen without it, if it is
    /// still the one asked for last (its number).
    SetupReveal(u64),
    /// The sheet's language-servers tick.
    SetupServers(bool),
    /// The sheet's explain tick.
    SetupExplain(bool),
    /// The sheet's language for the explanations, by its English name.
    SetupLanguage(String),
    /// The sheet's Apply (or Explain).
    SetupApply,
    /// The folders opened here before, read as the window opened (see
    /// `crate::app::recent`).
    RecentRead(Vec<PathBuf>),
    /// Close the folder open, back to the welcome screen and its recent
    /// folders.
    CloseFolder,
    /// Take a folder off the recent folders (the welcome screen's ×): a
    /// stale one stayed for good.
    ForgetRecent(PathBuf),
    /// The working tree's changes read, for the Files view's marks (see
    /// `App::sync_git_status`).
    GitStatusRead {
        stamp: Stamp,
        result: Result<Vec<(String, char)>, String>,
    },
    /// What HEAD is, read for the status bar (see `App::sync_head`).
    HeadRead {
        stamp: Stamp,
        result: Result<Option<clew_protocol::HeadName>, String>,
    },
    /// A look at what the open project's language servers still take to
    /// set up is in (see `App::look_for_missing_setup`); `seq` says which.
    MissingSetupFound {
        stamp: Stamp,
        seq: u64,
        servers: Vec<crate::app::setup::SetupServer>,
    },
    /// The status bar's Set up: every language server that still takes
    /// something, set up in one click.
    SetUpMissing,
    /// Put the sheet away (not a first open's: that is answered).
    SetupClose,
    /// The client-side (fallback) scan finished. Its stamp is transport-bound
    /// (the transport and the project instance it was started under): the
    /// root alone cannot tell a local scan of `/p` from a
    /// remote project that happens to live at `/p`, so a scan that outlived a
    /// transport switch must not install itself as the new host's project.
    ScanDone {
        stamp: Stamp,
        result: ScanResult,
        /// What the walk skipped or added (see `fs_scan::ScanReport`), for
        /// the status line and the tree's marks.
        report: fs_scan::ScanReport,
    },
    /// The project's persisted state finished loading off the UI thread:
    /// reading history, bookmarks, notes, `lsp.toml`, the reading target, the
    /// walkthrough library, and the derived caches (explanations, overview,
    /// stats, semantic index). Applied only to the project instance it was
    /// read for (its stamp).
    StateLoaded {
        stamp: Stamp,
        state: Handoff<LoadedProjectState>,
    },
    /// A structural change (file created/deleted/renamed) rebuilt the tree; swap
    /// it in without the full project-open reset. Stamped with the project
    /// instance the rescan was started under.
    TreeUpdated {
        stamp: Stamp,
        /// Which of the session's rescans it is (`ProjectSession::tree_rescans`).
        seq: u64,
        result: ScanResult,
        /// What the rescan skipped or added (see `ScanDone::report`).
        report: fs_scan::ScanReport,
    },
    ToggleDir(String),
    /// What folders of the project leave out, read for the Files view
    /// (`App::sync_left_out`): each folder asked of, and `None` for one
    /// that could not be.
    LeftOutRead {
        stamp: Stamp,
        listings: Vec<(String, Option<clew_core::fs_scan::LeftOut>)>,
    },
    /// A folder picked from what the Files view's search found: shown in
    /// the tree (`App::on_folder_found`).
    FolderFound(String),
    /// A tree row was right-clicked: the file or folder (`dir`) it is.
    TreeMenuFor {
        rel: String,
        dir: bool,
    },
    /// Where, in the window: the tree's menu opens there.
    TreeMenuAt {
        x: f32,
        y: f32,
    },
    TreeMenuClosed,
    TreeMenuAct(crate::app::state::TreeAct),
}

/// Keeping the index current: watcher batches, the symbol and structure indexes.
#[derive(Debug, Clone)]
pub enum WatchMsg {
    SymbolIndexDone {
        stamp: Stamp,
        indexed: index::Indexed,
    },
    /// The project-wide Rust structure index finished building for the
    /// project instance its stamp names (checked like `SymbolIndexDone`).
    StructureBuilt {
        stamp: Stamp,
        /// The registry revision the build's files were read at. The index is
        /// rebuilt as Rust files change, so two builds of the same project can
        /// be in flight, and the one that arrives last is not the one that read
        /// the newest bytes — nothing else in the payload can tell them apart,
        /// and applying the older one pins the hover peek to the pre-edit
        /// relations until the next edit happens to trigger another build.
        rev: u64,
        index: structure::StructureIndex,
    },
    /// Off-thread re-hash classified content-tracked paths (modified / deleted),
    /// and an existence probe of the other changed paths reported whether any is
    /// a create/delete of a (non-source) tree entry that needs a rescan.
    FilesRehashed {
        stamp: Stamp,
        events: Vec<watch::FileEvent>,
        /// The registry version each path was hashed AGAINST when this batch
        /// went out (`0` for a path we did not track yet). Two batches can be
        /// in flight over the same file and they do not complete in read
        /// order — a big batch reads a file early and lands late. Applying
        /// blindly would roll the registry and symbol index back to the older
        /// read, so a batch is only applied to a file whose recorded version
        /// still is the one it was computed from (a compare-and-swap).
        baselines: HashMap<PathBuf, crate::incremental::Version>,
        fs_structural: bool,
        /// Dropped once the chunk is applied: the rehash reads its next chunk
        /// only then (see `watch::rehash_stream`).
        ack: watch::ChunkAck,
    },
    /// The second half of applying a watcher batch: the source files it
    /// modified were parsed (symbols, raw imports) on the blocking pool.
    /// Applied per file only while the registry still records the exact bytes
    /// that were parsed (`IndexedFile::hash`), and only in the project
    /// instance the batch belonged to — so the UI thread never parses, and a
    /// parse that a newer edit overtook cannot roll the index back.
    FilesIndexed {
        stamp: Stamp,
        files: Vec<IndexedFile>,
    },
}

/// The code panes: opening files, highlighting, selection, scrolling, folding, find, the diff and the keyboard.
#[derive(Debug, Clone)]
pub enum EditorMsg {
    OpenRel {
        rel: String,
        line: Option<usize>,
    },
    OpenAbs {
        abs: PathBuf,
        line: Option<usize>,
        push: bool,
    },
    /// Open a search result, line `line` (1-based) of `abs`: at `at` (a
    /// language server's place on the line) where it has one, else on what
    /// the search matched in it.
    OpenHit {
        abs: PathBuf,
        line: usize,
        at: Option<(usize, crate::viewer::PositionEncoding)>,
    },
    FileLoaded {
        stamp: Stamp,
        /// The load token minted at request time; applied only while the pane
        /// still expects this exact load (see `ProjectLink::pane_pending`).
        req: u64,
        pane: usize,
        abs: PathBuf,
        target: Option<usize>,
        result: Result<crate::app::media::Loaded, String>,
    },
    /// A picture file's pixels, decoded off the window's thread (`None`
    /// for a file that is no picture after all): for the panes whose media
    /// came of read `id`.
    PictureDecoded {
        id: u64,
        picture: Option<crate::editor::media::Picture>,
    },
    /// A PDF's pages, measured (`None` for one that cannot be drawn).
    PdfOpened {
        id: u64,
        bytes: Arc<Vec<u8>>,
        pages: Option<Vec<crate::editor::pdf::PageSize>>,
    },
    /// Page `page` of a PDF, drawn `pixels` wide (`None`: it could not be).
    PdfPageDrawn {
        id: u64,
        page: usize,
        pixels: u32,
        drawn: Option<iced::widget::image::Handle>,
    },
    /// What the reader does in `pane`, showing a data file.
    Data(usize, crate::app::data::DataMsg),
    /// JSON too long to be read on the window's thread, read: `None` where
    /// it is no JSON after all.
    DataRead {
        id: u64,
        data: Option<Box<crate::editor::data::Data>>,
    },
    /// What `source`, the text of `abs`, holds, read away from the window:
    /// `None` where it is only text.
    TextRead {
        abs: PathBuf,
        source: Arc<String>,
        data: Option<Box<crate::editor::data::Data>>,
    },
    /// The room `pane` gives a file that is no text, as it is shown and
    /// whenever it changes: a PDF's pages are laid out and drawn for it.
    MediaRoom {
        pane: usize,
        room: iced::Size,
    },
    /// A document's source and the PDF made of it, each where the other is.
    Sync(SyncMsg),
    /// What a place of the one is in the other, looked up.
    LookedUp {
        stamp: Stamp,
        answer: Box<LookedUp>,
    },
    /// A press on the picture in this pane: its own size, or fitted again.
    PictureZoom(usize),
    /// Show this file in the system's file manager: a way on from a file
    /// with no preview.
    RevealFile(PathBuf),
    /// Open this file in the application the system keeps for its kind —
    /// never one whose opening would run it
    /// (`content::opens_in_its_app`).
    OpenInApp(PathBuf),
    /// An open a time-travel start held back, whose load failed meanwhile,
    /// carried out now (`App::carry_out_superseded`): `said` is what that
    /// failure says on the status line, as a load's own answer, after what
    /// came with carrying it out.
    HeldOpenFailed {
        stamp: Stamp,
        said: String,
    },
    Highlighted {
        stamp: Stamp,
        abs: PathBuf,
        /// Hash of the source these were computed from. Two highlight passes
        /// for one file can be in flight at once and finish in either order,
        /// so the result has to name the bytes it describes — matching on the
        /// path (and the line COUNT) let a stale pass repaint the view while
        /// the pane's own source was already newer.
        src_hash: crate::incremental::Version,
        lines: Vec<HlLine>,
        symbols: Vec<Symbol>,
        /// Signature line (1-based) -> doc comment, extracted alongside symbols.
        docs: HashMap<usize, String>,
        /// 0-based lines gated off by an inactive `#[cfg]` (dimmed).
        inactive: HashSet<usize>,
        /// The reading target `inactive` was evaluated against. Unlike the
        /// rest of the bundle it does not follow from the bytes, so the hash
        /// cannot vouch for it: the user may have picked another target while
        /// this pass ran, and the same source then has a different answer.
        target: Arc<inactive::Target>,
        /// The build facts `inactive` was evaluated against, for the same
        /// reason (`ProjectSession::build_facts`).
        facts: Arc<clew_protocol::BuildFacts>,
    },
    /// Per-line git blame + change status finished loading for `abs`.
    GitInfoLoaded {
        stamp: Stamp,
        abs: PathBuf,
        /// The request stamp minted when this pass started (same id space as
        /// server `GitInfo` requests). Only the newest request for the file
        /// may paint its gutter: two passes for one file finish in either
        /// order, and the older one landing last described bytes the pane no
        /// longer shows.
        req: u64,
        /// `Ok(None)`: nothing to show (untracked, not a repository). `Err`:
        /// git could not answer, with the reason.
        info: Result<Option<Arc<git::GitInfo>>, String>,
    },
    Scrolled(usize, scrollable::Viewport),
    /// The code view of `pane` is shown, or took a new height: measured by
    /// itself, as the scroll reports it only while the code overflows —
    /// grown until the code fit, the view was never told so, and kept a
    /// scroll that left it empty under the last lines.
    ViewMeasured {
        pane: usize,
        height: f32,
    },
    PaneFocused(usize),
    /// The keys to what `0` shows — its code, its page — as a click in it
    /// gives them: the code of jump mode's it has as a whole
    /// (`ui::jump::panel`).
    PaneKeys(usize),
    ToggleSplit,
    /// Close this pane of a split (its ×): the other is kept, whichever
    /// was being read.
    ClosePane(usize),
    SelectStart {
        pane: usize,
        line: usize,
        col: usize,
    },
    SelectDrag {
        pane: usize,
        line: usize,
        col: usize,
    },
    /// A selection dragged past the edge of `pane`'s code, the pointer
    /// still held there: the view goes on after it, by `by` pixels.
    DragScrolled {
        pane: usize,
        by: iced::Vector,
    },
    SelectEnd,
    /// All of the file in view selected.
    SelectAll,
    CopySelection,
    /// Toggle the fold headed by `line` in `pane` (gutter arrow click).
    FoldToggle {
        pane: usize,
        line: usize,
    },
    /// Scroll `pane` to a fraction `[0,1]` of the file (minimap click/drag).
    MinimapScrolled {
        pane: usize,
        fraction: f32,
    },
    /// The reader scrolled `pane` — its code, or the rendered markdown,
    /// notebook or diff shown in its place — with the wheel, the trackpad or
    /// the scrollbar (`ui::reader_scroll`), once per input event that moved
    /// it. Sent only while a walkthrough step waits to settle in the pane's
    /// file (`ui::reader_scroll_report`), the one thing it tells. `Scrolled`
    /// reports every change of the viewport, the app's own scrolls included;
    /// this is only ever the reader's (see `App::reader_moved_caret`).
    ReaderScrolled(usize),
    /// Toggle the diff-vs-HEAD view for the active file. Pressed while a diff
    /// is still loading, it cancels that load.
    ToggleDiff,
    /// The diff for `abs` finished computing. `req` is the load it answers
    /// (`ProjectSession::diff_pending`): a load the user cancelled, or one superseded by
    /// a newer toggle, is dropped. `Ok(None)` = git does not track the file;
    /// `Ok(Some(lines))` = its diff against HEAD, empty when it is unchanged;
    /// `Err` = git could not be asked, which is not the same answer and is
    /// reported as an error.
    DiffLoaded {
        stamp: Stamp,
        req: u64,
        abs: PathBuf,
        rel: String,
        result: Result<Option<Vec<git::DiffLine>>, String>,
    },
    OutlineJump(usize),
    FontSizeDelta(f32),
    FontSizeReset,
    KeyPressed(keyboard::Key, keyboard::Modifiers),
    /// Run a keymap command action the way its chord does — through
    /// `App::run_command_action`, the ONE table of what an action does, which
    /// can look at the app's state first (Explain All cancels a running
    /// pass). The menu bar sends this for a click on an action's item and for
    /// a chord AppKit matched as that item's key equivalent, so a click, a
    /// menu-owned chord and a chord the key handler sees can never disagree.
    RunAction(keymap::Action),
    ModifiersChanged(keyboard::Modifiers),
    FindOpened,
    FindQueryChanged(String),
    /// The find bar's Match case, Whole word or Regular expression.
    FindToggle(crate::SearchOpt),
    FindStep(i32),
    /// Enter in the find bar's field: the next match — or, the bar opened
    /// with `/`, the keys back to the code on the match found.
    FindSubmitted,
    FindClosed,
    /// Toggle "skim" for the active file: fold function/method bodies to
    /// signatures + summaries, or expand them again.
    SkimFile,
    /// Scroll the active pane by whole screens — down when positive — its
    /// caret going as far ("Scroll Down", said or picked in the palette).
    ScrollPages(i32),
    /// Scroll the active pane by lines, as [`EditorMsg::ScrollPages`] does
    /// by screens ("scroll down 10 lines").
    ScrollLines(i32),
    /// Move the active pane's caret (the top or the end of the file).
    MoveCaret(crate::viewer::Motion),
    /// Close (`true`) or open every fold of the active pane (`zM`, `zR`).
    FoldAll(bool),
    /// Open or close the fold the caret is in (`za`).
    FoldHere,
    /// Go to `line` (1-based) of the active pane's file ("go to line 30").
    GotoLineNumber(usize),
    /// Toggle a notebook cell's outputs between collapsed and expanded.
    NbToggleOutputs {
        pane: usize,
        cell: usize,
    },
    /// Expand (or collapse) every cell's outputs in a notebook at once.
    NbExpandAll {
        pane: usize,
        expand: bool,
    },
    /// Turn a file from its page to its source, or back: a markdown file, a
    /// LaTeX or a Typst one; a notebook from its cells to its script.
    ToggleMarkdownSource(usize),
    /// The page of `abs`, made of `of` (`app::pages`).
    PageMade {
        abs: PathBuf,
        of: crate::viewer::PageOf,
        page: crate::app::pages::MadePage,
    },
    /// `pane`'s page, or its notebook, is read at another part of it than
    /// before: scrolling either tells the app nothing else.
    PageRead(usize),
    /// A press on a block of `pane`'s page.
    PagePressed {
        pane: usize,
        item: usize,
    },
    /// A press on `pane`'s page beside its blocks: in its margins, between
    /// two of them, under its end.
    PageBeside(usize),
    /// A link pressed in `pane`'s page.
    PageLink {
        pane: usize,
        url: String,
    },
    /// The Copy of a code block pressed in `pane`'s page: `code` is
    /// copied, as `ContentMsg::Copy` copies it.
    PageCopy {
        pane: usize,
        code: String,
    },
    /// A fold of `pane`'s page was pressed, the one known by `key`
    /// (`mddoc::Fold`): a `<details>`' summary, or the arrow before a
    /// heading.
    PageFold {
        pane: usize,
        key: u64,
    },
}

/// The Cmd-hover peek and the right-click context menu.
#[derive(Debug, Clone)]
pub enum HoverMsg {
    ContextMenuOpened {
        pane: usize,
        line: usize,
        col: usize,
        x: f32,
        y: f32,
    },
    /// A line's ▶ in the gutter was clicked (1-based `line` of `pane`, at
    /// `x`, `y` in the code's space): what starts there is offered, run or
    /// debugged.
    RunMarkClicked {
        pane: usize,
        line: usize,
        x: f32,
        y: f32,
    },
    ContextMenuClosed,
    ContextGoto(GotoKind),
    /// The pointer came onto a word of the code, at `line` and `col`, whose
    /// top left corner is at `x`, `y` in the code's scrolled space.
    Requested {
        pane: usize,
        line: usize,
        col: usize,
        x: f32,
        y: f32,
    },
    /// The hover dwell elapsed for a token — show the peek if the cursor is still
    /// on it (`hover_gen` still equals `ProjectSession::hover_gen`). Debounces flicker
    /// while moving.
    Dwell {
        stamp: Stamp,
        hover_gen: u64,
        pane: usize,
        line: usize,
        col: usize,
        x: f32,
        y: f32,
    },
    /// The cursor left the code — clear any open peek.
    Cleared,
    /// The pointer left the peeked word a moment ago ([`HOVER_LEAVE_GRACE`]):
    /// the peek goes, unless the pointer came back to the word or went into
    /// the peek since. `leave` is the leaving it was scheduled for
    /// (`ProjectSession::hover_leave`).
    ///
    /// [`HOVER_LEAVE_GRACE`]: crate::app::hover::HOVER_LEAVE_GRACE
    Left {
        stamp: Stamp,
        leave: u64,
    },
    /// The pointer rests on gutter line `line` (0-based) of `pane`, whose row
    /// begins at `x`, `y` in the code's scrolled space — or has left the
    /// gutter (`None`).
    Gutter {
        pane: usize,
        line: Option<usize>,
        x: f32,
        y: f32,
    },
    /// It rested there long enough: its tip shows, if the pointer is still
    /// on the line `generation` was taken for.
    GutterDue {
        stamp: Stamp,
        generation: u64,
    },
    /// The cursor entered (true) or left (false) the hover tooltip itself.
    Pin(bool),
    /// The context menu's language action ([`crate::ContextMenu::insight`]),
    /// at the menu's position.
    Insight,
    /// The same at the caret (`ge`).
    InsightAtCursor,
    /// One of the language's other actions ([`crate::InsightKind::more_for_lang`])
    /// at the context menu's position.
    InsightOf(crate::app::model::InsightKind),
    /// The language's answer: `None` when it had nothing to say there.
    InsightAnswered {
        stamp: Stamp,
        /// Which request it answers ([`crate::app::model::Insight::token`]).
        token: u64,
        result: Result<Option<crate::app::model::InsightAnswer>, String>,
    },
    /// Close the insight popup.
    InsightClose,
    /// Open where the insight points (a macro's definition).
    InsightOpenDefinition,
    Answered {
        stamp: Stamp,
        /// `ProjectSession::hover_gen` at request time — the peek this text was fetched
        /// for. Coordinates alone repeat across files, so after the pane's
        /// document is replaced under a motionless cursor a stale result
        /// would otherwise paint a tooltip for the file that is gone.
        hover_gen: u64,
        line: usize,
        col: usize,
        text: Option<String>,
        /// Whether `text` is markdown (a language server's answer), to be
        /// set as the insight popups' are; else plain (a debugger's value).
        markdown: bool,
    },
    /// What stands at a place of a document, and what it says in markdown
    /// (`App::peek_in_document`).
    InDocument {
        stamp: Stamp,
        /// As [`HoverMsg::Answered`]'s.
        hover_gen: u64,
        line: usize,
        col: usize,
        found: Option<crate::app::documents::pointed::Found>,
        text: Option<String>,
    },
}

/// Getting around: search, the finder, go-to-definition and references.
#[derive(Debug, Clone)]
pub enum NavMsg {
    SearchQueryChanged(String),
    /// Put away a language server's list (references, definitions) and go
    /// back to the search.
    ListingClosed,
    /// Typing in the search sidebar paused: search, if `typed` is still the
    /// latest edit ([`SearchState::typed`](crate::app::model::SearchState)).
    SearchSettled {
        stamp: Stamp,
        typed: u64,
    },
    SearchSubmitted,
    SearchDone {
        stamp: Stamp,
        /// Submission counter value at request time; only the latest submission
        /// may paint the Search sidebar (see `ProjectSession::search_seq`).
        seq: u64,
        /// The hits, and the files that could not be searched.
        result: search::SearchReport,
    },
    /// Toggle a match option (regex / case-sensitive / whole-word).
    SearchToggle(SearchOpt),
    SearchIncludeChanged(String),
    SearchExcludeChanged(String),
    FinderOpened(FinderMode),
    FinderClosed,
    FinderQueryChanged(String),
    /// Open what a finder row names: a file (`line: None`) or a symbol's
    /// definition. The row's target itself, not its index into the file list
    /// or the symbol index — both are replaced by a rescan or a re-index.
    FinderPick {
        abs: PathBuf,
        line: Option<usize>,
        /// The symbol's name, for a symbol: the caret lands on it.
        name: Option<String>,
    },
    FinderConfirm,
    /// Open the command bar: the finder, its suggestions showing.
    PaletteOpened,
    /// Run the palette command with this title (see `app::palette`).
    PaletteRun(String),
    /// Do what one of the command bar's suggestions offers.
    PaletteSuggestion(crate::app::palette::Suggestion),
    GotoLineRequested,
    DefinitionResult {
        stamp: Stamp,
        /// `ProjectSession::goto_seq` value at request time; a superseded request's result
        /// must not jump the editor.
        seq: u64,
        result: Result<Vec<lsp::client::Target>, String>,
    },
    ReferencesResult {
        stamp: Stamp,
        /// `ProjectSession::search_seq` value at request time (references paint the Search
        /// sidebar, so they share its staleness counter).
        seq: u64,
        result: Result<Vec<lsp::client::Target>, String>,
    },
    /// The preview lines for a location list (references, or the several
    /// targets of one definition) were read off the UI thread: `(hit index,
    /// preview)` pairs. `seq` is the `ProjectSession::search_seq` the list was painted
    /// under; a list the sidebar has since moved on from is left alone.
    LocationPreviews {
        stamp: Stamp,
        seq: u64,
        previews: Vec<(usize, String)>,
    },
    /// The Search sidebar's previews in their languages' colours, one per
    /// hit, for the colouring `generation` (`SearchState::styled_gen`).
    PreviewsStyled {
        stamp: Stamp,
        generation: u64,
        styled: Vec<Vec<(String, Option<u8>)>>,
        /// What each preview marks, as found in its line
        /// (`SearchState::marks`).
        marks: Vec<Option<Vec<(usize, usize)>>>,
    },
    /// Jump to the exact line where `caller` calls `callee` (from CALLED BY),
    /// resolved live from the caller file; falls back to the caller's definition.
    JumpToCall {
        caller_file: PathBuf,
        caller: String,
        /// Where the caller is defined (1-based): which of the file's
        /// same-name functions (`Item.total`, `Cart.total`) it is.
        caller_line: usize,
        callee: String,
    },
    /// The line of the call [`NavMsg::JumpToCall`] asked for, found off the
    /// update loop — or the caller's own, not found.
    CallSiteFound {
        stamp: Stamp,
        caller_file: PathBuf,
        line: usize,
    },
}

/// The reading session: notes, what is ticked as understood, the trail,
/// the reading target.
#[derive(Debug, Clone)]
pub enum ReadingMsg {
    /// The note at the caret's line, opened to be written or changed: its
    /// symbol's where one starts there, else the line's own.
    NoteAtCaret,
    /// The same from the code's context menu, for the line it was opened on.
    NoteFromMenu,
    /// From the code's context menu: the function, class or type its line
    /// is in ticked as understood, or its tick taken off.
    UnderstoodFromMenu,
    /// Remove the note on (rel, 1-based line) — its identity; the list is
    /// kept sorted, so another window's insertion shifts every index.
    LineNoteRemove {
        rel: String,
        line: usize,
    },
    /// Open the editor for the note on (rel, 1-based line).
    LineNoteEdit(String, usize),
    /// The draft of a line's note changed.
    LineNoteInput(String),
    /// Save the draft of a line's note: the note written, or, emptied,
    /// taken away.
    LineNoteSave,
    /// Cancel editing a line's note.
    LineNoteCancel,
    /// What is typed in the Notes view's search.
    NotesSearch(String),
    /// The Notes view's switch: the open file's notes, or the project's.
    NotesLevel(ReadLevel),
    /// What is typed in the Outline's search.
    OutlineSearch(String),
    /// Enter in it: to the first part it found.
    OutlineSubmitted,
    /// To a part of the file being read, by its number in the Outline.
    OutlineGo(usize),
    /// The Outline's list, scrolled this far down.
    OutlineScrolled(f32),
    /// What is typed in the Reading trail's search.
    TrailSearch(String),
    /// What is typed in the Progress view's search.
    ProgressSearch(String),
    /// The Progress view's switch: the open file's outline, or every
    /// file's.
    ProgressLevel(ReadLevel),
    /// The Progress view's filter: all its symbols, those to tick, or those
    /// ticked.
    ProgressFilter(ReadFilter),
    /// The Progress view's list of the project, scrolled this far down.
    ProgressScrolled(f32),
    /// What is typed in the Problems view's search.
    ProblemsSearch(String),
    /// The Problems view's switch: the open file's problems, or the
    /// project's.
    ProblemsLevel(ReadLevel),
    /// The Problems view's filter: all of them, the errors, or the
    /// warnings.
    ProblemsFilter(crate::ProblemFilter),
    /// The Problems view, of the file being read: the status bar's counts
    /// were pressed.
    ProblemsShow,
    /// To a problem of the list: line `line` (0-based) of `abs`, at the
    /// character its server named, counted in `encoding`.
    ProblemOpen {
        abs: PathBuf,
        line: usize,
        character: usize,
        encoding: crate::viewer::PositionEncoding,
    },
    /// To the next problem of the file being read, or (`false`) to the one
    /// before.
    ProblemStep(bool),
    /// Toggle the "understood" flag on a symbol (from the Progress view's
    /// outline).
    NoteToggleUnderstood {
        rel: String,
        symbol: String,
    },
    /// Open the note editor for a symbol (from the Notes list).
    NoteEditStart {
        rel: String,
        symbol: String,
    },
    /// The reading-note draft text changed.
    NoteEditInput(String),
    /// Save the reading-note draft.
    NoteEditSave,
    /// Cancel editing the reading note.
    NoteEditCancel,
    /// Remove a symbol's note (from the Notes list, or its editor): its
    /// words only — a symbol ticked as understood stays ticked.
    NoteRemove {
        rel: String,
        symbol: String,
    },
    /// Jump to a noted symbol (resolving its live line; opens the file top if the
    /// symbol is orphaned).
    NoteJump {
        rel: String,
        symbol: String,
    },
    GoBack,
    GoForward,
    /// Jump to node `id` of the history tree view — ignored unless `id`
    /// still names a visit to `loc`: node ids are renumbered when the oldest
    /// visits are evicted, and a trail can be replaced wholesale (loaded,
    /// adopted from the remote host), so a bare id could name another visit
    /// by the time the click lands.
    HistoryJump {
        id: usize,
        loc: Loc,
    },
    /// Collapse / expand node `id`'s subtree in the TRAIL view (checked like
    /// [`ReadingMsg::HistoryJump`]).
    TrailToggleCollapse {
        id: usize,
        loc: Loc,
    },
    /// Clear the whole navigation history tree.
    HistoryClear,
    /// The trail just cleared, put back — over an empty trail only.
    HistoryRestore,
    /// A write of the reading trail of the project at `root` finished (see
    /// `App::save_history`). Not stamped: the writer is the window's, and
    /// its next write must start whichever project is open now.
    TrailSaved {
        root: PathBuf,
        result: Result<(), String>,
    },
    /// Pick the target the `#[cfg]` dimming is evaluated against.
    TargetSelected(inactive::Target),
}

/// The History view: the project's commits.
#[derive(Debug, Clone)]
pub enum HistoryMsg {
    /// Show the History view: of the file `path` — the file, in its
    /// search — or of the whole project.
    Show { path: Option<String> },
    /// The search as typed: words of a message or an author's name,
    /// `@author`, a commit id, a file or a folder.
    Query(String),
    /// The search as it stood a moment after it was typed (`n`, its
    /// number): read then, if no key came since — a read per key walked the
    /// whole history once for each.
    QuerySettled(u64),
    /// Every branch's commits, or only HEAD's.
    AllBranches(bool),
    /// The next page.
    More,
    /// The list scrolled: near its end, the next page comes.
    Scrolled { near_end: bool },
    /// A page read.
    Loaded {
        stamp: Stamp,
        generation: u64,
        skip: usize,
        result: Result<clew_protocol::LogPage, String>,
    },
    /// Open (or close) a commit to its message and files.
    Toggle(String),
    /// A commit read whole.
    DetailRead {
        stamp: Stamp,
        sha: String,
        result: Result<Option<clew_protocol::CommitDetail>, String>,
    },
    /// Open (or close) the uncommitted changes to their files.
    ToggleChanges,
    /// Read file `rel` as commit `sha` left it, in Time Travel.
    OpenAt { sha: String, rel: String },
    /// Open the changed file `rel` in its Diff.
    OpenChanged(String),
    /// Copy commit `sha`'s whole id.
    CopyId(String),
    /// The view on screen, a moment on: whether its repository moved is
    /// asked again.
    Watch,
    /// What the repository's names point at, read (`App::sync_repo_tip`).
    TipRead {
        stamp: Stamp,
        result: Result<Option<String>, String>,
    },
    /// The project's repository on its host, read from its checkout: where
    /// its authors' pictures are asked for (`app::faces`).
    FacesHome {
        stamp: Stamp,
        home: Option<crate::app::faces::Home>,
    },
    /// What the host said of the authors it was asked about.
    FacesLooked {
        stamp: Stamp,
        looked: crate::app::faces::Looked,
    },
    /// An author's picture, downloaded or not.
    FaceCame {
        stamp: Stamp,
        author: String,
        picture: Option<iced::widget::image::Handle>,
    },
}

/// The Calls tab's call hierarchy.
#[derive(Debug, Clone)]
pub enum CallsMsg {
    /// Open the call hierarchy for the symbol under the cursor (`gc`).
    Requested,
    /// Open the call hierarchy from the right-click context menu.
    FromMenu,
    /// Open the call hierarchy of the function the margin's Calls is about
    /// (its "Open the Call Hierarchy").
    OfFunction,
    /// A row of the tree, or its head, pressed: the code it names, at
    /// `line` (from 1). The tree stays as the reader lands there, where
    /// their own move to another function is followed.
    Open { abs: PathBuf, line: usize },
    /// The caret went into another function a moment ago (`token` names
    /// the wait) and has rested there: that function's tree is asked for.
    /// One asked for at every function a held arrow key crossed.
    Rested { stamp: Stamp, token: u64 },
    /// Code the tree was traced from changed a moment ago (`token` names
    /// the wait): it is traced again from its own function, the way it
    /// reads, where its language server says it is now. A note said "Code
    /// changed since this was traced", with a Refresh to press.
    Settled { stamp: Stamp, token: u64 },
    /// `prepareCallHierarchy` resolved the anchor item(s). `token` was minted
    /// at request time; only the awaited request may install a tree.
    Prepared {
        stamp: Stamp,
        token: u64,
        direction: callgraph::Direction,
        lang: &'static str,
        items: Vec<lsp::client::CallItem>,
        /// The tree shown, traced again after its code changed
        /// ([`CallsMsg::Settled`]): its open rows open again.
        again: bool,
        /// Asked for the function the caret went into, not by the reader:
        /// said in the view alone, and with nothing found the view is
        /// empty, not left on the function before.
        followed: bool,
    },
    /// The request `token` got no answer (the server gone, an error, none
    /// in time): a tree traced again stays as it was.
    NotTraced { stamp: Stamp, token: u64 },
    /// Expand (fetch children of, or toggle) node `id` of the call tree
    /// identified by `token` — ignored when the tree was replaced since the
    /// view built this message (a direction flip, a new hierarchy), so a click
    /// can never act on a different tree's node that happens to share the
    /// index.
    ExpandNode { token: u64, id: usize },
    /// A node's callers/callees arrived. `token` names the tree the fetch was
    /// issued from; node ids are bare indices, so a result for a replaced tree
    /// must not graft onto whatever occupies that index now.
    Children {
        stamp: Stamp,
        token: u64,
        id: usize,
        items: Vec<lsp::client::CallItem>,
    },
    /// Flip between callers and callees.
    Direction,
    /// Recursively expand the whole tree (to the project boundary).
    ExpandAll,
}

/// A note under the Imports tab's header (`ui::panels::imports_tab`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportNote {
    /// The project's import cycles.
    Cycles,
    /// The files the symbol index left out for their size.
    LeftOut,
}

/// The project graphs and their overlays: imports and the call graph.
#[derive(Debug, Clone)]
pub enum GraphMsg {
    /// A node of the map was clicked: what it is, and how to open it — or
    /// a click off them put the one picked down. The map stays where it
    /// is: the node is under the pointer.
    Picked(Option<crate::app::model::GraphPick>),
    /// A node picked from a row of the picked node's panel: it is picked,
    /// and the camera goes to it — it may be off the screen.
    GoTo(crate::app::model::GraphPick),
    /// Put the map's camera back where it starts: zoom, pan and turn.
    FitView,
    /// What the map's search field says now: the camera goes to the best
    /// match, lit, the rest stepped back; empty, back over the whole map.
    Search(String),
    /// On to the next match (or, with Shift held or `false`, the one
    /// before).
    SearchStep(bool),
    /// A remote project's tsconfig/jsconfig path mappings were fetched from
    /// the host (see `App::fetch_remote_ts_configs`); applied only to the
    /// project instance they were fetched for, and only while no later fetch
    /// or drop of them has happened (`generation`).
    RemoteTsConfigsLoaded {
        stamp: Stamp,
        /// `ProjectSession::remote_ts_configs_gen` when the fetch started.
        generation: u64,
        result: Result<imports::TsConfigs, String>,
    },
    /// An import-graph job finished (see `App::schedule_imports`): the graph
    /// with its batch applied, and that graph's cycles — or why the job
    /// failed. Applied only to the project instance it was spawned for.
    ImportGraphUpdated {
        stamp: Stamp,
        result: Result<crate::app::tasks::ImportJobDone, String>,
        /// Lay the overview's module map out again from the result.
        refresh_overview: bool,
    },
    /// How often each file changed over the recent history arrived (or did
    /// not): the change-frequency overlay's data.
    ChurnLoaded {
        stamp: Stamp,
        result: Result<Vec<clew_protocol::FileChurn>, String>,
    },
    /// Colour the map by change frequency instead of by language, or back.
    ToggleHeat,
    /// Expand/collapse node `id` of the import tree identified by `token`
    /// (`ProjectSession::import_tree_token`) — ignored when the tree was
    /// rebuilt since the view drew it (focus moved, direction flipped, the
    /// graph changed), so a click can never toggle another tree's node that
    /// happens to share the index.
    ImportExpand { token: u64, id: usize },
    /// Flip the import tree between Imports and Importers.
    ImportDirection,
    /// A row of the import tree was pressed: show `abs`, at `line` (from 1)
    /// when the row names one. The tree stays.
    ImportOpen { abs: PathBuf, line: Option<usize> },
    /// Show, or put away, what a note under the Imports tab's header is
    /// about: the cycles themselves, the files left out.
    ToggleImportNote(ImportNote),
    /// Recursively expand the whole import tree (to the project boundary).
    ImportExpandAll,
    /// Open a project-wide graph overlay (or switch which one).
    OpenOverlay(Overlay),
    /// Close the project-graph overlay.
    CloseOverlay,
    /// From an overlay or the overview's map: open a file and close the
    /// overlay, leaving the sidebar as it is.
    OverlayOpenImports(PathBuf),
    /// From an overlay: open a file at a line and close the overlay.
    OverlayOpenAt { abs: PathBuf, line: usize },
    /// The project call graph finished (re)building off-thread — or failed
    /// to (the server refused, the transport died, the build panicked, the
    /// graph did not validate), which is reported, never drawn as a project
    /// without calls.
    ProjectCallsBuilt {
        stamp: Stamp,
        graph: Result<projectcalls::ProjectCallGraph, String>,
    },
    /// The project's maps were read — here, or on its host — at the file
    /// registry's revision `rev`, or why they could not be.
    MapsBuilt {
        stamp: Stamp,
        rev: u64,
        maps: Result<Vec<clew_protocol::ProjectMap>, String>,
    },
    /// Show the map with this id in the Maps overlay.
    SelectMap(String),
    /// Tick this language in the graphs' filter, or untick it — they
    /// show the languages ticked (`App::graph_only`) — or, `None`, untick
    /// them all: every language is shown.
    ToggleLanguage(Option<&'static str>),
    /// A map's layout, computed off the UI thread (see
    /// `App::refresh_graph_layout`) for `overlay` — or why it could not be.
    /// Applied only while it is the one requested last (`seq`,
    /// `ProjectSession::graph_layout_seq`).
    GraphLaidOut {
        stamp: Stamp,
        seq: u64,
        overlay: Overlay,
        layout: Result<crate::graphlayout::Layout, String>,
        /// With the Import Graph's, narrowed to some languages: what its
        /// list says of that part (`App::import_ranks_shown`).
        narrowed: Option<Arc<crate::ui::ImportsOf>>,
    },
    /// Flip the current overlay between the list and the node-link map.
    OverlayViewToggle,
    /// Flip the graph map between 3D (orbit + depth) and flat 2D.
    Toggle3D,
    /// Start / stop the 3D map's idle auto-spin.
    ToggleSpin,
    /// Kick a background LSP pass that rebuilds the call graph with exact edges.
    RefineProjectCalls,
    /// The bound on a wait for a starting language server ran out (see
    /// `App::fold_refine_pending`): the refinement is handed back if that
    /// wait is still on.
    RefineWaitOver {
        stamp: Stamp,
        /// The wait it bounds (`ProjectCallsState::refine_wait`, or
        /// `refine_full_wait`), by its number.
        wait: u64,
    },
    /// Progress of the running LSP refine.
    RefineProgress {
        stamp: Stamp,
        generation: u64,
        done: usize,
        total: usize,
    },
    /// The LSP-precise call graph finished (re)building. Carries the symbol-keyed
    /// edge set (kept for incremental patching) and the ready display graph —
    /// or why the pass failed (a step it runs on the blocking pool panicked),
    /// which hands the call graph back to the name-based build.
    ProjectCallsRefined {
        stamp: Stamp,
        generation: u64,
        /// Boxed: a whole graph and its edge set, every other message the
        /// size of it otherwise.
        result: Result<Box<crate::app::tasks::RefineDone>, String>,
    },
}

/// Explanations: the explain pass and the explanation overlay.
#[derive(Debug, Clone)]
pub enum ExplainMsg {
    /// Explain the function at the right-click context menu.
    FromMenu,
    /// Explain the whole project (bottom-up LLM pass), at the user's word:
    /// every node whose prompt changed is paid for.
    Project,
    /// The automatic refresh pass, started because source files changed: it
    /// pays for code that changed — found by content, wherever it changed —
    /// and for what quotes a summary it writes, never for a new prompt
    /// wording (`explain::Reuse::ChangedSources`).
    Refresh,
    /// Cancel the running explain pass (abort remaining LLM calls).
    Cancel,
    /// Force an immediate refresh of the whole understanding (explanations →
    /// index → overview), bypassing the auto-refresh cooldown. User-initiated.
    RefreshAll,
    /// Explain-pass progress. `done` counts attempts (successes + failures);
    /// `failed` is how many of those attempts errored, so the UI can report
    /// honestly instead of implying every counted item succeeded.
    Progress {
        stamp: Stamp,
        generation: u64,
        done: usize,
        total: usize,
        failed: usize,
    },
    /// The explain pass finished with the fresh cache. `failures` says what
    /// it could not explain and why, and why it stopped short if it did — a
    /// key the provider rejected, calls cancelled, a failure of its own.
    Done {
        stamp: Stamp,
        generation: u64,
        cache: explain::Cache,
        failures: PassFailures,
        /// What the pass paid for, and what it kept or left and why
        /// (`explain::Tally`). Boxed: the report is the larger part of the
        /// message, and every other one would be carried at its size.
        tally: Box<explain::Tally>,
        /// The entries the pass changed, and what each replaced
        /// (`explain::Pass::written`): what the window saves.
        written: explain::Unsaved,
    },
    /// Show a file's / folder's explanation (Cmd+click in the tree).
    Show(explain::Node),
    /// The file's Explain: its explanation shown — written first, it alone,
    /// when it has none. It only showed one, and for a file not yet
    /// explained said "Not explained." and did nothing.
    Explain(explain::Node),
    /// Re-explain the node in the open explanation modal: it, and what quotes
    /// its summary (`explain::Reuse::Node`).
    ReexplainNode,
    /// The margin's note back on what the caret is in: the × of a folder's
    /// card, or another file's.
    Caret,
    /// Show (or generate on demand) a function's block-by-block walkthrough.
    Blocks(explain::Node),
    /// The function the caret is in, explained block by block in the
    /// margin — or, so shown, its summary again (the View menu's
    /// "Explanation in Blocks").
    ToggleBlocks,
    /// The block walkthrough for `node` finished (or failed).
    BlocksExplained {
        stamp: Stamp,
        node: explain::Node,
        detail: Result<String, String>,
    },
    /// This window's changes were merged into the shared derived store off
    /// the UI thread. `merged` is the store's content afterwards (other
    /// windows' summaries too); it is adopted only when it was saved, and
    /// while the in-memory cache is still the one the merge started from
    /// (`seq` = `ExplainState::cache_seq` at dispatch) — a newer in-memory
    /// change must not be rolled back by an older merge.
    Persisted {
        stamp: Stamp,
        seq: u64,
        merged: Handoff<explain::Cache>,
        /// How many summaries the saved file left out to fit its size cap
        /// (`explain::edit`), or why nothing was saved.
        saved: Result<usize, String>,
        /// The saves this was the last of (`ExplainState::save`): what they
        /// could not save waits in it, for the window to take back.
        chain: crate::app::state::SaveChain,
    },
}

/// Rich content: rendered math and diagrams, and links clicked in it.
#[derive(Debug, Clone)]
pub enum ContentMsg {
    /// A background pass finished rendering mermaid blocks to SVG: what
    /// rendered, and what failed (each with a placeholder to show instead).
    SvgsGenerated {
        stamp: Stamp,
        generation: u64,
        map: SvgBatch,
    },
    /// Formulas typeset (`app::formulas`): each one's key, and what it is
    /// set as — none for one that is not TeX the renderer reads.
    FormulasDrawn { pieces: crate::ai::render::Pieces },
    /// A markdown link in an explanation was clicked.
    OpenLink(String),
    /// Copy these words: a code block's, in a document.
    Copy(String),
    /// A document's picture on the web came, or did not.
    WebPicture {
        url: String,
        picture: crate::app::webpics::WebPicture,
    },
}

/// The overview and stats homes.
#[derive(Debug, Clone)]
pub enum OverviewMsg {
    /// Show the architecture overview "home" in the main area.
    Show,
    /// Generate (or regenerate) the architecture overview: all of it, in
    /// the language it was last written in.
    Generate,
    /// Open or close the regenerate menu.
    RegenMenu(bool),
    /// Choose the language the menu writes in, by its English name.
    RegenLanguage(String),
    /// Regenerate the overview, in the language the menu has chosen.
    Regenerate,
    /// Show the code-statistics "home" in the main area (computes if stale).
    ShowStats,
    /// List the languages folded into the statistics' "N more" row one by
    /// one, or fold them again.
    ToggleAllLanguages,
    /// Put the overview or the statistics away: the code they covered is
    /// shown again.
    Close,
    /// A stats computation finished for the project its stamp names — or
    /// failed, which is not an empty report (see `on_stats_done`).
    StatsDone {
        stamp: Stamp,
        /// The registry revision the run was started at.
        rev: u64,
        report: Result<stats::StatsReport, String>,
    },
    /// The overview finished generating. `seq` names the generation request
    /// (`OverviewState::seq`); an older request that lands after a newer one
    /// was started is dropped without touching the busy flag the newer one
    /// owns.
    Done {
        stamp: Stamp,
        seq: u64,
        prompt_hash: incremental::Version,
        result: Result<String, String>,
    },
}

/// Walkthroughs: generating, saving and reading tours.
#[derive(Debug, Clone)]
pub enum WalkMsg {
    /// Generate a new walkthrough for `scope` (empty = the whole codebase). The
    /// result is upserted into the library by scope, then opened.
    Generate(String),
    /// Generate a narrated walkthrough of the current branch/PR diff (or the last
    /// commit when there's no base branch). Upserted into the library like a tour.
    GenerateDiff,
    /// Make a walkthrough of the last debug run, from its trace.
    GenerateTrace,
    /// Regenerate the library tour with this scope (tours are keyed by the
    /// scope they were generated for; an index into this window's copy of
    /// the library can shift when another window saves a tour).
    Regenerate(String),
    /// Delete the library tour with this scope and persist the smaller library.
    Delete(String),
    /// A walkthrough finished generating; `scope` keys the upsert into the
    /// library, the stamp names the project it was generated for (a slow
    /// generation must not be saved into another project's library).
    Done {
        stamp: Stamp,
        /// The generation request this answers (`WalkState::pending`). Only
        /// the awaited one may clear the busy row, retry, or open the tour; a
        /// superseded one is still saved into the library (it was paid for).
        seq: u64,
        scope: String,
        /// The tour, or why there is none — a failure to parse the model's
        /// answer being one a generation is retried once for.
        result: Result<walkthrough::Walkthrough, walkthrough::Failure>,
    },
    /// The run's walkthrough was opened as recorded, without the AI's
    /// narration, which failed (`why`): said, with a way to try again.
    Unnarrated { stamp: Stamp, seq: u64, why: String },
    /// Take the failed generation's row out of the list
    /// (`WalkState::failed`).
    ForgetFailure,
    /// Stop the generation under way (`WalkState::generating`): its request
    /// is dropped, and nothing it would have brought is kept.
    Cancel,
    /// Open the library tour with this scope for reading.
    Open(String),
    /// Return from a tour to the library list.
    Back,
    /// Flip the top input between searching the library and generating a tour.
    ToggleMode,
    /// Jump to step `step` of the tour with this scope — ignored unless that
    /// tour is the one open (a step index means nothing in another tour).
    Goto { scope: String, step: usize },
    /// Move by a relative offset (Next / Prev).
    Step(i32),
    /// Clear what was walked of the tour with this scope
    /// (`Walkthrough::walked`): it starts from its first stop again.
    ClearRecord(String),
    /// The top input (search query / scope prompt) changed.
    InputChanged(String),
    /// Drag the divider between the WALK steps list and the narration.
    ResizeNarration(f32),
}

/// Semantic search and its embedding index.
#[derive(Debug, Clone)]
pub enum SemanticMsg {
    /// Build / refresh the semantic embedding index.
    BuildIndex,
    /// The embedding index finished building — or did not, and hands back
    /// the index it started from.
    IndexBuilt {
        stamp: Stamp,
        result: Result<embed::Index, crate::app::tasks::EmbedBuildFailed>,
    },
    /// A finished build was merged into the stored index off the UI thread.
    /// `saved` reports whether the merged file reached the disk; the merged
    /// index is usable for the session either way.
    IndexMerged {
        stamp: Stamp,
        index: Handoff<embed::Index>,
        saved: Result<(), String>,
    },
    /// The Semantic-tab query text changed.
    QueryChanged(String),
    /// Run the semantic search for the current query.
    Search,
    /// The query's embedding vector (or an error); the handler ranks the index.
    /// `seq` is the search submission it answers (`ProjectSession::semantic_seq`): only
    /// the latest may paint results or clear the spinner.
    Results {
        stamp: Stamp,
        seq: u64,
        query: String,
        /// The model and endpoint that produced the query vector.
        space: embed::Space,
        result: Result<Vec<f32>, String>,
    },
    /// Open a semantic result: jump to the function/file in the code.
    OpenNode(explain::Node),
}

/// The Ask panel: questions, answers streaming in, pinned selections.
#[derive(Debug, Clone)]
pub enum AskMsg {
    /// The question's field was typed in, clicked in or moved through.
    Edit(iced::widget::text_editor::Action),
    /// Toolbar "Ask" (⇧⌘A): open the Ask window as a card, or put it away.
    Toggle,
    /// Open the Ask window (as a card, when it is put away) with its input
    /// focused.
    Open,
    /// Make the card large and centred.
    Expand,
    /// Make the large window a card in the corner again.
    Shrink,
    /// Hide the card to its pill in the corner, the conversation kept.
    Hide,
    /// Start a new session: an empty card, the last one kept in the menu.
    NewSession,
    /// Open or close the menu of sessions under the card's title.
    SessionsMenu(bool),
    /// What the menu's search looks for changed.
    SessionsQuery(String),
    /// Enter in the menu's search: go back to the first session it found.
    OpenFirstFound,
    /// Go back to a session.
    SwitchSession(u64),
    /// Forget a session.
    DeleteSession(u64),
    /// Put Ask away: the pill goes too, until Ask is called again.
    Close,
    /// The Ask input box text changed.
    InputChanged(String),
    /// Submit the current question.
    Submit,
    /// Ask a suggested (context-aware) question: fill the input and submit it.
    Suggested(String),
    /// Try again: ask the question of turn `n`, whose answer failed, in its
    /// place — the failed turn goes, rather than a second copy of the
    /// question and its failure under it.
    AskAgain(usize),
    /// The model's questions for "Try Asking" came, for where the reader
    /// was (`app::suggest`).
    SuggestionsCame {
        stamp: Stamp,
        key: crate::app::suggest::SuggestKey,
        result: Result<String, String>,
    },
    /// The question's embedding vector came back (retrieval step). The stamp
    /// names the project the question was asked in.
    Retrieved {
        stamp: Stamp,
        /// The stream id minted for this question at submit — its identity
        /// until the answer streams (`InFlight::ask_retrieval`): a question
        /// stopped, cleared or superseded while being embedded is dropped.
        stream: u64,
        question: String,
        /// The question was said aloud (`AskTurn::spoken`).
        spoken: bool,
        /// The space used to embed this question. `None` answers from pinned
        /// or live debugger context without semantic retrieval.
        space: Option<embed::Space>,
        qvec: Result<Vec<f32>, String>,
    },
    /// The context for the retrieval-mode answer on `stream` was assembled off
    /// the UI thread (source bodies read and parsed). The stream is started
    /// only while its turn is still open — Stop, Ask Clear, or a project
    /// switch in between closes the turn and this is dropped unsent.
    ContextReady {
        stamp: Stamp,
        stream: u64,
        messages: Vec<llm::ChatMsg>,
    },
    /// A streamed token for the answer on `stream` — appended to THAT turn.
    /// The id is the identity check: a delta from a superseded stream (a
    /// project switch, a newer question, Ask Clear) matches no open turn and
    /// is dropped, instead of being appended to whatever turn happens to be
    /// streaming now.
    Delta {
        stamp: Stamp,
        stream: u64,
        text: String,
    },
    /// Text an agent step on `stream` is writing, as it comes: shown, and
    /// said, as the answer — until [`AskMsg::DraftEnd`] says whether it was
    /// the answer or a remark before tool calls.
    Draft {
        stamp: Stamp,
        stream: u64,
        text: String,
    },
    /// The text since the last [`AskMsg::Draft`] began was the answer
    /// (`kept`), or a remark before tool calls, taken back out of it — or
    /// is taken back as its step is asked `again`.
    DraftEnd {
        stamp: Stamp,
        stream: u64,
        kept: bool,
        again: bool,
    },
    /// The streamed answer on `stream` ended — finished, stopped on request,
    /// or failed. Identified like [`AskMsg::Delta`].
    StreamEnded {
        stamp: Stamp,
        stream: u64,
        outcome: clew_protocol::StreamOutcome,
    },
    /// The agent on `stream` made a tool call — append a step chip to THAT turn.
    AgentStepped {
        stamp: Stamp,
        stream: u64,
        step: AgentStep,
    },
    /// The agent turn on `stream` ended (see [`AskMsg::StreamEnded`]).
    AgentTurnEnded {
        stamp: Stamp,
        stream: u64,
        outcome: clew_protocol::StreamOutcome,
    },
    /// Stop the in-flight Ask answer, whatever kind it is: an agent turn (on
    /// the server), a streamed answer on the server, or one streaming from
    /// the provider locally (the client AI endpoint). See
    /// [`crate::App::ask_stream_active`] for when a Stop button applies.
    Stop,
    /// Send the queued question at this place now: the answer coming in is
    /// stopped, and it is asked next.
    SendQueuedNow(usize),
    /// Take the queued question at this place off the queue.
    DropQueued(usize),
    /// Clear the whole Ask conversation.
    Clear,
    /// Remove the pinned code-selection context with this identity
    /// ([`crate::AskPin::key`]).
    Unpin(u64),
    /// Jump to the pinned selection with this identity (open its file at its
    /// line).
    PinGoto(u64),
    /// Add the current code selection as a context chip and open the Ask panel.
    AboutSelection,
    /// The question's MCP servers answered (or did not in time); `token`
    /// names the question (`InFlight::ask_gather`).
    McpGathered {
        stamp: Stamp,
        token: u64,
        question: String,
        /// The question was said aloud (`AskTurn::spoken`).
        spoken: bool,
        gathered: Vec<clew_core::mcp::hub::Gathered>,
    },
    /// The agent turn on `stream` calls MCP tool `tool` (its model name).
    AgentToolCalled {
        stamp: Stamp,
        stream: u64,
        call: u64,
        tool: String,
        args: serde_json::Value,
    },
    /// An MCP tool call of the turn on `stream` finished.
    McpToolDone {
        stamp: Stamp,
        stream: u64,
        call: u64,
        result: Result<clew_core::mcp::ToolOutput, String>,
    },
    /// The user answered an approval card of the turn on `stream` with
    /// `option` (an id the card offered).
    Approve {
        stream: u64,
        key: ApprovalKey,
        option: String,
    },
    /// The approval card of the turn on `stream` turned to its answers'
    /// `page` (`ui::panels::shown_answers`).
    AnswersPage {
        stream: u64,
        key: ApprovalKey,
        page: usize,
    },
    /// Who answers: clew's own agent (`None`) or the ACP agent named.
    PickAgent(Option<String>),
    /// The ACP agent `name` started with its first session — or did not.
    AcpReady {
        stamp: Stamp,
        name: String,
        result: Result<(Arc<clew_core::acp::Agent>, String), String>,
    },
    /// A new session with the running ACP agent opened — or did not.
    AcpSession {
        stamp: Stamp,
        result: Result<String, String>,
    },
    /// What the running ACP agent reported.
    AcpEvent {
        stamp: Stamp,
        event: clew_core::acp::AgentEvent,
    },
    /// The ACP agent ended the turn on `stream`.
    AcpTurnEnded {
        stamp: Stamp,
        stream: u64,
        result: Result<clew_core::acp::StopReason, String>,
    },
    /// The ACP agent has not ended the turn stopped on `stream` in good time.
    AcpCancelOverdue {
        stamp: Stamp,
        /// The stopped turn's.
        stream: u64,
    },
    /// Choose `value` for the ACP session's setting `option` (its mode, its
    /// model…).
    AcpOption { option: String, value: String },
    /// A setting's choice took effect (the settings as they are now) — or
    /// did not.
    AcpOptionSet {
        stamp: Stamp,
        /// The agent ([`clew_core::acp::Agent::id`]) and session the choice
        /// was made in, and the choice.
        agent: u64,
        session: String,
        option: String,
        value: String,
        result: Result<Vec<clew_core::acp::ConfigOption>, String>,
    },
}

/// The MCP servers and ACP agents section of the settings modal. Every
/// change is written to config.toml at once.
#[derive(Debug, Clone)]
pub enum IntegrationsMsg {
    /// The add-a-server form's fields.
    McpName(String),
    McpTarget(String),
    McpExtra(String),
    /// Add the server the form describes.
    McpAdd,
    /// The MCP registry search's words.
    RegistryQuery(String),
    /// Esc in the registry search: its words cleared, if it had any.
    RegistryEscaped,
    /// Search the MCP registry for them.
    RegistrySearch,
    /// What search `seq` found.
    RegistryFound {
        seq: u64,
        result: Result<Vec<clew_core::mcp::registry::Entry>, String>,
    },
    /// Fill the add-a-server form from the found entry at this index.
    RegistryUse(usize),
    McpRemove(String),
    McpEnable(String, bool),
    McpApprove(String, clew_core::mcp::Approve),
    /// Connect to the server and list its tools, to see that it works.
    McpTest(String),
    McpTested {
        name: String,
        outcome: Result<(clew_core::mcp::ServerInfo, usize), String>,
    },
    /// Sign in to the HTTP server in the browser (MCP's OAuth flow).
    McpSignIn(String),
    McpSignedIn {
        name: String,
        result: Result<(), String>,
    },
    /// Forget the sign-in to the server.
    McpSignOut(String),
    McpSignedOut {
        name: String,
        result: Result<(), String>,
    },
    /// The add-an-agent form's fields.
    AcpName(String),
    AcpCommand(String),
    AcpAdd,
    /// Add the preset agent at this index of `acp::config::PRESETS`.
    AcpPreset(usize),
    AcpRemove(String),
    AcpShareMcp(String, bool),
}

impl IntegrationsMsg {
    /// See [`Message::origin`]: none of these belong to a project.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            IntegrationsMsg::McpName(..)
            | IntegrationsMsg::McpTarget(..)
            | IntegrationsMsg::McpExtra(..)
            | IntegrationsMsg::McpAdd
            | IntegrationsMsg::RegistryQuery(..)
            | IntegrationsMsg::RegistryEscaped
            | IntegrationsMsg::RegistrySearch
            | IntegrationsMsg::RegistryFound { .. }
            | IntegrationsMsg::RegistryUse(..)
            | IntegrationsMsg::McpRemove(..)
            | IntegrationsMsg::McpEnable(..)
            | IntegrationsMsg::McpApprove(..)
            | IntegrationsMsg::McpTest(..)
            | IntegrationsMsg::McpTested { .. }
            | IntegrationsMsg::McpSignIn(..)
            | IntegrationsMsg::McpSignedIn { .. }
            | IntegrationsMsg::McpSignOut(..)
            | IntegrationsMsg::McpSignedOut { .. }
            | IntegrationsMsg::AcpName(..)
            | IntegrationsMsg::AcpCommand(..)
            | IntegrationsMsg::AcpAdd
            | IntegrationsMsg::AcpPreset(..)
            | IntegrationsMsg::AcpRemove(..)
            | IntegrationsMsg::AcpShareMcp(..) => None,
        }
    }
}

/// The settings' languages of the open project. A choice is saved at once,
/// for this project on this machine (`clew_core::lsp::choices`).
#[derive(Debug, Clone)]
pub enum LanguagesMsg {
    /// The project's choices, read when it opened.
    ChoicesLoaded {
        stamp: Stamp,
        choices: clew_protocol::LanguageChoices,
    },
    /// Look again at what there is to choose from.
    Refresh,
    /// The listing landed.
    Listed {
        stamp: Stamp,
        result: Result<clew_protocol::LanguageOptions, String>,
    },
    /// Use this Python interpreter — `None`: let clew find one.
    ChoosePython(Option<String>),
    /// Make these the project's choices: a pick in the view (a feature, a
    /// tag, a compilation database, a toolchain, a reset).
    Choose(Box<clew_protocol::LanguageChoices>),
    /// A typed field changed.
    Draft(LangField, String),
    /// Use what is typed in the field.
    UseDraft(LangField),
    /// The language a server program is being chosen for: its key, or
    /// the key of the server beside its main one (`python.also`).
    ServerLanguage(String),
    /// Whether the server program being chosen runs beside the language's
    /// main server rather than in its place.
    ServerBeside(bool),
    /// Pick a file (or, for a compilation database, a folder) for the field
    /// in a dialog — a project on this machine.
    Browse(LangField),
    /// The dialog closed.
    Browsed {
        stamp: Stamp,
        field: LangField,
        path: Option<PathBuf>,
    },
    /// A choice was saved, or could not be.
    Saved {
        stamp: Stamp,
        result: Result<(), String>,
    },
    /// What the project's build leaves out was read.
    FactsLoaded {
        stamp: Stamp,
        result: Result<clew_protocol::BuildFacts, String>,
    },
}

/// A typed field of the settings' languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LangField {
    /// A Python interpreter's path.
    PythonPath,
    /// A Rust target triple.
    RustTarget,
    /// A Go build tag to add.
    GoTag,
    /// A folder holding a `compile_commands.json`.
    CDatabase,
    /// Flags for C/C++ files no compilation database covers.
    CFlags,
    /// A TypeScript's `tsserver.js` (or its folder).
    TypeScriptPath,
    /// A `zig` compiler.
    ZigPath,
    /// A JDK's home folder.
    JavaHome,
    /// A PHP version.
    PhpVersion,
    /// A C# solution file.
    CSharpSolution,
    /// A language server program.
    ServerCommand,
    /// Its arguments.
    ServerArgs,
}

impl LanguagesMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            LanguagesMsg::ChoicesLoaded { stamp, .. }
            | LanguagesMsg::Listed { stamp, .. }
            | LanguagesMsg::Browsed { stamp, .. }
            | LanguagesMsg::Saved { stamp, .. }
            | LanguagesMsg::FactsLoaded { stamp, .. } => Some(Origin::Stamped(stamp)),
            LanguagesMsg::Refresh
            | LanguagesMsg::ChoosePython(..)
            | LanguagesMsg::Choose(..)
            | LanguagesMsg::Draft(..)
            | LanguagesMsg::UseDraft(..)
            | LanguagesMsg::ServerLanguage(..)
            | LanguagesMsg::ServerBeside(..)
            | LanguagesMsg::Browse(..) => None,
        }
    }
}

/// Git history in the reader: time travel and "Why is this here?".
#[derive(Debug, Clone)]
pub enum TimeTravelMsg {
    /// Step back through the file's history from the commit `sha` (the
    /// margin's History, a commit picked).
    StartAt { sha: String },
    /// The commits that touched `abs`, for the margin's History.
    MarginHistory {
        stamp: Stamp,
        abs: PathBuf,
        result: Result<Vec<crate::git::HistCommit>, String>,
    },
    /// Explain why the right-clicked line (or selection) exists, from git blame.
    WhyIsThisHere,
    /// The "why is this here?" answer finished generating.
    BlameWhyDone {
        stamp: Stamp,
        /// Which request this answers (see
        /// [`crate::app::model::BlameWhy::token`]).
        token: u64,
        title: String,
        commits: Vec<(String, String)>,
        result: Result<String, String>,
    },
    /// Close the "why is this here?" popup.
    BlameWhyClose,
    /// Ask the popup's question again, its answer having failed.
    BlameWhyAgain,
    /// Enter git time travel for the active file; `symbol` scopes it to the
    /// function under the cursor.
    Start { symbol: bool },
    /// Commits for a time-travel session finished loading.
    Ready {
        stamp: Stamp,
        generation: u64,
        abs: PathBuf,
        rel: String,
        lang: Option<&'static str>,
        scope: TimeScope,
        /// `Err` = the history could not be read (git failed, the transport
        /// refused) — not the same answer as an empty history.
        commits: Result<Vec<git::HistCommit>, String>,
    },
    /// Scrub to commit index `idx` (0 = newest).
    Goto(usize),
    /// The historical content for a step finished loading (`Err` = git could
    /// not produce that revision).
    Step {
        stamp: Stamp,
        generation: u64,
        idx: usize,
        step: Result<Box<TimeStep>, String>,
    },
    /// The historical view scrolled (tracked for its sticky headers).
    Scrolled(scrollable::Viewport),
    /// Place the caret / begin a selection in the historical (read-only) view.
    SelectStart { line: usize, col: usize },
    /// Extend the historical view's selection while dragging.
    SelectDrag { line: usize, col: usize },
    /// Switch a session between whole-file and the current function's scope.
    ToggleScope,
    /// The scrubber's What & Why: the summary of what the commit on screen
    /// changed and why, read under the code — asked of the model where the
    /// commit has none (or one that failed), and, shown, put away.
    Why,
    /// Put away what is read under the code (its ×). What was written is
    /// kept.
    HideReading,
    /// Ask again for the summary of commit `sha` in session `session`, the
    /// one whose summary failed: the status bar's Try again. It asked about
    /// the commit on screen — another, scrubbed to meanwhile, paid for
    /// unasked — and, the session gone, did nothing.
    WhyOf { session: u64, sha: String },
    /// A "what & why" summary finished for commit `sha`. `session` is the
    /// time-travel SESSION it was asked in ([`crate::TimeTravel::session`]),
    /// not the per-step load generation: scrubbing to another commit while
    /// the summary is generated must not drop it (and strand the spinner).
    WhyDone {
        stamp: Stamp,
        session: u64,
        sha: String,
        result: Result<String, String>,
    },
    /// Generate the "story of this function" narrative (symbol scope).
    Story,
    /// The story finished. `session` names the session in the scope it was
    /// asked in ([`crate::TimeTravel::scoped`]), which a re-scope moves on:
    /// a story tells that scope's commits.
    StoryDone {
        stamp: Stamp,
        session: u64,
        result: Result<String, String>,
    },
    /// Leave time travel, back to the live file.
    Exit,
}

/// The debugger: sessions, adapter events, breakpoints and watches.
#[derive(Debug, Clone)]
pub enum DebugMsg {
    /// Start (or restart) a debug session from the project's launch config.
    Start,
    /// Run the program the same way, without the debugger: the adapter is
    /// told `noDebug`, and no breakpoint is set in it.
    Run,
    /// The strip's Run (or, `debug`, its Debug) pressed: with more than
    /// one thing to run, the menu to pick from; else it runs, as
    /// [`Self::Run`] and [`Self::Start`] do.
    Choose { debug: bool },
    /// Put Run's menu away.
    ChooserClose,
    /// Run a row of the menu: its target, the configuration beside it or
    /// its own (`config` none), with the debugger or without.
    RunChoice {
        target: crate::app::runchoice::RunTarget,
        config: Option<u64>,
        no_debug: bool,
    },
    /// A row's gear: the sheet setting what it is given — or, for a launch
    /// file's configuration or a package's script, the file it is set in.
    Configure {
        target: crate::app::runchoice::RunTarget,
        config: Option<u64>,
    },
    /// The run header's gear: the settings of the row the run on screen
    /// was started from.
    ConfigureRan,
    /// The menu's +: a configuration to add beside the file being read's.
    ConfigNew,
    /// A field of the settings sheet typed in.
    ConfigField(crate::app::runchoice::RunField, String),
    /// Keep what the settings sheet holds, and close it.
    ConfigSave,
    /// Close the settings sheet, keeping nothing of it.
    ConfigCancel,
    /// Remove the configuration the settings sheet is open on, and close it.
    ConfigRemove,
    /// Run (`no_debug`) or debug the one test at a 1-based line of the
    /// active file — the code menu's line — or, `None`, at the cursor: Run
    /// Test, Debug Test.
    RunTest { line: Option<usize>, no_debug: bool },
    /// Run (`no_debug`) or debug the program that starts at a 1-based line
    /// of the active file — a gutter ▶'s: a Rust `main`, built by Cargo; a
    /// Python `__main__` block's file, run as a script.
    RunMain { line: usize, no_debug: bool },
    /// Build the Lake project of the Lean file read, or run its tests
    /// (`lake build`, `lake test`): the palette's Lean: Build Project and
    /// Lean: Run Project Tests.
    RunLake(crate::app::runplan::LakeTask),
    /// Run the script `script` of the package in `dir` (the project's
    /// root when empty) by its package manager: the palette's `npm run
    /// dev` and the like.
    RunScript { dir: String, script: String },
    /// The adapter is ready; carry its handle + the TCP address it announced
    /// (for child sessions).
    /// Every DAP-side message names the `run` it belongs to (`App::debug_run`):
    /// a late event from a stopped session must not land on the next one.
    DapStarted {
        stamp: Stamp,
        run: u64,
        client: dap::DapClient,
        addr: Option<std::net::SocketAddr>,
        /// The adapter's `supportsEvaluateForHovers` capability.
        hover_safe: bool,
        /// The adapter runs on clew-server, its stdio proxied over the
        /// transport — a remote one, or a local stdio adapter — and so dies
        /// with it; a local TCP adapter (js-debug, delve) does not.
        proxied: bool,
    },
    /// A child session (js-debug) is ready; it becomes the active client.
    DapChildStarted {
        stamp: Stamp,
        run: u64,
        /// Its id within the run (`crate::app::state::DebugChildren`).
        child: crate::app::state::DebugSessionId,
        client: dap::DapClient,
        /// The child's own `supportsEvaluateForHovers` promise.
        hover_safe: bool,
    },
    /// An event pushed from the debug adapter, on the run's own session.
    DapEvent {
        stamp: Stamp,
        run: u64,
        event: dap::DapEvent,
    },
    /// An event pushed on one of the run's js-debug child sessions.
    DapChildEvent {
        stamp: Stamp,
        run: u64,
        child: crate::app::state::DebugSessionId,
        event: dap::DapEvent,
    },
    /// The stopped frame's stack + scopes/variables finished loading.
    /// `stop` is the `App::debug_stop` the fetch was issued at (checked with
    /// `owns_debug_stop`): within one run the program may already have
    /// continued or stopped again, and this describes the older pause.
    ///
    /// `record`: a new stop, kept in the trace and the reading trail — not a
    /// paused session shown again when it comes back on screen.
    DapStopInspected {
        stamp: Stamp,
        run: u64,
        stop: u64,
        record: bool,
        frames: Vec<dap::StackFrame>,
        scopes: Vec<DebugScope>,
    },
    /// The adapter answered a `setBreakpoints`. Each entry pairs one file with
    /// the adapter's verdict on the lines we sent for it, already joined back
    /// to the requested line (`dap::Breakpoint::requested_line`).
    ///
    /// Carried back rather than discarded because the answer is the only thing
    /// that distinguishes a breakpoint that will fire from one the adapter
    /// refused, and the gutter draws from `App::debug.breakpoints`.
    DapBreakpointsAnswered {
        stamp: Stamp,
        run: u64,
        /// The session that answered: breakpoint handles are its own.
        session: crate::app::state::DebugSessionId,
        answers: Vec<(PathBuf, Result<Vec<dap::Breakpoint>, String>)>,
    },
    /// A session's configuration (every file's breakpoints, then
    /// `configurationDone`) was answered. `rev` is the breakpoint revision
    /// it was a snapshot of (`DebugState::bp_rev`).
    DapConfigured {
        stamp: Stamp,
        run: u64,
        session: crate::app::state::DebugSessionId,
        rev: u64,
        answers: Vec<(PathBuf, Result<Vec<dap::Breakpoint>, String>)>,
    },
    /// Stepping / continue control.
    Control(DebugCmd),
    /// A control request failed before this run left the requested stop.
    /// Restore only while `(run, stop)` still names this pending control;
    /// a newer adapter event or run supersedes it.
    DapControlFailed {
        stamp: Stamp,
        run: u64,
        stop: u64,
        current: Option<(PathBuf, usize)>,
        /// The session it was sent to.
        session: crate::app::state::DebugSessionId,
        error: String,
    },
    /// Session `session` of run `run` took a Continue (`continued`) or a
    /// step: it runs on. Continued, a session still paused comes on screen
    /// (`App::show_paused_debug_session`).
    DapControlled {
        stamp: Stamp,
        run: u64,
        session: crate::app::state::DebugSessionId,
        continued: bool,
    },
    /// End the debug session.
    Stop,
    /// Show a tab of the bottom panel: its run comes on screen.
    ShowTab(crate::app::state::RunTab),
    /// Close a tab of the bottom panel, ending its run if it still runs.
    CloseTab(crate::app::state::RunTab),
    /// The ended run on screen, run again as it was (Run or Debug): in its
    /// own tab.
    Again,
    /// Toggle a breakpoint at (file, 1-based line) — from the code context menu.
    BreakpointToggle { path: PathBuf, line: usize },
    /// Toggle a breakpoint at the right-clicked line (code context menu).
    ToggleBreakpointFromMenu,
    /// Open the condition editor for the right-clicked line (context menu).
    ConditionalBreakpointFromMenu,
    /// The breakpoint-condition draft changed.
    BpConditionInput(String),
    /// Apply the drafted condition (set a conditional breakpoint).
    BpConditionSet,
    /// Close the condition editor.
    BpConditionCancel,
    /// Remove the breakpoint the condition editor is open on, and close it.
    BpConditionRemove,
    /// The add-watch input changed.
    WatchInput(String),
    /// What is typed for the running program changed.
    ProgramInput(String),
    /// Send what is typed to the running program, as a line.
    ProgramInputSent,
    /// Add the current input as a watch expression.
    WatchAdd,
    /// Remove a watch expression by identity (its text), from both the watch
    /// list and the last stop's evaluated values.
    WatchRemoveExpr(String),
    /// Open or close a variable in the panel: its children, by its DAP
    /// `variablesReference`, read when first opened at a stop.
    ToggleVar(i64),
    /// A variable's children, read at stop `stop` of run `run`.
    VarChildren {
        stamp: Stamp,
        run: u64,
        stop: u64,
        reference: i64,
        vars: Vec<crate::dap::Variable>,
    },
    /// Toggle evaluating the hovered identifier in the paused debuggee. Off by
    /// default: an evaluation can run code (property getters, `Debug`
    /// impls) in the program being debugged, so it is opt-in.
    ToggleHoverEval,
    /// Watch expressions finished evaluating: (expression, value) pairs.
    /// `stop` names the pause they were read in — see `DapStopInspected`.
    WatchesEvaluated {
        stamp: Stamp,
        run: u64,
        stop: u64,
        vals: Vec<(String, String)>,
    },
    /// Cargo could not build the run's program: the run ends, its tab kept
    /// with Cargo's errors in it — a failed start took the tab, and with it
    /// the compiler's every word of why.
    BuildFailed {
        stamp: Stamp,
        run: u64,
        error: String,
        /// Built, and what was asked of it could not be found in it: the
        /// test was not run, and the build did not fail.
        built: bool,
    },
    /// Starting the debugger failed: the run's own start, which ends the run
    /// (a js-debug child that cannot start is `ChildFailed`).
    Failed {
        stamp: Stamp,
        run: u64,
        error: String,
    },
    /// A js-debug child session could not start: connecting to the adapter
    /// or its `initialize` failed. Only that child is over, unless no child
    /// of the run has started yet — then it was the run's real target, and
    /// the run fails with it (see `App::on_debug_child_failed`).
    ChildFailed {
        stamp: Stamp,
        run: u64,
        child: crate::app::state::DebugSessionId,
        error: String,
    },
    /// A remote project's host has no debugger that reaches this run's test
    /// or program (a C test with no CTest build, a Kotlin file `kotlinc`
    /// runs): it is run instead, without one, and said so.
    NoDebuggerThere { stamp: Stamp, run: u64 },
    /// This computer has no debugger for the program a plain Run starts:
    /// it is run by itself, and is running — no adapter comes to say so.
    RunsAlone { stamp: Stamp, run: u64 },
    /// The debug adapter this run needs must be installed first: raises the
    /// consent modal (nothing is installed without the user's approval).
    NeedsInstall {
        stamp: Stamp,
        run: u64,
        install: dap::AdapterInstall,
    },
    /// A consented debug-adapter install finished; the stamp names the
    /// project instance the debug session was for (it starts only if that
    /// instance is still the open one — decided by the handler, since the
    /// install itself is reported whatever the project).
    AdapterInstalled {
        stamp: Stamp,
        /// What was installed: a debug adapter, pytest (which runs tests),
        /// or a script's own packages — each said as what it is.
        install: crate::dap::AdapterInstall,
        result: Result<(), String>,
    },
}

/// Language servers: starting and provisioning them, inlay hints, the Language Servers panel.
#[derive(Debug, Clone)]
pub enum LspMsg {
    /// Inlay hints came back from the language server for `abs`.
    InlayHintsLoaded {
        stamp: Stamp,
        abs: PathBuf,
        /// The value of `inlay_gen` when the request went out. Toggling hints
        /// off bumps it, so a reply already in flight is recognized as
        /// belonging to the previous "on" period and dropped — clearing the
        /// hints on toggle was not enough, the late reply put them straight
        /// back while the toggle read as off.
        hint_gen: u64,
        /// Hash of the bytes the request was computed against. Hints carry
        /// line/character positions, so applying a reply to any other content
        /// puts every chip on the wrong token — and `hint_gen` cannot catch
        /// that, because editing the file does not touch it.
        src_hash: crate::incremental::Version,
        hints: Vec<lsp::client::InlayHint>,
    },
    StartResult {
        stamp: Stamp,
        language: String,
        /// Spawn generation minted when this start began; a result from a
        /// superseded spawn (restart, project switch) is dropped.
        generation: u64,
        result: Result<lsp::client::LspClient, String>,
    },
    /// Allow the install (or build) the consent question with this number
    /// asks about (see `crate::app::model::Question`).
    ConsentAllowed(u64),
    /// Approve running the language-server command the project's `lsp.toml`
    /// names (recorded against its fingerprint, so an edit re-asks) — the
    /// one the question with this number shows.
    CommandAllowed(u64),
    /// Decline the project's language-server command (question number).
    CommandDismissed(u64),
    /// The download prompt's "Use That One": run the server's own program
    /// found on PATH instead (`LspConsent::on_path`).
    ConsentUsePath(u64),
    ConsentDismissed(u64),
    /// The program the download question for `language` would fetch is on
    /// PATH by its `name`, at `program`, and runs: the question offers it
    /// (`LspConsent::on_path`).
    FoundOnPath {
        stamp: Stamp,
        language: String,
        name: &'static str,
        program: PathBuf,
    },
    /// Whether the project's Rust toolchain has Rust's own sources
    /// (`rust-src`), looked at as rust-analyzer started: `None` with no
    /// rustup toolchain to ask; `Err` with the toolchain they are missing
    /// from (`None` its default).
    RustSrcFound {
        stamp: Stamp,
        found: Option<Result<(), Option<String>>>,
    },
    /// The status bar's Add Rust's Sources: `rustup component add rust-src`.
    AddRustSrc,
    /// How adding them went: rustup's word why, where it could not.
    RustSrcAdded {
        stamp: Stamp,
        result: Result<(), String>,
    },
    DownloadResult {
        stamp: Stamp,
        language: String,
        /// Spawn generation minted when the install began (same space as
        /// `LspMsg::StartResult::generation`).
        generation: u64,
        result: Result<PathBuf, String>,
    },
    /// A server fetched ahead of need (the setup sheet) is in, or failed —
    /// not started: it starts when a file of its language opens. Same
    /// staleness rule as [`LspMsg::DownloadResult`].
    Fetched {
        stamp: Stamp,
        language: String,
        generation: u64,
        result: Result<PathBuf, String>,
    },
    /// The off-thread staging of a repository-named language-server command
    /// (`lsp.toml` `command`) finished: its bytes were hashed and, when that
    /// fingerprint is already approved, copied to clew's private exec store.
    /// Applied only while the slot is still waiting for THIS staging
    /// (`generation`, same space as `LspMsg::StartResult::generation`) in the same
    /// project instance, over the same transport (its stamp).
    Staged {
        stamp: Stamp,
        language: String,
        generation: u64,
        result: Result<Box<LspStagedCommand>, String>,
    },
    /// The Language Servers panel's background listing finished: the store's
    /// installed servers (with their on-disk sizes) and, per language, where
    /// its server would come from. `seq` retires a listing a newer one
    /// superseded; the stamp, one made for another project instance — whose
    /// lsp.toml and host (this machine or a remote) the rows were resolved
    /// against.
    PanelListed {
        stamp: Stamp,
        seq: u64,
        installed: Vec<lsp::store::InstalledServer>,
        located: HashMap<String, LocatedKind>,
    },
    /// A server was removed from the store off the UI thread (`Err` = why
    /// not).
    Removed {
        name: String,
        version: String,
        result: Result<(), String>,
    },
    /// Toggle LSP inlay hints (inferred types, parameter names).
    ToggleInlayHints,
    TogglePanel,
    Restart(String),
    Remove {
        name: String,
        version: String,
    },
    DownloadFor(String),
    /// Time to look at the folders the servers read outside the project's
    /// own watch (`App::look_outside`).
    OutsideLook,
}

/// The DOCS tab.
#[derive(Debug, Clone)]
pub enum DocsMsg {
    /// Expand / collapse a file group in the DOCS tree.
    ToggleFile(String),
    /// Filter the DOCS tree by item name.
    FilterChanged(String),
    /// Toggle showing all symbols vs. only the public API.
    ToggleShowAll,
    /// Toggle grouping the Docs tree by module/package vs. by file.
    ToggleGrouping,
    /// Open the doc page for an exact top-level item of a file's index.
    Select { rel: String, item: usize },
    /// Open the doc page for the symbol under the cursor (from the code view's
    /// right-click menu).
    ViewFromMenu,
    /// Put the doc page away: the code it covered is shown again.
    ClosePage,
}

/// The settings modal and the appearance.
#[derive(Debug, Clone)]
pub enum SettingsMsg {
    /// Set the Light/Dark/System appearance preference.
    SetThemePref(theme::ThemePref),
    /// Speak another language, or follow the system's.
    SetLanguage(crate::i18n::LangPref),
    /// The OS light/dark appearance changed (only acted on when following System).
    SystemAppearanceChanged,
    /// Another window changed the appearance. The palette is process-global,
    /// so this window is already being painted in the new colors — what it
    /// still has to do is adopt the new preference and re-color its own
    /// cached diagram SVGs, which are per-window and would otherwise stay
    /// rendered in the previous palette forever.
    ThemeResynced,
    /// Pick the theme used for the light or dark slot (`is_light` selects which).
    SetThemeVariant {
        id: &'static str,
        is_light: bool,
    },
    /// Embedding settings draft edits.
    EmbedKeyChanged(String),
    EmbedModelChanged(String),
    EmbedBaseUrlChanged(String),
    /// Embeddings made on this computer (`true`), or by a service.
    EmbedHere(bool),
    /// EmbeddingGemma: download it, stop downloading it, how far it is, and
    /// how it ended; remove it, and how that ended.
    DownloadEmbedModel,
    CancelEmbedDownload,
    EmbedDownloadProgress {
        done: u64,
        total: Option<u64>,
    },
    EmbedDownloaded(Result<(), String>),
    RemoveEmbedModel,
    EmbedModelRemoved(Result<(), String>),
    /// Open / close the Settings modal: `Open` on the page it last showed,
    /// `OpenAt` on the one a flow needs (Voice, for a model to download).
    Open,
    OpenAt(SettingsPage),
    /// An AI action asked with no key: the Language model page, saying so,
    /// its key field taking the keyboard.
    NeedKey,
    Close,
    /// Put the AI fields back as Settings opened on them: what was typed
    /// there is kept as Settings closes, unless discarded first.
    Discard,
    /// Show one of Settings' pages.
    Page(SettingsPage),
    /// The Keyboard shortcuts page narrowed to what is typed in its filter;
    /// Escape in the filter.
    ShortcutsFilter(String),
    ShortcutsFilterEscaped,
    /// Ask the model the Language model page's fields name for a word, to
    /// see that they reach it.
    TestConnection,
    /// The same, of the model as saved — where no form is open (the
    /// tutorial's check before its tour spends calls on it).
    TestSavedConnection,
    /// Settings, at the Language model field a failure is about, the
    /// keyboard in it (a failure's Settings on the status line).
    Fix(crate::app::state::LlmField),
    /// Ask the provider the Language model page names which models its key
    /// can call; what asking `number` found.
    ListModels,
    ModelsListed {
        number: u64,
        result: Result<Vec<String>, String>,
    },
    /// What Test connection `number` found: the model's name, or why not.
    /// `saved`: of the model as saved ([`SettingsMsg::TestSavedConnection`]),
    /// not the form's fields.
    ConnectionTested {
        number: u64,
        saved: bool,
        result: Result<String, crate::app::state::TestFailure>,
    },
    /// LLM settings draft edits.
    ProviderPicked(llm::Provider),
    KeyChanged(String),
    ModelChanged(String),
    BaseUrlChanged(String),
    /// Save the LLM settings to the global config.
    Saved,
}

/// What the AI key spends: Settings → Usage.
#[derive(Debug, Clone)]
pub enum UsageMsg {
    /// The ledger, read back.
    Read(Vec<crate::app::usage::Entry>),
    /// A call's line was kept in the ledger — or why not.
    Written(Option<String>),
    /// Read the account's balance again.
    RefreshBalance,
    /// The balance, as the provider told it (`None`: it tells nothing).
    BalanceRead(Result<Option<Vec<(String, String)>>, String>),
    /// Open the provider's billing page.
    OpenBilling,
    /// A price field of the model in use, typed in.
    Price(crate::app::usage::PriceField, String),
    /// Back to Clew's own price for the model in use.
    ResetPrice,
    /// Show (`true`) or put away the fields of prices Clew knows.
    EditPrices(bool),
    /// A price was kept in `config.toml` — or why not.
    PriceSaved(Result<(), String>),
    /// Whether explanations are refreshed by themselves as code changes.
    KeepFresh(bool),
    /// Whether Ask's questions to try are written by the model.
    SuggestQuestions(bool),
    /// Clew's price list was fetched from its repository: whether a newer
    /// one is now in use — or why it could not be fetched.
    PricesFetched(Result<bool, String>),
}

/// Auto-update: checking, downloading and installing a release.
#[derive(Debug, Clone)]
pub enum UpdaterMsg {
    /// Manually check for updates (from the menu).
    Check,
    /// A version check finished. `manual` means announce the result even when
    /// already up to date.
    Checked {
        manual: bool,
        result: Result<clew_core::update::Release, String>,
    },
    /// Dismiss the "update available" banner for this session.
    BannerDismissed,
    /// Open the release-notes modal.
    ShowNotes,
    /// Close the release-notes modal.
    CloseNotes,
    /// Start downloading and installing the available update.
    InstallStart,
    /// Stop the download in progress (the banner's Cancel).
    CancelDownload,
    /// Streamed DMG download progress.
    DownloadProgress {
        generation: u64,
        done: u64,
        total: Option<u64>,
    },
    /// The DMG finished downloading (or failed).
    Downloaded {
        generation: u64,
        result: Result<PathBuf, String>,
    },
    /// The bundle swap and relauncher finished (or failed). `Ok` means quit so
    /// the detached helper can complete.
    Installed(Result<(), String>),
    /// Toggle the "check for updates automatically" preference.
    SetAuto(bool),
}

/// What a key does in the Files view's tree while it has the keyboard
/// (`ui::tree_keys`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeKey {
    /// ↑ / ↓: the row before, the row after.
    Up,
    Down,
    /// ←: a folder open is closed; else to the folder holding the row.
    Left,
    /// →: a folder closed is opened; an open one, to its first row.
    Right,
    /// Home / End: the first row, the last.
    First,
    Last,
    /// Page Up / Page Down: a treeful of rows up, down.
    PageUp,
    PageDown,
    /// Enter: a file is opened, the keyboard going to its code; a folder
    /// is opened or closed.
    Open,
    /// Space: a file is opened, the keyboard staying in the tree; a folder
    /// is opened or closed.
    Preview,
    /// Esc: the keyboard goes back to the code.
    Leave,
    /// ⇧F10 or the Menu key: the row's menu, as a right-click opens it.
    Menu,
    /// A letter: the filter above takes it, narrowing the tree.
    Type(char),
}

/// Where a page over the code is scrolled ([`WindowMsg::ScrollPage`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageScroll {
    /// A screen down.
    Down,
    /// A screen up.
    Up,
    Top,
    Bottom,
}

/// The window and its chrome: controls, layout, panels, menus, the shortcuts modal.
#[derive(Debug, Clone)]
pub enum WindowMsg {
    SidebarTabPicked(SidebarTab),
    /// Scroll the page over the code — the Overview, the statistics, a
    /// docs page, the Architecture page's side — as a voice or the agent
    /// asks: its keys are the wheel's.
    ScrollPage(PageScroll),
    /// Show / hide the left sidebar.
    ToggleLeftSidebar,
    /// Show / hide the right sidebar (Outline / Explain tabs).
    ToggleRightPanel,
    Resized(Size),
    /// The window moved on the screen, or is drawn at another scale.
    Moved,
    /// Start dragging the whole window (from the custom title-bar region).
    TitleBarDragged,
    /// Start resizing the window from one of its edges or corners: the
    /// borderless window's own grips (`ui::resize_grips`).
    ResizeDragged(iced::window::Direction),
    /// The window gained or lost focus (greys out the custom controls).
    FocusChanged(bool),
    /// The pointer entered or left the traffic-light cluster (shows the icons).
    ControlsHover(bool),
    /// The pointer came onto the status line's words and chips, or left
    /// them (`App::status_hovered`).
    StatusHover(bool),
    /// Take the failure the status line stands for off it
    /// (`App::failure_notice`): read, and nothing more to do about it.
    DismissFailure,
    /// Try the failed action on the status line again, and take the
    /// failure off it (`App::failure_notice`).
    RetryFailure,
    /// Custom window controls (frameless window has no OS buttons).
    Close,
    /// Open another window beside this one, with no folder in it: the
    /// shell's, which holds the windows (`Shell::NewWindow`).
    NewWindow,
    Minimize,
    ToggleFullscreen,
    /// What the window is in now, for its controls to show: asked after a
    /// toggle, and on each resize — the window leaves fullscreen by itself
    /// too (the green control, ⌃⌘F, Esc).
    ModeIs(iced::window::Mode),
    /// Drag a panel divider: the payload is the cursor's absolute x (sidebar /
    /// right panel) or y (bottom panel). See [`resize::Divider`].
    ResizeSidebar(f32),
    ResizeRight(f32),
    ResizeBottom(f32),
    /// Open the bottom panel, on what it showed last.
    ShowDebugPanel,
    /// Show the bottom panel's runs, or its terminals (one is opened where
    /// there is none).
    ShowPanel(crate::app::state::PanelKind),
    /// Collapse the bottom panel.
    CollapseBottom,
    /// Show / hide the toolbar's "More" overflow menu.
    ToggleToolsMenu,
    /// Open or close the strip's Run menu (Run, Debug, Fake Run, Fake
    /// Debug).
    ToggleRunMenu,
    ToggleTargetMenu,
    /// Show the keyboard shortcuts: Settings, on its Keyboard shortcuts
    /// page.
    OpenShortcuts,
    /// Begin capturing a new chord for an action (click a binding).
    RebindStart(keymap::Action),
    /// Stop capturing one, the binding as it was.
    RebindCancel,
    /// Reset one action's binding to its default.
    RebindReset(keymap::Action),
    /// Reset every binding to its default.
    RebindResetAll,
    /// Toggle the code minimap.
    ToggleMinimap,
    /// Show, or no longer, what the project's tree leaves out in the Files
    /// view: ignored files and folders (`app::leftout`).
    ToggleIgnoredFiles,
    /// [`WindowMsg::ToggleIgnoredFiles`] asked for by name, away from the
    /// Files view (the command palette): with that view brought forward,
    /// where its rows come and go.
    IgnoredFilesAsked,
    /// Toggle the caret line's blame, past its end.
    ToggleInlineBlame,
    /// Toggle the lines down the code's indentation.
    ToggleIndentGuides,
    /// Toggle code info showing when the pointer rests on a word
    /// ([`crate::App::peek_on_rest`]).
    TogglePeekOnRest,
    /// A file picker could not be shown ([`crate::app::tasks::NoDialog`]).
    NoFileDialog,
    /// Open / close the app menu of Windows and Linux (the top bar's ☰).
    ToggleAppMenu,
    /// Open / close the reader's View menu (the file tools' View ▾).
    ToggleViewMenu,
    /// Open / close the sidebar's More views menu (the ⋯ after its views).
    ToggleViewsMenu,
    /// The Files view's filter changed.
    FileFilterChanged(String),
    /// Enter in the Files view's filter: open the first file it lists.
    FileFilterSubmitted,
    /// Escape in the Files view's filter, while it has the keyboard: clear
    /// it (see `ui::escape_clears`).
    FileFilterEscaped,
    /// Maximize the window, or make it a window again (Windows and Linux).
    ToggleMaximize,
    /// The reading panel's view picked.
    MarginTabPicked(MarginTab),
    /// ↓ in the Files view's filter, while it has the keyboard: the
    /// keyboard goes down to the tree (`ui::escape_clears`).
    FileFilterDown,
    /// Tab gave the keys to another input box of the window (`ui::jump`).
    InputTabbed,
    /// The pointer pressed: the keyboard's ring is put away.
    RingEnd,
    /// The keyboard's ring is on another row of its menu now: what pressing
    /// it sends, and what it is called, as it said when built.
    RingMoved(Option<Box<Message>>, Option<String>),
    /// The pointer pressed while jump mode's codes are up: they are put
    /// away, the pointer having the window now.
    JumpEnd,
    /// The code of a field typed (`ui::jump`): the field — by its place
    /// among the window's — takes the keys, as a click on it gives them.
    JumpField(usize),
    /// The code typed of a field of a menu dropped over the window (its
    /// search), by its id: it takes the keys.
    JumpFocus(iced::widget::Id),
    /// The code typed of the Files view's tree as a whole
    /// (`ui::jump::panel`): it takes the keys, on the row they rest on.
    JumpTree,
    /// A key the Files view's tree took, while it has the keyboard
    /// (`ui::tree_keys`).
    TreeKey(TreeKey),
    /// The Files view's tree has the keyboard now, or no longer.
    TreeFocused(bool),
    /// A press on the Files view's tree: the keys are its, but the row they
    /// rest on is not ringed — the ring is for the keyboard, as a focus
    /// ring is only where keys moved it (`:focus-visible`).
    TreePointed,
    /// The Files view's tree scrolled: where it is, and how much of it
    /// shows.
    FilesTreeScrolled {
        offset: f32,
        height: f32,
    },
    /// Whether the window is maximized now, for its button to show.
    MaximizedIs(bool),
    /// Whether the window system composites the window over the desktop
    /// now, for its corners (`app::corners`).
    Composited(bool),
    /// Whether iced draws the window with its software renderer, as the
    /// window's own view finds it drawn (`ui::placed::watch_overlays`).
    SoftwareRenderer(bool),
}

/// The guided tour.
#[derive(Debug, Clone)]
pub enum TutorialMsg {
    /// The tour, asked for: the sheet that gets it ready first.
    Start,
    /// The sample is written, and looked at — or could not be.
    SampleWritten(Result<(crate::app::tour_sample::Placed, crate::app::setup::Census), String>),
    /// The sample, which could not be written, written again.
    RetrySample,
    /// The sheet's way to what a step needs: Settings, at its page.
    SetUp(SettingsPage),
    /// Semantic search, passed over for this tour.
    SkipEmbeddings,
    /// The sheet, closed: no tour.
    PrepClose,
    /// The sheet's Start the Tour.
    Go,
    /// Open a window and begin the tour in it: taken by the shell.
    InNewWindow(crate::app::tutorial::TourStart),
    /// Open the sample in this window, and begin the tour once it is open.
    BeginIn(crate::app::tutorial::TourStart),
    /// Begin the tour, on the sample now open.
    Begin,
    /// Move the tutorial by `delta` steps (+1 next, -1 back); past the end ends it.
    Step(i32),
    /// Go to this step of the tour (a chapter's first).
    GoTo(usize),
    /// Open the code's menu at the caret: the tour's own, for the step
    /// about a row of it.
    CodeMenu,
    /// Time Travel, begun on the function at the caret as this commit left
    /// it: the tour's own, for the step about it.
    Past(String),
    /// End the tutorial.
    Exit,
}

impl Message {
    /// What `dispatch` checks this message against before any handler sees
    /// it: the stamp of an async result, the transport instance of a
    /// transport event, or `None` for a message that is not the answer to
    /// anything in flight (a user action, a window event, a window-level
    /// result such as the updater's or the server-store listing). Each
    /// feature classifies its own messages, exhaustively.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            Message::Server(m) => m.origin(),
            Message::Connect(m) => m.origin(),
            Message::Project(m) => m.origin(),
            Message::Watch(m) => m.origin(),
            Message::Editor(m) => m.origin(),
            Message::Hover(m) => m.origin(),
            Message::Nav(m) => m.origin(),
            Message::Reading(m) => m.origin(),
            Message::Calls(m) => m.origin(),
            Message::History(m) => m.origin(),
            Message::Flow(m) => m.origin(),
            Message::Graph(m) => m.origin(),
            Message::Explain(m) => m.origin(),
            Message::Content(m) => m.origin(),
            Message::Overview(m) => m.origin(),
            Message::Walk(m) => m.origin(),
            Message::Semantic(m) => m.origin(),
            Message::Ask(m) => m.origin(),
            Message::Integrations(m) => m.origin(),
            Message::Languages(m) => m.origin(),
            Message::TimeTravel(m) => m.origin(),
            Message::Debug(m) => m.origin(),
            Message::Lsp(m) => m.origin(),
            Message::Docs(m) => m.origin(),
            Message::Glossary(m) => m.origin(),
            Message::Settings(m) => m.origin(),
            Message::Updater(m) => m.origin(),
            Message::Usage(m) => m.origin(),
            Message::Window(m) => m.origin(),
            Message::Tutorial(m) => m.origin(),
            Message::Voice(m) => m.origin(),
            Message::Fake(m) => m.origin(),
            Message::Plugin(m) => m.origin(),
            Message::Proof(m) => m.origin(),
            Message::Weak(m) => m.origin(),
            Message::Arch(m) => m.origin(),
            Message::Road(m) => m.origin(),
            Message::Terminal(m) => m.origin(),
            Message::Picker(_) => None,
            Message::Tick
            | Message::Noop
            | Message::Placed { .. }
            | Message::Armed(..)
            | Message::QuestionWake
            | Message::OverlayOpen(..) => None,
        }
    }
}

impl ServerMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            ServerMsg::RegisterProcFeed { stamp, .. } | ServerMsg::ResendNotReady { stamp, .. } => {
                Some(Origin::Stamped(stamp))
            }
            ServerMsg::Connected { conn, .. }
            | ServerMsg::Unavailable { conn, .. }
            | ServerMsg::HostKeyUnknown { conn, .. }
            | ServerMsg::HostKeyChanged { conn, .. }
            | ServerMsg::Event { conn, .. }
            | ServerMsg::Disconnected { conn, .. } => Some(Origin::Transport(*conn)),
        }
    }
}

impl ConnectMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            ConnectMsg::Open
            | ConnectMsg::Close
            | ConnectMsg::Field(..)
            | ConnectMsg::PickIdentity
            | ConnectMsg::IdentityPicked(..)
            | ConnectMsg::ToggleAiKeys(..)
            | ConnectMsg::RevokeAiKeys
            | ConnectMsg::Submit
            | ConnectMsg::TrustHost { .. }
            | ConnectMsg::TrustCancel
            | ConnectMsg::ForgetHostKey { .. }
            | ConnectMsg::ToSaved { .. }
            | ConnectMsg::RemoveSaved { .. }
            | ConnectMsg::Disconnect
            | ConnectMsg::BrowseTo(..)
            | ConnectMsg::OpenHere => None,
        }
    }
}

impl ProjectMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            ProjectMsg::ScanDone { stamp, .. }
            | ProjectMsg::StateLoaded { stamp, .. }
            | ProjectMsg::TreeUpdated { stamp, .. }
            | ProjectMsg::MissingSetupFound { stamp, .. }
            | ProjectMsg::GitStatusRead { stamp, .. }
            | ProjectMsg::LeftOutRead { stamp, .. }
            | ProjectMsg::HeadRead { stamp, .. } => Some(Origin::Stamped(stamp)),
            ProjectMsg::OpenFolderPressed
            | ProjectMsg::FolderPicked(..)
            | ProjectMsg::OpenInstead(..)
            | ProjectMsg::RecentRead(..)
            | ProjectMsg::CloseFolder
            | ProjectMsg::ForgetRecent(..)
            | ProjectMsg::ConsentAllowed(..)
            | ProjectMsg::OpenWithoutSetup(..)
            | ProjectMsg::ConsentDenied(..)
            | ProjectMsg::SetupShow(..)
            | ProjectMsg::SetupCounted { .. }
            | ProjectMsg::SetupReveal(..)
            | ProjectMsg::SetupServers(..)
            | ProjectMsg::SetupExplain(..)
            | ProjectMsg::SetupLanguage(..)
            | ProjectMsg::SetupApply
            | ProjectMsg::SetUpMissing
            | ProjectMsg::SetupClose
            | ProjectMsg::ToggleDir(..)
            | ProjectMsg::FolderFound(..)
            | ProjectMsg::TreeMenuFor { .. }
            | ProjectMsg::TreeMenuAt { .. }
            | ProjectMsg::TreeMenuClosed
            | ProjectMsg::TreeMenuAct(..) => None,
        }
    }
}

impl WatchMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            WatchMsg::SymbolIndexDone { stamp, .. }
            | WatchMsg::StructureBuilt { stamp, .. }
            | WatchMsg::FilesRehashed { stamp, .. }
            | WatchMsg::FilesIndexed { stamp, .. } => Some(Origin::Stamped(stamp)),
        }
    }
}

impl EditorMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            EditorMsg::FileLoaded { stamp, .. }
            | EditorMsg::LookedUp { stamp, .. }
            | EditorMsg::HeldOpenFailed { stamp, .. }
            | EditorMsg::Highlighted { stamp, .. }
            | EditorMsg::GitInfoLoaded { stamp, .. }
            | EditorMsg::DiffLoaded { stamp, .. } => Some(Origin::Stamped(stamp)),
            EditorMsg::OpenRel { .. }
            | EditorMsg::OpenAbs { .. }
            | EditorMsg::OpenHit { .. }
            // What is decoded for a pane names the read it is of: of a
            // project since left, it finds no pane to land in.
            | EditorMsg::PictureDecoded { .. }
            | EditorMsg::PdfOpened { .. }
            | EditorMsg::PdfPageDrawn { .. }
            | EditorMsg::Data(..)
            | EditorMsg::DataRead { .. }
            | EditorMsg::TextRead { .. }
            | EditorMsg::MediaRoom { .. }
            | EditorMsg::Sync(..)
            | EditorMsg::PictureZoom(..)
            | EditorMsg::RevealFile(..)
            | EditorMsg::OpenInApp(..)
            | EditorMsg::Scrolled(..)
            | EditorMsg::ViewMeasured { .. }
            | EditorMsg::PaneFocused(..)
            | EditorMsg::PaneKeys(..)
            | EditorMsg::ToggleSplit
            | EditorMsg::ClosePane(..)
            | EditorMsg::SelectStart { .. }
            | EditorMsg::SelectDrag { .. }
            | EditorMsg::DragScrolled { .. }
            | EditorMsg::SelectEnd
            | EditorMsg::SelectAll
            | EditorMsg::CopySelection
            | EditorMsg::FoldToggle { .. }
            | EditorMsg::MinimapScrolled { .. }
            | EditorMsg::ReaderScrolled(..)
            | EditorMsg::ToggleDiff
            | EditorMsg::OutlineJump(..)
            | EditorMsg::FontSizeDelta(..)
            | EditorMsg::FontSizeReset
            | EditorMsg::KeyPressed(..)
            | EditorMsg::RunAction(..)
            | EditorMsg::ModifiersChanged(..)
            | EditorMsg::FindOpened
            | EditorMsg::FindQueryChanged(..)
            | EditorMsg::FindToggle(..)
            | EditorMsg::FindStep(..)
            | EditorMsg::FindSubmitted
            | EditorMsg::FindClosed
            | EditorMsg::SkimFile
            | EditorMsg::ScrollPages(..)
            | EditorMsg::ScrollLines(..)
            | EditorMsg::MoveCaret(..)
            | EditorMsg::FoldAll(..)
            | EditorMsg::FoldHere
            | EditorMsg::GotoLineNumber(..)
            | EditorMsg::NbToggleOutputs { .. }
            | EditorMsg::NbExpandAll { .. }
            | EditorMsg::ToggleMarkdownSource(..)
            | EditorMsg::PageMade { .. }
            | EditorMsg::PageRead(..)
            | EditorMsg::PagePressed { .. }
            | EditorMsg::PageBeside(..)
            | EditorMsg::PageLink { .. }
            | EditorMsg::PageCopy { .. }
            | EditorMsg::PageFold { .. } => None,
        }
    }
}

impl HoverMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            HoverMsg::Dwell { stamp, .. }
            | HoverMsg::Answered { stamp, .. }
            | HoverMsg::InDocument { stamp, .. }
            | HoverMsg::GutterDue { stamp, .. }
            | HoverMsg::Left { stamp, .. }
            | HoverMsg::InsightAnswered { stamp, .. } => Some(Origin::Stamped(stamp)),
            HoverMsg::Gutter { .. }
            | HoverMsg::ContextMenuOpened { .. }
            | HoverMsg::RunMarkClicked { .. }
            | HoverMsg::ContextMenuClosed
            | HoverMsg::ContextGoto(..)
            | HoverMsg::Requested { .. }
            | HoverMsg::Cleared
            | HoverMsg::Pin(..)
            | HoverMsg::Insight
            | HoverMsg::InsightAtCursor
            | HoverMsg::InsightOf(_)
            | HoverMsg::InsightClose
            | HoverMsg::InsightOpenDefinition => None,
        }
    }
}

impl NavMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            NavMsg::SearchDone { stamp, .. }
            | NavMsg::SearchSettled { stamp, .. }
            | NavMsg::DefinitionResult { stamp, .. }
            | NavMsg::ReferencesResult { stamp, .. }
            | NavMsg::LocationPreviews { stamp, .. }
            | NavMsg::PreviewsStyled { stamp, .. }
            | NavMsg::CallSiteFound { stamp, .. } => Some(Origin::Stamped(stamp)),
            NavMsg::SearchQueryChanged(..)
            | NavMsg::ListingClosed
            | NavMsg::SearchSubmitted
            | NavMsg::SearchToggle(..)
            | NavMsg::SearchIncludeChanged(..)
            | NavMsg::SearchExcludeChanged(..)
            | NavMsg::FinderOpened(..)
            | NavMsg::FinderClosed
            | NavMsg::FinderQueryChanged(..)
            | NavMsg::FinderPick { .. }
            | NavMsg::FinderConfirm
            | NavMsg::PaletteOpened
            | NavMsg::PaletteRun(..)
            | NavMsg::PaletteSuggestion(..)
            | NavMsg::GotoLineRequested
            | NavMsg::JumpToCall { .. } => None,
        }
    }
}

impl ReadingMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            ReadingMsg::NoteAtCaret
            | ReadingMsg::NoteFromMenu
            | ReadingMsg::UnderstoodFromMenu
            | ReadingMsg::LineNoteRemove { .. }
            | ReadingMsg::LineNoteEdit(..)
            | ReadingMsg::LineNoteInput(..)
            | ReadingMsg::LineNoteSave
            | ReadingMsg::LineNoteCancel
            | ReadingMsg::NotesSearch(..)
            | ReadingMsg::NotesLevel(..)
            | ReadingMsg::OutlineSearch(..)
            | ReadingMsg::OutlineSubmitted
            | ReadingMsg::OutlineGo(..)
            | ReadingMsg::OutlineScrolled(..)
            | ReadingMsg::TrailSearch(..)
            | ReadingMsg::ProgressSearch(..)
            | ReadingMsg::ProgressLevel(..)
            | ReadingMsg::ProgressFilter(..)
            | ReadingMsg::ProgressScrolled(..)
            | ReadingMsg::ProblemsSearch(..)
            | ReadingMsg::ProblemsLevel(..)
            | ReadingMsg::ProblemsFilter(..)
            | ReadingMsg::ProblemsShow
            | ReadingMsg::ProblemOpen { .. }
            | ReadingMsg::ProblemStep(..)
            | ReadingMsg::NoteToggleUnderstood { .. }
            | ReadingMsg::NoteEditStart { .. }
            | ReadingMsg::NoteEditInput(..)
            | ReadingMsg::NoteEditSave
            | ReadingMsg::NoteEditCancel
            | ReadingMsg::NoteRemove { .. }
            | ReadingMsg::NoteJump { .. }
            | ReadingMsg::GoBack
            | ReadingMsg::GoForward
            | ReadingMsg::HistoryJump { .. }
            | ReadingMsg::TrailToggleCollapse { .. }
            | ReadingMsg::HistoryClear
            | ReadingMsg::HistoryRestore
            | ReadingMsg::TrailSaved { .. }
            | ReadingMsg::TargetSelected(..) => None,
        }
    }
}

impl HistoryMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            HistoryMsg::Loaded { stamp, .. }
            | HistoryMsg::DetailRead { stamp, .. }
            | HistoryMsg::TipRead { stamp, .. }
            | HistoryMsg::FacesHome { stamp, .. }
            | HistoryMsg::FacesLooked { stamp, .. }
            | HistoryMsg::FaceCame { stamp, .. } => Some(Origin::Stamped(stamp)),
            HistoryMsg::Show { .. }
            | HistoryMsg::Query(_)
            | HistoryMsg::QuerySettled(_)
            | HistoryMsg::AllBranches(_)
            | HistoryMsg::More
            | HistoryMsg::Scrolled { .. }
            | HistoryMsg::Toggle(_)
            | HistoryMsg::ToggleChanges
            | HistoryMsg::OpenAt { .. }
            | HistoryMsg::OpenChanged(_)
            | HistoryMsg::CopyId(_)
            | HistoryMsg::Watch => None,
        }
    }
}

impl CallsMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            CallsMsg::Prepared { stamp, .. }
            | CallsMsg::Children { stamp, .. }
            | CallsMsg::Settled { stamp, .. }
            | CallsMsg::Rested { stamp, .. }
            | CallsMsg::NotTraced { stamp, .. } => Some(Origin::Stamped(stamp)),
            CallsMsg::Requested
            | CallsMsg::FromMenu
            | CallsMsg::OfFunction
            | CallsMsg::Open { .. }
            | CallsMsg::ExpandNode { .. }
            | CallsMsg::Direction
            | CallsMsg::ExpandAll => None,
        }
    }
}

impl GraphMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            GraphMsg::RemoteTsConfigsLoaded { stamp, .. }
            | GraphMsg::ImportGraphUpdated { stamp, .. }
            | GraphMsg::ProjectCallsBuilt { stamp, .. }
            | GraphMsg::MapsBuilt { stamp, .. }
            | GraphMsg::ChurnLoaded { stamp, .. }
            | GraphMsg::GraphLaidOut { stamp, .. }
            | GraphMsg::RefineWaitOver { stamp, .. }
            | GraphMsg::RefineProgress { stamp, .. }
            | GraphMsg::ProjectCallsRefined { stamp, .. } => Some(Origin::Stamped(stamp)),
            GraphMsg::ImportExpand { .. }
            | GraphMsg::ImportDirection
            | GraphMsg::ImportOpen { .. }
            | GraphMsg::ToggleImportNote(..)
            | GraphMsg::ImportExpandAll
            | GraphMsg::OpenOverlay(..)
            | GraphMsg::CloseOverlay
            | GraphMsg::OverlayOpenImports(..)
            | GraphMsg::OverlayOpenAt { .. }
            | GraphMsg::OverlayViewToggle
            | GraphMsg::Toggle3D
            | GraphMsg::ToggleSpin
            | GraphMsg::ToggleHeat
            | GraphMsg::Picked(..)
            | GraphMsg::GoTo(..)
            | GraphMsg::FitView
            | GraphMsg::Search(_)
            | GraphMsg::SearchStep(_)
            | GraphMsg::SelectMap(..)
            | GraphMsg::ToggleLanguage(..)
            | GraphMsg::RefineProjectCalls => None,
        }
    }
}

impl ExplainMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            ExplainMsg::Progress { stamp, .. }
            | ExplainMsg::Done { stamp, .. }
            | ExplainMsg::BlocksExplained { stamp, .. }
            | ExplainMsg::Persisted { stamp, .. } => Some(Origin::Stamped(stamp)),
            ExplainMsg::FromMenu
            | ExplainMsg::Project
            | ExplainMsg::Refresh
            | ExplainMsg::Cancel
            | ExplainMsg::RefreshAll
            | ExplainMsg::Show(..)
            | ExplainMsg::Explain(..)
            | ExplainMsg::ReexplainNode
            | ExplainMsg::Caret
            | ExplainMsg::ToggleBlocks
            | ExplainMsg::Blocks(..) => None,
        }
    }
}

impl ContentMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            ContentMsg::SvgsGenerated { stamp, .. } => Some(Origin::Stamped(stamp)),
            // A formula's picture is the same in every project.
            ContentMsg::FormulasDrawn { .. }
            | ContentMsg::OpenLink(..)
            | ContentMsg::Copy(_)
            | ContentMsg::WebPicture { .. } => None,
        }
    }
}

impl OverviewMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            OverviewMsg::StatsDone { stamp, .. } | OverviewMsg::Done { stamp, .. } => {
                Some(Origin::Stamped(stamp))
            }
            OverviewMsg::Show
            | OverviewMsg::Generate
            | OverviewMsg::RegenMenu(_)
            | OverviewMsg::RegenLanguage(_)
            | OverviewMsg::Regenerate
            | OverviewMsg::ShowStats
            | OverviewMsg::ToggleAllLanguages
            | OverviewMsg::Close => None,
        }
    }
}

/// The FLOW tab: tracing where a value comes from and where it goes.
#[derive(Debug, Clone)]
pub enum FlowMsg {
    /// Trace the identifier under the context menu.
    FromMenu,
    /// Trace the identifier under the cursor of the active pane (the "Trace
    /// value at cursor" action, ⌘⇧V by default).
    AtCursor,
    /// The language server's definition and references of the traced
    /// identifier arrived (or did not).
    Found {
        stamp: Stamp,
        token: u64,
        /// The traced identifier.
        symbol: String,
        result: Result<(Vec<lsp::client::Target>, Vec<lsp::client::Target>), String>,
    },
    /// The text of the lines the trace's occurrences are on, by node id,
    /// read off disk (the open panes' lines were known already).
    Lines {
        stamp: Stamp,
        token: u64,
        lines: Vec<(usize, String)>,
    },
    /// Follow a `Passed` node into the callee's parameter.
    Expand { token: u64, id: usize },
    /// The callee's parameter was resolved (its name, where it is declared)
    /// and its references found: the node's children.
    Expanded {
        stamp: Stamp,
        token: u64,
        id: usize,
        result: Result<crate::app::flow::Followed, String>,
    },
    /// Fold or unfold a node with children.
    Toggle { token: u64, id: usize },
    /// A traced file changed a moment ago ([`App::sync_flow`]): the trace
    /// is made again, unless the wait `token` names was overtaken.
    Settled { stamp: Stamp, token: u64 },
    /// What is typed in the view's search, of its places.
    Search(String),
    /// Forget the trace.
    Clear,
}

impl FlowMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            FlowMsg::Found { stamp, .. }
            | FlowMsg::Lines { stamp, .. }
            | FlowMsg::Settled { stamp, .. }
            | FlowMsg::Expanded { stamp, .. } => Some(Origin::Stamped(stamp)),
            FlowMsg::FromMenu
            | FlowMsg::AtCursor
            | FlowMsg::Expand { .. }
            | FlowMsg::Toggle { .. }
            | FlowMsg::Search(..)
            | FlowMsg::Clear => None,
        }
    }
}

impl WalkMsg {
    /// What generates the tour of `scope` again: a change review re-runs
    /// the diff, a run's tour narrates the last run, any other is generated
    /// anew.
    pub(crate) fn again(scope: &str) -> WalkMsg {
        if scope.starts_with("@diff") {
            WalkMsg::GenerateDiff
        } else if scope.starts_with("@trace ") {
            WalkMsg::GenerateTrace
        } else {
            WalkMsg::Generate(scope.to_string())
        }
    }

    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            WalkMsg::Done { stamp, .. } | WalkMsg::Unnarrated { stamp, .. } => {
                Some(Origin::Stamped(stamp))
            }
            WalkMsg::Generate(..)
            | WalkMsg::GenerateDiff
            | WalkMsg::GenerateTrace
            | WalkMsg::Regenerate(..)
            | WalkMsg::Delete(..)
            | WalkMsg::ForgetFailure
            | WalkMsg::Cancel
            | WalkMsg::Open(..)
            | WalkMsg::Back
            | WalkMsg::ToggleMode
            | WalkMsg::Goto { .. }
            | WalkMsg::Step(..)
            | WalkMsg::ClearRecord(..)
            | WalkMsg::InputChanged(..)
            | WalkMsg::ResizeNarration(..) => None,
        }
    }
}

impl SemanticMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            SemanticMsg::IndexBuilt { stamp, .. }
            | SemanticMsg::IndexMerged { stamp, .. }
            | SemanticMsg::Results { stamp, .. } => Some(Origin::Stamped(stamp)),
            SemanticMsg::BuildIndex
            | SemanticMsg::QueryChanged(..)
            | SemanticMsg::Search
            | SemanticMsg::OpenNode(..) => None,
        }
    }
}

impl AskMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            AskMsg::Retrieved { stamp, .. }
            | AskMsg::ContextReady { stamp, .. }
            | AskMsg::Delta { stamp, .. }
            | AskMsg::Draft { stamp, .. }
            | AskMsg::DraftEnd { stamp, .. }
            | AskMsg::StreamEnded { stamp, .. }
            | AskMsg::AgentStepped { stamp, .. }
            | AskMsg::AgentTurnEnded { stamp, .. }
            | AskMsg::McpGathered { stamp, .. }
            | AskMsg::AgentToolCalled { stamp, .. }
            | AskMsg::McpToolDone { stamp, .. }
            | AskMsg::AcpReady { stamp, .. }
            | AskMsg::AcpSession { stamp, .. }
            | AskMsg::AcpEvent { stamp, .. }
            | AskMsg::AcpTurnEnded { stamp, .. }
            | AskMsg::AcpOptionSet { stamp, .. }
            | AskMsg::AcpCancelOverdue { stamp, .. }
            | AskMsg::SuggestionsCame { stamp, .. } => Some(Origin::Stamped(stamp)),
            AskMsg::Toggle
            | AskMsg::Open
            | AskMsg::Expand
            | AskMsg::Shrink
            | AskMsg::Hide
            | AskMsg::NewSession
            | AskMsg::SessionsMenu(..)
            | AskMsg::SessionsQuery(..)
            | AskMsg::OpenFirstFound
            | AskMsg::SwitchSession(..)
            | AskMsg::DeleteSession(..)
            | AskMsg::Close
            | AskMsg::InputChanged(..)
            | AskMsg::Edit(..)
            | AskMsg::Submit
            | AskMsg::Suggested(..)
            | AskMsg::AskAgain(..)
            | AskMsg::Stop
            | AskMsg::SendQueuedNow(..)
            | AskMsg::DropQueued(..)
            | AskMsg::Clear
            | AskMsg::Unpin(..)
            | AskMsg::PinGoto(..)
            | AskMsg::AboutSelection
            | AskMsg::Approve { .. }
            | AskMsg::AnswersPage { .. }
            | AskMsg::PickAgent(..)
            | AskMsg::AcpOption { .. } => None,
        }
    }
}

impl TimeTravelMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            TimeTravelMsg::BlameWhyDone { stamp, .. }
            | TimeTravelMsg::Ready { stamp, .. }
            | TimeTravelMsg::Step { stamp, .. }
            | TimeTravelMsg::WhyDone { stamp, .. }
            | TimeTravelMsg::StoryDone { stamp, .. }
            | TimeTravelMsg::MarginHistory { stamp, .. } => Some(Origin::Stamped(stamp)),
            TimeTravelMsg::WhyIsThisHere
            | TimeTravelMsg::StartAt { .. }
            | TimeTravelMsg::BlameWhyClose
            | TimeTravelMsg::BlameWhyAgain
            | TimeTravelMsg::Start { .. }
            | TimeTravelMsg::Goto(..)
            | TimeTravelMsg::Scrolled(..)
            | TimeTravelMsg::SelectStart { .. }
            | TimeTravelMsg::SelectDrag { .. }
            | TimeTravelMsg::ToggleScope
            | TimeTravelMsg::Why
            | TimeTravelMsg::HideReading
            | TimeTravelMsg::WhyOf { .. }
            | TimeTravelMsg::Story
            | TimeTravelMsg::Exit => None,
        }
    }
}

impl DebugMsg {
    /// The run a message from the debug adapter's side belongs to; `None`
    /// for the reader's own (a press, a key), which is the run on screen's.
    pub fn run(&self) -> Option<u64> {
        match self {
            DebugMsg::DapStarted { run, .. }
            | DebugMsg::DapChildStarted { run, .. }
            | DebugMsg::DapEvent { run, .. }
            | DebugMsg::DapChildEvent { run, .. }
            | DebugMsg::DapStopInspected { run, .. }
            | DebugMsg::DapControlFailed { run, .. }
            | DebugMsg::DapControlled { run, .. }
            | DebugMsg::DapBreakpointsAnswered { run, .. }
            | DebugMsg::DapConfigured { run, .. }
            | DebugMsg::WatchesEvaluated { run, .. }
            | DebugMsg::VarChildren { run, .. }
            | DebugMsg::BuildFailed { run, .. }
            | DebugMsg::Failed { run, .. }
            | DebugMsg::ChildFailed { run, .. }
            | DebugMsg::NoDebuggerThere { run, .. }
            | DebugMsg::RunsAlone { run, .. }
            | DebugMsg::NeedsInstall { run, .. } => Some(*run),
            _ => None,
        }
    }

    /// Whether this is a stop of the program: a run paused at one comes on
    /// screen — unless the one on screen is paused too, being read.
    pub fn is_stop(&self) -> bool {
        matches!(
            self,
            DebugMsg::DapEvent {
                event: crate::dap::DapEvent::Stopped(_),
                ..
            } | DebugMsg::DapChildEvent {
                event: crate::dap::DapEvent::Stopped(_),
                ..
            }
        )
    }

    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    /// `AdapterInstalled` carries a stamp but is not checked here: the install
    /// it reports is global and is announced whatever the project, and only
    /// its follow-up (starting the session) is project-scoped, which its
    /// handler decides from the stamp.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            DebugMsg::DapStarted { stamp, .. }
            | DebugMsg::DapChildStarted { stamp, .. }
            | DebugMsg::DapEvent { stamp, .. }
            | DebugMsg::DapChildEvent { stamp, .. }
            | DebugMsg::DapStopInspected { stamp, .. }
            | DebugMsg::DapControlFailed { stamp, .. }
            | DebugMsg::DapControlled { stamp, .. }
            | DebugMsg::DapBreakpointsAnswered { stamp, .. }
            | DebugMsg::DapConfigured { stamp, .. }
            | DebugMsg::WatchesEvaluated { stamp, .. }
            | DebugMsg::VarChildren { stamp, .. }
            | DebugMsg::BuildFailed { stamp, .. }
            | DebugMsg::Failed { stamp, .. }
            | DebugMsg::ChildFailed { stamp, .. }
            | DebugMsg::NoDebuggerThere { stamp, .. }
            | DebugMsg::RunsAlone { stamp, .. }
            | DebugMsg::NeedsInstall { stamp, .. } => Some(Origin::Stamped(stamp)),
            DebugMsg::Start
            | DebugMsg::Run
            | DebugMsg::Choose { .. }
            | DebugMsg::ChooserClose
            | DebugMsg::RunChoice { .. }
            | DebugMsg::Configure { .. }
            | DebugMsg::ConfigureRan
            | DebugMsg::ConfigNew
            | DebugMsg::ConfigField(..)
            | DebugMsg::ConfigSave
            | DebugMsg::ConfigCancel
            | DebugMsg::ConfigRemove
            | DebugMsg::RunTest { .. }
            | DebugMsg::RunMain { .. }
            | DebugMsg::RunLake(..)
            | DebugMsg::RunScript { .. }
            | DebugMsg::Control(..)
            | DebugMsg::Stop
            | DebugMsg::ShowTab(..)
            | DebugMsg::CloseTab(..)
            | DebugMsg::Again
            | DebugMsg::BreakpointToggle { .. }
            | DebugMsg::ToggleBreakpointFromMenu
            | DebugMsg::ConditionalBreakpointFromMenu
            | DebugMsg::BpConditionInput(..)
            | DebugMsg::BpConditionSet
            | DebugMsg::BpConditionCancel
            | DebugMsg::BpConditionRemove
            | DebugMsg::WatchInput(..)
            | DebugMsg::ProgramInput(..)
            | DebugMsg::ProgramInputSent
            | DebugMsg::WatchAdd
            | DebugMsg::WatchRemoveExpr(..)
            | DebugMsg::ToggleVar(..)
            | DebugMsg::ToggleHoverEval
            | DebugMsg::AdapterInstalled { .. } => None,
        }
    }
}

impl LspMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            LspMsg::InlayHintsLoaded { stamp, .. }
            | LspMsg::StartResult { stamp, .. }
            | LspMsg::DownloadResult { stamp, .. }
            | LspMsg::Fetched { stamp, .. }
            | LspMsg::Staged { stamp, .. }
            | LspMsg::FoundOnPath { stamp, .. }
            | LspMsg::RustSrcFound { stamp, .. }
            | LspMsg::RustSrcAdded { stamp, .. }
            | LspMsg::PanelListed { stamp, .. } => Some(Origin::Stamped(stamp)),
            LspMsg::ConsentAllowed(..)
            | LspMsg::CommandAllowed(..)
            | LspMsg::CommandDismissed(..)
            | LspMsg::ConsentDismissed(..)
            | LspMsg::ConsentUsePath(..)
            | LspMsg::Removed { .. }
            | LspMsg::ToggleInlayHints
            | LspMsg::TogglePanel
            | LspMsg::Restart(..)
            | LspMsg::AddRustSrc
            | LspMsg::Remove { .. }
            | LspMsg::OutsideLook
            | LspMsg::DownloadFor(..) => None,
        }
    }
}

/// The Glossary page: the project's terms and their one-line definitions.
#[derive(Debug, Clone)]
pub enum GlossaryMsg {
    /// Show the page (the ⋯ menu's Glossary row).
    Open,
    /// Leave the page for the code.
    Close,
    /// What the page's search box holds changed.
    Searched(String),
    /// Its list was scrolled, to this far under its top.
    Scrolled(f32),
}

impl GlossaryMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            GlossaryMsg::Open
            | GlossaryMsg::Close
            | GlossaryMsg::Searched(..)
            | GlossaryMsg::Scrolled(..) => None,
        }
    }
}

impl DocsMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            DocsMsg::ToggleFile(..)
            | DocsMsg::FilterChanged(..)
            | DocsMsg::ToggleShowAll
            | DocsMsg::ToggleGrouping
            | DocsMsg::Select { .. }
            | DocsMsg::ViewFromMenu
            | DocsMsg::ClosePage => None,
        }
    }
}

impl SettingsMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            SettingsMsg::SetThemePref(..)
            | SettingsMsg::TestConnection
            | SettingsMsg::TestSavedConnection
            | SettingsMsg::Fix(..)
            | SettingsMsg::ConnectionTested { .. }
            | SettingsMsg::SetLanguage(..)
            | SettingsMsg::SystemAppearanceChanged
            | SettingsMsg::ThemeResynced
            | SettingsMsg::SetThemeVariant { .. }
            | SettingsMsg::EmbedKeyChanged(..)
            | SettingsMsg::EmbedModelChanged(..)
            | SettingsMsg::EmbedBaseUrlChanged(..)
            | SettingsMsg::EmbedHere(..)
            | SettingsMsg::DownloadEmbedModel
            | SettingsMsg::CancelEmbedDownload
            | SettingsMsg::EmbedDownloadProgress { .. }
            | SettingsMsg::EmbedDownloaded(..)
            | SettingsMsg::RemoveEmbedModel
            | SettingsMsg::EmbedModelRemoved(..)
            | SettingsMsg::Open
            | SettingsMsg::OpenAt(..)
            | SettingsMsg::NeedKey
            | SettingsMsg::Close
            | SettingsMsg::Discard
            | SettingsMsg::Page(..)
            | SettingsMsg::ShortcutsFilter(..)
            | SettingsMsg::ShortcutsFilterEscaped
            | SettingsMsg::ListModels
            | SettingsMsg::ModelsListed { .. }
            | SettingsMsg::ProviderPicked(..)
            | SettingsMsg::KeyChanged(..)
            | SettingsMsg::ModelChanged(..)
            | SettingsMsg::BaseUrlChanged(..)
            | SettingsMsg::Saved => None,
        }
    }
}

impl UsageMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            UsageMsg::Read(..)
            | UsageMsg::Written(..)
            | UsageMsg::RefreshBalance
            | UsageMsg::BalanceRead(..)
            | UsageMsg::OpenBilling
            | UsageMsg::Price(..)
            | UsageMsg::ResetPrice
            | UsageMsg::EditPrices(..)
            | UsageMsg::PriceSaved(..)
            | UsageMsg::KeepFresh(..)
            | UsageMsg::SuggestQuestions(..)
            | UsageMsg::PricesFetched(..) => None,
        }
    }
}

impl UpdaterMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            UpdaterMsg::Check
            | UpdaterMsg::Checked { .. }
            | UpdaterMsg::BannerDismissed
            | UpdaterMsg::ShowNotes
            | UpdaterMsg::CloseNotes
            | UpdaterMsg::InstallStart
            | UpdaterMsg::CancelDownload
            | UpdaterMsg::DownloadProgress { .. }
            | UpdaterMsg::Downloaded { .. }
            | UpdaterMsg::Installed(..)
            | UpdaterMsg::SetAuto(..) => None,
        }
    }
}

impl WindowMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            WindowMsg::SidebarTabPicked(..)
            | WindowMsg::ScrollPage(..)
            | WindowMsg::ToggleLeftSidebar
            | WindowMsg::ToggleRightPanel
            | WindowMsg::Resized(..)
            | WindowMsg::Moved
            | WindowMsg::TitleBarDragged
            | WindowMsg::ResizeDragged(..)
            | WindowMsg::FocusChanged(..)
            | WindowMsg::ControlsHover(..)
            | WindowMsg::StatusHover(..)
            | WindowMsg::DismissFailure
            | WindowMsg::RetryFailure
            | WindowMsg::Close
            | WindowMsg::NewWindow
            | WindowMsg::Minimize
            | WindowMsg::ToggleFullscreen
            | WindowMsg::ModeIs(..)
            | WindowMsg::ResizeSidebar(..)
            | WindowMsg::ResizeRight(..)
            | WindowMsg::ResizeBottom(..)
            | WindowMsg::ShowDebugPanel
            | WindowMsg::ShowPanel(..)
            | WindowMsg::CollapseBottom
            | WindowMsg::ToggleToolsMenu
            | WindowMsg::ToggleRunMenu
            | WindowMsg::ToggleTargetMenu
            | WindowMsg::OpenShortcuts
            | WindowMsg::RebindStart(..)
            | WindowMsg::RebindCancel
            | WindowMsg::RebindReset(..)
            | WindowMsg::RebindResetAll
            | WindowMsg::ToggleMinimap
            | WindowMsg::ToggleIgnoredFiles
            | WindowMsg::IgnoredFilesAsked
            | WindowMsg::ToggleInlineBlame
            | WindowMsg::ToggleIndentGuides
            | WindowMsg::TogglePeekOnRest
            | WindowMsg::NoFileDialog
            | WindowMsg::ToggleAppMenu
            | WindowMsg::ToggleViewMenu
            | WindowMsg::ToggleViewsMenu
            | WindowMsg::FileFilterChanged(..)
            | WindowMsg::FileFilterSubmitted
            | WindowMsg::FileFilterEscaped
            | WindowMsg::FileFilterDown
            | WindowMsg::InputTabbed
            | WindowMsg::RingEnd
            | WindowMsg::RingMoved(..)
            | WindowMsg::JumpEnd
            | WindowMsg::JumpField(..)
            | WindowMsg::JumpFocus(..)
            | WindowMsg::JumpTree
            | WindowMsg::TreeKey(..)
            | WindowMsg::TreeFocused(..)
            | WindowMsg::TreePointed
            | WindowMsg::ToggleMaximize
            | WindowMsg::MarginTabPicked(..)
            | WindowMsg::FilesTreeScrolled { .. }
            | WindowMsg::MaximizedIs(..)
            | WindowMsg::Composited(..)
            | WindowMsg::SoftwareRenderer(..) => None,
        }
    }
}

impl TutorialMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            TutorialMsg::Start
            | TutorialMsg::SampleWritten(_)
            | TutorialMsg::RetrySample
            | TutorialMsg::SetUp(_)
            | TutorialMsg::SkipEmbeddings
            | TutorialMsg::PrepClose
            | TutorialMsg::Go
            | TutorialMsg::InNewWindow(_)
            | TutorialMsg::BeginIn(_)
            | TutorialMsg::Begin
            | TutorialMsg::Step(..)
            | TutorialMsg::GoTo(..)
            | TutorialMsg::CodeMenu
            | TutorialMsg::Past(..)
            | TutorialMsg::Exit => None,
        }
    }
}

/// The identity of what an asynchronous result was produced FOR: the project
/// instance open when its work was spawned and, for work that dies with its
/// transport, the transport instance it ran over.
///
/// Every async-result `Message` carries one (the `stamp` field), minted by
/// [`crate::App::stamp`] or [`crate::App::transport_stamp`] at the moment the
/// work is spawned, and `dispatch` checks it ONCE, before the message reaches
/// its handler (see [`Message::origin`] and `App::owns`). A result from a
/// project the window has since left — or opened again: a reopen is a new
/// instance — or, when transport-bound, from a transport that has since died
/// or been replaced, is dropped right there. Handlers keep only their
/// feature-local sequence checks, which order work WITHIN one project
/// instance (a newer search superseding an older one, a restarted server).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamp {
    /// The open project's root at spawn (`None`: none was open). Implied by
    /// `epoch` (every install and every transport switch mints a new one);
    /// carried so a stamp names what it belongs to on its own.
    pub root: Option<PathBuf>,
    /// `App::project_epoch` at spawn: the project instance.
    pub epoch: u64,
    /// `App::conn_gen` at spawn, for work that runs over — and dies with —
    /// the transport (a proxied process, a language server, a scan the
    /// transport parked); `None` for work that stays valid across a
    /// reconnect of the same project.
    pub conn: Option<u64>,
}

/// What `dispatch` checks an asynchronous message against (see
/// [`Message::origin`]).
#[derive(Debug, Clone, Copy)]
pub enum Origin<'a> {
    /// Project-scoped work, stamped when it was spawned.
    Stamped(&'a Stamp),
    /// A transport event, named by the transport instance (`conn_gen`) that
    /// emitted it: a late event from a dead or replaced transport must not
    /// act on the current one.
    Transport(u64),
}

/// A one-shot, cloneable carrier for a payload that is neither `Clone` nor
/// cheap to clone. `Message` must be `Clone` + `Debug`, but a large result
/// (a whole explanation cache, a project's loaded state) is only ever
/// consumed once, by one handler: that handler takes it out with
/// [`Handoff::take`]. A clone of the message shares the same slot, so the
/// payload is still moved exactly once and never copied.
pub struct Handoff<T>(std::sync::Arc<std::sync::Mutex<Option<T>>>);

impl<T> Handoff<T> {
    pub fn new(value: T) -> Self {
        Self(std::sync::Arc::new(std::sync::Mutex::new(Some(value))))
    }

    /// The payload, the first time only (`None` once taken).
    pub fn take(&self) -> Option<T> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

impl<T> Clone for Handoff<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> std::fmt::Debug for Handoff<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Handoff(..)")
    }
}

/// The weak spots page (`app::weakspots`).
#[derive(Debug, Clone)]
pub enum WeakMsg {
    /// Show the page, measuring the project if it changed since.
    Show,
    /// A pass's spots, ranked; `files` is how many files it measured.
    Built {
        stamp: Stamp,
        /// The file registry's revision it measured.
        rev: u64,
        files: usize,
        result: Result<Vec<clew_core::weakspots::Spot>, String>,
    },
    /// Open the `0`th spot's code.
    Open(usize),
    /// Ask about the `0`th spot.
    AskWhy(usize),
    /// Put the page away.
    Close,
}

impl WeakMsg {
    /// Where the message comes from, for `dispatch`'s ownership check.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            WeakMsg::Built { stamp, .. } => Some(Origin::Stamped(stamp)),
            WeakMsg::Show | WeakMsg::Open(_) | WeakMsg::AskWhy(_) | WeakMsg::Close => None,
        }
    }
}

/// The architecture page: the project's levels, from the whole of it in.
#[derive(Debug, Clone)]
pub enum ArchMsg {
    /// Show the page, at the level it was at.
    Show,
    /// Put the page away.
    Close,
    /// Go back out to the level `0` steps in (0: the whole project).
    Up(usize),
    /// Go into box `0` of the level shown.
    Enter(usize),
    /// Box `0` of the level shown is picked, by a click on it or on a row
    /// that names it: the side panel says what it is. `None`: a click on
    /// nothing, which lets it go.
    Point(Option<usize>),
    /// Open box `0`'s code.
    Open(usize),
    /// Walk through box `0`: its walkthrough, written where there is none.
    Walk(usize),
    /// Zoom the diagram to `zoom`, keeping the point `about` on its frame
    /// where it is (`None`: its middle).
    Zoom {
        zoom: f32,
        about: Option<iced::Point>,
    },
    /// Zoom the diagram by `factor` (the wheel, with Ctrl or ⌘ held),
    /// about the point `about` on its frame.
    ZoomBy {
        factor: f32,
        about: Option<iced::Point>,
    },
    /// Fold, or unfold, the side panel's "How It Works".
    FoldHow,
    /// Have the model write how the level shown works.
    Write,
    /// The model wrote how the level `key` works, from a prompt hashed
    /// `hash` — or failed to.
    Written {
        stamp: Stamp,
        /// The request this answers (`ArchPage::seq`).
        seq: u64,
        key: String,
        hash: incremental::Version,
        result: Result<String, String>,
    },
}

impl ArchMsg {
    /// Where the message comes from, for `dispatch`'s ownership check.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            ArchMsg::Written { stamp, .. } => Some(Origin::Stamped(stamp)),
            ArchMsg::Show
            | ArchMsg::Close
            | ArchMsg::Up(_)
            | ArchMsg::Enter(_)
            | ArchMsg::Point(_)
            | ArchMsg::Open(_)
            | ArchMsg::Walk(_)
            | ArchMsg::Zoom { .. }
            | ArchMsg::ZoomBy { .. }
            | ArchMsg::FoldHow
            | ArchMsg::Write => None,
        }
    }
}

/// The roadmap page: the project's levels as stops to read, and how far
/// the reader is along them.
#[derive(Debug, Clone)]
pub enum RoadMsg {
    /// Show the page, at the level it was at.
    Show,
    /// Put the page away.
    Close,
    /// Go back out to the level `0` steps in (0: the whole project).
    Up(usize),
    /// Go into stop `0` of the level shown.
    Enter(usize),
    /// Stop `0` of the level shown is picked, by a click on it or on a row
    /// that names it: the side panel says what it is. `None`: a click on
    /// nothing, which lets it go.
    Point(Option<usize>),
    /// Open stop `0`'s code, where reading it goes on: the first of it
    /// not ticked.
    Open(usize),
    /// Tick stop `0`, a symbol, as understood, or take its tick off.
    Tick(usize),
    /// Zoom the map to `zoom`, keeping the point `about` on its frame
    /// where it is (`None`: its middle).
    Zoom {
        zoom: f32,
        about: Option<iced::Point>,
    },
    /// Zoom the map by `factor` (the wheel, with Ctrl or ⌘ held), about
    /// the point `about` on its frame.
    ZoomBy {
        factor: f32,
        about: Option<iced::Point>,
    },
    /// Have the model plan the route across the level shown — again,
    /// where it has.
    Plan,
    /// The model planned the route across the level `key`, from a prompt
    /// hashed `hash` — or failed to.
    Planned {
        stamp: Stamp,
        /// The request this answers (`RoadPage::seq`).
        seq: u64,
        key: String,
        hash: incremental::Version,
        result: Result<String, String>,
    },
}

impl RoadMsg {
    /// Where the message comes from, for `dispatch`'s ownership check.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            RoadMsg::Planned { stamp, .. } => Some(Origin::Stamped(stamp)),
            RoadMsg::Show
            | RoadMsg::Close
            | RoadMsg::Up(_)
            | RoadMsg::Enter(_)
            | RoadMsg::Point(_)
            | RoadMsg::Open(_)
            | RoadMsg::Tick(_)
            | RoadMsg::Zoom { .. }
            | RoadMsg::ZoomBy { .. }
            | RoadMsg::Plan => None,
        }
    }
}

/// The bottom panel's terminals: a shell in a tab, in the open folder.
#[derive(Debug, Clone)]
pub enum TerminalMsg {
    /// Open another, in a tab of its own.
    New,
    /// Show terminal `0`.
    Show(u64),
    /// Close terminal `0`: its shell is told to go.
    Close(u64),
    /// What terminal `tab`'s session tells the window.
    Told {
        stamp: Stamp,
        tab: u64,
        told: crate::backend::terminal::Told,
    },
    /// What was typed or pasted into terminal `tab`, or what its mouse
    /// reports: the bytes its shell reads.
    Typed { tab: u64, bytes: Vec<u8> },
    /// Terminal `tab`'s view holds this many cells now.
    Sized {
        tab: u64,
        size: crate::backend::terminal::Size,
    },
    /// The terminal on screen has the keyboard now, or no longer.
    Keys(bool),
    /// How a terminal reaches the open folder's host is known
    /// (`server::terminal_shell`): it is started.
    Remote {
        stamp: Stamp,
        program: String,
        args: Vec<String>,
    },
}

impl TerminalMsg {
    /// Where the message comes from, for `dispatch`'s ownership check.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            TerminalMsg::Told { stamp, .. } | TerminalMsg::Remote { stamp, .. } => {
                Some(Origin::Stamped(stamp))
            }
            TerminalMsg::New
            | TerminalMsg::Show(_)
            | TerminalMsg::Close(_)
            | TerminalMsg::Typed { .. }
            | TerminalMsg::Sized { .. }
            | TerminalMsg::Keys(_) => None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum ProofMsg {
    /// Step Through Proof from the code's context menu.
    FromMenu,
    /// The Lean server's goals after each step of the proof asked.
    Answered {
        stamp: Stamp,
        /// Which asking it answers ([`crate::app::proof::ProofWalk::token`]).
        token: u64,
        result: Result<Vec<Option<Vec<String>>>, String>,
    },
    /// One step on (`true`) or back.
    Step(bool),
    /// Go to step `0`.
    Goto(usize),
    /// Put the proof away.
    Close,
    /// The cursor has rested where the goals were last asked for: ask the
    /// Lean server now, if `token` is still the latest asking.
    GoalsDue { token: u64 },
    /// The Lean server's goals at the cursor (`token`'s asking).
    Goals {
        stamp: Stamp,
        token: u64,
        result: Result<Option<clew_core::lsp::client::LeanGoal>, String>,
    },
    /// Restart File: the Lean server checks the open file afresh, against
    /// its imports as they are now built.
    RestartFile,
    /// Get Mathlib's build cache (`lake exe cache get`).
    GetMathlibCache,
    /// Not now: the Goals tab stops offering Mathlib's build cache for this
    /// Lake project (the palette still has it).
    DismissMathlibCache,
    /// A line `lake exe cache get` said.
    MathlibSaid { stamp: Stamp, line: String },
    /// `lake exe cache get` ended: its last words, if it failed.
    MathlibGot {
        stamp: Stamp,
        result: Result<(), String>,
    },
    /// Math Notation, on or off: goals and statements as mathematics, or
    /// as Lean writes them.
    ToggleMath,
    /// Pieces of formulas drawn (`app::leanmath`): each one's key, and its
    /// picture — none for one that would not draw.
    MathDrawn { drawn: crate::ai::render::Pieces },
}

impl ProofMsg {
    /// Where the message comes from, for `dispatch`'s ownership check.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            ProofMsg::Answered { stamp, .. }
            | ProofMsg::Goals { stamp, .. }
            | ProofMsg::MathlibSaid { stamp, .. }
            | ProofMsg::MathlibGot { stamp, .. } => Some(Origin::Stamped(stamp)),
            ProofMsg::FromMenu
            | ProofMsg::Step(_)
            | ProofMsg::Goto(_)
            | ProofMsg::Close
            | ProofMsg::RestartFile
            | ProofMsg::GetMathlibCache
            | ProofMsg::DismissMathlibCache
            | ProofMsg::ToggleMath
            // A formula's picture is the same in every project.
            | ProofMsg::MathDrawn { .. }
            | ProofMsg::GoalsDue { .. } => None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum FakeMsg {
    /// Fake Run (or, `debug`, Fake Debug) from the code's context menu.
    FromMenu { debug: bool },
    /// Fake Run (or, `debug`, Fake Debug) on the definition the caret is in
    /// (the shortcut, the palette, the strip's Run menu).
    AtCaret { debug: bool },
    /// The sheet's `0`th field now holds `1`.
    Field(usize, String),
    /// Ask the model for inputs to fill the empty fields with.
    Suggest,
    /// The suggested inputs, one per field.
    Suggested {
        stamp: Stamp,
        seq: u64,
        result: Result<Vec<String>, String>,
    },
    /// Run it with the sheet's inputs.
    Run,
    /// Close the sheet without running.
    CloseSheet,
    /// The run's agent turn did something (read a file, searched): what
    /// its step says.
    Read {
        stamp: Stamp,
        stream: u64,
        title: String,
    },
    /// Its answer's tokens.
    Delta {
        stamp: Stamp,
        stream: u64,
        text: String,
    },
    /// A step's text, the answer only if the step ends without tools.
    Draft {
        stamp: Stamp,
        stream: u64,
        text: String,
    },
    /// Whether that text was the answer.
    DraftEnd {
        stamp: Stamp,
        stream: u64,
        kept: bool,
    },
    /// The turn asked for a tool of the window's, which it was not offered.
    ToolCalled {
        stamp: Stamp,
        stream: u64,
        call: u64,
    },
    /// The turn ended.
    TurnEnded {
        stamp: Stamp,
        stream: u64,
        outcome: clew_protocol::StreamOutcome,
    },
    /// The answer of a run asked in one call.
    Answered {
        stamp: Stamp,
        seq: u64,
        result: Result<String, String>,
    },
    /// Stop the run being worked out.
    Stop,
    /// A debugger step command, on the trace.
    Step(SimCmd),
    /// Go to the trace's step `0` (a frame of the stack).
    Goto(usize),
    /// Ask about the step shown.
    AskWhy,
    /// Open the sheet on the inputs last run.
    EditInputs,
    /// Close the fake debug session.
    Close,
}

/// A debugger's step commands, on a fake run's trace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimCmd {
    /// The line before.
    Back,
    /// The next line no deeper in calls.
    Over,
    /// The next line, into what this one calls.
    Into,
    /// Back in the caller.
    Out,
    /// On to the next breakpoint, or the end.
    Continue,
    /// The first line again.
    Restart,
}

impl FakeMsg {
    /// See [`Message::origin`]. Exhaustive on purpose — no wildcard arm — so a
    /// new variant cannot compile until it is classified here.
    pub fn origin(&self) -> Option<Origin<'_>> {
        match self {
            FakeMsg::Suggested { stamp, .. }
            | FakeMsg::Read { stamp, .. }
            | FakeMsg::Delta { stamp, .. }
            | FakeMsg::Draft { stamp, .. }
            | FakeMsg::DraftEnd { stamp, .. }
            | FakeMsg::ToolCalled { stamp, .. }
            | FakeMsg::TurnEnded { stamp, .. }
            | FakeMsg::Answered { stamp, .. } => Some(Origin::Stamped(stamp)),
            FakeMsg::FromMenu { .. }
            | FakeMsg::AtCaret { .. }
            | FakeMsg::Field(..)
            | FakeMsg::Suggest
            | FakeMsg::Run
            | FakeMsg::CloseSheet
            | FakeMsg::Stop
            | FakeMsg::Step(..)
            | FakeMsg::Goto(..)
            | FakeMsg::AskWhy
            | FakeMsg::EditInputs
            | FakeMsg::Close => None,
        }
    }
}
