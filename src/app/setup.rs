//! Setting a project up: what its first open asks — where clew keeps its
//! data, its language servers, explaining it — and what "Set Up Project"
//! and Explain All ask again (see [`ProjectSetup`]).
//!
//! The free, local work (the scan, the symbol index, the graphs) starts on
//! its own. What downloads, runs the project's code or costs money waits for
//! this one sheet, asked once, instead of questions that came one by one
//! whenever a file of a new language happened to open.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use iced::Task;

use clew_core::{fs_scan, highlight, lsp, outline};

use crate::app::message::{Message, ProjectMsg};
use crate::app::model::LspSlot;
use crate::app::state::App;
use crate::explain;
use crate::{tr, trn};

/// What the sheet is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupMode {
    /// A first open: where clew keeps its data, then what to set up. Not
    /// answering it opens nothing.
    Open,
    /// "Set Up Project": what to set up now.
    Manage,
    /// Explain All, asked first: what it costs.
    Explain,
}

/// What setting a language server up takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fetch {
    /// Nothing: installed, or on the PATH.
    Nothing,
    /// A download of a verified binary.
    Download,
    /// An install with a tool of the machine's (`go`, `npm`, `cargo`).
    Install(String),
    /// Nothing fetched: the server's own program, already on this
    /// computer, chosen for the project in place of Clew's copy — as a
    /// first open offers it ([`crate::LspMsg::FoundOnPath`]). The tour said
    /// "pyright: install with npm" with pyright on the PATH.
    OnPath(PathBuf),
    /// Nothing Clew can fetch: the server runs from a toolchain of the
    /// machine's that is not installed (Lean's, through elan), and how to
    /// install it. Said on the sheet; a Lean project opened on a machine
    /// without Lean was not told of it there at all.
    Missing(&'static str),
}

impl Fetch {
    /// Whether setting the server up fetches or picks something: not
    /// [`Fetch::Nothing`], nor [`Fetch::Missing`], which only the user can
    /// put in place.
    pub fn fetches(&self) -> bool {
        matches!(self, Fetch::Download | Fetch::Install(_) | Fetch::OnPath(_))
    }
}

/// A language server the project needs, as the sheet lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupServer {
    pub language: String,
    pub name: String,
    pub fetch: Fetch,
    /// It builds the project to understand it: it runs the project's own
    /// code.
    pub builds: bool,
}

impl SetupServer {
    /// Whether setting it up asks anything: a download, an install or the
    /// leave to build.
    pub fn asks(&self) -> bool {
        self.fetch != Fetch::Nothing || self.builds
    }

    /// Whether the sheet can set it up: not one whose toolchain is not
    /// installed ([`Fetch::Missing`]), listed to say how to get it.
    pub fn settable(&self) -> bool {
        !matches!(self.fetch, Fetch::Missing(_))
    }
}

/// How long the sheet's estimate stands before Enter presses its Explain:
/// a held or doubled Enter — the first opening the sheet from the command
/// bar — started a paid pass whose cost was never on screen to be read.
/// A press of the button itself is not held back.
pub const SHEET_READ: std::time::Duration = std::time::Duration::from_millis(700);

/// How long a sheet asked for over the open project waits, off screen, for
/// its look at the project: most looks are in well within it, and the
/// sheet opens saying what it found. Put up at once, it said "Counting…"
/// for an instant and then set its figures in that line's place — a flash
/// at every open. Past this it opens on the look still under way, its
/// figures' places standing.
pub const SHEET_HOLD: std::time::Duration = std::time::Duration::from_millis(200);

/// What a look at the project found.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Census {
    /// The servers that take something to set up (see [`SetupServer::asks`]).
    pub servers: Vec<SetupServer>,
    /// About how many AI calls explaining what is not explained yet takes;
    /// `None` where it cannot be told (a project on another machine).
    pub calls: Option<usize>,
    /// How many AI calls an Explain All makes now, counted over what is
    /// explained already ([`explain::calls_left`]): what `calls` becomes,
    /// in the language the sheet writes in, where there was something
    /// explained to count over. `None` where there was not, and `calls` is
    /// an estimate of all the code.
    pub left: Option<explain::Left>,
    /// About how many files and folders an Explain All writes a summary
    /// of: what the Overview written after it reads, and so what that one
    /// call is sized by ([`crate::app::usage::overview_estimate`]).
    pub nodes: usize,
}

/// The sheet on screen: what it is for, for which project, what is ticked,
/// and what the look at the project found (`None` while it looks).
#[derive(Debug, Clone)]
pub struct ProjectSetup {
    pub mode: SetupMode,
    pub root: PathBuf,
    pub servers: bool,
    /// The reader said no to the servers: unticked them, or chose Open
    /// without setup. Not the same as `servers` off, which a look that
    /// found nothing to set up also leaves — a later server that needs a
    /// download is asked about then.
    pub servers_declined: bool,
    pub explain: bool,
    pub census: Option<Census>,
    /// The look found no code to explain in the sheet's folder — not
    /// "all of it explained already", which the count less what is
    /// explained also makes 0.
    pub no_code: bool,
    /// What the explanations are to be written in, by its English name.
    pub language: String,
}

impl ProjectSetup {
    /// The calls left, where they were counted, are those in the sheet's
    /// language: another than the code is explained in explains all of it
    /// again.
    pub(crate) fn count_calls(&mut self) {
        if let Some(census) = &mut self.census
            && let Some(left) = &census.left
        {
            census.calls = Some(left.in_language(&self.language));
        }
    }
}

/// What a first open's answer asked for, carried out once the project is
/// open and its language choices and saved state have loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupIntent {
    pub root: PathBuf,
    /// The languages whose servers to set up now, and how.
    pub fetch: Vec<(String, Fetch)>,
    pub explain: bool,
    /// The sheet's servers were left unticked (or the answer was Open
    /// without setup): no language server is asked about on this open —
    /// each is left "not set up", for the status bar's Set up to offer.
    pub servers_not_now: bool,
}

