//! Window lifecycle and chrome: construction, the iced hooks (view, theme,
//! title, subscription), window geometry and panel layout, the sidebar tabs,
//! and the refresh tick.
//!
//! Its messages, [`WindowMsg`], arrive through `App::update_window`.

use crate::app::prelude::*;
use crate::*;

impl App {
    pub(crate) fn new() -> (Self, Task<Message>) {
        let mut app = App::blank();
        // On a remote connection the path is on that host, so it can't be
        // validated locally — it goes to the server as given. It still passes
        // the workspace-trust gate first: `request_open` is host-aware (the
        // approval is recorded for THIS host), and a remote repository is no
        // more trustworthy than a local one — its `.clew/lsp.toml` and
        // `launch.json` are read and acted on the same way.
        let open_task = if app.connection.is_remote() {
            match path_argument(std::env::args_os()) {
                Some(arg) => app.request_open(arg),
                None => Task::none(),
            }
        } else {
            match path_argument(std::env::args_os()) {
                Some(arg) => {
                    let path = arg.canonicalize().unwrap_or_else(|_| arg.clone());
                    if path.is_dir() {
                        app.request_open(path)
                    } else if path.is_file() {
                        // Open the parent directory as the project, then the file.
                        let root = path
                            .parent()
                            .map(Path::to_path_buf)
                            .unwrap_or_else(|| path.clone());
                        app.pending_open = Some(path);
                        app.request_open(root)
                    } else {
                        app.status = tr!("No such path: {path}", path = arg.display());
                        Task::none()
                    }
                }
                None => Task::none(),
            }
        };
        app.say_unused_at_start(crate::app::state::Unused::at_start());
        // Silently check for a newer release in the background (once per process).
        let check = app.startup_update_check();
        // And the plugins kept up to date for theirs.
        let plugins = app.startup_plugin_updates();
        // What the AI key has spent so far, and on which model: estimates
        // draw on both.
        app.refresh_usage_model();
        let ledger = app.read_ledger();
        let recent = app.read_recent_folders();
        (
            app,
            Task::batch([open_task, check, plugins, ledger, recent]),
        )
    }

    /// Say which of clew's own files the window started without. With a
    /// folder on its way, whose progress the status line says, they are said
    /// with the folder's own (`on_project_state_loaded`).
    pub(crate) fn say_unused_at_start(&mut self, unused: crate::app::state::Unused) {
        match unused.said() {
            Some(said) if self.status.is_empty() => self.status = said,
            _ => self.unused = unused,
        }
    }

    /// The transport this window starts on. `CLEW_SSH` selects a remote host
    /// for manual testing — but never inside the test suite, where an
    /// exported value would silently turn every fixture remote and make
    /// assertions depend on the developer's shell.
    fn startup_connection() -> connect::ConnTarget {
        if cfg!(test) {
            connect::ConnTarget::Local
        } else {
            connect::ConnTarget::from_env()
        }
    }

