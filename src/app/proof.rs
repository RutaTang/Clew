//! Step Through Proof (Lean): a declaration's tactic proof walked one
//! tactic at a time, as a debugger walks a program — the goals after each
//! tactic read from the Lean server (`$/lean/plainGoal`), next to the goals
//! before it, with what the tactic brought, changed and closed marked, and
//! its line lit in the code. Real answers, not the model's: the server
//! elaborates the proof as Lean checks it.
//!
//! Its messages, [`ProofMsg`], arrive through `App::update_proof`.

use std::path::{Path, PathBuf};

use clew_core::leanproof::{self, ProofStep};
use clew_core::lsp::client::LeanGoal;

use crate::app::prelude::*;
use crate::*;

/// A proof being stepped through.
#[derive(Debug, Clone)]
pub struct ProofWalk {
    /// The file it is in.
    pub(crate) abs: PathBuf,
    /// What is proved: the declaration's name.
    pub(crate) name: String,
    /// Its start, then each tactic.
    pub(crate) steps: Vec<ProofStep>,
    /// The goals after each step, once the Lean server has answered for
    /// all of them (`None` while it is asked); a step it has no tactic
    /// state at is `None` in it.
    pub(crate) goals: Option<Vec<Option<Vec<String>>>>,
    /// The goals answered, kept from `goals` the moment their formulas
    /// take to draw (`app::leanmath`).
    pub(crate) held: Option<Vec<Option<Vec<String>>>>,
    /// Why the server could not be asked, or failed to answer.
    pub(crate) failed: Option<String>,
    /// The step shown.
    pub(crate) at: usize,
    /// Which asking the answer must be for: a later one replaces it.
    pub(crate) token: u64,
}

/// The margin's Goals tab: the Lean server's goals where the cursor rests
/// in a Lean file, and the file's messages on that line — asked again as
/// the cursor moves, and as the server checks more of the file.
#[derive(Debug, Clone)]
pub struct LeanGoals {
    /// The file asked about.
    pub(crate) abs: PathBuf,
    /// The 0-based line and display column asked about.
    pub(crate) line: usize,
    pub(crate) col: usize,
    /// The server's diagnostics version when asked: moved on, the file has
    /// been checked further, and what it says there may have changed.
    pub(crate) checked: u64,
    /// Lean had not checked as far as the line when asked (its
    /// `$/lean/fileProgress`): asked again once it has. Lean answers a
    /// line it has not reached once it gets there — or the request runs
    /// out of time first — and a file that checks clean says no more
    /// diagnostics: its goals stayed "timed out" for good.
    pub(crate) behind: bool,
    /// Which asking is the latest: an answer for an older one is dropped.
    pub(crate) token: u64,
    /// Asked and not yet answered (or about to be: the cursor is resting).
    pub(crate) asking: bool,
    /// The last answer, and the line it was for: kept while the next one
    /// is asked, so the goals do not blink away at every keystroke.
    pub(crate) answer: Option<(usize, Result<Option<LeanGoal>, String>)>,
    /// The answer to this asking, kept from `answer` the moment its
    /// formulas take to draw (`app::leanmath`): still asking, meanwhile.
    pub(crate) held: Option<Result<Option<LeanGoal>, String>>,
}

/// How long the cursor rests before the goals there are asked for: moving
/// line by line asks once, where it stops.
const GOALS_REST: std::time::Duration = std::time::Duration::from_millis(180);

impl ProofWalk {
    /// The goals after step `i`, when known.
    pub(crate) fn after(&self, i: usize) -> Option<&[String]> {
        self.goals.as_ref()?.get(i)?.as_deref()
    }

    /// The goals before step `i`: those after the one before it.
    pub(crate) fn before(&self, i: usize) -> Option<&[String]> {
        self.after(i.checked_sub(1)?)
    }
}

/// The steps of the innermost declaration of `source` around 0-based
/// `line` that is proved by tactics, with its name. Symbols' lines are
/// 1-based, as the outline gives them.
pub(crate) fn proof_at(
    source: &str,
    symbols: &[clew_core::outline::Symbol],
    line: usize,
) -> Option<(String, Vec<ProofStep>)> {
    symbols
        .iter()
        .filter(|s| s.line <= line + 1 && line < s.end_line.max(s.line))
        .filter_map(|s| {
            let steps = leanproof::proof_steps(source, s.line - 1, s.end_line.max(s.line) - 1);
            (!steps.is_empty()).then(|| (s.end_line.saturating_sub(s.line), s.name.clone(), steps))
        })
        .min_by_key(|(span, ..)| *span)
        .map(|(_, name, steps)| (name, steps))
}

