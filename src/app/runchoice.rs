//! What Run and Debug can run in a project, each a row of the menu they
//! open ([`App::run_choices`]): the file being read, the configurations of
//! the project's launch file, the package's programs and scripts, the
//! test the caret is in — and the reader's own: what a row is given when
//! it runs (its arguments, the folder it runs in, its environment), and
//! configurations added beside a program's row to run it another way.
//!
//! What the reader sets is the reader's, not the repository's: it is kept
//! with the project's other derived files in clew's own data directory
//! (`clew_core::derived::dir`), as its breakpoints are, never in the
//! project's `.clew/`.

use clew_core::kept::{self, Format};
use clew_core::statefile::StoreError;
use serde::{Deserialize, Serialize};

use crate::app::debug::has_debugger;
use crate::app::prelude::*;
use crate::app::runplan::RunPlan;
use crate::*;

/// What a row runs.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RunTarget {
    /// A file's own program, as its margin ▶ runs it — whatever a launch
    /// file names. By its path in the project.
    File { rel: String },
    /// A program Cargo runs by name: a binary of a package, or one of its
    /// examples. The package by its manifest's path in the project.
    Cargo {
        manifest: String,
        package: String,
        example: bool,
        name: String,
    },
    /// A configuration of the project's launch file: its place among those
    /// that launch a program, and its name.
    Launch { index: usize, name: String },
    /// A script of a package (`npm run dev`): the package's folder in the
    /// project, nothing for its root.
    Script { dir: String, script: String },
    /// One of the tests of the file being read, as its margin ▶ runs it
    /// alone: the test the caret is in, one case of it, a group's (a
    /// class's, a module's), or a doc comment's example. By its file's
    /// path in the project, what it is named through (the modules or
    /// classes around it), and what its run is called — and the 1-based
    /// line it was found on, which is not kept: what the reader sets for a
    /// test is the test's by its name, wherever its lines move to
    /// ([`RunTarget::kept_as`]).
    Test {
        rel: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        within: Vec<String>,
        name: String,
        #[serde(default, skip_serializing)]
        line: usize,
    },
}

impl RunTarget {
    /// Whether configurations are added beside its row: a program's. A
    /// test's row is there while the caret is in the test, and has its own
    /// settings alone.
    pub(crate) fn takes_configurations(&self) -> bool {
        matches!(self, RunTarget::File { .. } | RunTarget::Cargo { .. })
    }

    /// Whether a test's folder is the reader's to set: it runs where its
    /// tool runs it (its package's folder, its project's), so only a
    /// program's is.
    pub(crate) fn takes_folder(&self) -> bool {
        self.takes_configurations()
    }

    /// Whether `kept`, a target something is kept for, is this one: a
    /// test by its file and its name, whatever line it is on by now.
    pub(crate) fn kept_as(&self, kept: &RunTarget) -> bool {
        match (self, kept) {
            (
                RunTarget::Test {
                    rel, within, name, ..
                },
                RunTarget::Test {
                    rel: kept_rel,
                    within: kept_within,
                    name: kept_name,
                    ..
                },
            ) => rel == kept_rel && within == kept_within && name == kept_name,
            _ => self == kept,
        }
    }
}

/// What the reader gives a run, as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Given {
    /// Its arguments, as a shell line names them.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub args: String,
    /// The folder it runs in: from the project's folder, or a whole path.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cwd: String,
    /// Variables set for it: `NAME=value` words, as before a command.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub env: String,
}

impl Given {
    pub(crate) fn is_empty(&self) -> bool {
        self.args.trim().is_empty() && self.cwd.trim().is_empty() && self.env.trim().is_empty()
    }

    /// The arguments, one a word.
    pub(crate) fn args(&self) -> Vec<String> {
        words(&self.args)
    }

    /// The folder, for a project at `root`; `None` where none is given.
    pub(crate) fn cwd(&self, root: &Path) -> Option<PathBuf> {
        let typed = self.cwd.trim();
        (!typed.is_empty()).then(|| crate::app::tasks::resolve_rel(root, typed))
    }

    /// The variables, in order: each `NAME=value` word whose name a
    /// variable's may be; a later one of a name over an earlier.
    pub(crate) fn env(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for word in words(&self.env) {
            let Some((name, value)) = word.split_once('=') else {
                continue;
            };
            let named = !name.is_empty()
                && !name.starts_with(|c: char| c.is_ascii_digit())
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            if named {
                out.retain(|(n, _)| n != name);
                out.push((name.to_string(), value.to_string()));
            }
        }
        out
    }
}

/// The words of a line as a shell reads them: parted by blanks, a part in
/// single quotes as written, one in double quotes with `\"` and `\\` read,
/// a backslash elsewhere taking the next character as it is. A quote left
/// open runs to the end of the line.
pub(crate) fn words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {
                if started {
                    out.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            '\'' => {
                started = true;
                for c in chars.by_ref() {
                    if c == '\'' {
                        break;
                    }
                    word.push(c);
                }
            }
            '"' => {
                started = true;
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' if matches!(chars.peek(), Some('"' | '\\')) => {
                            word.extend(chars.next());
                        }
                        c => word.push(c),
                    }
                }
            }
            '\\' => {
                started = true;
                word.extend(chars.next());
            }
            c => {
                started = true;
                word.push(c);
            }
        }
    }
    if started {
        out.push(word);
    }
    out
}

/// Something of the reader's kept for a row: what its target is given, or
/// a configuration added beside it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub id: u64,
    pub target: RunTarget,
    /// `None`: what the target's own row is given. `Some`: a configuration
    /// added beside it, under this name — empty, it goes by its target's
    /// and what it is given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default)]
    pub given: Given,
}

