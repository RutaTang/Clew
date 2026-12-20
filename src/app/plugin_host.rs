//! What a plugin may ask of the open project (`clew_plugin::runtime::Host`),
//! answered here for a local project and through the server for a remote
//! one, as the rest of the window reads them (`App::local_project_state`).
//!
//! A plugin runs on a blocking thread, so the remote answers, which are
//! asynchronous, are waited for with the runtime's handle. Every path a
//! plugin names has passed `confine::check_lexical` in the runtime already;
//! a local read confines it again against the root
//! (`read_confined_capped_checked`), as every read of the window's does.

use std::path::PathBuf;
use std::sync::Arc;

use clew_core::fs_scan::FileEntry;
use clew_plugin::manifest::{Connection, SettingValue};
use clew_plugin::runtime::{
    BlameLine, Commit, Hit, Host, Level, NetFailure, ProjectInfo, Query, Request, Response, Symbol,
};

use crate::app::rpc::AiClient;

/// The most of a file a plugin may read.
const MAX_READ_BYTES: u64 = 4 * 1024 * 1024;

/// Where the project is read from.
enum Source {
    Local(PathBuf),
    Remote(AiClient, tokio::runtime::Handle),
}

/// The open project, as plugins see it.
pub(crate) struct ProjectHost {
    source: Source,
    name: String,
    files: Arc<Vec<FileEntry>>,
    partial: bool,
    /// What the plugin logs and how far it has come, for the window.
    events: std::sync::Mutex<Vec<HostEvent>>,
    /// How far a run has come, as the plugin said: done in the high half,
    /// the total in the low; read by the window while it runs.
    progress: Arc<std::sync::atomic::AtomicU64>,
    /// Set when the user asks the run to stop.
    stop: Arc<std::sync::atomic::AtomicBool>,
    /// When the run must end: a remote call waited on gives up then.
    ends: std::sync::Mutex<Option<std::time::Instant>>,
    /// Each file's place in `files`, by its path, made at the first read:
    /// a plugin reading every file looked each up across all of them.
    index: std::sync::OnceLock<std::collections::HashMap<String, usize>>,
    /// What the user set the plugin's settings to, as the run began: one
    /// changed meanwhile is the next run's.
    settings: std::collections::BTreeMap<String, SettingValue>,
    /// Where the tokens the user gave are kept, and the plugin run, whose
    /// they are; `None` for one only tried, which connects to nothing.
    tokens: Option<(PathBuf, String)>,
}

/// `done` of `total`, packed as [`ProjectHost`] keeps it.
pub(crate) fn unpack_progress(packed: u64) -> (u32, u32) {
    ((packed >> 32) as u32, packed as u32)
}

/// What a plugin said while it ran, for the window to show once it is done.
#[derive(Debug, Clone)]
pub(crate) enum HostEvent {
    Log(Level, String),
    /// It asks for the user to be shown where this connection of its is
    /// connected.
    Connect(String),
}

impl ProjectHost {
    /// A host over a local project at `root`.
    pub(crate) fn local(
        root: PathBuf,
        name: String,
        files: Arc<Vec<FileEntry>>,
        partial: bool,
    ) -> Self {
        ProjectHost {
            source: Source::Local(root),
            name,
            files,
            partial,
            events: Default::default(),
            progress: Default::default(),
            stop: Default::default(),
            ends: Default::default(),
            index: Default::default(),
            settings: Default::default(),
            tokens: None,
        }
    }

    /// A host over a remote project, read through `ai`; remote answers are
    /// waited for on `handle`.
    pub(crate) fn remote(
        ai: AiClient,
        handle: tokio::runtime::Handle,
        name: String,
        files: Arc<Vec<FileEntry>>,
        partial: bool,
    ) -> Self {
        ProjectHost {
            source: Source::Remote(ai, handle),
            name,
            files,
            partial,
            events: Default::default(),
            progress: Default::default(),
            stop: Default::default(),
            ends: Default::default(),
            index: Default::default(),
            settings: Default::default(),
            tokens: None,
        }
    }

    /// What the window sets when the user stops the run.
    pub(crate) fn with_stop(mut self, stop: Arc<std::sync::atomic::AtomicBool>) -> Self {
        self.stop = stop;
        self
    }

    /// What the user set the settings of the plugin run to.
    pub(crate) fn with_settings(
        mut self,
        settings: std::collections::BTreeMap<String, SettingValue>,
    ) -> Self {
        self.settings = settings;
        self
    }

    /// The plugin run is `id`, installed in `data`: what it connects to is
    /// sent the tokens the user gave it there.
    pub(crate) fn with_tokens(mut self, data: PathBuf, id: String) -> Self {
        self.tokens = Some((data, id));
        self
    }