    pub(crate) fn blank() -> Self {
        App {
            proj: ProjectSession::default(),
            server: crate::app::server::ServerLink::default(),
            pending_open: None,
            pending_open_line: None,
            pending_consent: None,
            setup: None,
            setup_held: None,
            setup_seq: 0,
            setup_counted_at: None,
            pending_setup: None,
            trust: clew_core::trust::Trust::load(),
            scanning: false,
            sidebar: SidebarTab::Files,
            call_token: 0,
            flow_token: 0,
            debug_run: 0,
            debug_run_live: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            debug_stop: 0,
            debug_run_high: 0,
            debug_parked: Vec::new(),
            debug_off_screen: false,
            run_tab_last: 0,
            run_shown: None,
            panel_kind: Default::default(),
            import_dir: imports::Dir::Imports,
            call_dir: callgraph::Direction::Incoming,
            trail_writer: TrailWriter::default(),
            connection: Self::startup_connection(),
            left_local: None,
            panes_covered: false,
            dial: None,
            escape_taken: false,
            // A CLEW_SSH startup target never carries the per-host AI-key
            // opt-in; only the Connect flow can grant it.
            remote_ai_opt_in: false,
            saved_connections: connect::load(),
            connect: None,
            next_req_id: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(1)),
            session_first_req: 0,
            pending_scan_root: None,
            conn_gen: 0,
            conn_respawn: false,
            handshake_failure: None,
            quitting: false,
            project_epoch: 0,
            server_epoch: 0,
            next_proc_id: 1,
            lsp_gen: std::collections::HashMap::new(),
            embed_available: embed::Config::available(),
            embed_missing: crate::app::embedding::why_no_embeddings(),
            show_bottom: false,
            ask_view: AskView::Hidden,
            ask_sessions_menu: false,
            ask_menu_covered: false,
            ask_sessions_query: String::new(),
            voice: crate::app::voice::VoiceState::new(),
            local_embedding: crate::app::embedding::LocalEmbedding {
                program: clew_core::embed::local::program().is_some(),
                ..Default::default()
            },
            debug: DebugState::default(),
            debug_hover_eval: false,
            llm_available: llm::Config::available(),
            llm_config_cache: None,
            web_pictures: std::collections::HashMap::new(),
            model_check: Default::default(),
            show_tools_menu: false,
            show_run_menu: false,
            show_target_menu: false,
            show_app_menu: false,
            margin_tab: MarginTab::default(),
            show_view_menu: false,
            show_views_menu: false,
            picker: None,
            file_filter: String::new(),
            side_plugin: None,
            side_search: String::new(),
            side_hint: String::new(),
            tree_focused: false,
            tree_ring: false,
            keymap: keymap::Keymap::load(),
            rebinding: None,
            keymap_notice: None,
            show_inlay_hints: view_pref(VIEW_INLAY_HINTS, true),
            sync_pdf: view_pref(VIEW_SYNC_PDF, true),
            show_lean_math: view_pref(VIEW_LEAN_MATH, true),
            lean_math: Default::default(),
            formulas: Default::default(),
            show_minimap: view_pref(VIEW_MINIMAP, false),
            show_ignored: view_pref(VIEW_IGNORED_FILES, false),
            data_forms: HashMap::new(),
            read_as_pages: HashSet::new(),
            show_inline_blame: view_pref(VIEW_BLAME, false),
            show_indent_guides: view_pref(VIEW_INDENT_GUIDES, false),
            peek_on_rest: view_pref(VIEW_PEEK_ON_REST, false),
            keep_explanations_fresh: view_pref(KEEP_EXPLANATIONS_FRESH, true),
            suggest_questions: view_pref(SUGGEST_QUESTIONS, true),
            settings: SettingsDraft::default(),
            ask_agent: crate::app::integrations::stored_ask_agent(),
            overlay_open: false,
            arm_on_enter: window_unplaced(),
            acp_agents: clew_core::acp::config::load().0,
            // The appearance and the language the first frame is drawn in:
            // the saved ones for the first window, those of the windows open
            // for a later one.
            theme_pref: {
                crate::fonts::follow(crate::i18n::init().resolve());
                theme::init()
            },
            update: UpdateState {
                auto_check: updater::auto_check_enabled(),
                ..UpdateState::default()
            },
            usage: Default::default(),
            plugins: crate::app::plugins::Plugins::new(),
            graph_mode: true,
            graph_3d: true,
            graph_spin: true,
            graph_heat: false,
            graph_fit_rev: 0,
            graph_search: String::new(),
            graph_found: 0,
            graph_focus_rev: 0,
            show_left_sidebar: true,
            show_right_panel: true,
            lsp_doc_rev: 1,
            blame_why_seq: 0,
            insight_seq: 0,
            proof_seq: 0,
            lean_goals_seq: 0,
            lean_goals_offered: false,
            palette: Vec::new(),
            palette_recent: Vec::new(),
            palette_home: Vec::new(),
            palette_screen: Vec::new(),
            inlay_gen: 0,
            server_panel: false,
            installed_servers: Vec::new(),
            lsp_located: HashMap::new(),
            server_panel_seq: 0,
            selecting: false,
            code_focused: true,
            jump: None,
            ring: None,
            ring_code: false,
            ring_said: String::new(),
            menu_up: false,
            menu_tree_keys: false,
            pending_g: false,
            pending_z: false,
            pending_y: false,
            pending_count: None,
            code_jump: None,
            modifiers: keyboard::Modifiers::default(),
            // Nothing said until there is something to say: with no folder
            // open, the welcome page offers one, and the Files view says
            // there is none — the status bar said it a third time.
            unused: Default::default(),
            status: String::new(),
            status_seen: String::new(),
            status_since: None,
            status_lang: crate::i18n::current(),
            waiting_said: None,
            failure_notice: None,
            main_window: None,
            tutorial: None,
            tutorial_layout: None,
            tour_prep: None,
            tour_sample: None,
            // Read as the window opens (`App::new`), off this thread.
            recent_folders: Vec::new(),
            recent_store: if cfg!(test) {
                None
            } else {
                crate::app::recent::store()
            },
            tour_then: None,
            window_width: 1280.0,
            window_height: 800.0,
            fullscreen: false,
            maximized: false,
            window_outer: iced::Size::ZERO,
            window_frame: 0.0,
            window_radius: 0.0,
            composited: composited_from_start(),
            software_renderer: false,
            window_focused: true,
            asking: Default::default(),
            controls_hovered: false,
            status_hovered: false,
            // The design's sidebar, as it is laid out: its views take 234
            // between its 10s.
            sidebar_width: 254.0,
            right_width: 272.0,
            bottom_height: 340.0,
            bottom_sized: false,
            font_size: saved_code_size(),
            #[cfg(test)]
            stale_dropped: 0,
            walk_ui: WalkUi::default(),
            docs_view: DocsView::default(),
        }
    }

    /// The window title — `project — file` when a file is open, so each window
    /// is distinguishable in the Dock's window list and the Window menu.
    pub(crate) fn title(&self) -> String {
        let project = self.proj.project.as_ref().map(|p| {
            p.root
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        });
        let file = self.active_viewer().map(|v| {
            v.abs
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        });
        // In the order they are spelled (`highlight::in_order`): the Dock
        // and the Window menu draw a direction override as the file would
        // like to be read.
        let title = match (project, file) {
            (Some(p), Some(f)) => format!("{p} — {f}"),
            (Some(p), None) => p,
            _ => return "Clew".to_string(),
        };
        crate::highlight::in_order(&title).into_owned()
    }

    pub(crate) fn view(&self) -> Element<'_, Message> {
        ui::view(self)
    }

    pub(crate) fn theme(&self) -> iced::Theme {
        theme::app_theme()
    }

    /// This window's own async subscriptions: its clew-server stream and, while
    /// something is changing, a refresh tick. Global input events and the menu
    /// bridge live in the multi-window shell (see `crate::shell`), which routes
    /// them to the right window.
    pub(crate) fn window_subscription(&self) -> Subscription<Message> {
        let mut subs = Vec::new();
        // Start this window's clew-server only when it actually needs one — a
        // project is open or being opened, or the source is remote. An empty
        // window stays server-free until the user opens a folder: `start_scan`
        // then defers the OpenProject to `on_server_connected`, so the server
        // spins up on demand. On-disk changes are watched by that server, which
        // streams FilesChanged / Tree notifications (see `handle_server_event`).
        // When this stops holding, `update` releases the transport explicitly.
        if self.wants_server() {
            subs.push(server::subscription(server::ConnKey {
                target: self.connection.clone(),
                seq: self.conn_gen,
                respawn: self.conn_respawn,
            }));
        }
        // Poll for live refresh only while something is changing (a server is
        // starting, indexing, the management panel is open, an auto-refresh is
        // queued waiting out its cooldown, a bookmark/note edit waits to be
        // sent again, or the call-graph refine holds files for a server) —
        // idle stays quiet.
        if self.wants_tick() {
            subs.push(
                iced::time::every(std::time::Duration::from_millis(400)).map(|_| Message::Tick),
            );
        } else if self.status_may_expire() {
            // A notice on the status line, to be taken away once read.
            subs.push(iced::time::every(STATUS_CHECK).map(|_| Message::Tick));
        }
        // What the servers read outside the project's own watch — an
        // environment's packages: they watch nothing themselves, and are
        // told.
        if self.looks_outside() {
            subs.push(
                iced::time::every(crate::app::lsp::OUTSIDE_LOOK)
                    .map(|_| Message::Lsp(LspMsg::OutsideLook)),
            );
        }
        // The level meter and the pause that ends listening, read only while
        // the microphone is open — and the moment the pill says what was
        // heard, so it goes when the moment is over; and what went unsaid
        // of an answer, waiting for Clew to be free to say it.
        if self.voice.is_listening() || self.voice.heard_fresh() || self.voice.speech.has_put_off()
        {
            subs.push(
                iced::time::every(crate::app::voice::LISTEN_TICK)
                    .map(|_| Message::Voice(crate::VoiceMsg::Tick)),
            );
        }
        // While the microphone waits for "Hey, Clew": what it hears, heard
        // off this thread — the window hears only of the phrase.
        if let Some(wait) = self.voice.wake.wait() {
            subs.push(crate::app::wake::subscription(wait));
        }
        // While Clew speaks: the meter, and the moment all is said — when
        // the microphone, on, opens again.
        if self.voice.speech.is_speaking() {
            subs.push(
                iced::time::every(crate::app::speech::SPEAK_TICK)
                    .map(|_| Message::Voice(crate::VoiceMsg::SpeakTick)),
            );
        }
        // What an agent outside Clew asks of the window through
        // `clew-server mcp`: trying a plugin it built, installing one.
        if let Some(data) = clew_core::lsp::store::data_root() {
            subs.push(crate::app::plugins::requests_subscription(data));
        }
        // While the History view shows, in the window in front: whether its
        // repository moved, asked now and then. A commit, a fetch, a branch
        // made in a terminal changes no file the watcher reports, and the
        // view had a button to be read again by.
        if self.history_shows() && self.window_focused {
            subs.push(
                iced::time::every(crate::app::history::WATCH_EVERY)
                    .map(|_| Message::History(HistoryMsg::Watch)),
            );
        }
        // While a plugin's command runs: how far it has come, as it says.
        if self.plugins.running.is_some() {
            subs.push(
                iced::time::every(std::time::Duration::from_millis(250))
                    .map(|_| Message::Plugin(crate::app::plugins::PluginMsg::ProgressTick)),
            );
        }
        // No per-frame clock for the graph maps: the canvas requests its own
        // redraws (`canvas::Action::request_redraw`) while its simulation
        // moves and stops when it settles. The `window::frames()`
        // subscription this replaced ran update + view for EVERY window on
        // every frame for as long as a map was merely visible — settled or
        // not, and the Overview home shows one by default.
        Subscription::batch(subs)
    }

    /// Whether the window polls (`Message::Tick`) — see `subscription`. A
    /// refine holding files, or a full pass, for a server that is loading
    /// the project (`App::settle_refine_wait`) polls too: rust-analyzer can
    /// say it has loaded with no progress report in flight, a server just
    /// started is loaded once its grace runs out, and no message would
    /// follow either — the files waited out the whole bound, then were
    /// refined.
    pub(crate) fn wants_tick(&self) -> bool {
        let calls = &self.proj.project_calls;
        self.lsp_needs_refresh()
            || self.proj.refresh_pending
            || self.remote_edits_waiting()
            || calls.refine_wait.is_some()
            || calls.refine_full_wait.is_some()
    }

    /// Keep the draggable panel sizes within sensible bounds for the current
    /// window, so a panel can never be dragged to nothing or over the code.
    pub(crate) fn clamp_panel_sizes(&mut self) {
        let w = self.window_width.max(400.0);
        let h = self.window_height.max(300.0);
        // (At its narrowest its views' icons are still apart.)
        self.sidebar_width = self.sidebar_width.clamp(180.0, (w * 0.5).max(200.0));
        self.right_width = self.right_width.clamp(240.0, (w * 0.6).max(280.0));
        self.bottom_height = self.bottom_height.clamp(100.0, (h * 0.75).max(160.0));
    }

    /// The bottom panel's height as laid out: the reader's, once they set
    /// it; till then no more than about a third of the window — at 700
    /// high, its 340 took over half the editor, and 6 lines of code showed
    /// over a run.
    pub(crate) fn bottom_shown_height(&self) -> f32 {
        if self.bottom_sized {
            self.bottom_height
        } else {
            self.bottom_height
                .min((self.window_height * BOTTOM_SHARE).max(BOTTOM_LEAST))
        }
    }

    /// The code's line height: airy, as the design sets code — 24 for the
    /// default 13.
    pub fn line_height(&self) -> f32 {
        self.font_size + 11.0
    }

    pub fn active_viewer(&self) -> Option<&Viewer> {
        self.proj.panes[self.proj.active].as_ref()
    }

    pub(crate) fn active_viewer_mut(&mut self) -> Option<&mut Viewer> {
        self.proj.panes[self.proj.active].as_mut()
    }

    pub(crate) fn on_window_resized(&mut self, size: Size) -> Task<Message> {
        self.window_outer = size;
        self.reframe();
        // Keep panel sizes sane against the new window bounds.
        self.clamp_panel_sizes();
        // Keep the materialized window generous enough for the new
        // height until the next scroll event refines it.
        for v in self.proj.panes.iter_mut().flatten() {
            v.viewport_h = v.viewport_h.max(size.height);
        }
        // The content layer is re-laid-out on resize; re-assert the frameless
        // chrome so the corner clip and hidden title bar survive (idempotent,
        // cheap). Leaving native fullscreen also lands here, where AppKit has
        // rebuilt and re-shown the title bar.
        #[cfg(target_os = "macos")]
        macos::configure_frameless(macos::WINDOW_RADIUS);
        // And so does entering or leaving it by the window's own means: the
        // controls show what the window is in.
        // A window maximized by the system's own means (a double click on
        // the bar, a snap) is a resize too: its button shows "restore".
        match self.main_window {
            Some(id) => Task::batch([
                iced::window::mode(id).map(|mode| Message::Window(WindowMsg::ModeIs(mode))),
                iced::window::is_maximized(id)
                    .map(|now| Message::Window(WindowMsg::MaximizedIs(now))),
            ]),
            None => Task::none(),
        }
    }

    /// The frame round the window, its corners, and the room inside it,
    /// from the window's size and whether it fills the screen. Before the
    /// system has said the window's size there is nothing to frame.
    pub(crate) fn reframe(&mut self) {
        if self.window_outer == Size::ZERO {
            return;
        }
        let full = self.maximized || self.fullscreen;
        self.window_frame = crate::ui::window_frame_for(full);
        self.window_radius =
            crate::ui::window_radius_for(full, self.composited && !self.software_renderer);
        self.window_width = self.window_outer.width - 2.0 * self.window_frame;
        self.window_height = self.window_outer.height - 2.0 * self.window_frame;
    }

    /// Close every menu of the chrome: they open one at a time.
    pub(crate) fn close_menus(&mut self) {
        self.show_tools_menu = false;
        self.show_run_menu = false;
        self.show_target_menu = false;
        self.show_app_menu = false;
        self.show_view_menu = false;
        self.show_views_menu = false;
        self.proj.run_chooser = None;
    }

    pub(crate) fn on_sidebar_tab_picked(&mut self, tab: SidebarTab) -> Task<Message> {
        self.sidebar = tab;
        self.show_left_sidebar = true; // reveal it for external triggers
        // Close the menu that opened this, if one did.
        self.show_tools_menu = false;
        self.show_views_menu = false;
        match tab {
            // The search input takes keyboard focus — except while the
            // tutorial shows the tab, whose keys step the tour.
            SidebarTab::Search if self.tutorial.is_none() => {
                self.code_focused = false;
                operation::focus(ui::search_input_id())
            }
            // Its index brought up to date with the notes as it is shown,
            // where it is behind them.
            SidebarTab::Semantic => self.keep_embed_index(),
            SidebarTab::Walk => {
                // Prepare the open tour's current step (markdown/mermaid)
                // if we haven't yet (e.g. a cached tour was just loaded).
                match self
                    .proj
                    .walk
                    .open_tour()
                    .and_then(|w| w.steps.get(self.proj.walk.step))
                {
                    Some(step) if self.proj.walk.prepared.is_empty() => {
                        let said = step.said().into_owned();
                        let (prepared, task) = self.prepare_segments(&said);
                        self.proj.walk.prepared = prepared;
                        task
                    }
                    _ => Task::none(),
                }
            }
            SidebarTab::Docs => {
                // Build the API docs the first time the tab is opened — and
                // REBUILD them when the index predates the current revision.
                // Gating on an empty list alone meant every edit made while
                // another tab was visible (the only automatic rebuild fires on
                // `FilesChanged` while DOCS is the visible tab) left the
                // pre-edit API surface standing here for the rest of the
                // session: old signatures, old doc text, and an "Open source"
                // button jumping to a line the edit had moved.
                self.ensure_docs();
                Task::none()
            }
            // On the place being read: it opened at the oldest stop, the
            // current one off its foot.
            SidebarTab::Trail => self.trail_to_current(),
            // Its first page, the uncommitted changes at its head, and
            // whether the repository moved while another view showed.
            SidebarTab::History => {
                self.proj.git_status_stale = true;
                self.proj.repo_tip_stale = true;
                Task::batch([
                    self.sync_history(),
                    self.sync_git_status().unwrap_or_else(Task::none),
                ])
            }
            _ => Task::none(),
        }
    }

    /// The Reading trail's list scrolled to the place being read: its row
    /// at the same share of the way down as it is of the list, so on screen
    /// wherever it is.
    pub(crate) fn trail_to_current(&self) -> Task<Message> {
        // With a search typed the list is what it found, read from its top.
        if !self.proj.trail_query.trim().is_empty() {
            return Task::none();
        }
        let visits = self.proj.history.flatten_with(&self.proj.trail_collapsed);
        let Some(y) = trail_offset(&visits, &self.proj.history.current_path()) else {
            return Task::none();
        };
        iced::widget::operation::snap_to(
            ui::trail_scroll_id(),
            iced::widget::scrollable::RelativeOffset { x: 0.0, y },
        )
    }

    /// Note what the status line says now: when it says something new, the
    /// time it began to (see `status_since`).
    pub(crate) fn note_status(&mut self) {
        if self.status != self.status_seen {
            self.status_seen.clone_from(&self.status);
            self.status_since = (!self.status.is_empty()).then(std::time::Instant::now);
            self.status_lang = crate::i18n::current();
        }
    }

    /// The language spoken changed (here, or in another window): a plain
    /// notice on the status line, worded in the one spoken before, goes —
    /// what tells of work still under way stays, to be said over by its
    /// end. Failures are worded as they are drawn, and stay.
    pub(crate) fn status_follows_language(&mut self) {
        if crate::i18n::current() == self.status_lang || self.status != self.status_seen {
            return;
        }
        if !self.status_stands() {
            self.status.clear();
            self.note_status();
        }
    }

    /// Whether what the status line says is of work under way, by how such
    /// words end ("Loading {file}…"): over, it says something else or
    /// nothing. The line holds such words back until the wait has lasted
    /// (`ui::statusbar`).
    pub(crate) fn status_tells_of_a_wait(&self) -> bool {
        self.status.ends_with('…') || self.status.ends_with("...")
    }

    /// Whether what the status line says tells of something still going on —
    /// work under way ("Loading…"), a wait, an edit not saved, a link that
    /// failed — and so stands for as long as it does.
    fn status_stands(&self) -> bool {
        let calls = &self.proj.project_calls;
        self.status_tells_of_a_wait()
            || self.waiting_said.is_some()
            || self.says_not_saved()
            || self.handshake_failure.as_deref() == Some(self.status.as_str())
            || calls.refine_wait.is_some()
            || calls.refine_full_wait.is_some()
    }

    /// [`Self::say_failure_again`] of words already said — as tests put a
    /// failure on the line.
    #[cfg(test)]
    pub(crate) fn say_failure(
        &mut self,
        said: String,
        retry: Option<Message>,
        of: crate::app::state::FailureOf,
    ) {
        self.say_failure_again(move || said.clone(), retry, of);
    }

    /// Say that an AI action failed: on the status line, in a place of its
    /// own that other messages do not take, standing until it is dismissed,
    /// tried again, or the same work succeeds (`forget_failure_of`) — with
    /// `retry` to try it again (`App::failure_notice`). What `say` makes of
    /// it is said again in the language spoken whenever it is shown: a
    /// change of language says it anew.
    pub(crate) fn say_failure_again(
        &mut self,
        say: impl Fn() -> String + Send + Sync + 'static,
        retry: Option<Message>,
        of: crate::app::state::FailureOf,
    ) {
        let said = say();
        self.status = said.clone();
        // Said where the pointer rests, it holds still from the first: as
        // the failure it takes the place of did, or with nothing beside it,
        // as nothing is.
        let held = self
            .failure_notice
            .as_ref()
            .and_then(|f| f.held)
            .or(self.status_hovered.then_some(false));
        self.failure_notice = Some(crate::app::state::FailureNotice {
            said,
            retry,
            of,
            again: Some(crate::app::state::SayAgain(std::sync::Arc::new(say))),
            about: None,
            subject: None,
            spot: None,
            held,
        });
    }

    /// Say what the failure standing now is of, as its words name it, and
    /// where in Settings → Plugins it is about (`FailureNotice::subject`,
    /// `FailureNotice::spot`).
    pub(crate) fn failure_in(
        &mut self,
        subject: Option<String>,
        spot: Option<crate::app::plugins::SettingsSpot>,
    ) {
        if let Some(notice) = self.failure_notice.as_mut() {
            notice.subject = subject;
            notice.spot = spot;
        }
    }

    /// Say which Language model field the failure standing now is about
    /// (`FailureNotice::about`).
    pub(crate) fn failure_about(&mut self, field: Option<crate::app::state::LlmField>) {
        if let Some(notice) = self.failure_notice.as_mut() {
            notice.about = field;
        }
    }

    /// The failure the status line stands, if it stands one.
    pub(crate) fn failure_shown(&self) -> Option<&crate::app::state::FailureNotice> {
        self.failure_notice
            .as_ref()
            .filter(|f| !f.said.is_empty())
            .filter(|f| {
                // An Ask answer's failure is said in the conversation while Ask
                // is open: there alone.
                !(f.of == crate::app::state::FailureOf::Ask && self.ask_view.is_open())
            })
    }

    /// Whether the status line says something beside the failure it stands
    /// (`failure_notice`) — its own words are not said again — or, with
    /// none standing, says anything.
    pub(crate) fn said_beside_failure(&self) -> bool {
        !self.status.is_empty()
            && self
                .failure_notice
                .as_ref()
                .is_none_or(|f| f.said != self.status)
    }

    /// Take a standing failure of `of` away: what it was of was done again
    /// successfully, or dismissed where it was asked for.
    pub(crate) fn forget_failure_of(&mut self, of: crate::app::state::FailureOf) {
        if self.failure_notice.as_ref().is_some_and(|f| f.of == of) {
            let notice = self.failure_notice.take();
            if notice.is_some_and(|f| f.said == self.status) {
                self.status.clear();
            }
        }
    }

    /// Whether the status line says a notice that will be taken away.
    pub(crate) fn status_may_expire(&self) -> bool {
        self.status_since.is_some() && !self.status_stands()
    }

    /// Take a notice off the status line once it has been up for
    /// `STATUS_LIFETIME`: the line goes back to the project's counts. Not
    /// while the pointer is on the line: what is read there, or reached
    /// for, stays; and one said meanwhile beside a failure held still may
    /// have had no room to be said in (`FailureNotice::held`).
    pub(crate) fn expire_status(&mut self) {
        let due = self
            .status_since
            .is_some_and(|since| since.elapsed() >= STATUS_LIFETIME);
        if due && self.status_may_expire() && !self.status_hovered {
            self.status.clear();
            self.note_status();
        }
    }

    pub(crate) fn on_tick(&mut self) -> Task<Message> {
        self.expire_status();
        // Journaled edits held back after a transient failure, once due.
        self.send_remote_edits();
        // Snapshot each ready server's diagnostics + inlay-refresh epoch.
        let versions: Vec<(String, u64, u64)> = self
            .proj
            .link
            .lsp
            .iter()
            .filter_map(|(lang, slot)| match slot {
                LspSlot::Ready(c) => Some((lang.clone(), c.diag_version(), c.inlay_epoch())),
                _ => None,
            })
            .collect();
        // Languages where the server just did work (re-analyzed, or asked
        // us to refresh inlay hints): (re)fetch hints for their shown
        // files. This is what makes hints appear after a cold-start
        // server finishes indexing and pushes inlayHint/refresh.
        let changed: Vec<String> = versions
            .iter()
            .filter(|(lang, diag, epoch)| {
                self.proj.link.seen_diag_version.get(lang).copied() != Some(*diag)
                    || self.proj.link.seen_inlay_epoch.get(lang).copied() != Some(*epoch)
            })
            .map(|(lang, _, _)| lang.clone())
            .collect();
        for (lang, diag, epoch) in &versions {
            self.proj.link.seen_diag_version.insert(lang.clone(), *diag);
            self.proj.link.seen_inlay_epoch.insert(lang.clone(), *epoch);
        }
        let mut inlay_tasks = Vec::new();
        for lang in &changed {
            let files: Vec<PathBuf> = self
                .proj
                .panes
                .iter()
                .flatten()
                .filter(|v| v.lsp_lang() == Some(lang.as_str()))
                .map(|v| v.abs.clone())
                .collect();
            for abs in files {
                inlay_tasks.push(self.inlay_request_lookup(&abs));
            }
        }
        // A change queued — during the pause between automatic passes,
        // behind a pass, or while it was still landing: asked for again,
        // under the one set of rules (`request_auto_refresh`). The tick had
        // rules of its own, and by them began a pass with no key to pay
        // for it, which asked for one unprompted.
        let refresh = if self.proj.refresh_pending {
            self.request_auto_refresh()
        } else {
            Task::none()
        };
        Task::batch([Task::batch(inlay_tasks), refresh])
    }
}