/// The file, in the project's derived directory.
#[derive(Debug, Default, Serialize, Deserialize)]
struct RunsFile {
    kept: Vec<Kept>,
}

impl clew_core::kept::Kept for RunsFile {
    const FILE: &'static str = "runs.json";
    const FORMAT: Format = Format {
        told_by: &["id"],
        ..Format::numbered_in("version")
    };
}

impl RunsFile {
    /// What of it has a row. A path that would leave the project has none,
    /// and nothing is kept for the launch file's configurations and the
    /// package's scripts: one written into the file is not read out of it.
    fn shown(self) -> Vec<Kept> {
        let has_row = |k: &Kept| match &k.target {
            RunTarget::File { rel } | RunTarget::Test { rel, .. } => {
                clew_core::statefile::safe_rel(rel)
            }
            RunTarget::Cargo { manifest, .. } => clew_core::statefile::safe_rel(manifest),
            RunTarget::Launch { .. } | RunTarget::Script { .. } => false,
        };
        self.kept.into_iter().filter(has_row).collect()
    }
}

/// What is kept in `dir`: nothing where there is no file yet, and why not
/// where there is one this clew must leave alone.
pub(crate) fn load(dir: &Path) -> Result<Vec<Kept>, StoreError> {
    let file = kept::load::<RunsFile>(dir)?.unwrap_or_default();
    Ok(file.shown())
}

/// Make `change` to what is kept in `dir`, in the file as it stands —
/// another window's changes since this one read it are kept — and give back
/// what is kept then; made to `mine`, this window's own, where the file
/// cannot be changed, and the `Err` says why ([`kept::edit`]).
pub(crate) fn change(
    dir: &Path,
    mine: &[Kept],
    change: impl FnOnce(&mut Vec<Kept>),
) -> (Vec<Kept>, std::io::Result<()>) {
    let mine = RunsFile {
        kept: mine.to_vec(),
    };
    let (file, saved) = kept::edit(dir, mine, |file| change(&mut file.kept));
    (file.shown(), saved)
}

/// The file a run is asked of, where it is not the one being read: what
/// the run's own questions are put to — its language, whether it has a
/// `main`, what it is compiled in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunSubject {
    pub abs: PathBuf,
    pub lang_key: Option<&'static str>,
    pub source: Arc<String>,
}

/// What a run was asked for from the menu, or by Run with nothing chosen:
/// kept with the run, for Run Again and its header's settings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Asked {
    /// Its row's target; `None` where Run found nothing it could name.
    pub target: Option<RunTarget>,
    /// The configuration added beside the target's own row, by its id.
    pub config: Option<u64>,
    /// What the reader gives it.
    pub given: Given,
    /// The file it runs, where that is not the one being read.
    pub subject: Option<RunSubject>,
    /// A file's own program: the launch file is left aside.
    pub no_launch_file: bool,
    /// Which of the launch file's configurations, among those that launch.
    pub launch: Option<usize>,
    /// Picked from the menu, not found for the file being read: nothing
    /// is said of that file as it starts.
    pub chosen: bool,
}

/// A row of the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub target: RunTarget,
    /// The configuration added beside the target's own row, by its id.
    pub config: Option<u64>,
    pub label: String,
    /// What it is given, said after its label.
    pub detail: String,
    /// Rows of one group stand together, a line between two groups.
    pub group: u8,
    /// Whether Debug runs it under a debugger: a package's script has none.
    pub debugs: bool,
}

/// The menu Run or Debug opened: its rows, as they were when it opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunChooser {
    /// Debug's, not Run's.
    pub debug: bool,
    pub rows: Vec<Choice>,
}

/// Which of a row's settings a sheet sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditOf {
    /// What the target's own row is given.
    Own,
    /// A configuration not yet kept: added beside the row when saved.
    New,
    /// A kept configuration, by its id.
    Config(u64),
}

/// A field of the settings sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunField {
    Name,
    Args,
    Cwd,
    Env,
}

/// The settings sheet: what a row is given, being typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunEdit {
    pub target: RunTarget,
    pub of: EditOf,
    /// The target's own name, for the sheet's title.
    pub label: String,
    pub name: String,
    pub given: Given,
}

/// What a row says of what it is given: its arguments — or, with none,
/// its variables.
fn said_of(given: &Given) -> String {
    match given.args.trim() {
        "" => given.env.trim().to_string(),
        args => args.to_string(),
    }
}

/// The name a file goes by in a row: its own, without its folders.
fn file_label(rel: &str) -> String {
    rel.rsplit('/').next().unwrap_or(rel).to_string()
}

impl App {
    /// The file a run's questions are put to: the one it was asked of from
    /// the menu, else the one being read — or the document that is a part
    /// of, which is made whole.
    pub(crate) fn run_subject(&self) -> Option<RunSubject> {
        if let Some(subject) = self.debug.asking.as_ref().and_then(|a| a.subject.clone()) {
            return Some(subject);
        }
        let v = self.active_viewer()?;
        if let Some(main) = self.document_of(v).filter(|main| *main != v.abs) {
            return Some(RunSubject {
                lang_key: clew_core::highlight::detect(&main),
                abs: main,
                // (Nothing is asked of a document's text.)
                source: Arc::default(),
            });
        }
        Some(RunSubject {
            abs: v.abs.clone(),
            lang_key: v.lang_key,
            source: v.source.clone(),
        })
    }