/// Mathlib's build cache for the project: wanted, being got, or neither.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum MathlibCache {
    /// Not looked at yet.
    #[default]
    Unknown,
    /// Nothing to get: no Mathlib, or a project on another host.
    Ready,
    /// The project uses Mathlib and its build is in place: got again from
    /// the palette, as after `lake update` moves Mathlib on and its build
    /// is out of date.
    Built,
    /// The project uses Mathlib and its build is not there.
    Missing,
    /// `lake exe cache get` at work: the last line it said.
    Getting(String),
    /// It failed: its last words.
    Failed(String),
    /// Missing, and put by for now ("Not Now"): the palette still offers it.
    Dismissed,
}

/// How often, at most, a line `lake exe cache get` says is passed on: it
/// redraws its progress many times a second.
const MATHLIB_SAID_EVERY: std::time::Duration = std::time::Duration::from_millis(150);

/// Run `lake exe cache get` in `root` with `lake`, passing on what it says
/// (`said`, at most every [`MATHLIB_SAID_EVERY`]); its last words when it
/// fails.
pub(crate) fn get_mathlib_cache(
    lake: &Path,
    root: &Path,
    said: &dyn Fn(String),
) -> Result<(), String> {
    use std::io::Read;
    use std::process::Stdio;
    let mut command = clew_core::spawn::command(lake);
    command
        .args(["exe", "cache", "get"])
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // The toolchain's own `lean` beside its `lake`, first.
    if let Some(dir) = lake.parent() {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let dirs = std::iter::once(dir.to_path_buf()).chain(std::env::split_paths(&path));
        if let Ok(joined) = std::env::join_paths(dirs) {
            command.env("PATH", joined);
        }
    }
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    // Both streams, as they come, into lines: progress is redrawn with `\r`.
    let (lines, heard) = std::sync::mpsc::channel::<String>();
    let readers: Vec<_> = [
        child
            .stdout
            .take()
            .map(|o| Box::new(o) as Box<dyn Read + Send>),
        child
            .stderr
            .take()
            .map(|e| Box::new(e) as Box<dyn Read + Send>),
    ]
    .into_iter()
    .flatten()
    .map(|mut stream| {
        let lines = lines.clone();
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            let mut line = Vec::new();
            while let Ok(n) = stream.read(&mut buf) {
                if n == 0 {
                    break;
                }
                for &b in &buf[..n] {
                    if b == b'\n' || b == b'\r' {
                        if !line.is_empty() {
                            let _ = lines.send(String::from_utf8_lossy(&line).into_owned());
                            line.clear();
                        }
                    } else if line.len() < 4096 {
                        line.push(b);
                    }
                }
            }
            if !line.is_empty() {
                let _ = lines.send(String::from_utf8_lossy(&line).into_owned());
            }
        })
    })
    .collect();
    drop(lines);
    let mut last = String::new();
    let mut passed = std::time::Instant::now() - MATHLIB_SAID_EVERY;
    for line in heard {
        let line = line.trim().to_string();
        if line.is_empty() {
            continue;
        }
        last = line;
        if passed.elapsed() >= MATHLIB_SAID_EVERY {
            passed = std::time::Instant::now();
            said(last.clone());
        }
    }
    for reader in readers {
        let _ = reader.join();
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else if last.is_empty() {
        Err(format!("lake exited with {status}"))
    } else {
        Err(last)
    }
}