impl App {
    /// Handle a [`WindowMsg`]: this feature's share of what `dispatch` routes
    /// (after its one ownership check and the menu bookkeeping).
    pub(crate) fn update_window(&mut self, message: WindowMsg) -> Task<Message> {
        match message {
            WindowMsg::SidebarTabPicked(tab) => self.on_sidebar_tab_picked(tab),
            WindowMsg::ScrollPage(to) => {
                use crate::app::message::PageScroll;
                let id = match ui::pane_cover(self) {
                    Some(ui::PaneCover::Glossary) => ui::glossary_scroll_id(),
                    Some(cover) if cover.is_page() => ui::page_scroll_id(),
                    _ => return Task::none(),
                };
                // A screen, less what stays in view to read on from.
                let screen = (self.window_height - 200.0).max(120.0);
                match to {
                    PageScroll::Down => {
                        operation::scroll_by(id, AbsoluteOffset { x: 0.0, y: screen })
                    }
                    PageScroll::Up => {
                        operation::scroll_by(id, AbsoluteOffset { x: 0.0, y: -screen })
                    }
                    PageScroll::Top => operation::snap_to(id, scrollable::RelativeOffset::START),
                    PageScroll::Bottom => operation::snap_to_end(id),
                }
            }
            WindowMsg::ToggleLeftSidebar => {
                self.show_left_sidebar = !self.show_left_sidebar;
                Task::none()
            }
            WindowMsg::ToggleRightPanel => {
                self.show_right_panel = !self.show_right_panel;
                self.margin_calls_wanted()
            }
            // Drag *this* window — not `window::latest()`, which would drag the
            // most-recently-opened window no matter which one you grabbed.
            WindowMsg::TitleBarDragged => match self.main_window {
                Some(id) => iced::window::drag(id),
                None => Task::none(),
            },
            // The system resizes it from here, as from a frame of its own.
            WindowMsg::ResizeDragged(direction) => match self.main_window {
                Some(id) => iced::window::drag_resize(id, direction),
                None => Task::none(),
            },
            WindowMsg::FocusChanged(focused) => {
                self.window_focused = focused;
                // The window coming to the front: the question in it is
                // within reach from now, though it may never have been
                // told it had lost the focus (some platforms report no
                // focus at start), and the click that raised it is no
                // answer (`App::track_question`).
                if focused {
                    self.asking.question = None;
                }
                // When following the system appearance, re-check on focus — the
                // user may have flipped the OS theme while clew was in the
                // background. Only re-color if it actually changed.
                if focused {
                    // A commit, a checkout made elsewhere: the Files view's
                    // marks are read anew.
                    self.proj.git_status_stale = true;
                    self.proj.head_stale = true;
                    self.proj.repo_tip_stale = true;
                    // And what a build or an install made meanwhile, among
                    // the ignored files shown.
                    self.left_out_all_stale();
                    // The History view on screen is read again: a branch or
                    // a tag deleted elsewhere moves no HEAD, and stayed.
                    if self.sidebar == SidebarTab::History && self.show_left_sidebar {
                        self.proj.git_log.asked = false;
                    }
                    self.follow_system_appearance();
                    // Another window may have saved Settings while this one was
                    // in the background: re-read the AI config on next use.
                    self.invalidate_llm_config();
                    // Or downloaded or removed the embedding model, or chosen
                    // another source: what can be made follows, and the
                    // server is told what is in effect now.
                    self.refresh_embeddings();
                    self.send_ai_config();
                    // A compositing manager may have come or gone meanwhile
                    // (a desktop's switch for games, say).
                    return self.ask_composited();
                }
                Task::none()
            }
            WindowMsg::ControlsHover(over) => {
                self.controls_hovered = over;
                Task::none()
            }
            WindowMsg::StatusHover(over) => {
                self.status_hovered = over;
                let beside = self.said_beside_failure();
                if let Some(notice) = self.failure_notice.as_mut() {
                    notice.held = over.then_some(beside);
                }
                // A notice that waited out the pointer is given its time
                // again, to be read now it can be (`expire_status`).
                if !over && self.status_since.is_some() {
                    self.status_since = Some(std::time::Instant::now());
                }
                Task::none()
            }
            WindowMsg::DismissFailure => {
                if let Some(notice) = self.failure_notice.take()
                    && notice.said == self.status
                {
                    self.status.clear();
                }
                Task::none()
            }
            // Tried again: the failure is not the news, what it tries is.
            WindowMsg::RetryFailure => {
                // One that asks first (the cost sheet, the key, a fake run's
                // inputs) stands until the work starts again: cancelled
                // there, the failure was gone, and nothing had been tried.
                if let Some(retry) = self
                    .failure_notice
                    .as_ref()
                    .filter(|n| n.asks_first())
                    .and_then(|n| n.retry.clone())
                {
                    return self.update(retry);
                }
                let Some(notice) = self.failure_notice.take() else {
                    return Task::none();
                };
                if notice.said == self.status {
                    self.status.clear();
                }
                match notice.retry {
                    Some(retry) => self.update(retry),
                    None => Task::none(),
                }
            }
            // Closing is the shell's (`Shell::CloseRequested`): it asks about
            // edits the window cannot send before it lets the window go, and
            // it tears the window down. It takes this message before it
            // reaches the App, so a close can never skip the question.
            WindowMsg::Close => Task::none(),
            // Another window is the shell's to open too: it holds them all.
            // This one only puts away the menu the row was picked from
            // (`ui::closes_app_menu`).
            WindowMsg::NewWindow => Task::none(),
            // These act on *this* App's own window (not `window::latest()`, which
            // is wrong once there are several windows).
            WindowMsg::Minimize => {
                // A frameless window can't be minimized via winit (no
                // miniaturizable style mask); minimize its NSWindow directly.
                #[cfg(target_os = "macos")]
                macos::minimize_key_window();
                #[cfg(not(target_os = "macos"))]
                if let Some(id) = self.main_window {
                    return iced::window::minimize(id, true);
                }
                Task::none()
            }
            // The window is asked what it is in, not a flag remembered: it
            // leaves fullscreen by itself too (the green control, ⌃⌘F,
            // Esc), and the remembered flag then made the next toggle do
            // nothing.
            WindowMsg::ToggleFullscreen => match self.main_window {
                Some(id) => iced::window::mode(id).then(move |mode| {
                    let next = if mode == iced::window::Mode::Fullscreen {
                        iced::window::Mode::Windowed
                    } else {
                        iced::window::Mode::Fullscreen
                    };
                    Task::batch([
                        iced::window::set_mode(id, next),
                        Task::done(Message::Window(WindowMsg::ModeIs(next))),
                    ])
                }),
                None => Task::none(),
            },
            WindowMsg::ModeIs(mode) => {
                self.fullscreen = mode == iced::window::Mode::Fullscreen;
                // Filling the screen, the window has no frame or rounded
                // corners; a window again, it has them again.
                self.reframe();
                self.clamp_panel_sizes();
                Task::none()
            }
            WindowMsg::Composited(now) => {
                self.composited = now;
                self.reframe();
                Task::none()
            }
            WindowMsg::SoftwareRenderer(now) => {
                self.software_renderer = now;
                self.reframe();
                Task::none()
            }
            WindowMsg::Resized(size) => self.on_window_resized(size),
            // Moved, or drawn at another scale, at the same size: what is in
            // it is where it was in the window, not on the screen — every
            // question's answers report anew, and wait anew (`ui::placed`).
            // (Wayland tells a client nothing of where its window is: a move
            // there reaches it as the pointer's own motion.)
            WindowMsg::Moved => {
                self.asking.places.clear();
                Task::none()
            }
            WindowMsg::ResizeSidebar(x) => {
                self.sidebar_width = x;
                self.clamp_panel_sizes();
                Task::none()
            }
            WindowMsg::ResizeRight(x) => {
                // The margin reaches from the pointer to the sheet's right
                // edge (its border inside the gap before the tool strip).
                self.right_width = crate::ui::margin_width_at(self.window_width, x);
                self.clamp_panel_sizes();
                Task::none()
            }
            WindowMsg::ResizeBottom(y) => {
                self.bottom_height = self.window_height - y;
                self.bottom_sized = true;
                self.clamp_panel_sizes();
                Task::none()
            }
            WindowMsg::ShowDebugPanel => self.show_panel(self.panel_kind),
            WindowMsg::ShowPanel(kind) => self.show_panel(kind),
            WindowMsg::CollapseBottom => {
                self.show_bottom = false;
                Task::none()
            }
            WindowMsg::ToggleToolsMenu => {
                // Its tools on the strip, there is no ⋯ to open a menu
                // from: one opened then hung under a button not there.
                let open = !self.show_tools_menu && !crate::ui::tools_on_strip(self);
                self.close_menus();
                self.show_tools_menu = open;
                Task::none()
            }
            WindowMsg::ToggleRunMenu => {
                // The four ways to run on the strip, there is no bug to
                // open their menu from: one opened then hung under a button
                // not there.
                let open = !self.show_run_menu && !crate::ui::runs_on_strip(self);
                self.close_menus();
                self.show_run_menu = open;
                Task::none()
            }
            WindowMsg::ToggleTargetMenu => {
                let open = !self.show_target_menu;
                self.close_menus();
                self.show_target_menu = open;
                Task::none()
            }
            WindowMsg::ToggleAppMenu => {
                let open = !self.show_app_menu;
                self.close_menus();
                self.show_app_menu = open;
                Task::none()
            }
            WindowMsg::ToggleViewMenu => {
                let open = !self.show_view_menu;
                self.close_menus();
                self.show_view_menu = open;
                Task::none()
            }
            WindowMsg::ToggleViewsMenu => {
                let open = !self.show_views_menu;
                self.close_menus();
                self.show_views_menu = open;
                Task::none()
            }
            WindowMsg::FileFilterChanged(filter) => {
                self.file_filter = filter;
                Task::none()
            }
            // The Escape that clears a filled filter does only that: the
            // same press, forwarded to the key handler (`shell::forward_key`),
            // also closed the find bar or the Ask card, or dropped the code
            // selection. An empty filter leaves Escape to do what it does.
            WindowMsg::FileFilterEscaped => {
                if !self.file_filter.is_empty() {
                    self.file_filter.clear();
                    self.escape_taken = true;
                }
                // The field gives up the keys on Esc: they go back to the
                // code, as Esc in the tree gives them.
                self.code_focused = true;
                Task::none()
            }
            // ↓ in the filter: the keyboard goes down to the tree, on its
            // first row (filtered) or the file being read.
            WindowMsg::FileFilterDown => {
                self.code_focused = false;
                if !self.file_filter.trim().is_empty() {
                    self.proj.tree_cursor =
                        crate::ui::tree_rows(self).first().map(|r| r.rel.clone());
                }
                Task::batch([
                    iced::widget::operation::focus(crate::ui::files_tree_keys_id()),
                    self.reveal_tree_cursor(),
                ])
            }
            WindowMsg::TreeFocused(focused) => {
                self.tree_focused = focused;
                // Brought in by the keys (its code in jump mode, ↓ from
                // the filter), the row they rest on is ringed; a click says so after this
                // (`TreePointed`) and takes the ring away.
                self.tree_ring = focused;
                if focused {
                    // The keys are the tree's now, not the code's.
                    self.code_focused = false;
                }
                Task::none()
            }
            WindowMsg::TreePointed => {
                self.tree_ring = false;
                Task::none()
            }
            WindowMsg::TreeKey(key) => {
                // A key moved in the tree: its row is ringed from now on.
                self.tree_ring = true;
                self.on_tree_key(key)
            }
            WindowMsg::InputTabbed => {
                let _ = self.end_ring(false);
                self.code_focused = false;
                self.clear_pending_keys();
                Task::none()
            }
            WindowMsg::RingEnd => {
                let _ = self.end_ring(false);
                Task::none()
            }
            WindowMsg::RingMoved(press, name) => {
                self.on_ring_moved(press.map(|p| *p), name);
                Task::none()
            }
            // The pointer has the window: what it pressed says what comes
            // next, in the status line too.
            WindowMsg::JumpEnd => {
                if self.jump.is_some() {
                    self.status.clear();
                    let _ = self.end_jump(false);
                }
                Task::none()
            }
            WindowMsg::JumpField(index) => {
                ui::jump::focus_field(self.main_window, index);
                self.code_focused = false;
                Task::none()
            }
            WindowMsg::JumpFocus(id) => {
                self.code_focused = false;
                operation::focus(id)
            }
            WindowMsg::JumpTree => {
                self.code_focused = false;
                Task::batch([
                    operation::focus(crate::ui::files_tree_keys_id()),
                    self.reveal_tree_cursor(),
                ])
            }
            // Enter takes what the search found first, as a click on its
            // row would — a file opened, a folder shown in the tree: typing
            // a file's name and pressing Enter did nothing.
            WindowMsg::FileFilterSubmitted => {
                let first = crate::ui::files_shown_found(self, &self.file_filter)
                    .into_iter()
                    .next()
                    .map(|f| (f.dir.is_some(), f.rel.into_owned()));
                match first {
                    Some((true, rel)) => Task::done(Message::Project(ProjectMsg::FolderFound(rel))),
                    Some((false, rel)) => {
                        Task::done(Message::Editor(EditorMsg::OpenRel { rel, line: None }))
                    }
                    None => Task::none(),
                }
            }
            // Asked first, then set: what the button shows next is what was
            // asked for, not a read that may race the change.
            WindowMsg::ToggleMaximize => match self.main_window {
                Some(id) => iced::window::is_maximized(id).then(move |was| {
                    Task::batch([
                        iced::window::maximize(id, !was),
                        Task::done(Message::Window(WindowMsg::MaximizedIs(!was))),
                    ])
                }),
                None => Task::none(),
            },
            WindowMsg::FilesTreeScrolled { offset, height } => {
                self.proj.tree_scroll = Some((offset, height));
                Task::none()
            }
            WindowMsg::MarginTabPicked(tab) => {
                self.margin_tab = tab;
                self.show_right_panel = true;
                self.margin_calls_wanted()
            }
            WindowMsg::MaximizedIs(now) => {
                self.maximized = now;
                // Maximized, the window has no frame; restored, it has again.
                self.reframe();
                self.clamp_panel_sizes();
                Task::none()
            }
            WindowMsg::OpenShortcuts => {
                // The shortcuts are a page of Settings, not a panel apart.
                self.rebinding = None;
                self.keymap_notice = None;
                self.update(Message::Settings(SettingsMsg::OpenAt(
                    crate::SettingsPage::Shortcuts,
                )))
            }
            WindowMsg::RebindStart(action) => {
                self.rebinding = Some(keymap::Rebind::Action(action));
                self.keymap_notice = None;
                Task::none()
            }
            WindowMsg::RebindCancel => {
                self.rebinding = None;
                self.keymap_notice = None;
                Task::none()
            }
            WindowMsg::RebindReset(action) => {
                self.rebinding = None;
                // A plugin's command was given its default since it moved
                // away: said as a command of Clew's own holding it is.
                let taken = self
                    .plugin_holding(&action.default_chord(), None)
                    .or_else(|| {
                        self.keymap
                            .reset(action)
                            .err()
                            .map(|other| crate::i18n::lookup(other.label()).to_string())
                    });
                if let Some(other) = taken {
                    // Said in its own row, which then waits for other keys
                    // (or Cancel): the way on from a default that is taken.
                    self.rebinding = Some(keymap::Rebind::Action(action));
                    self.keymap_notice =
                        Some(tr!("Its default is used by “{action}”", action = other));
                    return Task::none();
                }
                self.keymap_notice = None;
                if let Err(e) = self.keymap.save() {
                    self.status = tr!("Could not save shortcuts: {error}", error = e);
                }
                Task::none()
            }
            WindowMsg::RebindResetAll => {
                self.keymap.reset_all();
                self.rebinding = None;
                self.keymap_notice = None;
                if let Err(e) = self.keymap.save() {
                    self.status = tr!("Could not save shortcuts: {error}", error = e);
                }
                Task::none()
            }
            WindowMsg::ToggleMinimap => {
                self.show_minimap = !self.show_minimap;
                self.keep_view_pref(VIEW_MINIMAP, self.show_minimap);
                Task::none()
            }
            WindowMsg::ToggleIgnoredFiles => self.on_toggle_ignored_files(),
            WindowMsg::IgnoredFilesAsked => {
                let shown = self.on_sidebar_tab_picked(SidebarTab::Files);
                Task::batch([shown, self.on_toggle_ignored_files()])
            }
            WindowMsg::ToggleInlineBlame => {
                self.show_inline_blame = !self.show_inline_blame;
                self.keep_view_pref(VIEW_BLAME, self.show_inline_blame);
                Task::none()
            }
            WindowMsg::ToggleIndentGuides => {
                self.show_indent_guides = !self.show_indent_guides;
                self.keep_view_pref(VIEW_INDENT_GUIDES, self.show_indent_guides);
                Task::none()
            }
            WindowMsg::TogglePeekOnRest => {
                self.peek_on_rest = !self.peek_on_rest;
                self.keep_view_pref(VIEW_PEEK_ON_REST, self.peek_on_rest);
                // What was on its way for a pointer at rest is called off:
                // switched off, its card opened a moment later all the same.
                if !self.peek_on_rest {
                    self.proj.hover_gen = self.proj.hover_gen.wrapping_add(1);
                }
                Task::none()
            }
            WindowMsg::NoFileDialog => {
                self.status =
                    tr!("No file dialog could open here. Install xdg-desktop-portal or zenity.")
                        .into();
                Task::none()
            }
        }
    }
}