    /// `abs` as a run's subject: its language by its name, its text as it
    /// is on this computer's disk (a remote project's is not here to read).
    fn subject_of(&self, abs: &Path) -> RunSubject {
        let source = match self.connection.is_remote() {
            true => None,
            false => clew_core::statefile::read_capped(abs, 4 << 20),
        };
        RunSubject {
            abs: abs.to_path_buf(),
            lang_key: clew_core::highlight::detect(abs),
            source: Arc::new(source.unwrap_or_default()),
        }
    }

    /// Whether a run now leaves the launch file aside: a file's own
    /// program was asked for.
    pub(crate) fn leaves_launch_file(&self) -> bool {
        self.debug.asking.as_ref().is_some_and(|a| a.no_launch_file)
    }

    /// What a run starting now is given by the reader.
    pub(crate) fn given_now(&self) -> Given {
        self.debug
            .asking
            .as_ref()
            .map(|a| a.given.clone())
            .unwrap_or_default()
    }

    /// Whether the reader sets what this project's runs are given: a
    /// project on this computer. A remote host is asked for a task by what
    /// it is, never by a command line.
    pub(crate) fn runs_take_settings(&self) -> bool {
        self.proj.project.is_some() && !self.connection.is_remote()
    }

    /// What is kept for `target`: its own row's (`config` none), or the
    /// configuration's. No folder for a test, whatever the file says: it
    /// runs where its tool runs it.
    pub(crate) fn given_for(&self, target: &RunTarget, config: Option<u64>) -> Given {
        if !self.runs_take_settings() {
            return Given::default();
        }
        let mut given = self
            .proj
            .run_kept
            .iter()
            .find(|k| match config {
                Some(id) => k.id == id,
                None => k.name.is_none() && target.kept_as(&k.target),
            })
            .map(|k| k.given.clone())
            .unwrap_or_default();
        if !target.takes_folder() {
            given.cwd.clear();
        }
        given
    }

    /// Read again what is kept for the project just opened.
    pub(crate) fn restore_run_kept(&mut self) {
        self.proj.run_kept.clear();
        let Some(dir) = self.proj.derived_dir.clone() else {
            return;
        };
        match load(&dir) {
            Ok(kept) => self.proj.run_kept = kept,
            // Said with the project's others (`on_project_state_loaded`).
            Err(e) => {
                let file = dir.join(<RunsFile as kept::Kept>::FILE);
                self.proj.inflight.unused.add(&file, &e);
            }
        }
    }

    /// Make `edit` to what is kept, on disk where the project has a data
    /// directory, and in this window either way.
    fn keep_runs(&mut self, edit: impl FnOnce(&mut Vec<Kept>)) {
        let Some(dir) = self.proj.derived_dir.clone() else {
            edit(&mut self.proj.run_kept);
            return;
        };
        let (kept, saved) = change(&dir, &self.proj.run_kept, edit);
        self.proj.run_kept = kept;
        if let Err(e) = saved {
            self.status = tr!(
                "Could not save the run configurations ({error}). They'll last only for this session.",
                error = crate::i18n::message(&e.to_string())
            );
        }
    }

    /// What `target`'s own row is called.
    pub(crate) fn target_label(&self, target: &RunTarget) -> String {
        match target {
            RunTarget::File { rel } => file_label(rel),
            RunTarget::Cargo {
                example: false,
                name,
                ..
            } => name.clone(),
            RunTarget::Cargo {
                example: true,
                name,
                ..
            } => tr!("{name} example", name = name),
            RunTarget::Launch { name, .. } | RunTarget::Test { name, .. } => name.clone(),
            RunTarget::Script { dir, script } => {
                let pm = self
                    .proj
                    .package_scripts
                    .iter()
                    .find(|(d, _, _)| d == dir)
                    .map_or("npm", |(_, pm, _)| *pm);
                format!("{pm} run {script}")
            }
        }
    }

    /// A Cargo target as a row's.
    fn cargo_row(&self, target: &clew_core::cargorun::CargoTarget) -> Option<RunTarget> {
        use clew_core::cargorun::TargetKind;
        let (example, name) = match &target.kind {
            TargetKind::Bin(name) => (false, name.clone()),
            TargetKind::Example(name) => (true, name.clone()),
            _ => return None,
        };
        Some(RunTarget::Cargo {
            manifest: self.project_rel(&target.manifest)?,
            package: target.package.clone(),
            example,
            name,
        })
    }

    /// What Run runs for the file being read with no launch file to name
    /// anything: the program it is compiled in, the document it is a part
    /// of, the script it is — or the project's one program, for a module
    /// that does not run on its own. `None` for a file with nothing to run.
    /// With no file open, the document of a project that is one.
    pub(crate) fn reading_target(&self) -> Option<RunTarget> {
        let Some(viewer) = self.active_viewer() else {
            let [document] = &self.documents_of_project()[..] else {
                return None;
            };
            return Some(RunTarget::File {
                rel: self.project_rel(document)?,
            });
        };
        let own = || {
            Some(RunTarget::File {
                rel: self.project_rel(&viewer.abs)?,
            })
        };
        if let Some(document) = self.document_of(viewer) {
            return Some(RunTarget::File {
                rel: self.project_rel(&document)?,
            });
        }
        let remote = self.connection.is_remote();
        match viewer.lang_key {
            // A part of no document.
            Some(lang) if clew_core::typeset::compiles(lang) => None,
            Some("rust") if !remote => match crate::app::runplan::cargo_plan_for(&viewer.abs) {
                Ok(RunPlan::Cargo { target, .. }) => self.cargo_row(&target).or_else(own),
                _ => None,
            },
            Some("rust") => own(),
            Some("lean") => clew_core::lean_has_main(&viewer.source).then(own).flatten(),
            lang => {
                if let Some(script) = self.debuggable_script() {
                    return Some(RunTarget::File {
                        rel: self.project_rel(&script)?,
                    });
                }
                let runs = self.page_to_debug().is_some()
                    || lang.is_some_and(|l| {
                        matches!(l, "javascript" | "typescript" | "tsx")
                            || clew_core::langtests::handles_main(l)
                            || clew_core::langtests::debugs_main(l)
                    });
                runs.then(own).flatten()
            }
        }
    }