impl App {
    /// Step Through Proof from the context menu: the proof of the
    /// declaration it was opened on, asked of the Lean server step by step.
    fn on_proof_from_menu(&mut self) -> Task<Message> {
        let Some(menu) = self.proj.context_menu.take() else {
            return Task::none();
        };
        let Some(v) = self.proj.panes.get(menu.pane).and_then(Option::as_ref) else {
            return Task::none();
        };
        if v.lang_key != Some("lean") {
            return Task::none();
        }
        let Some((name, steps)) = proof_at(&v.source, &v.symbols, menu.line) else {
            self.status =
                tr!("No tactic proof here. Put the cursor in a theorem proved with `by`.").into();
            return Task::none();
        };
        let abs = v.abs.clone();
        let client = match self.proj.link.lsp.get("lean") {
            Some(LspSlot::Ready(c)) => c.clone(),
            Some(LspSlot::Starting | LspSlot::AwaitingConsent) => {
                self.status =
                    tr!("The Lean server is still starting. Ask again once it's ready.").into();
                return Task::none();
            }
            // Not there: started, as it is when a Lean file is opened — and
            // said to be starting only where it is. A start that waits (for
            // Mathlib's build cache, for a question to be answered) is
            // said by what it waits for.
            None => {
                let start = self.ensure_lsp("lean");
                if matches!(self.proj.link.lsp.get("lean"), Some(LspSlot::Starting)) {
                    self.status =
                        tr!("The Lean server is still starting. Ask again once it's ready.").into();
                }
                return start;
            }
            // Not to be had, for what the status bar says of it.
            Some(_) => {
                self.status = tr!("The Lean server isn't running.").into();
                return Task::none();
            }
        };
        // Where each step's goals are read: the end of its text, in the
        // server's units.
        let positions: Vec<(usize, usize)> = steps
            .iter()
            .map(|s| {
                let text = v.source_line(s.last).unwrap_or("");
                let end = s.end.min(text.len());
                let end = (0..=end)
                    .rev()
                    .find(|&i| text.is_char_boundary(i))
                    .unwrap_or(0);
                (s.last, client.encoding.units_in(&text[..end]))
            })
            .collect();
        self.proof_seq += 1;
        let token = self.proof_seq;
        self.proj.proof = Some(ProofWalk {
            abs: abs.clone(),
            name: name.clone(),
            steps,
            goals: None,
            held: None,
            failed: None,
            at: 0,
            token,
        });
        self.show_runs_panel();
        self.status = tr!(
            "Asking the Lean server for each step of {name}…",
            name = name
        );
        let stamp = self.stamp();
        Task::perform(
            async move {
                let mut goals = Vec::with_capacity(positions.len());
                for (line, character) in positions {
                    goals.push(client.lean_tactic_goals(&abs, line, character).await?);
                }
                Ok(goals)
            },
            move |result| {
                Message::Proof(ProofMsg::Answered {
                    stamp: stamp.clone(),
                    token,
                    result,
                })
            },
        )
    }

    /// The Lean server's goals for each step of the proof asked
    /// (`token`): shown from its start.
    fn on_proof_answered(
        &mut self,
        token: u64,
        result: Result<Vec<Option<Vec<String>>>, String>,
    ) -> Task<Message> {
        let Some(walk) = self.proj.proof.as_mut().filter(|w| w.token == token) else {
            return Task::none();
        };
        match result {
            Ok(goals) => match self.math_hold_walk(&goals) {
                // Its formulas are being drawn: walked once they are.
                Some(drawing) => {
                    if let Some(walk) = self.proj.proof.as_mut() {
                        walk.held = Some(goals);
                    }
                    drawing
                }
                None => self.proof_walk_ready(goals),
            },
            Err(why) => {
                walk.failed = Some(why);
                self.status = tr!("The Lean server gave no goals for this proof").into();
                Task::none()
            }
        }
    }

    /// The proof's goals are in, and drawn: its first step is shown.
    pub(crate) fn proof_walk_ready(&mut self, goals: Vec<Option<Vec<String>>>) -> Task<Message> {
        let Some(walk) = self.proj.proof.as_mut() else {
            return Task::none();
        };
        walk.goals = Some(goals);
        walk.at = 0;
        self.status = tr!("Proof ready. Step through it below.").into();
        self.proof_show_step()
    }

    /// Show the step the walk is at: its line, in view.
    fn proof_show_step(&mut self) -> Task<Message> {
        let Some(walk) = self.proj.proof.as_ref() else {
            return Task::none();
        };
        let Some(step) = walk.steps.get(walk.at) else {
            return Task::none();
        };
        let (abs, line) = (walk.abs.clone(), step.first + 1);
        self.open_file(abs, Some(line), false)
    }