/// The View menu's choices, as the global config's root keeps them: a
/// minimap or blame turned on is there next launch (they were this
/// session's only, unlike the theme).
/// How long a notice stays on the status line: long enough to be read.
/// The share of the window's height the bottom panel takes until the
/// reader sizes it, and the least it is then.
const BOTTOM_SHARE: f32 = 0.36;
const BOTTOM_LEAST: f32 = 200.0;

pub(crate) const STATUS_LIFETIME: std::time::Duration = std::time::Duration::from_secs(12);
/// How often a notice on the status line is looked at to see whether its
/// time is up.
const STATUS_CHECK: std::time::Duration = std::time::Duration::from_secs(1);

pub(crate) const VIEW_INLAY_HINTS: &str = "view_inlay_hints";
pub(crate) const VIEW_SYNC_PDF: &str = "view_sync_pdf";
pub(crate) const VIEW_LEAN_MATH: &str = "view_lean_math";
pub(crate) const VIEW_MINIMAP: &str = "view_minimap";
/// Whether the Files view shows ignored files ([`App::show_ignored`]).
pub(crate) const VIEW_IGNORED_FILES: &str = "view_ignored_files";
pub(crate) const VIEW_BLAME: &str = "view_inline_blame";
pub(crate) const VIEW_INDENT_GUIDES: &str = "view_indent_guides";
pub(crate) const VIEW_PEEK_ON_REST: &str = "view_peek_on_rest";
/// Whether explanations are refreshed by themselves as code changes.
pub(crate) const KEEP_EXPLANATIONS_FRESH: &str = "keep_explanations_fresh";
/// How far down the trail's list to scroll for the place being read: its
/// row's share of the way down the list (so on screen, wherever it is) —
/// or, inside a folded branch, the share of the fold that holds it. `path`
/// is the current visit's id and its ancestors'; `None` with no trail.
pub(crate) fn trail_offset(visits: &[crate::history::Visit], path: &[usize]) -> Option<f32> {
    let i = path
        .iter()
        .find_map(|id| visits.iter().position(|v| v.id == *id))?;
    Some(if visits.len() > 1 {
        i as f32 / (visits.len() - 1) as f32
    } else {
        0.0
    })
}