    /// The test the caret is in, as a row, and whether a debugger runs
    /// it ([`Self::test_target_at`]).
    pub(crate) fn caret_test(&self) -> Option<(RunTarget, bool)> {
        let line = self.active_viewer()?.caret?.0 + 1;
        self.test_target_at(line)
    }

    /// The test 1-based `line` of the file being read is in, as a row, and
    /// whether a debugger runs it: what Run Test runs from there
    /// ([`App::test_at`]) — a test, one case of it, a class's or a
    /// module's tests, a doc comment's example — called as its run is.
    /// `None` on a line in no test, and in a test that has no ▶ in the
    /// margin: a Rust file in no Cargo package. The tests of the whole
    /// file are the file's own row's, not this one.
    pub(crate) fn test_target_at(&self, line: usize) -> Option<(RunTarget, bool)> {
        let viewer = self.active_viewer()?;
        if viewer.lang_key == Some("rust") && !viewer.in_cargo_package() {
            return None;
        }
        let found = viewer.runnables();
        let test = clew_core::runnables::runnable_at(&found, line)?;
        if test.name.is_empty() {
            return None;
        }
        let (name, debugs) = match self.test_at(self.proj.active, line)? {
            crate::TestAt::One => (test.name.clone(), true),
            crate::TestAt::Case(name) | crate::TestAt::Group(name) => (name, true),
            // rustdoc builds and runs an example itself.
            crate::TestAt::Doctest(name) => (name, false),
        };
        Some((
            RunTarget::Test {
                rel: self.project_rel(&viewer.abs)?,
                within: test.scopes.clone(),
                name,
                line,
            },
            debugs,
        ))
    }

    /// The one row of `rows`, where it is the caret's test: with no
    /// program to run, the test being read is what there is to run.
    fn only_test(rows: &[Choice]) -> Option<RunTarget> {
        match rows {
            [only] if matches!(only.target, RunTarget::Test { .. }) => Some(only.target.clone()),
            _ => None,
        }
    }

    /// The configurations of the project's launch file that launch a
    /// program, by name, and which of them Run runs with nothing chosen.
    /// None for a project with no launch file — or on another computer,
    /// whose launch file is read where it is, as the run starts.
    fn launch_rows(&self) -> Option<(Vec<String>, usize)> {
        if self.connection.is_remote() {
            return None;
        }
        let root = &self.proj.project.as_ref()?.root;
        let reading = self.active_viewer().map(|v| v.abs.clone());
        crate::app::tasks::launch_names(root, reading.as_deref())
    }