    /// The 1-based line of `abs` the proof walk is on, lit in the code as
    /// a paused debugger's is; none while a run's tab is shown.
    pub(crate) fn proof_line(&self, abs: &Path) -> Option<usize> {
        if self.shown_run_tab().is_some() {
            return None;
        }
        let walk = self.proj.proof.as_ref().filter(|w| w.goals.is_some())?;
        (walk.abs == abs).then(|| walk.steps.get(walk.at).map(|s| s.first + 1))?
    }

    /// The margin tab shown: the one chosen, but the notes for Goals beside
    /// a file that is not Lean.
    pub(crate) fn margin_tab_shown(&self) -> crate::MarginTab {
        match self.margin_tab {
            crate::MarginTab::Goals if !self.reading_lean() => crate::MarginTab::Notes,
            tab => tab,
        }
    }

    /// Whether the file being read is Lean.
    pub(crate) fn reading_lean(&self) -> bool {
        self.active_viewer()
            .is_some_and(|v| v.lang_key == Some("lean"))
    }

    /// The folder, relative to the project, of the Lake project of the
    /// Lean file read, in a remote project: read from its listing, its
    /// files being on its host. `None` for the project's own, or no Lean
    /// file read.
    pub(crate) fn remote_lake_folder(&self) -> Option<String> {
        let project = self.proj.project.as_ref()?;
        let file = self.lean_file()?;
        let rel = file
            .strip_prefix(&project.root)
            .ok()?
            .to_string_lossy()
            .replace('\\', "/");
        let folder = clew_core::lake_folder_in(project.files.iter().map(|f| f.rel.as_str()), &rel);
        (!folder.is_empty()).then_some(folder)
    }

    /// The Lean file being read: the active one, else any open.
    pub(crate) fn lean_file(&self) -> Option<PathBuf> {
        self.active_viewer()
            .filter(|v| v.lang_key == Some("lean"))
            .or_else(|| {
                self.proj
                    .panes
                    .iter()
                    .flatten()
                    .find(|v| v.lang_key == Some("lean"))
            })
            .map(|v| v.abs.clone())
    }

    /// A Lean file of another Lake project than the one Lean's server was
    /// started in: the server is started again in that one, where its
    /// imports resolve (a repository's proofs and its extracted code are
    /// often two). `None` while it is where it should be.
    fn sync_lean_root(&mut self) -> Option<Task<Message>> {
        if !self.reading_lean() {
            return None;
        }
        if !matches!(self.proj.link.lsp.get("lean"), Some(LspSlot::Ready(_))) {
            return None;
        }
        let lake = match self.connection.is_remote() {
            // Read from the project's listing: its files are on its host.
            true => {
                let root = self.proj.project.as_ref()?.root.clone();
                self.remote_lake_folder()
                    .map_or_else(|| root.clone(), |folder| root.join(folder))
            }
            false => self.lake_of_lean_file()?,
        };
        let started = self.proj.link.lean_root.as_ref()?;
        if *started == lake {
            return None;
        }
        self.reset_lsp("lean");
        self.proj.lean_goals = None;
        Some(self.ensure_lsp("lean"))
    }

    /// The Lake project of the Lean file read — the folder of the nearest
    /// lakefile above it in the project, else the project; a dependency's
    /// file, the project's holding it — looked for on disk once per file:
    /// this runs on every message while one is read. `None` for a file
    /// outside the project (the toolchain's sources, where go to
    /// definition goes): the server that runs serves it where it is.
    fn lake_of_lean_file(&mut self) -> Option<PathBuf> {
        let file = self.lean_file()?;
        if let Some((known, lake)) = &self.proj.lean_lake
            && *known == file
        {
            return lake.clone();
        }
        let root = self.proj.project.as_ref()?.root.clone();
        let lake = clew_core::lake_root(&root, &file);
        self.proj.lean_lake = Some((file, lake.clone()));
        lake
    }

