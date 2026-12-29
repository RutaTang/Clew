//! The project lifecycle: workspace-trust consent, scanning (server-side or
//! the local fallback), installing a scanned project, loading its persisted
//! state off the UI thread, splicing tree updates, leaving a project, and the
//! ownership check that tells a current result from a stale one.
//!
//! Its messages, [`ProjectMsg`], arrive through `App::update_project`.

use clew_core::kept::Kept;

use crate::app::prelude::*;
use crate::*;

/// The status line for a project just scanned: its size, and what the walk
/// skipped or added when it did (see `fs_scan::ScanReport::summary`).
pub(crate) fn scan_status(files: usize, truncated: bool, report: &fs_scan::ScanReport) -> String {
    let size = if truncated {
        trn!("1 file (truncated)", "{n} files (truncated)", files)
    } else {
        trn!("1 file", "{n} files", files)
    };
    match scan_summary(report) {
        Some(summary) => crate::i18n::sentences(&size, &summary),
        None => size,
    }
}

/// One line describing what a scan skipped or added, in the language
/// spoken, or `None` when it was a plain walk — what
/// `fs_scan::ScanReport::summary` says in English.
fn scan_summary(report: &fs_scan::ScanReport) -> Option<String> {
    let mut parts = Vec::new();
    if report.non_utf8 > 0 {
        parts.push(trn!(
            "1 entry skipped (name is not UTF-8)",
            "{n} entries skipped (name is not UTF-8)",
            report.non_utf8
        ));
    }
    if report.walk_errors > 0 {
        parts.push(match &report.first_error {
            Some(error) => trn!(
                "1 unreadable entry (first: {error})",
                "{n} unreadable entries (first: {error})",
                report.walk_errors,
                error = error
            ),
            None => trn!(
                "1 unreadable entry",
                "{n} unreadable entries",
                report.walk_errors
            ),
        });
    }
    if !report.tracked_ignored.is_empty() {
        parts.push(trn!(
            "1 tracked file shown despite .gitignore or a build-directory name",
            "{n} tracked files shown despite .gitignore or a build-directory name",
            report.tracked_ignored.len()
        ));
    }
    if let Some(error) = &report.tracked_error {
        parts.push(tr!(
            "git could not list the tracked files, so ignored files that git tracks may be missing ({error})",
            error = error
        ));
    }
    parts
        .into_iter()
        .reduce(|said, part| crate::i18n::sentences(&said, &part))
}

/// The status line for a project's file set: "120 files, 1042 symbols".
pub(crate) fn size_status(files: usize, symbols: usize) -> String {
    format!(
        "{}, {}",
        trn!("1 file", "{n} files", files),
        trn!("1 symbol", "{n} symbols", symbols)
    )
}

/// The languages among `files` that clew ships a server for, sorted — which
/// rows the server panel shows (`ProjectSession::project_languages`). Taken
/// again whenever the file list is: set once, at open, a language whose
/// first file came later had no row, and one whose last file went kept it.
pub(crate) fn served_languages(files: &[fs_scan::FileEntry]) -> Vec<String> {
    file_languages(files)
        .into_iter()
        .filter(|l| lsp::registry::default_for_language(l).is_some())
        .collect()
}

/// Every language among `files`, sorted — served by clew or not: the ones
/// a server program of the user's can be chosen for
/// (`ProjectSession::file_languages`).
fn file_languages(files: &[fs_scan::FileEntry]) -> Vec<String> {
    let mut langs: Vec<String> = files
        .iter()
        .filter_map(|f| highlight::detect(&f.abs))
        .map(|l| l.to_string())
        .collect();
    langs.sort();
    langs.dedup();
    langs
}

/// Walk `root` on the blocking pool, WITH the report of what the walk skipped
/// or added (`fs_scan::scan_with_report`) — the plain `scan` only logs it,
/// where no reader sees it. A walk that panicked is an empty tree whose
/// report says so, never an empty project passing for a real one.
async fn scan_off_thread(root: PathBuf) -> (ScanResult, fs_scan::ScanReport) {
    let fallback = root.clone();
    tokio::task::spawn_blocking(move || fs_scan::scan_with_report(root))
        .await
        .unwrap_or_else(|e| {
            (
                ScanResult {
                    root: fallback,
                    tree: DirNode::default(),
                    files: Vec::new(),
                    truncated: false,
                },
                fs_scan::ScanReport {
                    walk_errors: 1,
                    first_error: Some(tr!("the scan stopped unexpectedly: {error}", error = e)),
                    ..Default::default()
                },
            )
        })
}

impl App {
    /// Gate every project open behind consent recorded **outside** the project.
    ///
    /// Consent used to be "a `.clew/` directory exists", but that directory is
    /// part of the repository — a hostile repo could ship one and grant itself
    /// permission, along with the `lsp.toml` inside it. The record now lives in
    /// clew's global data directory, keyed by the canonical root.
    pub(crate) fn request_open(&mut self, root: PathBuf) -> Task<Message> {
        // Trust is host-scoped: the same absolute path on an SSH host is a
        // different project than the local one.
        if self
            .trust
            .is_root_trusted(self.connection.approval_host(), &root)
        {
            return self.start_scan(root);
        }
        // Otherwise ask, in the setup sheet (see `crate::app::setup`): where
        // clew keeps its data, and what to set up — filled in by a look at
        // the project that reads it and writes nothing.
        self.pending_consent = Some(root.clone());
        self.show_setup(crate::app::setup::SetupMode::Open, root)
    }

    pub(crate) fn start_scan(&mut self, root: PathBuf) -> Task<Message> {
        self.scanning = true;
        self.status = tr!("Scanning {path}…", path = root.display());
        // Preferred: let clew-server scan and return the tree (its `Tree` reply
        // builds the project via `handle_server_reply`).
        if self.server.is_up() {
            if self.request_open_project(root.clone()) {
                return Task::none();
            }
            // Channel closed mid-session. For a REMOTE project there is
            // nothing to fall back TO: `root` names a path on the other host,
            // and scanning it here would open whatever this machine happens
            // to have there. Park the request for the reconnect instead.
            if self.connection.is_remote() {
                self.pending_scan_root = Some(root);
                self.status =
                    tr!("Lost the connection to the remote host. Reopening once reconnected…")
                        .into();
                return Task::none();
            }
        } else {
            // Server not up yet: defer. `ServerMsg::Connected` sends the OpenProject
            // once it is; `ServerMsg::Unavailable` falls back to a local scan, and
            // so does `on_handshake_failed` when the server that came up
            // speaks another protocol — every path out of the wait releases
            // this root, or the window sits on "Scanning…" forever. This is
            // what removes the duplicate scan at startup.
            //
            // A transport that gave up, or was refused, is not coming back on
            // its own (`handshake_failure`): the open dials again, whichever
            // way it was asked for — the stale Connect browser's Open, a
            // recent project — or the root waited for good.
            self.retry_server_after_handshake_failure();
            self.pending_scan_root = Some(root);
            return Task::none();
        }
        self.local_scan(root)
    }

    /// Ask the server to open `root` and return its tree. Records `root` as the
    /// pending scan so the `Tree` reply can build the project. Returns false if
    /// the request could not be sent (no server / channel closed).
    pub(crate) fn request_open_project(&mut self, root: PathBuf) -> bool {
        let request = clew_protocol::Request::OpenProject {
            root: root.to_string_lossy().into_owned(),
        };
        match self.send_to_server(request) {
            Some(id) => {
                // The host stops every install it runs as it takes the open
                // up, before its answer — which may come first — so they are
                // given up now: their "cancelled" is nobody's, and should the
                // open fail, leaving this project on screen, its languages
                // are asked about again (`on_open_project_failed`).
                let link = &mut self.proj.link;
                for (language, install) in link.remote_installs.drain() {
                    link.abandoned_installs.insert(install);
                    link.interrupted_languages.push(language);
                }
                self.pending_scan_root = Some(root);
                // Correlated: a failure is this open's answer, not a stray
                // status line (`on_open_project_failed`).
                self.server.pending_open = Some(id);
                true
            }
            None => false,
        }
    }