/// [`App::suggest_questions`], kept between launches.
pub(crate) const SUGGEST_QUESTIONS: &str = "suggest_questions";

/// A View-menu choice as saved, or `default` when it never was (or the
/// config cannot be read).
fn view_pref(key: &str, default: bool) -> bool {
    // A test's app is the app as shipped: the suite shares one data
    // directory, so a test that toggled a choice would change every later
    // test's view.
    if cfg!(test) {
        return default;
    }
    clew_core::globalconfig::get(key)
        .and_then(|v| v.as_bool())
        .unwrap_or(default)
}

/// The code's text size as the reader last set it — by the zoom keys or
/// Settings → Appearance — within what the view draws. It was the default
/// at every launch, whatever had been chosen.
fn saved_code_size() -> f32 {
    if cfg!(test) {
        return DEFAULT_FONT_SIZE;
    }
    clew_core::globalconfig::get(CODE_SIZE_KEY)
        .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
        .map(|size| (size as f32).clamp(theme::MIN_TEXT_SIZE, MAX_FONT_SIZE))
        .unwrap_or(DEFAULT_FONT_SIZE)
}

/// What is chosen for Clew, not for one window: the code's text size, the
/// View menu's switches and the two that decide what the AI is asked
/// unasked. Each is kept in `config.toml` for the next launch, and read from
/// it as a window is made — so a window open already went on as it was:
/// "Keep Explanations Fresh" switched off in one window was still on in the
/// one beside it, which went on paying for passes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Shared {
    pub font_size: f32,
    pub minimap: bool,
    pub ignored_files: bool,
    pub inline_blame: bool,
    pub indent_guides: bool,
    pub peek_on_rest: bool,
    pub inlay_hints: bool,
    pub sync_pdf: bool,
    pub lean_math: bool,
    pub keep_fresh: bool,
    pub suggest_questions: bool,
}