    /// Lean's server checks each document it holds open in a process of
    /// its own, with all the file imports loaded (Mathlib's take
    /// gigabytes), for as long as it is open: a Lean file that has left
    /// both panes is closed on the server, as an editor closes it with its
    /// tab. Opened again with the file ([`App::ensure_lsp`]). Kept open,
    /// every file read in a session held its worker, until memory ran out.
    fn sync_lean_docs(&mut self) {
        let Some(LspSlot::Ready(client)) = self.proj.link.lsp.get("lean") else {
            return;
        };
        let panes = &self.proj.panes;
        let gone: Vec<PathBuf> = self
            .proj
            .link
            .lsp_opened
            .iter()
            .filter(|p| crate::highlight::detect(p) == Some("lean"))
            .filter(|p| !panes.iter().flatten().any(|v| v.lsp_path() == **p))
            .cloned()
            .collect();
        if gone.is_empty() {
            return;
        }
        let client = client.clone();
        for path in gone {
            client.did_close(&path);
            self.proj.link.lsp_opened.remove(&path);
        }
    }

    /// Keep the margin's Goals up with where the cursor is: the first Lean
    /// file read turns the margin to them (once — the tab is the reader's
    /// after that); while they are shown, the cursor resting somewhere new,
    /// or the server having checked more of the file, asks the server
    /// again. Run after every update ([`App::update`]).
    pub(crate) fn sync_lean_goals(&mut self) -> Option<Task<Message>> {
        self.sync_lean_docs();
        if let Some(restart) = self.sync_lean_root() {
            return Some(restart);
        }
        // Whether the Lake project of the file read wants Mathlib's build
        // cache: looked at once per Lake project, when a file of it is first
        // read. The opened folder's was looked at, and a repository whose
        // proofs are a Lake project of their own in `verification/` was
        // never offered the cache: Lean built all of Mathlib, for hours.
        if self.reading_lean() && !matches!(self.proj.mathlib, MathlibCache::Getting(_)) {
            if self.connection.is_remote() {
                // Its build is on its host, not looked at from here: one
                // whose file imports Mathlib may get the cache, from the
                // palette.
                if self.proj.mathlib == MathlibCache::Unknown {
                    let mathlib = self.active_viewer().is_some_and(|v| {
                        clew_core::lean_header_imports(&v.source)
                            .iter()
                            .any(|m| m == "Mathlib" || m.starts_with("Mathlib."))
                    });
                    self.proj.mathlib = match mathlib {
                        true => MathlibCache::Built,
                        false => MathlibCache::Ready,
                    };
                }
            } else if let Some(lake) = self.lake_of_lean_file()
                && self.proj.mathlib_root.as_ref() != Some(&lake)
            {
                self.proj.mathlib = match clew_core::mathlib_build(&lake) {
                    Some((_, false)) => MathlibCache::Missing,
                    Some((_, true)) => MathlibCache::Built,
                    None => MathlibCache::Ready,
                };
                self.proj.mathlib_root = Some(lake);
            }
        }
        // A folder of a Lake project's sources, opened on its own: Lean finds
        // none of the project's modules. Looked for once.
        if self.reading_lean()
            && self.proj.lean_outer.is_none()
            && !self.connection.is_remote()
            && let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone())
        {
            self.proj.lean_outer = Some(clew_core::lake_project_above(&root));
        }
        if self.reading_lean() && !self.lean_goals_offered {
            self.lean_goals_offered = true;
            if self.margin_tab == crate::MarginTab::Notes {
                self.margin_tab = crate::MarginTab::Goals;
            }
        }
        if self.margin_tab_shown() != crate::MarginTab::Goals || !crate::ui::right_panel_shown(self)
        {
            return None;
        }
        let v = self.active_viewer()?;
        let (line, col) = v.caret.unwrap_or((0, 0));
        let abs = v.abs.clone();
        match self.proj.link.lsp.get("lean") {
            Some(LspSlot::Ready(_)) => {}
            // No server, and the tab is open on what only one can say: it
            // is started, as it is when a Lean file is opened — nobody is
            // sent to start it. Once for where the cursor is: one that
            // exits as soon as it is asked is not started over and over,
            // but when the cursor next moves.
            None => {
                let here = (abs, line, col);
                if self.proj.lean_started_at.as_ref() == Some(&here) {
                    return None;
                }
                self.proj.lean_started_at = Some(here);
                return Some(self.ensure_lsp("lean"));
            }
            // On its way, or not to be had: the status bar's to say.
            Some(_) => return None,
        }
        let (checked, behind) = match self.proj.link.lsp_snapshots.get("lean") {
            Some(Ok(snapshot)) => (
                snapshot.diag_version,
                snapshot.checking(&abs).is_some_and(|at| at <= line),
            ),
            _ => (0, false),
        };
        if self.proj.lean_goals.as_ref().is_some_and(|g| {
            g.abs == abs
                && g.line == line
                && g.col == col
                && g.checked == checked
                && g.behind == behind
        }) {
            return None;
        }
        self.lean_goals_seq += 1;
        let token = self.lean_goals_seq;
        // What was said is kept for the same file while the next is asked.
        let answer = self
            .proj
            .lean_goals
            .take()
            .filter(|g| g.abs == abs)
            .and_then(|g| g.answer);
        self.proj.lean_goals = Some(LeanGoals {
            abs,
            line,
            col,
            checked,
            behind,
            token,
            asking: true,
            answer,
            held: None,
        });
        Some(Task::perform(tokio::time::sleep(GOALS_REST), move |()| {
            Message::Proof(ProofMsg::GoalsDue { token })
        }))
    }

    /// The cursor has rested: ask the Lean server for the goals there.
    fn on_goals_due(&mut self, token: u64) -> Task<Message> {
        let Some(goals) = self.proj.lean_goals.as_ref().filter(|g| g.token == token) else {
            return Task::none();
        };
        let Some(LspSlot::Ready(client)) = self.proj.link.lsp.get("lean") else {
            return Task::none();
        };
        let client = client.clone();
        let (abs, line, col) = (goals.abs.clone(), goals.line, goals.col);
        let Some(v) = self.proj.panes.iter().flatten().find(|v| v.abs == abs) else {
            return Task::none();
        };
        let source_line = v.source_line(line).unwrap_or("").to_string();
        let character = crate::editor::viewer::Col(col).to_offset(&source_line, client.encoding);
        let stamp = self.stamp();
        Task::perform(
            async move { client.lean_goal(&abs, line, character).await },
            move |result| {
                Message::Proof(ProofMsg::Goals {
                    stamp: stamp.clone(),
                    token,
                    result,
                })
            },
        )
    }

    /// Get Mathlib's build cache: `lake exe cache get` in the project, with
    /// the project's `lake` — what Lean's own extension offers a Mathlib
    /// project, whose first file opened otherwise had Lean build all of
    /// Mathlib, for hours, with nothing said of it.
    fn on_get_mathlib_cache(&mut self) -> Task<Message> {
        use iced::futures::channel::mpsc;
        if matches!(self.proj.mathlib, MathlibCache::Getting(_)) {
            return Task::none();
        }
        if self.connection.is_remote() {
            return self.get_remote_mathlib_cache();
        }
        // In the Lake project whose Mathlib is missing: `lake exe cache get`
        // in a folder with no lakefile finds no Mathlib to get.
        let Some(root) = self
            .proj
            .mathlib_root
            .clone()
            .or_else(|| self.proj.project.as_ref().map(|p| p.root.clone()))
        else {
            return Task::none();
        };
        let lake = match self
            .effective_server("lean")
            .map(|server| clew_core::lsp::store::locate(&server))
        {
            Some(clew_core::lsp::store::Located::Ready(lake)) => lake,
            _ => {
                self.status = tr!("Lean's lake wasn't found. Install Lean with elan.").into();
                return Task::none();
            }
        };
        self.proj.mathlib = MathlibCache::Getting(String::new());
        // Lean's server stops while the cache is put in place: building
        // what the open files import, it builds Mathlib itself, into the
        // same folder `cache get` unpacks into. Started again once it ends
        // ([`App::ensure_lsp`] waits for that).
        self.reset_lsp("lean");
        self.proj.lean_goals = None;
        let stamp = self.stamp();
        let (tx, rx) = mpsc::unbounded::<Message>();
        std::thread::spawn(move || {
            let said_stamp = stamp.clone();
            let said = tx.clone();
            let result = get_mathlib_cache(&lake, &root, &move |line| {
                let _ = said.unbounded_send(Message::Proof(ProofMsg::MathlibSaid {
                    stamp: said_stamp.clone(),
                    line,
                }));
            });
            let _ = tx.unbounded_send(Message::Proof(ProofMsg::MathlibGot { stamp, result }));
        });
        Task::run(rx, std::convert::identity)
    }

    /// Get Mathlib's build cache where a remote project is: `lake exe cache
    /// get` run on its host (`RunTask`), in the Lake project of the Lean
    /// file read, said on the Goals' card as it goes.
    fn get_remote_mathlib_cache(&mut self) -> Task<Message> {
        let Some(rel) = self.lean_file().and_then(|f| self.project_rel(&f)) else {
            self.status = tr!("Open a Lean file of the project first.").into();
            return Task::none();
        };
        let remote = match self.remote_run(clew_protocol::ProjectTask::MathlibCache { file: rel }) {
            Ok(remote) => remote,
            Err(error) => {
                self.status = error;
                return Task::none();
            }
        };
        self.proj.mathlib = MathlibCache::Getting(String::new());
        self.reset_lsp("lean");
        self.proj.lean_goals = None;
        let stamp = self.stamp();
        let stream = iced::stream::channel(
            16,
            move |mut output: iced::futures::channel::mpsc::Sender<Message>| async move {
                use iced::futures::SinkExt;
                use tokio::io::AsyncBufReadExt;
                let crate::app::debug::RemoteRun { stdin, stdout, end } = remote;
                let mut lines = tokio::io::BufReader::new(stdout).lines();
                let mut last = String::new();
                let mut passed = std::time::Instant::now() - MATHLIB_SAID_EVERY;
                while let Ok(Some(line)) = lines.next_line().await {
                    // Progress is redrawn with `\r`: its last state.
                    let line = line
                        .rsplit('\r')
                        .next()
                        .unwrap_or_default()
                        .trim()
                        .to_string();
                    if line.is_empty() {
                        continue;
                    }
                    last.clone_from(&line);
                    if passed.elapsed() >= MATHLIB_SAID_EVERY {
                        passed = std::time::Instant::now();
                        let _ = output
                            .send(Message::Proof(ProofMsg::MathlibSaid {
                                stamp: stamp.clone(),
                                line,
                            }))
                            .await;
                    }
                }
                drop(stdin);
                let result = match end.await {
                    Ok(Some(0)) => Ok(()),
                    _ if last.is_empty() => {
                        Err(tr!("lake exe cache get failed on the remote host.").into())
                    }
                    _ => Err(last),
                };
                let _ = output
                    .send(Message::Proof(ProofMsg::MathlibGot { stamp, result }))
                    .await;
            },
        );
        Task::run(stream, std::convert::identity)
    }

    /// `lake exe cache get` ended: Mathlib's build is looked for again, and
    /// the open Lean files are checked afresh against it.
    fn on_mathlib_got(&mut self, result: Result<(), String>) -> Task<Message> {
        let root = self
            .proj
            .mathlib_root
            .clone()
            .or_else(|| self.proj.project.as_ref().map(|p| p.root.clone()));
        let still_missing = root.is_some_and(|r| clew_core::mathlib_build_missing(&r).is_some());
        self.proj.mathlib = match result {
            Err(why) => MathlibCache::Failed(why),
            Ok(()) if still_missing => MathlibCache::Failed(
                tr!("lake exe cache get finished, but Mathlib's compiled files are still missing. This version of Mathlib may have no cache.").into(),
            ),
            Ok(()) => MathlibCache::Built,
        };
        // Lean's server, stopped for the fetch, starts again — against the
        // build as it is now — whichever way it ended.
        if !matches!(self.proj.link.lsp.get("lean"), Some(LspSlot::Ready(_))) {
            if self.proj.mathlib == MathlibCache::Built {
                self.status = tr!("Mathlib's build cache is in place").into();
            }
            return match self.lean_file() {
                Some(_) => self.ensure_lsp("lean"),
                None => Task::none(),
            };
        }
        if self.proj.mathlib == MathlibCache::Built {
            self.status = tr!("Mathlib's build cache is in place").into();
            let lean: Vec<(PathBuf, std::sync::Arc<String>)> = self
                .proj
                .panes
                .iter()
                .flatten()
                .filter(|v| v.lang_key == Some("lean"))
                .map(|v| (v.abs.clone(), v.source.clone()))
                .collect();
            if let Some(LspSlot::Ready(client)) = self.proj.link.lsp.get("lean") {
                let client = client.clone();
                for (abs, source) in lean {
                    client.did_close(&abs);
                    self.lsp_doc_rev += 1;
                    client.did_open(&abs, "lean", self.lsp_doc_rev, &source);
                    self.proj.link.lsp_opened.insert(abs);
                }
                self.proj.lean_goals = None;
            }
        }
        Task::none()
    }

    /// Restart File: the Lean server checks the open Lean file afresh, as
    /// closing and opening it again does — against its imports as they are
    /// built now. What Lean asks for once a file's imports changed ("Imports
    /// are out of date and must be rebuilt").
    fn on_lean_restart_file(&mut self) -> Task<Message> {
        let Some(v) = self.active_viewer().filter(|v| v.lang_key == Some("lean")) else {
            return Task::none();
        };
        let (abs, source) = (v.abs.clone(), v.source.clone());
        let client = match self.proj.link.lsp.get("lean") {
            Some(LspSlot::Ready(c)) => c.clone(),
            Some(LspSlot::Starting | LspSlot::AwaitingConsent) => {
                self.status =
                    tr!("The Lean server is still starting. Ask again once it's ready.").into();
                return Task::none();
            }
            // Not there: started, as it is when a Lean file is opened — and
            // said to be starting only where it is. A start that waits (for
            // Mathlib's build cache, for a question to be answered) is
            // said by what it waits for.
            None => {
                let start = self.ensure_lsp("lean");
                if matches!(self.proj.link.lsp.get("lean"), Some(LspSlot::Starting)) {
                    self.status =
                        tr!("The Lean server is still starting. Ask again once it's ready.").into();
                }
                return start;
            }
            // Not to be had, for what the status bar says of it.
            Some(_) => {
                self.status = tr!("The Lean server isn't running.").into();
                return Task::none();
            }
        };
        client.did_close(&abs);
        self.lsp_doc_rev += 1;
        client.did_open(&abs, "lean", self.lsp_doc_rev, &source);
        self.proj.link.lsp_opened.insert(abs.clone());
        // Asked again once the file is checked anew; said meanwhile.
        self.proj.lean_goals = None;
        let checked = match self.proj.link.lsp_snapshots.get("lean") {
            Some(Ok(snapshot)) => snapshot.diag_version,
            _ => 0,
        };
        self.proj.lean_restarting = Some((abs.clone(), checked));
        let name = abs
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.status = tr!("Lean is checking {file} again…", file = name);
        Task::none()
    }

    /// The Lean server's goals at the cursor, for asking `token`.
    /// Handle a [`ProofMsg`].
    pub(crate) fn update_proof(&mut self, message: ProofMsg) -> Task<Message> {
        match message {
            ProofMsg::GoalsDue { token } => self.on_goals_due(token),
            ProofMsg::Goals { token, result, .. } => self.on_goals(token, result),
            ProofMsg::ToggleMath => self.on_toggle_math(),
            ProofMsg::MathDrawn { drawn } => self.on_math_drawn(drawn),
            ProofMsg::RestartFile => self.on_lean_restart_file(),
            ProofMsg::GetMathlibCache => self.on_get_mathlib_cache(),
            ProofMsg::DismissMathlibCache => {
                self.proj.mathlib = MathlibCache::Dismissed;
                Task::none()
            }
            ProofMsg::MathlibSaid { line, .. } => {
                if let MathlibCache::Getting(said) = &mut self.proj.mathlib {
                    *said = line;
                }
                Task::none()
            }
            ProofMsg::MathlibGot { result, .. } => self.on_mathlib_got(result),
            ProofMsg::FromMenu => self.on_proof_from_menu(),
            ProofMsg::Answered { token, result, .. } => self.on_proof_answered(token, result),
            ProofMsg::Step(forward) => {
                let Some(walk) = self.proj.proof.as_mut().filter(|w| w.goals.is_some()) else {
                    return Task::none();
                };
                let last = walk.steps.len().saturating_sub(1);
                let at = if forward {
                    (walk.at + 1).min(last)
                } else {
                    walk.at.saturating_sub(1)
                };
                if at == walk.at {
                    return Task::none();
                }
                walk.at = at;
                self.proof_show_step()
            }
            ProofMsg::Goto(at) => {
                let Some(walk) = self
                    .proj
                    .proof
                    .as_mut()
                    .filter(|w| w.goals.is_some() && at < w.steps.len())
                else {
                    return Task::none();
                };
                walk.at = at;
                self.proof_show_step()
            }
            ProofMsg::Close => {
                self.proj.proof = None;
                Task::none()
            }
        }
    }
}