    /// Where the plugin's progress is told, for the window to read.
    pub(crate) fn with_progress(mut self, progress: Arc<std::sync::atomic::AtomicU64>) -> Self {
        self.progress = progress;
        self
    }

    /// What the plugin said while it ran.
    pub(crate) fn take_events(&self) -> Vec<HostEvent> {
        std::mem::take(&mut *self.events.lock().unwrap_or_else(|e| e.into_inner()))
    }

    fn entry(&self, rel: &str) -> Option<&FileEntry> {
        let index = self.index.get_or_init(|| {
            self.files
                .iter()
                .enumerate()
                .map(|(at, f)| (f.rel.clone(), at))
                .collect()
        });
        index.get(rel).and_then(|&at| self.files.get(at))
    }

    /// Wait for `future` on the remote runtime — until the user stops the
    /// run or its time is up. Waited for whole, a read of a slow host held a
    /// stopped run for a minute (a git log, five), the chip saying it was
    /// stopping and every other command refused meanwhile.
    fn wait<T>(
        &self,
        handle: &tokio::runtime::Handle,
        future: impl std::future::Future<Output = Result<T, String>>,
    ) -> Result<T, String> {
        let stop = self.stop.clone();
        let ends = *self.ends.lock().unwrap_or_else(|e| e.into_inner());
        handle.block_on(async move {
            let given_up = async {
                loop {
                    if stop.load(std::sync::atomic::Ordering::Relaxed) {
                        return clew_plugin::runtime::STOPPED_BY_USER.to_string();
                    }
                    if ends.is_some_and(|ends| std::time::Instant::now() >= ends) {
                        return "the run's time ran out".to_string();
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
            };
            tokio::select! {
                answer = future => answer,
                why = given_up => Err(why),
            }
        })
    }
}

impl Host for ProjectHost {
    fn setting(&self, id: &str) -> Option<SettingValue> {
        self.settings.get(id).cloned()
    }

    fn language(&self) -> String {
        crate::i18n::current().code().to_string()
    }

    fn info(&self) -> ProjectInfo {
        ProjectInfo {
            name: self.name.clone(),
            files: self.files.len().min(u32::MAX as usize) as u32,
            partial: self.partial,
            remote: matches!(self.source, Source::Remote(..)),
        }
    }

    fn files(&self) -> Vec<String> {
        self.files.iter().map(|f| f.rel.clone()).collect()
    }

    fn read(&self, path: &str) -> Result<String, String> {
        let entry = self
            .entry(path)
            .ok_or_else(|| format!("{path} is not a file of the project"))?;
        match &self.source {
            Source::Local(root) => {
                match clew_core::fs_scan::read_confined_capped_checked(
                    root,
                    &entry.abs,
                    MAX_READ_BYTES,
                ) {
                    Ok(Some(text)) => Ok(text),
                    Ok(None) => Err(format!("{path} is not text, or larger than 4 MB")),
                    Err(e) => Err(format!("{path}: {e}")),
                }
            }
            Source::Remote(ai, handle) => {
                let rels = vec![path.to_string()];
                let read = self.wait(handle, async {
                    let ask = |rels| ai.request(clew_protocol::Request::ReadSources { rels });
                    Ok(crate::sources::read(rels, ask).await)
                })?;
                read.files
                    .into_iter()
                    .find(|(rel, _)| rel == path)
                    .map(|(_, text)| text)
                    .ok_or_else(|| match read.unread.into_iter().next() {
                        Some((_, Some(why))) => format!("{path}: {why}"),
                        _ => format!("could not read {path} from the remote host"),
                    })
            }
        }
    }

    fn outline(&self, path: &str) -> Result<Vec<Symbol>, String> {
        let text = self.read(path)?;
        let lang = crate::highlight::detect(std::path::Path::new(path))
            .ok_or_else(|| format!("Clew has no outline for {path}"))?;
        Ok(clew_core::outline::extract(&text, lang)
            .into_iter()
            .map(|s| Symbol {
                name: s.name,
                kind: s.kind,
                line: s.line.min(u32::MAX as usize) as u32,
                end_line: s.end_line.min(u32::MAX as usize) as u32,
            })
            .collect())
    }

    fn search(&self, query: &Query) -> Result<Vec<Hit>, String> {
        let include = query.include.join(" ");
        let exclude = query.exclude.join(" ");
        let (hits, error) = match &self.source {
            Source::Local(root) => {
                let report = clew_core::search::search_report(
                    root,
                    self.files.clone(),
                    clew_core::search::SearchOptions {
                        query: query.query.clone(),
                        regex: query.regex,
                        case_sensitive: query.case_sensitive,
                        whole_word: query.whole_word,
                        include,
                        exclude,
                    },
                );
                let hits = report
                    .hits
                    .into_iter()
                    .map(|h| (h.rel, h.line, h.preview))
                    .collect::<Vec<_>>();
                (hits, report.error)
            }
            Source::Remote(ai, handle) => {
                let request = clew_protocol::Request::Search {
                    query: query.query.clone(),
                    regex: query.regex,
                    case_sensitive: query.case_sensitive,
                    whole_word: query.whole_word,
                    include,
                    exclude,
                };
                match self.wait(handle, ai.request(request))? {
                    clew_protocol::Event::SearchResults { hits, error, .. } => (
                        hits.into_iter()
                            .map(|h| (h.rel.to_string(), h.line, h.preview))
                            .collect::<Vec<_>>(),
                        error,
                    ),
                    _ => return Err("the search was not answered".to_string()),
                }
            }
        };
        if let Some(error) = error {
            return Err(error);
        }
        Ok(hits
            .into_iter()
            .map(|(path, line, text)| Hit {
                path,
                line: line.min(u32::MAX as usize) as u32,
                text,
            })
            .collect())
    }

    fn git_log(&self, path: Option<&str>, limit: u32) -> Result<Vec<Commit>, String> {
        let op = clew_protocol::GitOp::Log {
            all: false,
            rel: path.map(String::from),
            author: None,
            grep: None,
            find: None,
            skip: 0,
            limit: limit.max(1) as usize,
        };
        let result = match &self.source {
            Source::Local(root) => clew_core::git::run_op(root, op).map_err(|e| e.to_string())?,
            Source::Remote(ai, handle) => self.wait(handle, ai.git(op))?,
        };
        let clew_protocol::GitResult::Log(page) = result else {
            return Err("git answered something else".to_string());
        };
        Ok(page
            .commits
            .into_iter()
            .map(|c| Commit {
                id: c.sha,
                author: c.author,
                time: c.time,
                subject: c.subject,
            })
            .collect())
    }

    fn git_blame(&self, path: &str) -> Result<Vec<BlameLine>, String> {
        let entry = self
            .entry(path)
            .ok_or_else(|| format!("{path} is not a file of the project"))?;
        let info = match &self.source {
            Source::Local(root) => {
                clew_core::git::try_info(root, &entry.abs).map_err(|e| e.to_string())?
            }
            Source::Remote(ai, handle) => {
                let request = clew_protocol::Request::GitInfo {
                    rel: path.to_string(),
                };
                match self.wait(handle, ai.request(request))? {
                    clew_protocol::Event::GitInfo { info, .. } => info,
                    _ => return Err("git answered something else".to_string()),
                }
            }
        };
        let info = info.ok_or_else(|| "the project has no git history".to_string())?;
        Ok(info
            .blame
            .into_iter()
            .enumerate()
            .map(|(i, b)| BlameLine {
                line: (i + 1).min(u32::MAX as usize) as u32,
                author: b.author,
                time: b.time,
                commit: b.commit,
            })
            .collect())
    }

    fn send(&self, connection: &Connection, request: &Request) -> Result<Response, NetFailure> {
        use clew_plugin::connect::{REQUEST_DEADLINE, send};
        let Some((data, id)) = &self.tokens else {
            return Err(NetFailure::NotConnected);
        };
        let ends = *self.ends.lock().unwrap_or_else(|e| e.into_inner());
        let within = ends.map_or(REQUEST_DEADLINE, |ends| {
            ends.saturating_duration_since(std::time::Instant::now())
        });
        send(data, id, connection, request, within, &|| self.stop_asked())
    }

    fn connected(&self, connection: &Connection) -> bool {
        let tokens = self.tokens.as_ref();
        tokens.is_some_and(|(data, id)| clew_plugin::tokens::connected(data, id, connection))
    }

    fn address(&self, connection: &Connection) -> Option<String> {
        let (data, id) = self.tokens.as_ref()?;
        clew_plugin::tokens::address(data, id, connection)
    }

    fn connect(&self, connection: &Connection) {
        let mut events = self.events.lock().unwrap_or_else(|e| e.into_inner());
        events.push(HostEvent::Connect(connection.id.clone()));
    }

    fn progress(&self, done: u32, total: u32) {
        self.progress.store(
            (u64::from(done) << 32) | u64::from(total),
            std::sync::atomic::Ordering::Relaxed,
        );
    }

    fn log(&self, level: Level, message: &str) {
        self.events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(HostEvent::Log(level, message.to_string()));
    }
    fn note(&self, note: clew_plugin::runtime::LogNote) {
        self.log(Level::Warning, &crate::app::plugins::log_note_words(note));
    }
    fn stop_asked(&self) -> bool {
        self.stop.load(std::sync::atomic::Ordering::Relaxed)
    }
    fn run_ends(&self, ends: std::time::Instant) {
        *self.ends.lock().unwrap_or_else(|e| e.into_inner()) = Some(ends);
    }
}