impl App {
    /// What this window has of what is chosen for every window.
    pub(crate) fn shared(&self) -> Shared {
        Shared {
            font_size: self.font_size,
            minimap: self.show_minimap,
            ignored_files: self.show_ignored,
            inline_blame: self.show_inline_blame,
            indent_guides: self.show_indent_guides,
            peek_on_rest: self.peek_on_rest,
            inlay_hints: self.show_inlay_hints,
            sync_pdf: self.sync_pdf,
            lean_math: self.show_lean_math,
            keep_fresh: self.keep_explanations_fresh,
            suggest_questions: self.suggest_questions,
        }
    }

    /// Take `shared` as it is: for a window not on screen yet, with nothing
    /// in it to draw again.
    pub(crate) fn join(&mut self, shared: Shared) {
        self.font_size = shared.font_size;
        self.show_minimap = shared.minimap;
        self.show_ignored = shared.ignored_files;
        self.show_inline_blame = shared.inline_blame;
        self.show_indent_guides = shared.indent_guides;
        self.peek_on_rest = shared.peek_on_rest;
        self.show_inlay_hints = shared.inlay_hints;
        self.sync_pdf = shared.sync_pdf;
        self.show_lean_math = shared.lean_math;
        self.keep_explanations_fresh = shared.keep_fresh;
        self.suggest_questions = shared.suggest_questions;
    }