    /// The server could not open the project this window is opening (its
    /// scan or its commit failed — the server answers every `OpenProject`).
    /// The wait ends here either way: `scanning` and `pending_scan_root` are
    /// released, as on every other way out of an open.
    ///
    /// The server is left holding what it failed on: it tore the previous
    /// project down before scanning (its root, file list, watcher, processes
    /// and approvals), so it now holds the new root half-open — no files, no
    /// watcher — and a search sent to it waits out its scan and fails,
    /// minutes later. So:
    ///
    /// - a remote project has nothing to fall back to — the path names a
    ///   directory on the other host — so the window says why and keeps the
    ///   project it shows, which the server is told to open again: its reads,
    ///   blame and state requests name paths inside it;
    /// - a local project is scanned here, like one opened while no server was
    ///   up, and this window stops using that server — latched the way a
    ///   handshake refusal is, since opening the same root again would fail
    ///   the same way; the next project the user opens re-arms it.
    ///
    /// `Cancelled` means a newer open took over; that one owns the wait.
    pub(crate) fn on_open_project_failed(
        &mut self,
        code: clew_protocol::ErrorCode,
        message: String,
    ) -> Task<Message> {
        if code == clew_protocol::ErrorCode::Cancelled || !self.scanning {
            return Task::none();
        }
        let Some(root) = self.pending_scan_root.take() else {
            return Task::none();
        };
        if self.connection.is_remote() {
            self.scanning = false;
            self.status = tr!(
                "Could not open {path} on the remote host: {error}",
                path = root.display(),
                error = message
            );
            // The host left this project for the one it could not open, and
            // stopped the installs it ran for it (`request_open_project`):
            // they are asked for again once it is back — left as they were,
            // the languages read "unsupported" for good. So are those it took
            // up while the open was pending, which the reopen stops in turn,
            // and every language still waiting on it: what it was asked
            // meanwhile it answered for the other root, an answer dropped.
            let link = &mut self.proj.link;
            let mut interrupted = std::mem::take(&mut link.interrupted_languages);
            for (language, install) in link.remote_installs.drain() {
                link.abandoned_installs.insert(install);
                interrupted.push(language);
            }
            interrupted.extend(
                link.lsp
                    .iter()
                    .filter(|(_, slot)| matches!(slot, LspSlot::AwaitingConsent))
                    .map(|(language, _)| language.clone()),
            );
            interrupted.sort();
            interrupted.dedup();
            for language in &interrupted {
                self.reset_lsp(language);
            }
            self.sync_project_to_server();
            // The project's state is read again, and the edits its journal
            // held while the open was pending go after the reads: nothing
            // else would send them — no timer waits on them, and a
            // reconnect made during the open re-read nothing for this
            // project.
            self.request_remote_state();
            let again: Vec<Task<Message>> = interrupted
                .iter()
                .map(|language| self.ensure_lsp(language))
                .collect();
            return Task::batch(again);
        }
        let why = tr!(
            "clew-server could not open {path} ({error}). Scanning it locally instead.",
            path = root.display(),
            error = message
        );
        self.server.close();
        self.handshake_failure = Some(why.clone());
        self.status = why;
        self.local_scan(root)
    }

    /// Scan the project on the client (fallback when the server is unavailable).
    pub(crate) fn local_scan(&mut self, root: PathBuf) -> Task<Message> {
        // `ScanDone` is accepted only for the root recorded here, so a slow
        // scan of a project the user has already left can't re-open it — and
        // only on the transport and project instance it was started under, so
        // it cannot install this machine's tree after a switch to a host
        // where the same path names another machine's project.
        self.pending_scan_root = Some(root.clone());
        let stamp = self.transport_stamp();
        Task::perform(scan_off_thread(root), move |(result, report)| {
            Message::Project(ProjectMsg::ScanDone {
                stamp: stamp.clone(),
                result,
                report,
            })
        })
    }

    /// Re-scan the tree off-thread after a structural change, delivering the
    /// result as `TreeUpdated` (a light swap, not a full project reopen).
    pub(crate) fn rescan_tree(&mut self, root: PathBuf) -> Task<Message> {
        let stamp = self.stamp();
        self.proj.tree_rescans.0 += 1;
        let seq = self.proj.tree_rescans.0;
        Task::perform(scan_off_thread(root), move |(result, report)| {
            Message::Project(ProjectMsg::TreeUpdated {
                stamp: stamp.clone(),
                seq,
                result,
                report,
            })
        })
    }

    /// The first open of `root` answered — the folder the sheet within reach
    /// asks about, once it has been long enough to be read
    /// ([`App::may_allow`]): the project opens, its `.clew` made —
    /// `with_setup`, with what its sheet has ticked (Open); without, with
    /// nothing of it done (Not now).
    pub(crate) fn on_consent_allowed(&mut self, root: PathBuf, with_setup: bool) -> Task<Message> {
        if self.pending_consent.as_ref() != Some(&root)
            || !self.may_allow(&crate::app::model::Question::Project(root.clone()))
        {
            return Task::none();
        }
        self.pending_consent = None;
        if !with_setup && let Some(setup) = self.setup.as_mut().filter(|s| s.root == root) {
            setup.servers = false;
            setup.servers_declined = true;
            setup.explain = false;
        }
        // Consent is recorded outside the project (see `request_open`): a
        // repository must never be able to grant itself permission. It is
        // bound to the host it was granted for.
        let host = self.connection.approval_host().map(str::to_string);
        if let Err(e) = self.trust.update(|t| t.trust_root(host.as_deref(), &root)) {
            self.pending_open = None;
            self.setup = None;
            self.status = tr!("Cannot record consent: {error}", error = e);
            return Task::none();
        }
        // What else the sheet had ticked: the leave to build now, the rest
        // once the project is open.
        self.take_open_setup(&root);
        // `.clew/` still holds this project's own state (bookmarks, caches);
        // create it now so the first save doesn't fail, but a failure here is
        // not fatal — a read-only project still opens, it just can't persist.
        // Never for a remote project: the root is a remote path, and creating
        // it HERE would plant directories on the local machine.
        if self.local_project_state() {
            let _ = std::fs::create_dir_all(root.join(".clew"));
        }
        // The user asking for a project is the retry a latched handshake
        // refusal does not take on its own; `start_scan` below would otherwise
        // park this root waiting for a server that can never arrive.
        self.retry_server_after_handshake_failure();
        self.start_scan(root)
    }