    /// The menu's rows: the test the caret is in, where it is in one —
    /// the menu listed the file and the package's programs, and the test
    /// being read was run from its margin or the code's own menu alone —
    /// then the one Run runs with nothing chosen: the launch file's
    /// configurations, the file being read, the package's other programs,
    /// the reader's configurations of files not being read, then the
    /// package's scripts — each configuration under the row of what it
    /// runs.
    pub(crate) fn run_choices(&self) -> Vec<Choice> {
        let Some(project) = self.proj.project.as_ref() else {
            return Vec::new();
        };
        // A project on another computer runs what its host names (its
        // launch file is read there, as the run starts): nothing here to
        // pick from.
        if self.connection.is_remote() {
            return Vec::new();
        }
        let mut rows: Vec<Choice> = Vec::new();
        let mut listed: HashSet<RunTarget> = HashSet::new();
        // A target's own row, then the configurations added beside it.
        let mut push = |rows: &mut Vec<Choice>, target: RunTarget, group: u8, debugs: bool| {
            if !listed.insert(target.clone()) {
                return;
            }
            let label = self.target_label(&target);
            rows.push(Choice {
                detail: said_of(&self.given_for(&target, None)),
                target: target.clone(),
                config: None,
                label: label.clone(),
                group,
                debugs,
            });
            for kept in self
                .proj
                .run_kept
                .iter()
                .filter(|k| k.name.is_some() && k.target == target)
                .filter(|_| self.runs_take_settings())
            {
                // Under a name of its own, what it runs is said after it,
                // as a command line reads.
                let name = kept.name.as_deref().unwrap_or_default().trim();
                let given = said_of(&kept.given);
                rows.push(Choice {
                    target: target.clone(),
                    config: Some(kept.id),
                    label: match name.is_empty() {
                        true => label.clone(),
                        false => name.to_string(),
                    },
                    detail: match name.is_empty() {
                        true => given,
                        false => format!("{label} {given}").trim_end().to_string(),
                    },
                    group,
                    debugs,
                });
            }
        };
        let launch = self.launch_rows().filter(|(names, _)| !names.is_empty());
        // With the file's own row, where no launch file's configurations
        // stand between them; a group of its own over those.
        if let Some((target, debugs)) = self.caret_test() {
            let group = match launch.is_some() {
                true => u8::MAX,
                false => 0,
            };
            push(&mut rows, target, group, debugs);
        }
        let before = rows.len();
        if let Some((names, chosen)) = launch {
            let mut order: Vec<usize> = (0..names.len()).collect();
            if chosen < order.len() {
                order.remove(chosen);
                order.insert(0, chosen);
            }
            for index in order {
                let name = names[index].clone();
                push(&mut rows, RunTarget::Launch { index, name }, 0, true);
            }
        }
        let reading_group = u8::from(rows.len() > before);
        if let Some(target) = self.reading_target() {
            // A program out of its debugger's reach is still Debug's to
            // run, saying so.
            let debugs = match &target {
                RunTarget::File { rel } => {
                    has_debugger(clew_core::highlight::detect(Path::new(rel)))
                }
                _ => true,
            };
            push(&mut rows, target, reading_group, debugs);
        } else if self.active_viewer().is_none() {
            // Nothing open: the documents there are.
            for document in self.documents_of_project() {
                if let Some(rel) = self.project_rel(&document) {
                    push(&mut rows, RunTarget::File { rel }, reading_group, false);
                }
            }
        }
        // The package's programs: of the file being read's package, else
        // the one at the project's root.
        if !self.connection.is_remote() {
            let manifest = self
                .active_viewer()
                .and_then(|v| clew_core::cargorun::target_of(&v.abs))
                .map(|t| t.manifest)
                .unwrap_or_else(|| project.root.join("Cargo.toml"));
            for program in clew_core::cargorun::package_runnables(&manifest) {
                if let Some(target) = self.cargo_row(&program) {
                    push(&mut rows, target, reading_group + 1, true);
                }
            }
        }
        // The reader's configurations of files not being read, and of
        // programs not listed above: each under its own target's row.
        if self.runs_take_settings() {
            let others: Vec<RunTarget> = self
                .proj
                .run_kept
                .iter()
                .filter(|k| k.name.is_some())
                .map(|k| k.target.clone())
                .collect();
            for target in others {
                let there = match &target {
                    RunTarget::File { rel } => project.root.join(rel).is_file(),
                    RunTarget::Cargo { manifest, .. } => project.root.join(manifest).is_file(),
                    _ => false,
                };
                if there {
                    let debugs = match &target {
                        RunTarget::File { rel } => {
                            has_debugger(clew_core::highlight::detect(Path::new(rel)))
                        }
                        _ => true,
                    };
                    push(&mut rows, target, reading_group + 2, debugs);
                }
            }
        }
        // Its scripts: the root package's, and those of the package the
        // file being read is in.
        let reading_rel = self
            .active_viewer()
            .and_then(|v| self.project_rel(&v.abs))
            .unwrap_or_default();
        for (dir, _, scripts) in &self.proj.package_scripts {
            let near = dir.is_empty() || reading_rel.starts_with(&format!("{dir}/"));
            if !near {
                continue;
            }
            for script in scripts {
                let target = RunTarget::Script {
                    dir: dir.clone(),
                    script: script.clone(),
                };
                push(&mut rows, target, reading_group + 3, false);
            }
        }
        rows
    }

    /// [`Self::run_choices`], the packages' scripts read again first: as
    /// the menu opens, a script added since is in it.
    pub(crate) fn run_choices_now(&mut self) -> Vec<Choice> {
        self.refresh_package_scripts();
        self.run_choices()
    }

    /// The strip's Run or Debug pressed: with more than one thing to run,
    /// the menu to pick from; with one, or none, it runs — or says there
    /// is nothing to — as the shortcut does, nothing to choose.
    pub(crate) fn on_run_choose(&mut self, debug: bool) -> Task<Message> {
        if self.proj.project.is_none() {
            return Task::none();
        }
        // Pressed again with its menu up: put away.
        if self
            .proj
            .run_chooser
            .as_ref()
            .is_some_and(|c| c.debug == debug)
        {
            self.proj.run_chooser = None;
            return Task::none();
        }
        let rows = self.run_choices_now();
        self.close_menus();
        if rows.len() < 2 {
            self.proj.run_chooser = None;
            return self.run_default(!debug);
        }
        self.proj.run_chooser = Some(RunChooser { debug, rows });
        Task::none()
    }

    /// Run with nothing chosen: what the launch file names, else the file
    /// being read — given what the reader set for it.
    pub(crate) fn run_default(&mut self, no_debug: bool) -> Task<Message> {
        self.proj.run_chooser = None;
        // No program here, and the caret in a test: that test. Run said
        // there was nothing to run, and to right-click the test for it.
        if let Some(test) = Self::only_test(&self.run_choices()) {
            return self.run_choice(test, None, no_debug);
        }
        // A project on another computer runs what its host names: nothing
        // of it is named or set here.
        if self.runs_take_settings() {
            let target = match self.launch_rows() {
                Some((names, chosen)) => names.get(chosen).map(|name| RunTarget::Launch {
                    index: chosen,
                    name: name.clone(),
                }),
                None => self.reading_target(),
            };
            let given = target
                .as_ref()
                .map(|t| self.given_for(t, None))
                .unwrap_or_default();
            // The configuration chosen now is the one run again, whatever
            // file is being read by then.
            let launch = match &target {
                Some(RunTarget::Launch { index, .. }) => Some(*index),
                _ => None,
            };
            // With no file open, the one it is of is the target's.
            let subject = match (&target, &self.proj.project) {
                (Some(RunTarget::File { rel }), Some(project)) => {
                    let abs = project.root.join(rel);
                    let none_open = self.active_viewer().is_none();
                    none_open.then(|| self.subject_of(&abs))
                }
                _ => None,
            };
            self.debug.asking = Some(Asked {
                target,
                given,
                subject,
                launch,
                ..Default::default()
            });
        }
        let task = match no_debug {
            true => self.start_run(),
            false => self.start_debug(),
        };
        self.debug.asking = None;
        task
    }