    /// What brings this window to `shared`, another window's: for each
    /// choice it has otherwise, the message its own control sends — so what
    /// follows a choice follows here too (the hints fetched, the scroll kept
    /// in place under another text size, a pass begun or left alone).
    pub(crate) fn follow(&self, shared: &Shared) -> Vec<Message> {
        let mine = self.shared();
        let mut out = Vec::new();
        if mine.font_size != shared.font_size {
            out.push(Message::Editor(EditorMsg::FontSizeDelta(
                shared.font_size - mine.font_size,
            )));
        }
        for (differs, message) in [
            (
                mine.minimap != shared.minimap,
                Message::Window(WindowMsg::ToggleMinimap),
            ),
            (
                mine.ignored_files != shared.ignored_files,
                Message::Window(WindowMsg::ToggleIgnoredFiles),
            ),
            (
                mine.inline_blame != shared.inline_blame,
                Message::Window(WindowMsg::ToggleInlineBlame),
            ),
            (
                mine.indent_guides != shared.indent_guides,
                Message::Window(WindowMsg::ToggleIndentGuides),
            ),
            (
                mine.peek_on_rest != shared.peek_on_rest,
                Message::Window(WindowMsg::TogglePeekOnRest),
            ),
            (
                mine.inlay_hints != shared.inlay_hints,
                Message::Lsp(LspMsg::ToggleInlayHints),
            ),
            (
                mine.sync_pdf != shared.sync_pdf,
                Message::Editor(EditorMsg::Sync(SyncMsg::Keep(shared.sync_pdf))),
            ),
            (
                mine.lean_math != shared.lean_math,
                Message::Proof(ProofMsg::ToggleMath),
            ),
            (
                mine.keep_fresh != shared.keep_fresh,
                Message::Usage(UsageMsg::KeepFresh(shared.keep_fresh)),
            ),
            (
                mine.suggest_questions != shared.suggest_questions,
                Message::Usage(UsageMsg::SuggestQuestions(shared.suggest_questions)),
            ),
        ] {
            if differs {
                out.push(message);
            }
        }
        out
    }