/// Most files the estimate reads; past it, the rest are taken to be like
/// the ones read.
const SAMPLE_FILES: usize = 400;
/// A file larger than this is not read for the estimate.
const SAMPLE_MAX_BYTES: u64 = 512 * 1024;

/// About how many AI calls explaining `files` takes: one for each function,
/// each type, each file with something to explain and each folder holding
/// one (the pass's own units), read from an even sample of the code files
/// and scaled to all of them.
#[cfg(test)]
pub(crate) fn estimate_calls(files: &[fs_scan::FileEntry]) -> usize {
    estimate_units(files).calls
}

/// What a look at a project's files counts of an Explain All of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Units {
    /// The pass's own AI calls (`estimate_calls`).
    pub calls: usize,
    /// Of what they explain, the files and the folders: the summaries the
    /// Overview is written from.
    pub nodes: usize,
}

/// `estimate_calls`, and with it how many of those calls are a file's or
/// a folder's.
pub(crate) fn estimate_units(files: &[fs_scan::FileEntry]) -> Units {
    let code: Vec<(&fs_scan::FileEntry, &'static str)> = files
        .iter()
        .filter_map(|f| highlight::detect(&f.abs).map(|lang| (f, lang)))
        .collect();
    if code.is_empty() {
        return Units::default();
    }
    let step = code.len().div_ceil(SAMPLE_FILES);
    let (mut read, mut units, mut with_content) = (0usize, 0usize, 0usize);
    let mut folders = std::collections::HashSet::new();
    for (i, (file, lang)) in code.iter().enumerate() {
        let in_sample = i % step == 0;
        if !in_sample {
            continue;
        }
        let small = std::fs::metadata(&file.abs).is_ok_and(|m| m.len() <= SAMPLE_MAX_BYTES);
        let Some(source) = small
            .then(|| std::fs::read_to_string(&file.abs).ok())
            .flatten()
        else {
            continue;
        };
        read += 1;
        let symbols = outline::extract(&source, lang);
        // A function and a type each take a call of their own.
        units += symbols
            .iter()
            .filter(|s| {
                // (A document's figure is explained with its section.)
                (outline::is_callable(&s.kind) && !clew_core::passages::is_item(&s.kind))
                    || crate::typegraph::TYPE_KINDS.contains(&s.kind.as_str())
            })
            .count();
        if !symbols.is_empty() {
            with_content += 1;
            if let Some(parent) = Path::new(&file.rel).parent() {
                folders.insert(parent.to_path_buf());
            }
        }
    }
    // None of the sample could be read (each too large, or not text): a
    // call a file, as a guess — 0 says there is no code at all, and the
    // sheet said so of a folder holding a 9 MB `sqlite3.c`.
    if read == 0 {
        return Units {
            calls: code.len(),
            nodes: code.len(),
        };
    }
    let scale = code.len() as f64 / read as f64;
    // Folders are not sampled away: every folder holding a sampled file
    // with content counts once, and those the sample skipped are guessed
    // at the same rate.
    let folders = (folders.len() as f64 * scale.sqrt()).round() as usize;
    // At least one where there is code: scripts with no functions in them
    // are code too.
    Units {
        calls: (((units + with_content) as f64 * scale).round() as usize + folders).max(1),
        nodes: (with_content as f64 * scale).round() as usize + folders,
    }
}

/// The AI calls an Explain All making `calls` of its own makes in all: its
/// own, and the one the Overview is written with once it is done
/// (`on_explain_done`). That one stood in no figure the sheet asked by,
/// and on a small project it is the largest of them: after "5 AI calls,
/// 8.6k tokens" a sixth read and wrote 11k more. None where the pass has
/// none of its own: nothing is started.
pub(crate) fn calls_in_all(calls: usize) -> usize {
    if calls == 0 { 0 } else { calls + 1 }
}

/// Whether there is code among `files`: any file of a language Clew reads
/// — what Explain explains and the overview is of. Not only the languages
/// a server is set up for: a folder of shell scripts or SQL migrations is
/// code too, and opened on no overview of it.
pub(crate) fn has_code(files: &[fs_scan::FileEntry]) -> bool {
    files.iter().any(|f| highlight::detect(&f.abs).is_some())
}

impl App {
    /// Whether the folder open has no code in it ([`has_code`]): a
    /// folder of notes. False with no folder open.
    pub(crate) fn no_code(&self) -> bool {
        self.proj.code_languages.is_empty()
            && self
                .proj
                .project
                .as_ref()
                .is_some_and(|p| !has_code(&p.files))
    }
}

/// What decides the servers a project runs and what each still takes to
/// set up: the project's `lsp.toml` and the user's choices for it (clew's
/// own defaults on a first open, before either is read), and the leave to
/// build each server has on record for it. A copy, so a look runs off the
/// UI thread.
#[derive(Debug, Clone, Default)]
pub(crate) struct ServerLook {
    pub config: lsp::config::ProjectLspConfig,
    pub choices: clew_protocol::LanguageChoices,
    pub trust: clew_core::trust::Trust,
    /// Where a server's own program is looked for: the PATH children get.
    /// (Set here for a test, whose PATH is its thread's: the look runs on
    /// another.)
    pub path: Option<std::ffi::OsString>,
}

impl ServerLook {
    /// The language servers `languages` need in the project at `root` that
    /// take something to set up: a download, an install, or the leave to
    /// build that is not on record yet. Blocking: looks for each on disk.
    pub(crate) fn servers_for(&self, root: &Path, languages: &[String]) -> Vec<SetupServer> {
        languages
            .iter()
            .filter_map(|language| {
                let server = self.config.resolve_with(language, &self.choices)?;
                let fetch = match lsp::store::locate_on(&server, self.path.as_deref()) {
                    lsp::store::Located::NeedsDownload { download, .. } => self
                        .on_path(&server.server_name, download.binary, root)
                        .map_or(Fetch::Download, Fetch::OnPath),
                    // Its own program on this computer; else an install —
                    // or, where what installs it is not here (no npm), how
                    // to get that.
                    lsp::store::Located::NeedsInstall { install, .. } => {
                        match self.on_path(&server.server_name, install.binary, root) {
                            Some(found) => Fetch::OnPath(found),
                            None => match lsp::store::missing_installer(
                                install.tool,
                                self.path.as_deref(),
                            ) {
                                Some(how) => Fetch::Missing(how),
                                None => Fetch::Install(install.tool.to_string()),
                            },
                        }
                    }
                    // A toolchain not installed: said, with how to get it.
                    lsp::store::Located::Unsupported(_) => Fetch::Missing(
                        lsp::store::missing_toolchain(&server, self.path.as_deref())?,
                    ),
                    // The user's own program, run as found in place of
                    // Clew's copy (pyright installed with pip): said so, and
                    // set up as theirs, as one a download would replace is.
                    // The sheet said nothing of Python's server at all.
                    lsp::store::Located::Ready(found)
                        if server.chosen.is_none()
                            && self.users_own(&server.server_name).as_ref() == Some(&found) =>
                    {
                        Fetch::OnPath(found)
                    }
                    lsp::store::Located::Ready(_) | lsp::store::Located::RepoCommand(_) => {
                        Fetch::Nothing
                    }
                };
                // Let build already: nothing to ask. Nor of a server that
                // cannot run here yet.
                let builds = server.runs_project_code().is_some()
                    && !matches!(fetch, Fetch::Missing(_))
                    && !self.trust.is_build_trusted(None, root, &server.server_name);
                Some(SetupServer {
                    language: language.clone(),
                    name: server.server_name,
                    fetch,
                    builds,
                })
            })
            .filter(SetupServer::asks)
            .collect()
    }

    /// The program of the user's own that Clew runs as found for
    /// `server_name` rather than installing its copy, on this look's PATH.
    fn users_own(&self, server_name: &str) -> Option<PathBuf> {
        let path = self
            .path
            .clone()
            .unwrap_or_else(clew_core::linerpc::child_path);
        lsp::store::already_installed_on(server_name, &path)
    }

    /// The server `server_name`'s own program — `binary` names where it
    /// lands in Clew's copy, its file name what it goes by on the PATH —
    /// when this computer has one worth using, as a first open would offer
    /// it. Not for a server Clew's own install keeps from running the
    /// project's code ([`lsp::langenv::pins`]).
    fn on_path(&self, server_name: &str, binary: &str, root: &Path) -> Option<PathBuf> {
        if lsp::langenv::pins(server_name) {
            return None;
        }
        let name = Path::new(binary).file_name()?.to_str()?;
        let path = self
            .path
            .clone()
            .unwrap_or_else(clew_core::linerpc::child_path);
        let program = lsp::store::find_in_unresolved(&path, name)?;
        crate::app::lsp::worth_offering(&program, &path, Some(root)).then_some(program)
    }
}

/// Folders whose files are not the project's own code: others' code kept in
/// its tree, and the inputs of its tests.
const NOT_ITS_OWN_CODE: &[&str] = &[
    "vendor",
    "third_party",
    "third-party",
    "3rdparty",
    "fixture",
    "fixtures",
    "__fixtures__",
    "testdata",
    "test_data",
    "test-data",
    "__snapshots__",
];

/// Data formats: their servers are set up when one of their files is
/// opened, not asked about for the project.
const DATA_LANGUAGES: &[&str] = &["json", "toml"];

/// A language with at least this many files of the project's own code is
/// one it is written in, whatever its share.
const LANGUAGE_FILES: usize = 5;

/// The languages the project is written in, whose servers setting it up
/// offers (the sheet, the status bar's Set up): served by clew, in the
/// project's own code — not a test's fixture or a vendored library — and
/// more than a file or two of it, as a share. One `.php` among a Rust
/// project's fixtures is not a reason to install a PHP server: opening it
/// asks for one then.
pub(crate) fn setup_languages(files: &[fs_scan::FileEntry]) -> Vec<String> {
    let mut counts: std::collections::BTreeMap<String, usize> = Default::default();
    for f in files {
        let theirs = f
            .rel
            .split(['/', '\\'])
            .rev()
            .skip(1)
            .any(|dir| NOT_ITS_OWN_CODE.contains(&dir));
        if theirs {
            continue;
        }
        // Counted by the server that reads it: a project's `.ts`, `.tsx`
        // and `.js` files are one row, TypeScript's.
        let Some(language) = highlight::detect(&f.abs).map(lsp::registry::slot_language) else {
            continue;
        };
        if DATA_LANGUAGES.contains(&language)
            || lsp::registry::default_for_language(language).is_none()
        {
            continue;
        }
        *counts.entry(language.to_string()).or_default() += 1;
    }
    let total: usize = counts.values().sum();
    counts
        .into_iter()
        // At least 1 in 20 of the code's files, or a few of them.
        .filter(|(_, n)| *n >= LANGUAGE_FILES || n * 20 >= total)
        .map(|(language, _)| language)
        .collect()
}

/// A look at the project at `root` — its files listed, or `files` when they
/// already are: the servers it needs and about what explaining it costs.
/// `explained`: what Explain All has written of it already, where it is the
/// project open; what is left is counted over it. Blocking: reads files.
pub(crate) fn census(
    root: &Path,
    files: Option<Arc<Vec<fs_scan::FileEntry>>>,
    look: &ServerLook,
    explained: Option<&explain::Cache>,
) -> Census {
    let files = files.unwrap_or_else(|| Arc::new(fs_scan::scan(root.to_path_buf()).files));
    let units = estimate_units(&files);
    Census {
        servers: look.servers_for(root, &setup_languages(&files)),
        calls: Some(units.calls),
        nodes: units.nodes,
        left: explained
            .filter(|cache| !cache.is_empty())
            .and_then(|cache| explain_calls_left(root, &files, cache)),
    }
}

/// How many AI calls an Explain All of the project at `root` makes now,
/// over what `explained` holds of it: the pass itself, run with no model
/// ([`explain::calls_left`]). `None` where its folder could not be read.
///
/// The estimate less the summaries there are said "Nothing is left to
/// explain." of every project explained once, and its Explain could not be
/// pressed: a newer build's prompts — the reasons for a function's calls —
/// were never asked, with no way to ask them. Blocking: reads every file a
/// pass explains.
fn explain_calls_left(
    root: &Path,
    files: &[fs_scan::FileEntry],
    explained: &explain::Cache,
) -> Option<explain::Left> {
    let listed: Vec<PathBuf> = files.iter().map(|f| f.abs.clone()).collect();
    let inputs =
        crate::app::tasks::gather_explain_inputs(listed, root.to_path_buf(), explained).ok()?;
    Some(explain::Left::count(inputs, explained))
}

/// How the sheet names the servers it would set up: each, with what it
/// takes — "rust-analyzer: download, builds the project" — the servers
/// apart by a stronger mark than what each takes ("a: x, y; b: z",
/// 「a：x、y；b：z」), so the list reads as one server after another.
pub(crate) fn servers_line(servers: &[SetupServer]) -> String {
    servers
        .iter()
        .map(server_said)
        .reduce(|list, item| tr!("{list}; {item}", list = list, item = item))
        .unwrap_or_default()
}

/// [`servers_line`] with each server on a line of its own, as the sheet
/// lists them: four of them run together on one wrapped line — "a: x, y;
/// b: z; c: …" — had to be picked apart to be read.
pub(crate) fn servers_listed(servers: &[SetupServer]) -> String {
    servers
        .iter()
        .map(server_said)
        .collect::<Vec<_>>()
        .join("\n")
}

/// A server with what setting it up takes: "rust-analyzer: download,
/// builds the project".
fn server_said(s: &SetupServer) -> String {
    let mut takes: Vec<String> = Vec::new();
    match &s.fetch {
        Fetch::Nothing => {}
        Fetch::Download => takes.push(tr!("download").into()),
        Fetch::Install(tool) => takes.push(tr!("install with {tool}", tool = tool)),
        Fetch::OnPath(_) => takes.push(tr!("already installed").into()),
        Fetch::Missing(how) => takes.push(tr!(
            "not installed — {how}",
            how = crate::i18n::message(how)
        )),
    }
    if s.builds {
        takes.push(tr!("builds the project").into());
    }
    if takes.is_empty() {
        s.name.clone()
    } else {
        tr!("{server}: {needs}", server = s.name, needs = listed(takes))
    }
}

/// Items in a list as the reader's language writes one: "a, b, c" in
/// English, 「a、b、c」 in Chinese and Japanese.
fn listed(items: Vec<String>) -> String {
    items
        .into_iter()
        .reduce(|list, item| tr!("{list}, {item}", list = list, item = item))
        .unwrap_or_default()
}

/// `n` as a count said "about": two significant figures past a hundred,
/// grouped by thousands — 3,600, not 3,617.
pub(crate) fn about(n: usize) -> String {
    let rounded = if n < 100 {
        n
    } else {
        let unit = 10usize.pow((n as f64).log10().floor() as u32 - 1);
        (n + unit / 2) / unit * unit
    };
    crate::i18n::number(rounded as u64)
}

/// What explaining costs, as the sheet says it where it has no estimate:
/// `calls` from the look at the project (`None` while it looks, which
/// has no words: a quiet bar keeps the line's place — "Counting…" stood
/// there for an instant; `Some(None)` where it cannot be told). That the
/// search index is built after was said with it: how the app works, not
/// what the reader chooses.
pub(crate) fn explain_line(llm: bool, calls: Option<Option<usize>>) -> String {
    match calls {
        _ if !llm => tr!("Needs an API key in Settings.").into(),
        None => String::new(),
        Some(Some(0)) => tr!("Nothing left to explain.").into(),
        Some(Some(n)) => {
            let n = calls_in_all(n);
            trn!(
                "About {count} AI call.",
                "About {count} AI calls.",
                n,
                count = about(n)
            )
        }
        Some(None) => tr!("Paid AI calls.").into(),
    }
}

impl App {
    /// Show the sheet, for `mode`, over the project at `root`, and start the
    /// look at it that fills it in.
    pub(crate) fn show_setup(&mut self, mode: SetupMode, root: PathBuf) -> Task<Message> {
        let remote = self.connection.is_remote();
        // A folder not open yet has nothing written to go on in.
        let open = self.proj.project.as_ref().is_some_and(|p| p.root == root);
        // An overview asked for before the project was explained waits for
        // this pass: the language its menu chose is what both are asked in.
        let overview = &self.proj.overview;
        let menu = overview
            .asked
            .language
            .clone()
            .filter(|_| overview.after_explain);
        let language = if open {
            menu.unwrap_or_else(|| self.explain_language())
        } else {
            crate::i18n::current().english_name().to_string()
        };
        let sheet = ProjectSetup {
            mode,
            root: root.clone(),
            // Servers are ticked: they cost nothing but the download, and
            // without them go-to-definition is a guess. Explaining costs
            // money, so it waits for a tick — except where the sheet is
            // Explain All asking first, which shows no servers and sets
            // none up: ticked there, its Explain downloaded them and gave
            // them leave to build, unseen, over a decline.
            servers: mode != SetupMode::Explain,
            servers_declined: false,
            explain: mode == SetupMode::Explain,
            // A project on another machine cannot be looked at from here:
            // its servers run there and ask there, as they need.
            census: remote.then(Census::default),
            no_code: false,
            language,
        };
        // Over the open project, the sheet waits for its look before it is
        // on screen ([`SHEET_HOLD`]). Not a first open's, which is what
        // opening the folder shows and whose look lists a folder not read
        // yet; nor a remote project's, which has no look to wait for.
        let held = mode != SetupMode::Open && !remote;
        self.setup_seq += 1;
        if held {
            self.setup_held = Some(sheet);
        } else {
            self.setup_held = None;
            self.setup = Some(sheet);
        }
        self.setup_counted_at = remote.then(std::time::Instant::now);
        if remote {
            return Task::none();
        }
        // An open project's files are listed already; a first open's are
        // read for the look, before anything is written.
        let files = self
            .proj
            .project
            .as_ref()
            .filter(|p| p.root == root)
            .map(|p| p.files.clone());
        let look = self.server_look(&root);
        // What is explained of the project open: what an Explain All of it
        // has left to do is counted over it.
        let explained = self
            .proj
            .project
            .as_ref()
            .filter(|p| p.root == root)
            .map(|_| self.proj.explain.cache.clone());
        let seq = self.setup_seq;
        let look = Task::perform(
            async move {
                let looked = root.clone();
                let census = tokio::task::spawn_blocking(move || {
                    census(&looked, files, &look, explained.as_deref())
                })
                .await
                .unwrap_or_default();
                (root, census)
            },
            move |(root, census)| Message::Project(ProjectMsg::SetupCounted { seq, root, census }),
        );
        if !held {
            return look;
        }
        Task::batch([
            look,
            Task::perform(async { tokio::time::sleep(SHEET_HOLD).await }, move |()| {
                Message::Project(ProjectMsg::SetupReveal(seq))
            }),
        ])
    }

    /// A sheet has waited for its look as long as it does: on screen
    /// without it, if it is still the one asked for last.
    pub(crate) fn on_setup_reveal(&mut self, seq: u64) {
        if seq == self.setup_seq && self.setup_held.is_some() {
            self.setup = self.setup_held.take();
        }
    }

    /// The look at the project is in: what is explained already comes off
    /// the estimate.
    pub(crate) fn on_setup_counted(&mut self, root: PathBuf, mut census: Census) -> Task<Message> {
        let explained = if self.proj.project.as_ref().is_some_and(|p| p.root == root) {
            self.proj.explain.cache.len()
        } else {
            0
        };
        let no_code = census.calls == Some(0);
        // The estimate, less the summaries there are, where what is left
        // was not counted over them (`ProjectSetup::count_calls`).
        if census.left.is_none() {
            census.calls = census.calls.map(|c| c.saturating_sub(explained));
        }
        // What the status bar offers to set up is looked at afresh with the
        // sheet's own look at the open project: left as an earlier look had
        // it, the bar went on offering a server another window had put in
        // place since, over a sheet that said "Ready". (A look of its own,
        // by its own number: this one may be older than one an install's
        // end began.)
        let bar = if self.proj.project.as_ref().is_some_and(|p| p.root == root) {
            self.look_for_missing_setup()
        } else {
            Task::none()
        };
        // The sheet that waited for this look goes on screen with it.
        if self.setup_held.as_ref().is_some_and(|s| s.root == root) {
            self.setup = self.setup_held.take();
        }
        if let Some(setup) = self.setup.as_mut().filter(|s| s.root == root) {
            setup.no_code = no_code;
            // Nothing the sheet can set up for the servers — none listed,
            // or only ones whose toolchain is not installed: nothing ticked
            // for them. Ticked over those, Apply was lit and did nothing.
            if !census.servers.iter().any(SetupServer::settable) {
                setup.servers = false;
            }
            setup.census = Some(census);
            setup.count_calls();
            // Nothing left to explain: its tick, made while the look was on
            // its way, comes off with the choice — left on under a tick that
            // could no longer be changed, it started a pass of nothing.
            // (Explain All's own sheet has no tick: it is what it asks.)
            let nothing = setup.census.as_ref().is_some_and(|c| c.calls == Some(0));
            if nothing && setup.mode != SetupMode::Explain {
                setup.explain = false;
            }
            self.setup_counted_at = Some(std::time::Instant::now());
        }
        bar
    }

    /// The servers the sheet lists, when its servers are ticked.
    fn ticked_servers(setup: &ProjectSetup) -> Vec<SetupServer> {
        if !setup.servers {
            return Vec::new();
        }
        setup
            .census
            .as_ref()
            .map(|c| c.servers.clone())
            .unwrap_or_default()
    }

    /// Record the leave to build for the ticked servers that build the
    /// project — so none of them asks when it starts.
    fn allow_builds(&mut self, root: &Path, servers: &[SetupServer]) {
        let host = self.connection.approval_host().map(str::to_string);
        for server in servers.iter().filter(|s| s.builds) {
            if let Err(e) = self
                .trust
                .update(|t| t.trust_build(host.as_deref(), root, &server.name))
            {
                self.status = tr!("Could not record permission to build: {error}", error = e);
            }
        }
    }

    /// A first open was answered with Open: the leave to build is recorded
    /// now; the downloads and the explaining wait for the project to be open
    /// (see [`App::apply_pending_setup`]).
    pub(crate) fn take_open_setup(&mut self, root: &Path) {
        let Some(setup) = self
            .setup
            .take()
            .filter(|s| s.mode == SetupMode::Open && s.root == root)
        else {
            return;
        };
        let servers = Self::ticked_servers(&setup);
        self.allow_builds(root, &servers);
        let fetch: Vec<(String, Fetch)> = servers
            .iter()
            .filter(|s| s.fetch.fetches())
            .map(|s| (s.language.clone(), s.fetch.clone()))
            .collect();
        let explain = setup.explain && self.llm_available;
        let servers_not_now = setup.servers_declined;
        if !fetch.is_empty() || explain || servers_not_now {
            self.pending_setup = Some(SetupIntent {
                root: root.to_path_buf(),
                fetch,
                explain,
                servers_not_now,
            });
        }
    }

    /// The sheet's Apply (or Explain): what is ticked, now.
    pub(crate) fn on_setup_apply(&mut self) -> Task<Message> {
        let Some(setup) = self.setup.take() else {
            return Task::none();
        };
        if setup.mode == SetupMode::Open {
            // Its answer is Open (`ProjectMsg::ConsentAllowed`), not this.
            self.setup = Some(setup);
            return Task::none();
        }
        // Explain All's sheet sets up only the explaining it asks about: the
        // servers left for later stay so.
        // Nor are the servers asked for where their tick is off: Apply for
        // the explaining alone undid "Open Without Setup", and every server
        // left for later asked as its next file opened.
        let mut tasks = Vec::new();
        if setup.mode != SetupMode::Explain && setup.servers {
            let servers = Self::ticked_servers(&setup);
            // What is fetched now, for the status bar to say it is on its
            // way; and a look afresh once it is asked for, so what the bar
            // offers is what is still missing.
            self.proj.setting_up = servers
                .iter()
                .filter(|s| s.fetch.fetches())
                .map(|s| s.language.clone())
                .collect();
            tasks.push(self.set_up_servers(&setup.root, &servers));
            tasks.push(self.look_for_missing_setup());
        }
        if setup.explain {
            if setup.mode == SetupMode::Explain {
                if setup.language != self.explain_language() {
                    self.proj.overview.next_language = Some(setup.language.clone());
                }
                self.proj.explain.language = Some(setup.language);
            }
            tasks.push(self.on_explain_project(false));
        }
        Task::batch(tasks)
    }

    /// Set `servers` up for the project at `root`: the leave to build
    /// recorded, and each fetched — or, in hand and declined before,
    /// started afresh.
    fn set_up_servers(&mut self, root: &Path, servers: &[SetupServer]) -> Task<Message> {
        // Asked for now: the servers left for later at the first open are
        // asked about again as they start.
        self.proj.servers_not_now = false;
        self.proj.servers_asked.clear();
        self.allow_builds(root, servers);
        let mut tasks: Vec<Task<Message>> = Vec::new();
        for server in servers {
            if matches!(server.fetch, Fetch::Missing(_)) {
                continue;
            }
            if server.fetch.fetches() {
                tasks.push(self.set_up_server(&server.language, &server.fetch));
            } else if matches!(
                self.proj.link.lsp.get(&server.language),
                Some(LspSlot::Declined(_))
            ) {
                // In hand, and declined before — the leave to build, just
                // given above: started afresh, as the Languages page's "Ask
                // again" starts it (`LspMsg::DownloadFor`). Left declined,
                // it did not start until the project was opened again.
                self.proj.link.lsp.remove(&server.language);
                tasks.push(self.ensure_lsp(&server.language));
            }
        }
        Task::batch(tasks)
    }

    /// What decides the servers of the project at `root` (see
    /// [`ServerLook`]): the open project's `lsp.toml` and choices when it is
    /// the one open, clew's defaults before it is; the leave to build on
    /// record either way.
    pub(crate) fn server_look(&self, root: &Path) -> ServerLook {
        let open = self.proj.project.as_ref().is_some_and(|p| p.root == root);
        ServerLook {
            config: if open {
                self.proj.lsp_config.clone()
            } else {
                lsp::config::ProjectLspConfig::defaults_for(root)
            },
            choices: if open {
                self.proj.lang_choices.clone()
            } else {
                Default::default()
            },
            trust: self.trust.clone(),
            path: crate::app::lsp::path_set_here(),
        }
    }

    /// Look again at what the open project's language servers still take
    /// to set up: what the status bar's Set up does in one click (see
    /// [`App::missing_setup`]). Only once the project's `lsp.toml` and the
    /// user's choices for it are in — their landing looks again — and only
    /// for a project on this machine: a remote one's servers are set up on
    /// its host, which asks there as it needs them.
    pub(crate) fn look_for_missing_setup(&mut self) -> Task<Message> {
        // A look begun before this one saw less: its answer is not taken.
        self.proj.setup_look += 1;
        if self.connection.is_remote() {
            self.proj.setup_missing.clear();
            return Task::none();
        }
        let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone()) else {
            return Task::none();
        };
        if self.proj.inflight.state_loading || self.proj.inflight.choices_loading {
            return Task::none();
        }
        let files = self
            .proj
            .project
            .as_ref()
            .map(|p| p.files.clone())
            .unwrap_or_default();
        let look = self.server_look(&root);
        let (stamp, seq) = (self.stamp(), self.proj.setup_look);
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    look.servers_for(&root, &setup_languages(&files))
                })
                .await
                .unwrap_or_default()
            },
            move |servers| {
                Message::Project(ProjectMsg::MissingSetupFound {
                    stamp: stamp.clone(),
                    seq,
                    servers,
                })
            },
        )
    }

    /// A look at what the servers still take is in.
    pub(crate) fn on_missing_setup_found(
        &mut self,
        seq: u64,
        servers: Vec<SetupServer>,
    ) -> Task<Message> {
        if seq == self.proj.setup_look {
            self.proj.setup_missing = servers;
        }
        Task::none()
    }

    /// What the status bar offers to set up in one click: what the last
    /// look found, less what has been set up, is on its way or is being
    /// asked about since. A server the user declined, or whose download
    /// failed, is offered again.
    pub(crate) fn missing_setup(&self) -> Vec<&SetupServer> {
        let Some(root) = self.proj.project.as_ref().map(|p| p.root.as_path()) else {
            return Vec::new();
        };
        if self.connection.is_remote() {
            return Vec::new();
        }
        self.proj
            .setup_missing
            .iter()
            .filter(|s| {
                let open = match self.proj.link.lsp.get(&s.language) {
                    Some(LspSlot::Failed(_) | LspSlot::Declined(_)) | None => true,
                    Some(
                        LspSlot::Ready(_)
                        | LspSlot::Starting
                        | LspSlot::AwaitingConsent
                        | LspSlot::Unsupported(_),
                    ) => false,
                };
                // Nothing to set up of a toolchain not installed: the
                // sheet said how to get it.
                open && !matches!(s.fetch, Fetch::Missing(_))
                    && (s.fetch.fetches() || !self.trust.is_build_trusted(None, root, &s.name))
            })
            .collect()
    }

    /// Whether a one-click Set up is still fetching what it set up.
    pub(crate) fn setting_up(&self) -> bool {
        self.proj
            .setting_up
            .iter()
            .any(|language| self.proj.link.lsp_installs.contains_key(language))
    }

    /// The status bar's Set up: every server [`App::missing_setup`] offers,
    /// set up as the sheet's Apply sets them up.
    pub(crate) fn on_set_up_missing(&mut self) -> Task<Message> {
        let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone()) else {
            return Task::none();
        };
        let servers: Vec<SetupServer> = self.missing_setup().into_iter().cloned().collect();
        self.proj.setting_up = servers
            .iter()
            .filter(|s| s.fetch.fetches())
            .map(|s| s.language.clone())
            .collect();
        let set_up = self.set_up_servers(&root, &servers);
        // Looked at afresh: a server another window put in place since the
        // last look is found in hand — nothing fetches it, and no fetch's
        // end would take it off the status bar, where Set up stayed.
        Task::batch([set_up, self.look_for_missing_setup()])
    }

    /// Carry out a first open's answer once the project it was for is open
    /// and what its servers and its explaining read has loaded.
    pub(crate) fn apply_pending_setup(&mut self) -> Task<Message> {
        let ready = self.proj.project.as_ref().is_some_and(|p| {
            self.pending_setup
                .as_ref()
                .is_some_and(|intent| intent.root == p.root)
        }) && !self.proj.inflight.state_loading
            && !self.proj.inflight.choices_loading;
        if !ready {
            return Task::none();
        }
        let Some(intent) = self.pending_setup.take() else {
            return Task::none();
        };
        let mut tasks: Vec<Task<Message>> = intent
            .fetch
            .iter()
            .map(|(language, fetch)| self.set_up_server(language, fetch))
            .collect();
        if intent.explain {
            tasks.push(self.on_explain_project(false));
        }
        // The tour's sample, open and set up: its tour begins.
        tasks.push(self.begin_tour_when_open());
        Task::batch(tasks)
    }

    /// Fetch `language`'s server ahead of need — downloaded or installed,
    /// not started: it starts as ever, when a file of the language opens,
    /// at once then. The sheet's tick was the consent the download would
    /// otherwise ask for. A language whose server is in hand, on its way,
    /// running or asked about is left alone; one whose download was declined
    /// or failed is fetched: "Set Up Project" is where it is asked for again.
    /// Set `language`'s server up as a look at the project found it: the
    /// program on this computer chosen for it, or Clew's copy fetched.
    fn set_up_server(&mut self, language: &str, fetch: &Fetch) -> Task<Message> {
        match fetch {
            Fetch::OnPath(program) => self.use_server_program(language, program),
            _ => self.fetch_lsp(language),
        }
    }

    pub(crate) fn fetch_lsp(&mut self, language: &str) -> Task<Message> {
        if self.connection.is_remote() || self.proj.project.is_none() {
            return Task::none();
        }
        if self
            .proj
            .link
            .lsp
            .get(language)
            .is_some_and(|slot| !matches!(slot, LspSlot::Declined(_) | LspSlot::Failed(_)))
        {
            return Task::none();
        }
        let Some(server) = self.effective_server(language) else {
            return Task::none();
        };
        let (install, dest) = match lsp::store::locate(&server) {
            lsp::store::Located::NeedsDownload { download, dest_dir } => {
                (crate::app::lsp::LocalInstall::Download(download), dest_dir)
            }
            lsp::store::Located::NeedsInstall {
                install, dest_dir, ..
            } => (crate::app::lsp::LocalInstall::Toolchain(install), dest_dir),
            _ => return Task::none(),
        };
        // On its way: a file of the language opened meanwhile waits for it
        // rather than asking for it again.
        self.proj
            .link
            .lsp
            .insert(language.to_string(), LspSlot::Starting);
        self.install_lsp(
            language.to_string(),
            server.server_name,
            server.version,
            install,
            dest,
            false,
        )
    }

    /// A server fetched ahead of need is in (or failed): started now if a
    /// file of its language is open, else left in the store for when one
    /// is.
    pub(crate) fn on_lsp_fetched(
        &mut self,
        language: String,
        result: Result<PathBuf, String>,
    ) -> Task<Message> {
        match result {
            Ok(exe) => {
                // Said done, as a download a file asked for is: the status
                // bar said "Downloading rust-analyzer…" on, beside the
                // server's own "ready".
                self.status = tr!(
                    "{language} server installed",
                    language = crate::app::languages::language_name(&language)
                );
                // Set up — and looked at afresh, so a look begun before it
                // was in, landing after, does not offer it again.
                self.proj.setup_missing.retain(|s| s.language != language);
                let look = self.look_for_missing_setup();
                let wanted = self
                    .proj
                    .panes
                    .iter()
                    .flatten()
                    // By the server that reads it: a `.tsx` or `.js` file is
                    // TypeScript's, a `.scss` one CSS's — matched by its own
                    // language, the server fetched for the file open was
                    // "installed" and never started.
                    .any(|v| {
                        highlight::detect(&v.abs).map(lsp::registry::slot_language)
                            == Some(language.as_str())
                    });
                let start = if wanted {
                    self.start_lsp_with(&language, exe)
                } else {
                    self.proj.link.lsp.remove(&language);
                    Task::none()
                };
                Task::batch([start, look])
            }
            Err(e) => {
                self.status = tr!(
                    "Could not download the {language} server: {error}",
                    language = highlight::lang_name(&language).unwrap_or(&language),
                    error = e
                );
                self.proj.link.lsp.insert(language, LspSlot::Failed(e));
                Task::none()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(root: &Path, rel: &str) -> fs_scan::FileEntry {
        fs_scan::FileEntry {
            abs: root.join(rel),
            rel: rel.to_string(),
        }
    }

    /// The estimate counts what a pass explains — functions, types, files
    /// with something in them, their folders — and nothing for files that
    /// are no code.
    #[test]
    fn the_estimate_counts_functions_types_files_and_folders() {
        let dir = std::env::temp_dir().join(format!("clew-setup-estimate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src/net")).unwrap();
        std::fs::write(dir.join("src/lib.rs"), "pub fn a() {}\npub fn b() {}\n").unwrap();
        std::fs::write(
            dir.join("src/net/mod.rs"),
            "struct Link {\n    up: bool,\n}\nfn c() {}\n",
        )
        .unwrap();
        std::fs::write(dir.join("README.md"), "# words\n").unwrap();
        std::fs::write(dir.join("notes.bin"), [0u8, 1, 2]).unwrap();
        let files = vec![
            entry(&dir, "src/lib.rs"),
            entry(&dir, "src/net/mod.rs"),
            entry(&dir, "notes.bin"),
        ];
        // Three functions, a type, two files, two folders.
        assert_eq!(estimate_calls(&files), 3 + 1 + 2 + 2);
        assert_eq!(estimate_calls(&[]), 0);
        // Of them the files and the folders, which the Overview reads; and
        // its own call with the pass's, where the pass has any.
        assert_eq!(estimate_units(&files).nodes, 2 + 2);
        assert_eq!(estimate_units(&[]), Units::default());
        assert_eq!((calls_in_all(0), calls_in_all(8)), (0, 9));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Counts are said "about": two figures past a hundred, grouped.
    /// Setting a project up offers the servers of what it is written in:
    /// not a test fixture's language or a vendored library's, not a data
    /// format's, and not a language of a file or two among many.
    #[test]
    fn setup_offers_the_languages_the_project_is_written_in() {
        let root = Path::new("/p");
        let files: Vec<fs_scan::FileEntry> = (0..40)
            .map(|i| entry(root, &format!("src/m{i}.rs")))
            .chain(
                [
                    "tests/fixtures/langs/a.php",
                    "tests/fixtures/langs/a.zig",
                    "vendor/tree-sitter/src/parser.c",
                    "vendor/tree-sitter/src/scanner.c",
                    "third_party/x/y.go",
                    "Cargo.toml",
                    "crates/a/Cargo.toml",
                    "locales/fr.json",
                    "server/debug/dap.erl",
                ]
                .map(|rel| entry(root, rel)),
            )
            .collect();
        assert_eq!(setup_languages(&files), ["rust"]);
        // A few files of a language are a part of the project, whatever its
        // share; and in a small one, a single file can be.
        let mut more = files.clone();
        more.extend((0..5).map(|i| entry(root, &format!("web/p{i}.py"))));
        assert_eq!(setup_languages(&more), ["python", "rust"]);
        let small = [entry(root, "build.zig"), entry(root, "src/main.rs")];
        assert_eq!(setup_languages(&small), ["rust", "zig"]);
        // A web project's TypeScript, TSX and JavaScript are one server's,
        // offered once; its SCSS is CSS's server's; its components each
        // their own.
        let web: Vec<fs_scan::FileEntry> = [
            "src/main.ts",
            "src/App.tsx",
            "src/legacy.js",
            "src/theme.scss",
            "src/Card.vue",
            "src/Nav.svelte",
        ]
        .map(|rel| entry(root, rel))
        .into_iter()
        .collect();
        assert_eq!(
            setup_languages(&web),
            ["css", "svelte", "typescript", "vue"]
        );
        // Each rule on its own, where the share would not decide: a small
        // project's fixture, vendored code and manifest are not languages
        // it is written in.
        let small_with = |rel: &str| [entry(root, "src/main.rs"), entry(root, rel)];
        for theirs in [
            "tests/fixtures/a.php",
            "testdata/b.go",
            "vendor/lib/c.c",
            "Cargo.toml",
            "package.json",
        ] {
            assert_eq!(setup_languages(&small_with(theirs)), ["rust"], "{theirs}");
        }
        // A fixture's folder is only one when it is a folder: a file named
        // so is code.
        assert_eq!(
            setup_languages(&small_with("src/vendor.py")),
            ["python", "rust"]
        );
    }

    #[test]
    fn counts_are_said_about() {
        assert_eq!(about(7), "7");
        assert_eq!(about(99), "99");
        assert_eq!(about(3617), "3,600");
        assert_eq!(about(3650), "3,700");
        assert_eq!(about(128_400), "130,000");
    }

    /// What the sheet says for the servers and the explaining.
    #[test]
    fn the_sheet_says_what_each_choice_takes() {
        let servers = [
            SetupServer {
                language: "rust".into(),
                name: "rust-analyzer".into(),
                fetch: Fetch::Download,
                builds: true,
            },
            SetupServer {
                language: "python".into(),
                name: "pyright".into(),
                fetch: Fetch::Install("npm".into()),
                builds: false,
            },
        ];
        assert_eq!(
            servers_line(&servers),
            "rust-analyzer: download, builds the project; pyright: install with npm"
        );
        // As a list is written in the reader's language.
        crate::i18n::with_lang(crate::i18n::Lang::Zh, || {
            assert_eq!(
                servers_line(&servers),
                "rust-analyzer：需下载、会构建项目；pyright：使用 npm 安装"
            );
        });
        assert_eq!(
            explain_line(true, Some(Some(3617))),
            "About 3,600 AI calls."
        );
        // The pass's own calls and the Overview's, written when it is done.
        assert_eq!(explain_line(true, Some(Some(12))), "About 13 AI calls.");
        assert_eq!(explain_line(true, Some(Some(1))), "About 2 AI calls.");
        assert_eq!(explain_line(true, None), "");
        assert_eq!(explain_line(true, Some(None)), "Paid AI calls.");
        assert_eq!(
            explain_line(false, Some(Some(5))),
            "Needs an API key in Settings."
        );
        assert_eq!(
            explain_line(true, Some(Some(0))),
            "Nothing left to explain."
        );
    }

    /// A server that is in hand and builds nothing asks nothing, and is not
    /// listed.
    #[test]
    fn only_servers_that_take_something_are_listed() {
        let ready = SetupServer {
            language: "toml".into(),
            name: "taplo".into(),
            fetch: Fetch::Nothing,
            builds: false,
        };
        assert!(!ready.asks());
        let builds = SetupServer {
            builds: true,
            ..ready.clone()
        };
        assert!(builds.asks());
        let download = SetupServer {
            fetch: Fetch::Download,
            ..ready
        };
        assert!(download.asks());
    }
}