    /// Run a row of the menu: its target, the configuration beside it or
    /// its own, with the debugger or without.
    pub(crate) fn run_choice(
        &mut self,
        target: RunTarget,
        config: Option<u64>,
        no_debug: bool,
    ) -> Task<Message> {
        self.proj.run_chooser = None;
        let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone()) else {
            return Task::none();
        };
        let mut asked = Asked {
            target: Some(target.clone()),
            config,
            given: self.given_for(&target, config),
            chosen: true,
            ..Default::default()
        };
        let task = match target {
            RunTarget::Launch { index, .. } => {
                asked.launch = Some(index);
                self.debug.asking = Some(asked);
                self.start_session(no_debug, None)
            }
            // A package's script has no debugger: it runs.
            RunTarget::Script { dir, script } => {
                self.debug.asking = Some(asked);
                self.update_debug_here(DebugMsg::RunScript { dir, script })
            }
            RunTarget::Cargo {
                manifest,
                package,
                example,
                name,
            } => {
                use clew_core::cargorun::{CargoTarget, TargetKind};
                let target = CargoTarget {
                    manifest: root.join(manifest),
                    package,
                    kind: match example {
                        true => TargetKind::Example(name),
                        false => TargetKind::Bin(name),
                    },
                    module: Vec::new(),
                };
                self.debug.asking = Some(asked);
                self.start_session(no_debug, Some(RunPlan::Cargo { target, test: None }))
            }
            // The file being read's, where the caret was as the menu
            // opened: run as its margin ▶ runs it, given what the reader
            // set for it.
            RunTarget::Test { rel, line, .. } => {
                let reading = self
                    .active_viewer()
                    .is_some_and(|v| v.abs == root.join(&rel));
                match reading {
                    true => {
                        self.debug.asking = Some(asked);
                        self.run_test_at(Some(line), no_debug)
                    }
                    false => Task::none(),
                }
            }
            RunTarget::File { rel } => {
                let abs = root.join(&rel);
                asked.no_launch_file = true;
                if self.active_viewer().is_none_or(|v| v.abs != abs) {
                    asked.subject = Some(self.subject_of(&abs));
                }
                self.debug.asking = Some(asked);
                match no_debug {
                    true => self.start_run(),
                    false => self.start_debug(),
                }
            }
        };
        self.debug.asking = None;
        task
    }

    /// The run on screen started again as it was asked for: its plan, its
    /// row, its file — whatever is being read by now — given what the
    /// reader has set for it since.
    pub(crate) fn restart_session(&mut self, no_debug: bool) -> Task<Message> {
        let plan = self.debug.plan.clone();
        let asked = self.debug.ran.clone().map(|mut asked| {
            if let Some(target) = &asked.target {
                asked.given = self.given_for(target, asked.config);
            }
            // Its file as it now reads: the one being read is read there.
            asked.subject = asked
                .subject
                .filter(|s| self.active_viewer().is_none_or(|v| v.abs != s.abs))
                .map(|s| self.subject_of(&s.abs));
            asked
        });
        self.debug.asking = asked;
        let task = self.start_session(no_debug, plan);
        self.debug.asking = None;
        task
    }

    /// What the run starting now was asked for, as its tab keeps it: with
    /// the file it is of — the reader may be reading another by the time
    /// it is run again.
    pub(crate) fn asked_now(&self) -> Option<Asked> {
        let mut asked = self.debug.asking.clone()?;
        if asked.subject.is_none() {
            asked.subject = self.run_subject();
        }
        Some(asked)
    }

    /// The run starting now is the launch file's program, not the row's it
    /// was asked from (a C file's margin ▶ in a project `make` builds):
    /// nothing of that row is given it, and it is not that row's.
    pub(crate) fn asked_launch_file_ran(&mut self) {
        if let Some(asked) = self.debug.asking.as_mut()
            && !matches!(asked.target, Some(RunTarget::Launch { .. }))
        {
            asked.target = None;
            asked.config = None;
            asked.given = Given::default();
        }
    }

    /// The run starting now, asked for with nothing to name (a library's
    /// module being read, a README), found its program — the package's:
    /// named, and given what the reader set for it.
    pub(crate) fn asked_found(&mut self, plan: &RunPlan) {
        let RunPlan::Cargo { target, test: None } = plan else {
            return;
        };
        if self
            .debug
            .asking
            .as_ref()
            .is_none_or(|a| a.target.is_some())
        {
            return;
        }
        let Some(row) = self.cargo_row(target) else {
            return;
        };
        let given = self.given_for(&row, None);
        if let Some(asked) = self.debug.asking.as_mut() {
            asked.target = Some(row);
            asked.given = given;
        }
    }

    /// The row of the file being read's own program — what its margin ▶
    /// runs: the Cargo program a Rust file is compiled in, else the file.
    pub(crate) fn own_target(&self) -> Option<RunTarget> {
        if !self.runs_take_settings() {
            return None;
        }
        let viewer = self.active_viewer()?;
        if viewer.lang_key == Some("rust")
            && let Ok(RunPlan::Cargo { target, .. }) =
                crate::app::runplan::cargo_plan_for(&viewer.abs)
            && let Some(row) = self.cargo_row(&target)
        {
            return Some(row);
        }
        Some(RunTarget::File {
            rel: self.project_rel(&viewer.abs)?,
        })
    }

    /// Open the settings sheet for a row: what its target is given — a
    /// file's program, a Cargo one, a test — or the configuration beside
    /// it. A launch file's configuration is set in its file, and a
    /// package's script in its `package.json`: shown. The
    /// menu the gear was in is put away, and stays away as the sheet
    /// closes: what was asked of it was these settings, not a run.
    pub(crate) fn on_run_configure(
        &mut self,
        target: RunTarget,
        config: Option<u64>,
    ) -> Task<Message> {
        self.proj.run_chooser = None;
        let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone()) else {
            return Task::none();
        };
        match &target {
            RunTarget::Launch { .. } => match crate::app::tasks::launch_file_path(&root) {
                Some(path) => self.open_file(path, None, true),
                None => Task::none(),
            },
            RunTarget::Script { dir, .. } => {
                let manifest = match dir.is_empty() {
                    true => root.join("package.json"),
                    false => root.join(dir).join("package.json"),
                };
                self.open_file(manifest, None, true)
            }
            RunTarget::File { .. } | RunTarget::Cargo { .. } | RunTarget::Test { .. } => {
                if !self.runs_take_settings() {
                    return Task::none();
                }
                let kept = config.and_then(|id| self.proj.run_kept.iter().find(|k| k.id == id));
                self.proj.run_edit = Some(RunEdit {
                    label: self.target_label(&target),
                    of: match config {
                        Some(id) => EditOf::Config(id),
                        None => EditOf::Own,
                    },
                    name: kept.and_then(|k| k.name.clone()).unwrap_or_default(),
                    given: self.given_for(&target, config),
                    target,
                });
                operation::focus(crate::ui::run_edit_input_id(RunField::Args))
            }
        }
    }

    /// The menu's +: a configuration added beside the first row that takes
    /// one — the file being read's — starting from what that row is given.
    pub(crate) fn on_run_config_new(&mut self) -> Task<Message> {
        let Some(chooser) = self.proj.run_chooser.as_ref() else {
            return Task::none();
        };
        let Some(row) = self.new_config_row(&chooser.rows).cloned() else {
            return Task::none();
        };
        self.proj.run_chooser = None;
        self.proj.run_edit = Some(RunEdit {
            label: self.target_label(&row.target),
            of: EditOf::New,
            name: String::new(),
            given: self.given_for(&row.target, None),
            target: row.target,
        });
        operation::focus(crate::ui::run_edit_input_id(RunField::Name))
    }

    /// The row the menu's + adds a configuration beside: the first whose
    /// target takes one, its own row — the file's, not the caret's test's
    /// above it.
    pub(crate) fn new_config_row<'a>(&self, rows: &'a [Choice]) -> Option<&'a Choice> {
        rows.iter()
            .find(|r| r.config.is_none() && r.target.takes_configurations())
            .filter(|_| self.runs_take_settings())
    }

    /// The header's gear, on the run on screen: its row's settings.
    pub(crate) fn on_run_configure_ran(&mut self) -> Task<Message> {
        match self.ran_row() {
            Some((target, config)) => self.on_run_configure(target, config),
            None => Task::none(),
        }
    }

    /// The row the run on screen was started from, where it has settings
    /// to show: its target's, a configuration's, its launch file.
    pub(crate) fn ran_row(&self) -> Option<(RunTarget, Option<u64>)> {
        let asked = self.debug.ran.as_ref()?;
        let target = asked.target.clone()?;
        let shown = match &target {
            RunTarget::Launch { .. } | RunTarget::Script { .. } => true,
            RunTarget::File { .. } | RunTarget::Cargo { .. } | RunTarget::Test { .. } => {
                self.runs_take_settings()
            }
        };
        // A configuration removed since is no row any more.
        let config = asked
            .config
            .filter(|id| self.proj.run_kept.iter().any(|k| k.id == *id));
        shown.then_some((target, config))
    }

    /// The sheet's Save: what was typed kept — a row's own, with nothing
    /// in it, no longer kept at all. The menu it was opened from is not
    /// shown again: the next Run lists the rows as they now are.
    pub(crate) fn on_run_config_save(&mut self) -> Task<Message> {
        let Some(edit) = self.proj.run_edit.take() else {
            return Task::none();
        };
        let given = Given {
            args: edit.given.args.trim().to_string(),
            cwd: match edit.target.takes_folder() {
                true => edit.given.cwd.trim().to_string(),
                false => String::new(),
            },
            env: edit.given.env.trim().to_string(),
        };
        let name = edit.name.trim().to_string();
        let target = edit.target.clone();
        match edit.of {
            EditOf::Own => self.keep_runs(|kept| {
                let at = kept
                    .iter()
                    .position(|k| k.name.is_none() && target.kept_as(&k.target));
                match (at, given.is_empty()) {
                    (Some(at), true) => {
                        kept.remove(at);
                    }
                    (Some(at), false) => kept[at].given = given.clone(),
                    (None, true) => {}
                    (None, false) => kept.push(Kept {
                        id: kept.iter().map(|k| k.id).max().unwrap_or(0) + 1,
                        target: target.clone(),
                        name: None,
                        given: given.clone(),
                    }),
                }
            }),
            EditOf::New => self.keep_runs(|kept| {
                kept.push(Kept {
                    id: kept.iter().map(|k| k.id).max().unwrap_or(0) + 1,
                    target: target.clone(),
                    name: Some(name.clone()),
                    given: given.clone(),
                })
            }),
            EditOf::Config(id) => self.keep_runs(|kept| {
                if let Some(k) = kept.iter_mut().find(|k| k.id == id) {
                    k.name = Some(name.clone());
                    k.given = given.clone();
                }
            }),
        }
        Task::none()
    }

    /// The sheet's Remove: its configuration no longer kept.
    pub(crate) fn on_run_config_remove(&mut self) -> Task<Message> {
        let Some(edit) = self.proj.run_edit.take() else {
            return Task::none();
        };
        if let EditOf::Config(id) = edit.of {
            self.keep_runs(|kept| kept.retain(|k| k.id != id));
        }
        Task::none()
    }

    /// The sheet put away, nothing of it kept.
    pub(crate) fn on_run_config_cancel(&mut self) -> Task<Message> {
        self.proj.run_edit = None;
        Task::none()
    }

    /// A field of the sheet typed in.
    pub(crate) fn on_run_config_field(&mut self, field: RunField, value: String) {
        let Some(edit) = self.proj.run_edit.as_mut() else {
            return;
        };
        match field {
            RunField::Name => edit.name = value,
            RunField::Args => edit.given.args = value,
            RunField::Cwd => edit.given.cwd = value,
            RunField::Env => edit.given.env = value,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_read_into_words_as_a_shell_reads_it() {
        assert_eq!(words("  --port 8080  -v "), ["--port", "8080", "-v"]);
        assert_eq!(
            words(r#"--name "two words" 'it''s' a\ b "say \"hi\"""#),
            ["--name", "two words", "its", "a b", "say \"hi\""]
        );
        assert_eq!(words(r#""" ''"#), ["", ""], "an empty word is a word");
        assert_eq!(words("'open to the end"), ["open to the end"]);
        assert!(words("   ").is_empty());
    }

    #[test]
    fn what_is_given_is_read_from_what_was_typed() {
        let given = Given {
            args: "serve --port 8080".into(),
            cwd: " app ".into(),
            env: "PORT=1 DEBUG=\"a b\" not-one 9X=1 PORT=2 EMPTY=".into(),
        };
        assert_eq!(given.args(), ["serve", "--port", "8080"]);
        assert_eq!(given.cwd(Path::new("/p")), Some(PathBuf::from("/p/app")));
        assert_eq!(
            given.env(),
            [
                ("DEBUG".to_string(), "a b".to_string()),
                ("PORT".to_string(), "2".to_string()),
                ("EMPTY".to_string(), String::new()),
            ]
        );
        assert!(!given.is_empty());
        let none = Given {
            cwd: "  ".into(),
            ..Default::default()
        };
        assert!(none.is_empty() && none.cwd(Path::new("/p")).is_none());
        let whole = Given {
            cwd: "/tmp/there".into(),
            ..Default::default()
        };
        assert_eq!(
            whole.cwd(Path::new("/p")),
            Some(PathBuf::from("/tmp/there"))
        );
    }

    #[test]
    fn what_is_kept_is_read_back_and_changed_in_the_file_as_it_stands() {
        let dir = clew_core::testutil::TempDir::new("runs-kept");
        assert_eq!(load(dir.path()).unwrap(), []);
        let main = RunTarget::File {
            rel: "main.py".into(),
        };
        let own = Kept {
            id: 1,
            target: main.clone(),
            name: None,
            given: Given {
                args: "--port 8080".into(),
                ..Default::default()
            },
        };
        let (kept, saved) = change(dir.path(), &[], |k| k.push(own.clone()));
        saved.unwrap();
        assert_eq!(kept, std::slice::from_ref(&own));
        // Another window's change since: kept, with this one's.
        let demo = Kept {
            id: 2,
            target: RunTarget::Cargo {
                manifest: "Cargo.toml".into(),
                package: "shop".into(),
                example: true,
                name: "demo".into(),
            },
            name: Some("fast".into()),
            given: Given {
                env: "FAST=1".into(),
                ..Default::default()
            },
        };
        let (kept, saved) = change(dir.path(), &[], |k| k.push(demo.clone()));
        saved.unwrap();
        assert_eq!(kept, [own.clone(), demo.clone()]);
        assert_eq!(load(dir.path()).unwrap(), [own.clone(), demo]);
        // A later clew's file is left as it is, and what is set meanwhile is
        // this window's alone.
        let file = dir.path().join("runs.json");
        let later = r#"{"version":2,"kept":[]}"#;
        std::fs::write(&file, later).unwrap();
        assert!(matches!(
            load(dir.path()),
            Err(StoreError::NewerSchema { found: 2, .. })
        ));
        let (kept, saved) = change(dir.path(), std::slice::from_ref(&own), |k| {
            k[0].given.args = "--port 9090".into();
        });
        assert!(saved.is_err());
        assert_eq!(kept[0].given.args, "--port 9090");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), later);
        // A path that would leave the project is not a row.
        std::fs::write(
            &file,
            r#"{"version":1,"kept":[{"id":1,"target":{"kind":"file","rel":"../out.py"}}]}"#,
        )
        .unwrap();
        assert_eq!(load(dir.path()).unwrap(), []);
    }

    /// What a later clew added to a configuration stays with it when it is
    /// changed here, inside what it runs and what it is given too.
    #[test]
    fn what_a_later_clew_added_to_a_configuration_is_kept() {
        let dir = clew_core::testutil::TempDir::new("runs-later");
        let file = dir.path().join("runs.json");
        std::fs::write(
            &file,
            r#"{"version":1,"order":[3],"kept":[{"id":3,"pinned":true,"name":"fast",
                "target":{"kind":"file","rel":"main.py","module":"app"},
                "given":{"args":"-v","shell":"zsh"}}]}"#,
        )
        .unwrap();
        let (_, saved) = change(dir.path(), &[], |k| k[0].given.args = "-q".into());
        saved.unwrap();
        let now: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(
            now,
            serde_json::json!({"version": 1, "order": [3], "kept": [{
                "id": 3, "pinned": true, "name": "fast",
                "target": {"kind": "file", "rel": "main.py", "module": "app"},
                "given": {"args": "-q", "shell": "zsh"}}]})
        );
    }
}