    /// Install a freshly scanned project. `report` says what the walk skipped
    /// or added — a client-side scan's own; the server's scans say theirs in
    /// an `Event::Status` of their own, so theirs arrive empty here.
    pub(crate) fn on_scan_done(
        &mut self,
        result: ScanResult,
        report: fs_scan::ScanReport,
    ) -> Task<Message> {
        // Stop the OLD project's in-flight work before installing the new one,
        // while the server link, `agent_stream` and the debug session still name
        // it.
        let stop_old = self.drop_project_work();
        self.scanning = false;
        // A new project instance: results of tasks spawned under the old one
        // carry the old epoch in their stamps and are dropped in `dispatch`.
        self.project_epoch += 1;
        self.status = scan_status(result.files.len(), result.truncated, &report);
        // Everything anchored to the project being left goes with it — its
        // whole session, the same reset a transport switch performs
        // (`forget_project_state`). That includes any tree resync still awaited
        // for it (this tree IS the project's file list, and answers it better).
        let _ = self.forget_project_state();
        // A first open's answer is carried out for the project it opened.
        // Another opened instead (⌘O while it scanned) drops it: kept, it
        // waited for that path to open again, however much later, and ran
        // then with nothing on screen.
        if self
            .pending_setup
            .as_ref()
            .is_some_and(|intent| intent.root != result.root)
        {
            self.pending_setup = None;
        }
        // Opened without its servers set up: none is asked about now.
        self.proj.servers_not_now = self
            .pending_setup
            .as_ref()
            .is_some_and(|intent| intent.servers_not_now);
        // Tracked files the ignore rules hid, listed anyway: marked in the tree.
        self.proj.tracked_ignored = report.tracked_ignored.into_iter().collect();
        // Persisted project state (`.clew/`) lives WITH the project. For a
        // remote project those files are on the remote host — the same paths
        // on this machine belong to a different (or no) project — so nothing
        // is loaded from (or later saved to) the local disk; per-project
        // state starts fresh until it arrives over the protocol.
        let local_state = !self.connection.is_remote();
        // This project's derived-artifact store, in clew's OWN data dir and
        // keyed by host+root. It is not the project's `.clew/`, whose bytes
        // the repository controls — a cache shipped there was accepted as
        // clew's own index, which is a way to forge navigation, the graphs,
        // and the source handed to the model. Because the store is local, a
        // remote project caches exactly like a local one.
        self.proj.derived_dir =
            clew_core::derived::dir(self.connection.approval_host(), &result.root);
        let store = self.proj.derived_dir.clone();
        // Ask's sessions in this project, kept beside its other derived
        // files; the card starts on a new one.
        self.restore_ask_sessions();
        self.refresh_embeddings();
        // A project open re-reads the AI config (another window may have
        // saved Settings).
        self.invalidate_llm_config();
        self.proj.project_languages = served_languages(&result.files);
        self.proj.code_languages = super::setup::setup_languages(&result.files);
        // Land on the architecture-overview home (filled from the cache when
        // the project's state has loaded) — where there is code for it to
        // be of: over a folder with none it opened by itself, offering an
        // Explain All with nothing to explain.
        self.proj.overview.showing = super::setup::has_code(&result.files);
        self.proj.file_languages = file_languages(&result.files);
        // A folder on this machine, opened: offered again on the welcome
        // screen — not the tour's sample, which the tour brings itself.
        let sample = self
            .tour_sample
            .as_ref()
            .is_some_and(|s| s.root == result.root);
        if local_state && !sample {
            if let Some(store) = &self.recent_store {
                crate::app::recent::remember_in(store, &result.root);
            }
            self.recent_folders.retain(|r| *r != result.root);
            self.recent_folders.insert(0, result.root.clone());
            self.recent_folders.truncate(crate::app::recent::KEPT);
        }
        let files = Arc::new(result.files);
        self.proj.project = Some(Project {
            root: result.root,
            tree: result.tree,
            files: files.clone(),
            truncated: result.truncated,
        });
        // The breakpoints set in this project before, by this window or the
        // last run of clew.
        self.restore_breakpoints();
        self.restore_run_kept();
        // The server cleared its per-project LSP approvals on OpenProject;
        // push this project's recorded ones so its spawn paths (SpawnLsp, the
        // Ask agent) honor them.
        self.send_lsp_approvals();
        // A remote project's session state (history, bookmarks, notes,
        // reading target) lives in the REMOTE `.clew/`; fetch it over the
        // protocol.
        if !local_state {
            self.request_remote_state();
        }
        // The server already knows this project: either it produced this tree
        // (server-scan path in `start_scan`), or — if this came from the local
        // fallback — the `ServerMsg::Connected` handler syncs it when the server is up.

        // The project's persisted state — reading trail, bookmarks, notes,
        // `lsp.toml`, reading target, tours, and the derived caches (the
        // explanations, overview, stats and semantic index, the last of which
        // runs to tens of megabytes of JSON) — is read on the blocking pool.
        // It used to be read right here, on the thread that serves every
        // window. Until it lands (`on_project_state_loaded`) the stores hold
        // empty placeholders, and nothing writes one of them back over its
        // file (see `InFlight::state_loading`).
        let state_task = self.load_project_state(local_state, store.clone());
        // The user's choices for its languages, which its language servers
        // wait for (`ensure_lsp`).
        let choices_task = self.load_language_choices();

        // Build the project-wide symbol index in the background, warm-starting
        // from the persistent cache (only files changed while clew was closed
        // are re-read/re-parsed), and persist the refreshed cache.
        //
        // This runs for as long as the project is big, and the watcher stays
        // live throughout: by the time the result lands, some of the files it
        // hashed may already have been re-read at a newer version. The result
        // carries no clock of its own, so `on_symbol_index_done` merges it
        // against the registry — which is cleared just above, making every
        // entry it holds at that point the watcher's newer work.
        //
        // NEVER for a remote project: the file list's absolute paths name
        // files on the remote host, and reading them here would index
        // whatever this machine has at those paths — empty results at best,
        // another project's source (fed onward to AI features) at worst.
        // The server pushes a `ProjectSymbols` snapshot instead.
        self.proj.indexing = true;
        let index_task = if local_state {
            let index_root = self.proj.project.as_ref().unwrap().root.clone();
            let stamp = self.stamp();
            let index_store = store.clone();
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        index::build_indexed_warm(&index_root, index_store.as_deref(), files)
                    })
                    .await
                    .unwrap_or_default()
                },
                move |indexed| {
                    Message::Watch(WatchMsg::SymbolIndexDone {
                        stamp: stamp.clone(),
                        indexed,
                    })
                },
            )
        } else {
            Task::none()
        };

        // The file clew was started with, opened in the project it is in —
        // not in another opened while that one waited (its consent not yet
        // answered, ⌘O meanwhile), where it is no file of the project.
        let open_task = match self.pending_open.take() {
            Some(file)
                if self
                    .proj
                    .project
                    .as_ref()
                    .is_some_and(|p| file.starts_with(&p.root)) =>
            {
                let line = self.pending_open_line.take();
                self.open_file(file, line, true) // clears show_overview
            }
            _ => Task::none(),
        };
        // An open Language Servers panel lists THIS project's languages now
        // (its lsp.toml re-lists it again when it loads).
        let panel_task = if self.server_panel {
            self.refresh_server_panel()
        } else {
            Task::none()
        };
        // Its API index, so the views read from it open onto it.
        self.read_docs_ahead();
        // No auto-explain on startup: warm-start from the persisted cache and
        // show what's there. Explanations (re)generate only on an explicit
        // request (whole project / one function) or when a file's hash changes.
        Task::batch([
            stop_old,
            state_task,
            choices_task,
            index_task,
            open_task,
            panel_task,
        ])
    }

    /// Forget everything anchored to the open project: its panes, editors and
    /// popups, its reading state, every derived index and cache, and every
    /// request still in flight for it — by dropping its [`ProjectSession`]
    /// whole. The ONE reset both ways of leaving a project share: opening
    /// another (`on_scan_done`) and switching transport (`connect_to`), which
    /// used to keep the old project's time travel, diff, notes, bookmarks,
    /// tours and caches on screen until the next scan happened to replace
    /// them. There is no list of fields here to keep complete: a field added
    /// to the session is forgotten with it.
    ///
    /// Dropping the session also drops what it owns that runs: its language
    /// servers (their children are killed with their clients) and its
    /// abort-on-drop task handles. Work that must be told to stop elsewhere is
    /// `drop_project_work`'s, which runs first.
    ///
    /// Two drafts the user typed exist nowhere else, so a discarded one is
    /// reported (as is unsaved remote state) rather than left to vanish: in
    /// the status line, and returned, for a caller that sets its own status
    /// after. Told by the return, not by comparing status lines: a notice the
    /// line already held read as no notice at all.
    pub(crate) fn forget_project_state(&mut self) -> Option<String> {
        let left = std::mem::take(&mut self.proj);
        // A failure standing on the status bar is the project's: its Try
        // again acted on the next one — a walkthrough of the project left,
        // generated (and paid for) in the one opened.
        if let Some(notice) = self.failure_notice.take()
            && notice.said == self.status
        {
            self.status.clear();
        }
        // What the project left still waits for is forgotten with it: its
        // answers, arriving late, are nobody's (`App::session_first_req`).
        self.session_first_req = self.next_req_id.load(std::sync::atomic::Ordering::Relaxed);
        // The Language Servers panel's per-language rows were resolved against
        // the project being left (its lsp.toml, its host): they go with it,
        // and a listing still in flight for it is dropped by its stamp.
        self.lsp_located.clear();
        // Its breakpoints go too: they are kept with the project
        // (`breakpoints_store`) and set again when it opens. Held by absolute
        // path, those of a project left stayed in every gutter and every
        // debug run of the next — a remote project with the same paths as a
        // local one drew, and sent its debugger, the local one's.
        self.debug.breakpoints.clear();
        // What was set for its runs goes with it too, and the menu and the
        // sheet open on them.
        self.proj.run_kept.clear();
        self.proj.run_chooser = None;
        self.proj.run_edit = None;
        // A plugin command run on it, and one asking what to run with (at
        // one of its lines, perhaps): the run's end is dropped by its
        // stamp, and left set, "still running" refused every command after.
        self.plugins.running = None;
        self.plugins.running_again = None;
        self.plugins.progress = None;
        self.plugins.prompt = None;
        self.plugins.presses = Default::default();
        // The run itself stops: it read the project left.
        if let Some(stop) = self.plugins.stop.take() {
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        // So does the sheet asking about it ("Set Up Project", Explain All
        // asking first): left up, its Apply acted on whatever project was
        // open by then, at a cost the user had not seen. A first open's sheet
        // asks about the folder it names, not this project, and stays.
        if self
            .setup
            .as_ref()
            .is_some_and(|s| s.mode != crate::app::setup::SetupMode::Open)
        {
            self.setup = None;
        }
        // Nor one still waiting for its look at the project left.
        self.setup_held = None;
        // The two note editors carry a project-RELATIVE anchor plus a draft
        // (which is why neither may outlive its project: Save re-resolves the
        // root when it runs); what the user typed into them is lost with the
        // project, so say so.
        let dropped_drafts = [
            left.reading_note_edit.map(|(_, _, draft)| draft),
            left.note_edit.map(|(_, _, draft)| draft),
        ];
        // Both losses are said, together: the second used to replace the
        // first in the status line.
        let mut discarded = Vec::new();
        if dropped_drafts
            .iter()
            .flatten()
            .any(|draft| !draft.trim().is_empty())
        {
            discarded.push(tr!("Unsaved note was discarded with the previous project").to_string());
        }
        // Anything still marked dirty is a change this client holds and the
        // remote never received. Leaving the project discards it, so say so
        // rather than letting a session's bookmarks or notes disappear without
        // a word.
        if !left.remote_state_dirty.is_empty() {
            let mut lost: Vec<&str> = left.remote_state_dirty.iter().map(String::as_str).collect();
            lost.sort_unstable();
            discarded.push(tr!(
                "Changes not saved on the remote host were discarded: {files}",
                files = lost.join(", ")
            ));
        }
        if discarded.is_empty() {
            return None;
        }
        self.status = discarded
            .into_iter()
            .reduce(|said, part| crate::i18n::sentences(&said, &part))
            .unwrap_or_default();
        Some(self.status.clone())
    }

    /// Close the folder open: its work stopped and its session forgotten, as
    /// opening another does, and the welcome screen back with the folders
    /// opened before. Once a folder was open, the only way to another was
    /// the folder dialog.
    pub(crate) fn close_folder(&mut self) -> Task<Message> {
        if self.proj.project.is_none() {
            return Task::none();
        }
        let stop = self.drop_project_work();
        // Its late answers carry the old epoch, and are dropped.
        self.project_epoch += 1;
        let discarded = self.forget_project_state();
        self.pending_open = None;
        self.pending_open_line = None;
        self.status = discarded.unwrap_or_else(|| tr!("Folder closed").to_string());
        stop
    }

    /// Stop everything running FOR the project being left — the work itself,
    /// not just its results.
    ///
    /// Forgetting the project (`forget_project_state`, which drops its whole
    /// [`ProjectSession`]) makes its results ignorable — their stamps no
    /// longer match — and drops what it owns. What it cannot do is reach work
    /// that runs somewhere else: an Explain pass keeps issuing LLM calls, a
    /// server-side agent keeps calling tools against the OLD root, an LSP
    /// refine keeps querying servers through clones it already holds, and a
    /// debuggee keeps running. All of it is billed, and some of it feeds the
    /// next project's context. So this is not a reset: it is the list of
    /// things to TELL to stop.
    ///
    /// Runs wherever the project's work has to end, before the session is
    /// dropped (the handles and stream ids are in it): at both entries to a
    /// different project — opening one (`on_scan_done`) and switching
    /// transport (`connect_to`) — and when the window closes, which quitting
    /// does to every window (`on_window_closed`).
    /// Distinct from [`Self::drop_connection_state`], which handles the
    /// TRANSPORT dying, and must run before it — the `Cancel` has to reach the
    /// server over the channel the turn started on.
    pub(crate) fn drop_project_work(&mut self) -> Task<Message> {
        // The bottom-up Explain pass is thousands of LLM calls, and an iced
        // `Handle` does NOT abort when dropped: without this the calls keep
        // going (and keep being billed). Aborting stops scheduling; for the
        // client AI endpoint the calls already handed to `spawn_blocking`
        // still finish.
        if let Some(handle) = self.proj.explain.abort.take() {
            handle.abort();
        }
        // A walkthrough being generated, the same: its request runs on, and
        // is billed, after its project is gone.
        if let Some(handle) = self.proj.walk.abort.take() {
            handle.abort();
        }
        // The LSP refine holds CLONES of the old project's language-server
        // clients, so dropping them with the session does not stop it.
        self.abort_refine();
        // A plugin graph being built reads the old project for up to a
        // minute, with its memory, for nobody.
        self.stop_plugin_map_builds(None);
        // And a plugin's sidebar view: its build read on for up to half a
        // minute, its result dropped at the end.
        self.stop_side_builds(None);
        // The agent runs ON THE SERVER against the old root. Its cancel flag
        // lives in the server's map keyed by the stream id, so forgetting the
        // id locally would leave it looping with no way to stop it. (The
        // server also drains its own agent map on `OpenProject`, which covers
        // a lost frame or a client that never sends this.) A plain streamed
        // answer is cancelled there the same way, and one streaming from the
        // provider on THIS machine is aborted — `stop_ask_streams` covers all
        // three, plus a question still being retrieved.
        let stop_ask = self.stop_ask_streams();
        // And what is said of its answers: the conversation stays behind.
        self.stop_speaking();
        // The debuggee belongs to the old project: left running, its variables
        // would keep feeding the new project's Ask context. Literally the same
        // teardown the Stop button performs, rather than a copy of it that
        // reads the same: the copy was where the breakpoint-verdict reset would
        // have gone missing.
        // Its terminals go with the project's own state: the panel is back
        // on its runs.
        self.panel_kind = Default::default();
        Task::batch([stop_ask, self.stop_every_debug_run()])
    }

    /// Read the open project's persisted state on the blocking pool (see
    /// [`LoadedProjectState::read`]); it lands as `ProjectMsg::StateLoaded`.
    fn load_project_state(&mut self, local: bool, store: Option<PathBuf>) -> Task<Message> {
        let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone()) else {
            return Task::none();
        };
        self.proj.inflight.state_loading = true;
        let stamp = self.stamp();
        let read_root = root;
        Task::perform(
            async move {
                let read = tokio::task::spawn_blocking(move || {
                    LoadedProjectState::read(&read_root, store.as_deref(), local)
                })
                .await;
                read_or_unread(read)
            },
            move |state| {
                Message::Project(ProjectMsg::StateLoaded {
                    stamp: stamp.clone(),
                    state: Handoff::new(state),
                })
            },
        )
    }

    /// Record that the user changed per-project store `rel` while the project
    /// state was still loading: the in-memory copy is then newer than what the
    /// load read, and `on_project_state_loaded` keeps it.
    pub(crate) fn touch_project_state(&mut self, rel: &'static str) {
        if self.proj.inflight.state_loading {
            self.proj.inflight.state_touched.insert(rel);
        }
    }

    /// Back where the reader was: the file and line the reading trail
    /// stands on, opened as the project opens on its overview — every
    /// session started from the top, the overview, then "No file open".
    /// Not where a file is open already (one clew was started with, one
    /// opened meanwhile) or another page was gone to, nor for a file no
    /// longer in the project. The overview stays a click away.
    pub(crate) fn back_where_read(&mut self) -> Option<Task<Message>> {
        // The tour's sample, opened for a tour: the tour sets out what is
        // shown, and gives back the layout it found — a file opened here
        // as it began left the reader, at its end, on the last file the
        // tour showed, out of step with the trail.
        let sample = self
            .tour_sample
            .as_ref()
            .is_some_and(|s| self.proj.project.as_ref().is_some_and(|p| p.root == s.root));
        if sample
            || self.active_viewer().is_some()
            || !self.proj.overview.showing
            || self.pending_open.is_some()
        {
            return None;
        }
        let loc = self.proj.history.current_loc()?.clone();
        let listed = self
            .proj
            .project
            .as_ref()?
            .files
            .iter()
            .any(|f| f.abs == loc.path);
        listed.then(|| self.open_file(loc.path, loc.line, false))
    }

    /// The project's persisted state arrived (`ProjectMsg::StateLoaded`). Adopt each
    /// store the user has not changed meanwhile, report any that could not be
    /// read (they are left untouched on disk), replay trail visits made while
    /// loading onto the loaded trail, fill the derived caches where nothing
    /// newer exists, and start the language servers that waited for
    /// `lsp.toml`.
    pub(crate) fn on_project_state_loaded(&mut self, state: LoadedProjectState) -> Task<Message> {
        self.proj.inflight.state_loading = false;
        let touched = std::mem::take(&mut self.proj.inflight.state_touched);
        // With what was found so as the window and the project were opened.
        let mut unused =
            std::mem::take(&mut self.unused).and(std::mem::take(&mut self.proj.inflight.unused));
        let mut tasks: Vec<Task<Message>> = Vec::new();
        if let Some(why) = &state.unread {
            // Nothing was read: the stored trail is still on disk, and what
            // is in memory is only this session's visits.
            self.proj.inflight.state_unread = true;
            unused.add_unread(tr!("the project's saved state ({error})", error = why));
        }

        self.proj.gone_files.extend(state.gone);
        // A trail cleared before this state was read is not this one's to
        // bring back.
        self.proj.trail_cleared = None;
        if let Some(loaded) = state.history {
            match loaded {
                Ok(loaded) => {
                    // Visits made while the trail was loading (a file opened
                    // at startup, a quick click) are replayed onto it, in
                    // order, instead of either copy losing to the other.
                    let during = std::mem::replace(&mut self.proj.history, loaded);
                    let visits = during.flatten();
                    let replayed = !visits.is_empty();
                    for v in visits {
                        self.proj.history.push(v.loc, v.label);
                    }
                    self.proj.trail_collapsed.clear();
                    if replayed {
                        tasks.push(self.save_history());
                    } else if let Some(task) = self.back_where_read() {
                        tasks.push(task);
                    }
                }
                Err(e) => unused.add(Path::new("history.json"), &e),
            }
        }
        if let Some(loaded) = state.bookmarks
            && !touched.contains(bookmarks::REL)
        {
            match loaded {
                Ok(list) => self.proj.bookmarks = list,
                Err(e) => unused.add(Path::new(bookmarks::REL), &e),
            }
        }
        if let Some(loaded) = state.notes
            && !touched.contains(notes::REL)
        {
            match loaded {
                Ok(list) => self.proj.notes = list,
                Err(e) => unused.add(Path::new(notes::REL), &e),
            }
        }
        if let Some(loaded) = state.walk_library
            && !touched.contains(walkthrough::LIBRARY_REL)
        {
            match loaded {
                Ok(library) => self.proj.walk.library = library,
                Err(e) => unused.add(Path::new(walkthrough::LIBRARY_REL), &e),
            }
        }
        if let Some(loaded) = state.reading_target
            && !touched.contains("reading.toml")
        {
            match loaded {
                Ok(target) => {
                    let target = target.unwrap_or_else(inactive::Target::host);
                    if target != self.proj.reading_target {
                        self.proj.reading_target = target;
                        // Re-evaluate the dimming of anything already open.
                        self.redim_open_panes();
                    }
                }
                Err(e) => unused.add(Path::new("reading.toml"), &e),
            }
        }
        // A malformed lsp.toml is surfaced, not silently replaced by defaults
        // (which could resolve a different server than configured).
        if let Some(loaded) = state.lsp_config {
            match loaded {
                Ok(config) => {
                    self.proj.lsp_config = config;
                    // The panel's rows resolve through lsp.toml.
                    if self.server_panel {
                        tasks.push(self.refresh_server_panel());
                    }
                }
                Err(e) => unused.add_unread(e),
            }
        }
        // Derived caches: whatever this session already produced is newer.
        let explained = state.explain.unwrap_or_else(|(path, why)| {
            unused.add(&path, &why);
            explain::Cache::new()
        });
        if !explained.is_empty() {
            if self.proj.explain.cache.is_empty() {
                self.set_explain_cache(explained);
                // Code the index found changed since the last session,
                // before there were explanations here to bring up to date.
                if !self.proj.explain.changed_sources.is_empty() {
                    tasks.push(self.request_auto_refresh());
                }
            } else {
                let cache = self.explain_cache_mut();
                for (node, cached) in explained {
                    cache.entry(node).or_insert(cached);
                }
            }
        }
        match state.overview {
            Ok(Some(cached))
                if self.proj.overview.content.is_none() && !self.proj.overview.generating =>
            {
                self.proj.overview.prompt_hash = Some(cached.prompt_hash);
                // The architecture is read from the import graph too; if
                // imports aren't resolved yet, it fills in when they are
                // (`refresh_architecture`).
                tasks.push(self.install_overview(cached.overview));
                self.refresh_architecture();
            }
            Ok(_) => {}
            Err(e) => unused.add(Path::new(<overview::Cached as Kept>::FILE), &e),
        }
        if let Some(report) = state.stats
            && self.proj.stats.report.is_none()
        {
            self.proj.stats.report = Some(report);
        }
        if !state.embed.entries.is_empty()
            && self.proj.embed_index.entries.is_empty()
            && !self.proj.building_embeddings
        {
            self.proj.embed_index = state.embed;
        }
        // Semantic search on screen as the project opens: its index is
        // brought up to date with the notes just read, as it is when the
        // view is picked.
        if self.semantic_view_showing() {
            tasks.push(self.keep_embed_index());
        }
        match state.embed_unused {
            Some(embed::Unused::Newer(path, why)) => unused.add(&path, &why),
            Some(embed::Unused::Unread(problem)) => unused.add_unread(problem),
            None => {}
        }

        if let Some(said) = unused.said() {
            self.status = said;
        }
        // What the setup sheet asked for, now that the explanations it
        // would redo are known.
        tasks.push(self.apply_pending_setup());
        // What the servers still take, now that `lsp.toml` is known.
        tasks.push(self.look_for_missing_setup());
        // Language servers asked for before `lsp.toml` was known — after the
        // sheet's: a server it fetches is on its way, and is waited for.
        // Asked first, each popped the very download question the sheet's
        // tick had answered, and the tick was skipped.
        for language in std::mem::take(&mut self.proj.inflight.deferred_lsp) {
            tasks.push(self.ensure_lsp(&language));
        }
        // An agent's plugin try may have waited for this project: the
        // watch says only what changes, and a try left for another window
        // stays as it was.
        tasks.push(crate::app::plugins::pending_requests());
        Task::batch(tasks)
    }

    pub(crate) fn on_tree_updated(
        &mut self,
        seq: u64,
        result: ScanResult,
        report: fs_scan::ScanReport,
    ) -> Task<Message> {
        // (Applied only to the project instance this rescan was started for —
        // checked in `dispatch` from its stamp. The root alone could not say
        // that: a local project and a remote one can share an absolute path
        // while being different machines' code, and the file list drives the
        // index, the graphs and the AI context.)
        //
        // Nor when a later rescan's tree is already on screen: this one began
        // before it, so it saw less of the disk — the files created between
        // the two walks — and no later batch would bring them back, since
        // they are no longer news to the registry.
        if seq < self.proj.tree_rescans.1 {
            return Task::none();
        }
        self.proj.tree_rescans.1 = seq;
        let languages_before = self.proj.project_languages.clone();
        if let Some(p) = &mut self.proj.project {
            p.tree = result.tree;
            p.files = Arc::new(result.files);
            p.truncated = result.truncated;
            self.proj.project_languages = served_languages(&p.files);
            self.proj.code_languages = super::setup::setup_languages(&p.files);
            self.proj.file_languages = file_languages(&p.files);
        }
        // A language whose first file came, or whose last went: what its
        // server takes is looked at again.
        let look = if self.proj.project_languages != languages_before {
            self.look_for_missing_setup()
        } else {
            Task::none()
        };
        self.proj.tracked_ignored = report.tracked_ignored.iter().cloned().collect();
        self.left_out_after_tree();
        self.refresh_finder();
        // The file set changed, so imports that were unresolved (or
        // resolved to a since-moved file) may now resolve differently.
        let cycles = self.reresolve_import_graph();
        if let Some(p) = &self.proj.project {
            let size = size_status(p.files.len(), self.symbol_count());
            self.status = match scan_summary(&report) {
                Some(summary) => crate::i18n::sentences(&size, &summary),
                None => size,
            };
        }
        // An automatic pass that waited for this walk (`changes_landing`)
        // begins now, with the file just made among the project's.
        let refresh = if self.proj.refresh_pending {
            self.request_auto_refresh()
        } else {
            Task::none()
        };
        // This is the first point at which a created or deleted Rust file
        // is part of the file set, so it is where the structure index can
        // learn its `impl` blocks — the watcher batch that saw the creation
        // ran against the tree as it was before it (see `on_files_rehashed`).
        Task::batch([cycles, self.request_structure_build(), look, refresh])
    }

    /// Swap a server-sent file list into the project that is already open,
    /// keeping panes, scroll and every derived artifact. Shared by the
    /// watcher's structural notification and the resync `OpenProject` reply, so
    /// the same snapshot lands the same way whichever way it arrives. The
    /// snapshot names the project the server holds — one from a project we've
    /// already left must not splice its file list under the current root —
    /// and its scan order: a tree whose scan started before the one on screen
    /// saw less than it, and is dropped.
    ///
    /// Everything that holds POSITIONS into the old file list is refreshed
    /// with it, as `on_tree_updated` does for a local rescan: the finder's
    /// results are indices into `project.files`, so a finder left open would
    /// otherwise open whatever file now sits at a stale index. Imports that
    /// were unresolved (or resolved to a since-moved file) are re-resolved.
    pub(crate) fn splice_tree(
        &mut self,
        tree_root: &str,
        seq: u64,
        tree: clew_protocol::DirNode,
        files: Vec<clew_protocol::Rel>,
        tracked_ignored: Vec<clew_protocol::Rel>,
    ) -> Task<Message> {
        if !self.owns_server_event(tree_root) || seq <= self.proj.link.server_tree_seq {
            return Task::none();
        }
        let told = self
            .proj
            .link
            .lsp
            .iter()
            .any(|(_, slot)| matches!(slot, LspSlot::Ready(_)));
        let Some(project) = &mut self.proj.project else {
            return Task::none();
        };
        self.proj.link.server_tree_seq = seq;
        let root = project.root.clone();
        // The path-mapping configs the file list names, before and after,
        // with the bases the fetched ones extend: a tsconfig — or a base —
        // created or deleted on the host changes what is fetched.
        let fetched = self.proj.remote_ts_configs.clone();
        let configs = |files: &[fs_scan::FileEntry]| -> Vec<String> {
            let mut rels: Vec<String> = files
                .iter()
                .filter(|f| {
                    imports::is_resolution_metadata(Path::new(&f.rel))
                        || fetched.as_ref().is_some_and(|c| c.reads(&f.abs))
                })
                .map(|f| f.rel.clone())
                .collect();
            rels.sort_unstable();
            rels
        };
        let configs_before = configs(&project.files);
        // What this tree gained and lost, for the notice of changed files
        // that follows it: it says which of them came to be and which went
        // (`tell_servers_of_files`), which the disk says less well of a
        // file here and not at all of one on another machine. Kept only
        // while a server is there to be told.
        if told {
            let before: HashSet<&str> = project.files.iter().map(|f| f.rel.as_str()).collect();
            let after: HashSet<&str> = files.iter().map(String::as_str).collect();
            let delta = &mut self.proj.link.tree_delta;
            for rel in after.difference(&before) {
                delta.removed.remove(*rel);
                delta.created.insert(rel.to_string());
            }
            for rel in before.difference(&after) {
                delta.created.remove(*rel);
                delta.removed.insert(rel.to_string());
            }
        }
        project.tree = tree;
        project.files = Arc::new(
            files
                .into_iter()
                .map(|rel| fs_scan::FileEntry {
                    abs: root.join(&rel),
                    rel,
                })
                .collect(),
        );
        let configs_changed = configs(&project.files) != configs_before;
        self.proj.project_languages = served_languages(&project.files);
        self.proj.code_languages = super::setup::setup_languages(&project.files);
        self.proj.file_languages = file_languages(&project.files);
        // Marked in the tree, as a local rescan marks them.
        self.proj.tracked_ignored = tracked_ignored.into_iter().collect();
        self.left_out_after_tree();
        self.refresh_finder();
        if configs_changed {
            // The configs are settled before the re-resolve starts, so one
            // job runs, against the right ones.
            return self.queue_imports_after_ts_configs(imports::ImportBatch::reresolve);
        }
        self.reresolve_import_graph()
    }

    /// What the file tree's right-click menu does, on its file or folder.
    fn on_tree_menu_act(&mut self, act: crate::app::state::TreeAct) -> Task<Message> {
        use crate::app::state::TreeAct;
        let Some(menu) = self.proj.tree_menu.take() else {
            return Task::none();
        };
        let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone()) else {
            return Task::none();
        };
        let abs = crate::app::content::rel_abs(&root, &menu.rel);
        // A name with a line break (or any control character) in it is
        // not put on the clipboard: pasted into a terminal, the part after
        // the break runs as a command of its own — a repository's file
        // named for that.
        if matches!(act, TreeAct::CopyPath | TreeAct::CopyRelativePath)
            && menu.rel.chars().any(char::is_control)
        {
            self.status = tr!(
                "Didn't copy the path because it contains a line break or another control character"
            )
            .to_string();
            return Task::none();
        }
        match act {
            TreeAct::Open if menu.dir => self.on_toggle_dir(menu.rel),
            TreeAct::Open => self.update(Message::Editor(EditorMsg::OpenRel {
                rel: menu.rel,
                line: None,
            })),
            // Beside what is read: in the split's other half, opened if
            // it is not — the left half from the right one too, not over
            // the file being read.
            TreeAct::OpenInSplit => {
                let split = if self.proj.split {
                    self.proj.active = 1 - self.proj.active.min(1);
                    Task::none()
                } else {
                    self.on_toggle_split()
                };
                let open = self.update(Message::Editor(EditorMsg::OpenRel {
                    rel: menu.rel,
                    line: None,
                }));
                Task::batch([split, open])
            }
            TreeAct::OpenInApp => self.update(Message::Editor(EditorMsg::OpenInApp(abs))),
            TreeAct::CopyPath => {
                // A remote project's path as its host writes it.
                let path = if self.connection.is_remote() {
                    crate::ui::remote_join(&root.display().to_string(), &menu.rel)
                } else {
                    crate::app::content::plain_path(&abs)
                };
                self.status = tr!("Copied {path}", path = path.clone());
                iced::clipboard::write(path)
            }
            TreeAct::CopyRelativePath => {
                self.status = tr!("Copied {path}", path = menu.rel.clone());
                iced::clipboard::write(menu.rel)
            }
            TreeAct::Reveal => {
                if let Err(why) = crate::app::content::reveal_in_file_manager(&abs) {
                    self.status = why;
                }
                Task::none()
            }
            TreeAct::IgnoredFiles => self.update(Message::Window(WindowMsg::ToggleIgnoredFiles)),
        }
    }

    pub(crate) fn on_toggle_dir(&mut self, rel: String) -> Task<Message> {
        // Cmd+click a folder shows its architectural explanation instead
        // of expanding it.
        if self.modifiers.command()
            && let Some(project) = &self.proj.project
        {
            let node = explain::Node::Folder(project.root.join(&rel));
            self.show_right_panel = true;
            return self.show_explanation(node);
        }
        if !self.proj.expanded.remove(&rel) {
            // Opened: what it leaves out is read as it is now — no change
            // is told of inside a build's or a package's folder.
            if self.proj.left_out.listed.contains_key(&rel) {
                self.proj.left_out.stale.insert(rel.clone());
            }
            self.proj.expanded.insert(rel.clone());
        }
        // The keyboard rests where the pointer last pressed.
        self.proj.tree_cursor = Some(rel);
        Task::none()
    }

    /// Whether this project's `.clew/` state may touch the LOCAL filesystem.
    /// A remote project's root is a remote path: reading or creating a
    /// same-pathed `.clew/` on this machine would mix two hosts' data. Its
    /// state stays in memory until persistence migrates over the protocol.
    pub(crate) fn local_project_state(&self) -> bool {
        !self.connection.is_remote()
    }

    /// The work a "…ing" status line named is done and says nothing of its
    /// own: the line is cleared if it still says one of `busy`, so it does
    /// not go on saying "Explaining why…" under the answer. Whatever was
    /// said there since is left to be read.
    pub(crate) fn settle_status(&mut self, busy: &[&str]) {
        if busy.iter().any(|b| self.status == *b) {
            self.status.clear();
        }
    }

    /// The stamp for project-scoped work spawned now (see [`Stamp`]): its
    /// result is accepted while this project instance stays open, across
    /// reconnects of the transport.
    pub(crate) fn stamp(&self) -> Stamp {
        Stamp {
            root: self.proj.project.as_ref().map(|p| p.root.clone()),
            epoch: self.project_epoch,
            conn: None,
        }
    }

    /// The stamp for work that runs over the current transport and dies with
    /// it (a proxied process, a language server, a parked scan): its result
    /// is accepted only while this project instance is open over this very
    /// transport instance.
    pub(crate) fn transport_stamp(&self) -> Stamp {
        Stamp {
            conn: Some(self.conn_gen),
            ..self.stamp()
        }
    }

    /// Whether a result stamped `stamp` still belongs here. `epoch` is the
    /// authority — it tells apart two projects that share an absolute path on
    /// different hosts, and a project from its own reopening, which a `root`
    /// comparison cannot — and `root` is kept as a consistency check on the
    /// same instance.
    pub(crate) fn owns(&self, stamp: &Stamp) -> bool {
        stamp.epoch == self.project_epoch
            && stamp.root.as_deref() == self.proj.project.as_ref().map(|p| p.root.as_path())
            && stamp.conn.is_none_or(|conn| conn == self.conn_gen)
    }

    /// The one ownership check `dispatch` runs on every async message (see
    /// [`Message::origin`]).
    pub(crate) fn owns_origin(&self, origin: Origin<'_>) -> bool {
        match origin {
            Origin::Stamped(stamp) => self.owns(stamp),
            Origin::Transport(conn) => conn == self.conn_gen,
        }
    }

    /// Tell the clew-server which project to scan, so its file-backed flows
    /// (search today) have a file list. Sent on project open and on (re)connect,
    /// whichever happens second; a no-op until both a project and the server are
    /// present.
    pub(crate) fn sync_project_to_server(&mut self) {
        if let (true, Some(project)) = (self.server.is_up(), &self.proj.project) {
            let request = clew_protocol::Request::OpenProject {
                root: project.root.to_string_lossy().into_owned(),
            };
            let _ = self.send_to_server(request);
            // The server now serves THIS project instance: its notifications
            // (watcher changes, symbol publications, state reads) apply to it.
            self.server_epoch = self.project_epoch;
            // This OpenProject answers with a `Tree` for a project that is
            // already on screen, so mark it as a resync: the reply arm splices
            // the file list in place instead of discarding it. On a reconnect
            // that reply is the ONLY report of everything created while the
            // link was down; the watcher restarts from the current state and
            // reports only later changes.
            self.proj.link.pending_tree_resync = true;
            // OpenProject clears the server's approvals; re-push ours (the
            // serial request loop guarantees ordering).
            self.send_lsp_approvals();
        }
    }
}