    /// Whether `root`, a folder on this machine, is the one open in this
    /// window, or the one it is opening — asked about, or being read.
    /// `real` is `root` with its links followed, where that could be told:
    /// a folder reached by another name is the same folder.
    pub(crate) fn holds_folder(&self, root: &Path, real: Option<&Path>) -> bool {
        if self.connection.is_remote() {
            return false;
        }
        let same = |held: &Path| {
            held == root
                || real.is_some_and(|real| {
                    held == real || held.canonicalize().is_ok_and(|held| held == real)
                })
        };
        self.proj.project.as_ref().is_some_and(|p| same(&p.root))
            || self.pending_consent.as_deref().is_some_and(same)
            || self.pending_scan_root.as_deref().is_some_and(same)
    }

    /// Keep the code's text size for the next launch. Not kept, it still
    /// holds for this session, and the reader is told.
    pub(crate) fn keep_code_size(&mut self) {
        if cfg!(test) {
            return;
        }
        let saved = clew_core::globalconfig::set_keys(vec![(
            CODE_SIZE_KEY.to_string(),
            toml::Value::Float(f64::from(self.font_size)),
        )]);
        if let Err(e) = saved {
            self.status = tr!("Could not save settings: {error}", error = e);
        }
    }

    /// Keep a View-menu choice for the next launch. Not kept, it still holds
    /// for this session, and the reader is told.
    pub(crate) fn keep_view_pref(&mut self, key: &str, on: bool) {
        if cfg!(test) {
            return;
        }
        let saved =
            clew_core::globalconfig::set_keys(vec![(key.to_string(), toml::Value::Boolean(on))]);
        if let Err(e) = saved {
            self.status = tr!("Could not save settings: {error}", error = e);
        }
    }
}

/// Whether the window system tells a window nothing of where it is on the
/// screen: Wayland, which winit takes where `WAYLAND_DISPLAY` or
/// `WAYLAND_SOCKET` says it is. (macOS, Windows and X11 report a move.) As
/// noted at start ([`note_window_system`]), or read now.
fn window_unplaced() -> bool {
    *UNPLACED.get_or_init(wayland_named)
}

/// Whether the window system composites Clew's windows over the desktop
/// before anything is asked: Wayland always does, and Windows does a window
/// presented through a visual (`app::corners`). X is asked once the window
/// is up ([`App::ask_composited`]).
fn composited_from_start() -> bool {
    window_unplaced() || crate::app::corners::through_visual()
}

impl App {
    /// Have Windows draw no border of its own round this window, which
    /// presents through a visual and leaves its corners clear
    /// (`app::corners`). Nothing to do elsewhere.
    pub(crate) fn leave_edges_clear(&self) -> Task<Message> {
        #[cfg(windows)]
        if let Some(id) = self.main_window
            && crate::app::corners::through_visual()
        {
            return iced::window::raw_id::<Message>(id).then(|window| {
                crate::app::corners::leave_edges_clear(window);
                Task::none()
            });
        }
        Task::none()
    }

    /// Ask whether X composites this window (`app::corners`), for its
    /// corners: where they can be left clear, they are rounded. Nothing to
    /// ask on Wayland, which always composites, nor off Linux.
    pub(crate) fn ask_composited(&self) -> Task<Message> {
        #[cfg(all(unix, not(target_os = "macos")))]
        if let Some(id) = self.main_window
            && !window_unplaced()
        {
            return iced::window::raw_id::<Message>(id).then(|window| {
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            crate::app::corners::x11_composited(window)
                        })
                        .await
                        .unwrap_or(false)
                    },
                    |now| Message::Window(WindowMsg::Composited(now)),
                )
            });
        }
        Task::none()
    }
}

/// What [`window_unplaced`] says, once noted.
static UNPLACED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

/// Note which window system the windows will be on, before iced connects to
/// it: Wayland's client takes `WAYLAND_SOCKET` out of the environment as it
/// connects.
pub fn note_window_system() {
    let _ = UNPLACED.set(wayland_named());
}

/// Whether the environment names a Wayland display, as winit reads it.
fn wayland_named() -> bool {
    let named = |var| std::env::var_os(var).is_some_and(|v| !v.is_empty());
    cfg!(all(unix, not(target_os = "macos")))
        && (named("WAYLAND_DISPLAY") || named("WAYLAND_SOCKET"))
}

/// The path clew was started with (its first argument), as the system gave
/// it: a name that is not UTF-8 (a Latin-1 folder on Linux) is a path all
/// the same — read as a `String`, the `std::env::args` iterator panicked on
/// it, before any window was up.
pub(crate) fn path_argument(args: impl IntoIterator<Item = std::ffi::OsString>) -> Option<PathBuf> {
    args.into_iter().nth(1).map(PathBuf::from)
}