/// What a project-state read on the blocking pool came back as. A read that
/// panicked is a read that read nothing ([`LoadedProjectState::unread`]) —
/// never a load of empty stores, which lifted the guard on the wholesale
/// trail write and let the visits made since the open replace the stored
/// trail.
pub(crate) fn read_or_unread(
    read: Result<LoadedProjectState, tokio::task::JoinError>,
) -> LoadedProjectState {
    read.unwrap_or_else(|e| {
        LoadedProjectState::unread(tr!("the read failed unexpectedly: {error}", error = e))
    })
}

impl App {
    /// Handle a [`ProjectMsg`]: this feature's share of what `dispatch` routes
    /// (after its one ownership check and the menu bookkeeping).
    pub(crate) fn update_project(&mut self, message: ProjectMsg) -> Task<Message> {
        match message {
            // The picker walks THIS machine, so on a remote session it would
            // hand a local path to the remote server as the project root.
            // Route to the remote browser instead — the same thing the
            // Connect entry point does, including its transport check.
            ProjectMsg::OpenFolderPressed if self.connection.is_remote() => {
                self.connect = Some(ConnectUi::default());
                if self.server.is_up() {
                    self.enter_remote_browser(None);
                }
                Task::none()
            }
            ProjectMsg::OpenFolderPressed => {
                // A dialog that could not open before may now: the line that
                // said so is taken down as another is tried.
                self.settle_status(&[tr!(
                    "No file dialog could open here. Install xdg-desktop-portal or zenity."
                )]);
                pick_folder(self.main_window, tr!("Open a Project Folder").into()).map(|picked| {
                    match picked {
                        Ok(v) => Message::Project(ProjectMsg::FolderPicked(v)),
                        Err(_) => Message::Window(WindowMsg::NoFileDialog),
                    }
                })
            }
            ProjectMsg::FolderPicked(None) => Task::none(),
            // A picker opened before a connect can still answer after it: the
            // path is this machine's, so it is not a remote project's root.
            ProjectMsg::FolderPicked(Some(_)) if self.connection.is_remote() => Task::none(),
            // A dialog can hand back a path that is not there — one typed
            // into GTK's location bar, which completes as it is typed — and
            // opening it offered to set up a project, and make its `.clew`,
            // in a folder that does not exist.
            ProjectMsg::FolderPicked(Some(root)) if !root.is_dir() => {
                self.status = tr!("No folder at {path}", path = root.display());
                // A recent folder gone since: no longer offered.
                if self.recent_folders.contains(&root) {
                    self.recent_folders.retain(|r| *r != root);
                    if let Some(store) = &self.recent_store {
                        crate::app::recent::forget_in(store, &root);
                    }
                }
                Task::none()
            }
            ProjectMsg::CloseFolder => self.close_folder(),
            ProjectMsg::ForgetRecent(folder) => {
                self.recent_folders.retain(|r| *r != folder);
                if let Some(store) = &self.recent_store {
                    crate::app::recent::forget_in(store, &folder);
                }
                Task::none()
            }
            ProjectMsg::RecentRead(read) => {
                // After those opened meanwhile, which are newer.
                let mut folders = std::mem::take(&mut self.recent_folders);
                for r in read {
                    if !folders.contains(&r) {
                        folders.push(r);
                    }
                }
                folders.truncate(crate::app::recent::KEPT);
                self.recent_folders = folders;
                Task::none()
            }
            ProjectMsg::FolderPicked(Some(root)) | ProjectMsg::OpenInstead(root) => {
                // The user asking for a project is the retry a latched
                // handshake refusal does not take on its own; without it
                // `start_scan` would park this root waiting for a server that
                // can never arrive.
                self.retry_server_after_handshake_failure();
                self.request_open(root)
            }
            ProjectMsg::ConsentDenied(root) => {
                if self.pending_consent.as_ref() != Some(&root) {
                    return Task::none();
                }
                self.pending_consent = None;
                self.pending_open = None;
                self.setup = None;
                self.status = tr!("Project not opened").to_string();
                Task::none()
            }
            ProjectMsg::ConsentAllowed(root) => self.on_consent_allowed(root, true),
            ProjectMsg::OpenWithoutSetup(root) => self.on_consent_allowed(root, false),
            ProjectMsg::SetupShow(mode) => {
                // A first open's sheet is answered first. There is one sheet:
                // replaced (⌘⇧E reaches under it), the first open's question
                // read "Checking the project…" for good, and its Open lost
                // what it had ticked.
                if self
                    .setup
                    .as_ref()
                    .is_some_and(|s| s.mode == crate::app::setup::SetupMode::Open)
                {
                    return Task::none();
                }
                // Explaining needs a key: without one, Settings, where it
                // goes (the config may have changed since the flag was set).
                if mode == crate::app::setup::SetupMode::Explain
                    && let Err(open_settings) = self.require_llm()
                {
                    return open_settings;
                }
                // A pass running already: nothing to ask the cost of. Its
                // sheet came up over the first pass — from Semantic Search's
                // link, from the Overview's Generate — counted the whole
                // project again, and its Explain, pressed, started nothing.
                if mode == crate::app::setup::SetupMode::Explain && self.proj.explain.running {
                    self.status = tr!("Explain All is already running").into();
                    return Task::none();
                }
                match self.proj.project.as_ref() {
                    Some(p) => {
                        let root = p.root.clone();
                        self.show_setup(mode, root)
                    }
                    None => Task::none(),
                }
            }
            ProjectMsg::SetupCounted { seq, root, census } => {
                if seq == self.setup_seq {
                    self.on_setup_counted(root, census)
                } else {
                    Task::none()
                }
            }
            ProjectMsg::SetupReveal(seq) => {
                self.on_setup_reveal(seq);
                Task::none()
            }
            ProjectMsg::SetupServers(on) => {
                if let Some(setup) = self.setup.as_mut() {
                    setup.servers = on;
                    setup.servers_declined = !on;
                }
                Task::none()
            }
            ProjectMsg::SetupExplain(on) => {
                if let Some(setup) = self.setup.as_mut() {
                    setup.explain = on && self.llm_available;
                }
                Task::none()
            }
            ProjectMsg::SetupLanguage(language) => {
                if let Some(setup) = self.setup.as_mut() {
                    setup.language = language;
                    setup.count_calls();
                    // New figures, to be read before Enter presses Explain.
                    self.setup_counted_at = Some(std::time::Instant::now());
                }
                Task::none()
            }
            ProjectMsg::SetupApply => self.on_setup_apply(),
            ProjectMsg::MissingSetupFound { seq, servers, .. } => {
                self.on_missing_setup_found(seq, servers)
            }
            ProjectMsg::GitStatusRead { result, .. } => {
                self.proj.git_status_loading = false;
                // Not a repository (or git refused): no marks, not old ones.
                self.proj.git_status = result.unwrap_or_default().into_iter().collect();
                Task::none()
            }
            ProjectMsg::HeadRead { result, .. } => {
                self.proj.head_loading = false;
                // Not a repository (or git refused): no branch, not the old one.
                self.proj.head = result.ok().flatten();
                Task::none()
            }
            ProjectMsg::SetUpMissing => self.on_set_up_missing(),
            ProjectMsg::SetupClose => {
                // A first open's sheet is answered with Open or Not now.
                if self
                    .setup
                    .as_ref()
                    .is_some_and(|s| s.mode != crate::app::setup::SetupMode::Open)
                {
                    self.setup = None;
                }
                // Nor does one asked for a moment before come up after.
                self.setup_held = None;
                Task::none()
            }
            ProjectMsg::ScanDone { result, report, .. } => {
                // Accept only the scan we are waiting for: a slow scan of a
                // project the user has already left must not re-open it. The
                // root is not enough to say so — after a switch to a remote
                // host the same path names the OTHER machine's project, so a
                // local scan started before the switch must not install this
                // machine's tree as that project's (its transport-bound stamp
                // was checked in `dispatch`); within one instance, only the root still
                // being waited for opens.
                if !self.scanning || self.pending_scan_root.as_ref() != Some(&result.root) {
                    return Task::none();
                }
                self.pending_scan_root = None;
                self.on_scan_done(result, report)
            }
            ProjectMsg::StateLoaded { state, .. } => match state.take() {
                Some(state) => self.on_project_state_loaded(state),
                None => Task::none(),
            },
            ProjectMsg::TreeUpdated {
                seq,
                result,
                report,
                ..
            } => self.on_tree_updated(seq, result, report),
            ProjectMsg::ToggleDir(rel) => self.on_toggle_dir(rel),
            ProjectMsg::LeftOutRead { listings, .. } => self.on_left_out_read(listings),
            ProjectMsg::FolderFound(rel) => self.on_folder_found(rel),
            ProjectMsg::TreeMenuFor { rel, dir } => {
                self.proj.tree_menu_for = Some((rel, dir));
                self.proj.tree_menu_keys = false;
                Task::none()
            }
            ProjectMsg::TreeMenuAt { x, y } => {
                // No row said it was pressed — the room under the rows, a
                // view with none: the view's own menu, of no row
                // (`TreeMenu::rel` empty).
                let on_row = self.proj.tree_menu_for.is_some();
                if self.proj.project.is_some() {
                    let (rel, dir) = self.proj.tree_menu_for.take().unwrap_or_default();
                    self.proj.context_menu = None;
                    if on_row {
                        self.proj.tree_cursor = Some(rel.clone());
                    }
                    // A file on this computer that the system would show, not
                    // run, may be opened in its own application.
                    let opens = on_row
                        && !dir
                        && !self.connection.is_remote()
                        && self.proj.project.as_ref().is_some_and(|p| {
                            crate::app::content::opens_in_its_app(&crate::app::content::rel_abs(
                                &p.root, &rel,
                            ))
                        });
                    self.proj.tree_menu = Some(crate::app::state::TreeMenu {
                        rel,
                        dir,
                        opens,
                        x,
                        y,
                    });
                    // Opened from the keys (⇧F10, the Menu key): on its
                    // first row, Enter runs it — with nothing chosen,
                    // Enter did nothing until ↓ was pressed.
                    if std::mem::take(&mut self.proj.tree_menu_keys) {
                        return self.raise_ring(true);
                    }
                }
                Task::none()
            }
            ProjectMsg::TreeMenuClosed => {
                self.proj.tree_menu = None;
                Task::none()
            }
            ProjectMsg::TreeMenuAct(act) => self.on_tree_menu_act(act),
        }
    }
}
