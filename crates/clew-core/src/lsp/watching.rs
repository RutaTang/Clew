//! The files a language server asked to be told of when they change on disk.
//!
//! A server reads more of a project than the files it is sent: a module the
//! open file imports, a manifest, the packages of an environment. Most watch
//! none of it themselves. They ask their client to
//! (`client/registerCapability` of `workspace/didChangeWatchedFiles`), with
//! the patterns they care for, and are told by it. Asked and never told —
//! as Clew's servers were — pyright went on saying a package installed
//! since it started "could not be resolved", Swift's server knew nothing of
//! a file added to the package, and Lean's none of a module rebuilt.
//!
//! [`Watching`] is what one server asked for; the client tells it of the
//! changes that match ([`super::client::LspClient::files_changed`]).

use std::path::{Path, PathBuf};

use serde_json::Value;

/// The method a server registers to be told of files, and is told by.
pub(super) const METHOD: &str = "workspace/didChangeWatchedFiles";

/// Most registrations kept, and most patterns of one: a server asks for a
/// few dozen.
const MAX_REGISTRATIONS: usize = 64;
const MAX_WATCHERS: usize = 1024;

/// What happened to a file a server is told of, as LSP numbers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileChange {
    Created = 1,
    Changed = 2,
    Deleted = 3,
}

impl FileChange {
    /// Its bit in a watcher's `kind`: create 1, change 2, delete 4.
    fn bit(self) -> u64 {
        match self {
            FileChange::Created => 1,
            FileChange::Changed => 2,
            FileChange::Deleted => 4,
        }
    }
}

/// How lately a file must have come to be to be told as created rather than
/// changed. A server looks for new files only when told of one created
/// (pyright finds a new module so); a file saved by writing a new one over
/// the old is new too, and told so costs a fuller check, not a wrong one.
const NEWLY_CREATED: std::time::Duration = std::time::Duration::from_secs(60);

/// What happened to `path`, by what is on this machine's disk now: gone,
/// come to be just now, or changed. A file whose making cannot be dated is
/// told as created, which errs to the fuller check.
pub fn change_on_disk(path: &Path) -> FileChange {
    match std::fs::metadata(path) {
        Err(_) => FileChange::Deleted,
        Ok(meta) => match meta.created().map(|at| at.elapsed()) {
            Ok(Ok(age)) if age > NEWLY_CREATED => FileChange::Changed,
            _ => FileChange::Created,
        },
    }
}

/// How a server that asks for no file to be watched is told of the
/// project's files changing all the same.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Unasked {
    /// Not at all.
    #[default]
    Nothing,
    /// Of Python's sources ([`python_reads`]): pylsp checks the open files
    /// again when told of one.
    PythonSources,
    /// As a save ([`c_family_reads`]): clangd looks again at what the open
    /// files include only when told of one.
    Save,
}

impl Unasked {
    /// How `language`'s servers are told.
    pub(super) fn of(language: &str) -> Self {
        match language {
            "python" => Unasked::PythonSources,
            "c" | "cpp" => Unasked::Save,
            _ => Unasked::Nothing,
        }
    }
}

/// Whether Python's server reads `path`, a changed file of the project at
/// `root`, without being sent it: a Python source or stub, or a file its
/// settings are in — outside any hidden folder, environment or cache.
pub(super) fn python_reads(root: &Path, path: &Path) -> bool {
    let Ok(rel) = path.strip_prefix(root) else {
        return false;
    };
    let named = |names: &[&str]| {
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| names.contains(&name))
    };
    let python = path
        .extension()
        .is_some_and(|ext| ext == "py" || ext == "pyi")
        || named(&["pyproject.toml", "pyrightconfig.json", "setup.cfg"]);
    python
        && !rel.components().any(|part| {
            let part = part.as_os_str().to_string_lossy();
            part.starts_with('.')
                || matches!(&*part, "site-packages" | "__pycache__" | "node_modules")
        })
}

/// Whether clangd reads `path` for the files it has open: a source or a
/// header of C's family, or what says how they are built.
pub(super) fn c_family_reads(path: &Path) -> bool {
    const KINDS: [&str; 16] = [
        "c", "h", "cc", "cpp", "cxx", "c++", "hh", "hpp", "hxx", "h++", "inc", "inl", "ipp", "tpp",
        "m", "mm",
    ];
    let named = path.file_name().and_then(|name| name.to_str());
    matches!(
        named,
        Some("compile_commands.json" | "compile_flags.txt" | ".clangd")
    ) || path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| KINDS.contains(&ext))
}

/// One thing asked for: a pattern, the folder it is read from, and the
/// kinds of change wanted.
#[derive(Clone, Debug)]
struct Watcher {
    /// The folder the pattern is relative to. `None` for a pattern that
    /// names whole paths.
    base: Option<PathBuf>,
    glob: globset::GlobMatcher,
    kinds: u64,
}

impl Watcher {
    /// One entry of a registration's `watchers`. A pattern with no folder
    /// of its own is relative to `root`, the workspace folder, unless it
    /// names a whole path.
    fn read(watcher: &Value, root: &Path) -> Option<Self> {
        let (base, pattern) = match watcher.get("globPattern")? {
            // A pattern is written as LSP writes paths, with `/`: one
            // beginning `/` names a whole path on every system. Asked of
            // the system, `/etc/tool/config.toml` is not absolute on
            // Windows (no drive) and was read as relative to the project,
            // so the file it names was never told of.
            Value::String(pattern)
                if Path::new(pattern).is_absolute() || pattern.starts_with('/') =>
            {
                (None, pattern.as_str())
            }
            Value::String(pattern) => (Some(root.to_path_buf()), pattern.as_str()),
            relative => {
                // The folder as a URI, or as the workspace folder it is.
                let base = relative.get("baseUri")?;
                let uri = base.as_str().or_else(|| base.get("uri")?.as_str())?;
                (
                    Some(super::client::uri_to_path(uri)?),
                    relative.get("pattern")?.as_str()?,
                )
            }
        };
        // As LSP reads a pattern: `*` and `?` stay within one name, `**`
        // crosses folders.
        let glob = globset::GlobBuilder::new(pattern)
            .literal_separator(true)
            .build()
            .ok()?
            .compile_matcher();
        let kinds = watcher.get("kind").and_then(Value::as_u64).unwrap_or(7);
        Some(Self { base, glob, kinds })
    }

    /// Whether the pattern names `path`, whatever happened to it.
    fn names(&self, path: &Path) -> bool {
        match &self.base {
            Some(base) => path
                .strip_prefix(base)
                .is_ok_and(|rel| self.glob.is_match(slashed(rel))),
            None => self.glob.is_match(slashed(path)),
        }
    }
}

/// A path as a pattern reads one: its parts joined by `/`.
fn slashed(path: &Path) -> String {
    let text = path.to_string_lossy();
    match std::path::MAIN_SEPARATOR {
        '/' => text.into_owned(),
        other => text.replace(other, "/"),
    }
}

/// Everything one server asked to be told of, by the registration that
/// asked.
#[derive(Debug, Default)]
pub(super) struct Watching {
    registrations: Vec<(String, Vec<Watcher>)>,
    /// Bumped as what is asked for changes.
    epoch: u64,
}

impl Watching {
    /// Take what `client/registerCapability` asks to have watched. The same
    /// id again replaces what it asked before (rust-analyzer registers
    /// anew under one id as its workspace loads).
    pub(super) fn register(&mut self, params: Option<&Value>, root: &Path) {
        let asked = params
            .and_then(|p| p.get("registrations"))
            .and_then(Value::as_array);
        for registration in asked.into_iter().flatten() {
            if registration.get("method").and_then(Value::as_str) != Some(METHOD) {
                continue;
            }
            let Some(id) = registration.get("id").and_then(Value::as_str) else {
                continue;
            };
            let watchers: Vec<Watcher> = registration
                .get("registerOptions")
                .and_then(|options| options.get("watchers"))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .take(MAX_WATCHERS)
                .filter_map(|watcher| Watcher::read(watcher, root))
                .collect();
            self.registrations.retain(|(held, _)| held != id);
            if self.registrations.len() < MAX_REGISTRATIONS {
                self.registrations.push((id.to_string(), watchers));
            }
            self.epoch = self.epoch.wrapping_add(1);
        }
    }

    /// Drop what `client/unregisterCapability` takes back.
    pub(super) fn unregister(&mut self, params: Option<&Value>) {
        // "unregisterations": the protocol's own spelling.
        let taken = params
            .and_then(|p| {
                p.get("unregisterations")
                    .or_else(|| p.get("unregistrations"))
            })
            .and_then(Value::as_array);
        for unregistration in taken.into_iter().flatten() {
            let Some(id) = unregistration.get("id").and_then(Value::as_str) else {
                continue;
            };
            let before = self.registrations.len();
            self.registrations.retain(|(held, _)| held != id);
            if self.registrations.len() != before {
                self.epoch = self.epoch.wrapping_add(1);
            }
        }
    }

    /// Whether anything is asked for.
    pub(super) fn any(&self) -> bool {
        self.registrations.iter().any(|(_, w)| !w.is_empty())
    }

    pub(super) fn epoch(&self) -> u64 {
        self.epoch
    }

    /// How the server is told of this change to `path`, if it asked to be:
    /// as what happened, where it asked about that. A file that is there
    /// has come to be or has changed, and which is not always known — on
    /// this machine it is read off the file's age ([`change_on_disk`]), and
    /// a file saved by writing a new one over it is as new as one made. So
    /// where the server asked about the one and not the other, it is told
    /// as the one it asked about, rather than not told: a server asking
    /// only of changes never heard of such a save, and one asking only of
    /// new files never of one moved in with its old dates.
    pub(super) fn told_as(&self, path: &Path, change: FileChange) -> Option<FileChange> {
        let kinds = self
            .registrations
            .iter()
            .flat_map(|(_, watchers)| watchers)
            .filter(|watcher| watcher.names(path))
            .fold(0, |kinds, watcher| kinds | watcher.kinds);
        let or = match change {
            FileChange::Created => FileChange::Changed,
            FileChange::Changed => FileChange::Created,
            FileChange::Deleted => FileChange::Deleted,
        };
        [change, or].into_iter().find(|as_| kinds & as_.bit() != 0)
    }

    /// The folders asked about that are not in `root`: a watch on the
    /// project does not see them.
    pub(super) fn folders_outside(&self, root: &Path) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = Vec::new();
        for watcher in self.registrations.iter().flat_map(|(_, w)| w) {
            if let Some(base) = &watcher.base
                && !base.starts_with(root)
                && !out.contains(base)
            {
                out.push(base.clone());
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn asked(id: &str, watchers: Value) -> Value {
        json!({"registrations": [{
            "id": id, "method": METHOD, "registerOptions": {"watchers": watchers},
        }]})
    }

    /// A pattern is read as LSP writes it: relative to the workspace folder
    /// unless it names its own, `**` across folders and `*` within a name,
    /// and only for the kinds of change asked for.
    #[test]
    fn a_change_is_wanted_by_the_pattern_and_kind_asked_for() {
        let root = Path::new("/proj");
        let mut watching = Watching::default();
        assert!(!watching.any());
        watching.register(
            Some(&asked(
                "a",
                json!([
                    {"globPattern": "**/*.swift"},
                    {"globPattern": "**/Cargo.{lock,toml}", "kind": 2},
                    {"globPattern": {"baseUri": "file:///opt/lib/python3.12", "pattern": "**"}, "kind": 7},
                    {"globPattern": {"baseUri": {"uri": "file:///proj/sub", "name": "sub"}, "pattern": "*.md"}},
                    {"globPattern": "/etc/tool/config.toml"},
                    // Not a pattern, and not one of ours: left out.
                    {"globPattern": "[unclosed"},
                    {"kind": 7},
                ]),
            )),
            root,
        );
        assert!(watching.any());
        let wants = |path: &str, change| watching.told_as(Path::new(path), change) == Some(change);
        assert!(wants("/proj/Sources/app/main.swift", FileChange::Created));
        assert!(wants("/proj/main.swift", FileChange::Deleted));
        assert!(!wants("/proj/main.swiftx", FileChange::Created));
        // Relative to the project: one beside it is not asked for.
        assert!(!wants("/other/main.swift", FileChange::Created));
        // Only a change, of either name.
        assert!(wants("/proj/crates/a/Cargo.toml", FileChange::Changed));
        assert!(wants("/proj/Cargo.lock", FileChange::Changed));
        // One written anew over the old reads as made: told as the change
        // that was asked about. Gone was not asked about.
        assert_eq!(
            watching.told_as(Path::new("/proj/Cargo.lock"), FileChange::Created),
            Some(FileChange::Changed)
        );
        assert_eq!(
            watching.told_as(Path::new("/proj/Cargo.lock"), FileChange::Deleted),
            None
        );
        // A folder of its own, anywhere under it.
        assert!(wants(
            "/opt/lib/python3.12/site-packages/numpy",
            FileChange::Created
        ));
        assert!(!wants(
            "/opt/lib/python3.11/site-packages/numpy",
            FileChange::Created
        ));
        // `*` stays within one name.
        assert!(wants("/proj/sub/README.md", FileChange::Changed));
        assert!(!wants("/proj/sub/docs/README.md", FileChange::Changed));
        assert!(!wants("/proj/README.md", FileChange::Changed));
        // A whole path.
        assert!(wants("/etc/tool/config.toml", FileChange::Changed));
        assert_eq!(
            watching.folders_outside(root),
            [PathBuf::from("/opt/lib/python3.12")]
        );
    }

    /// A server that asks only of files made and gone is told of one moved
    /// in with its old dates, which reads as changed; several askings of
    /// one path are read together.
    #[test]
    fn a_file_that_is_there_is_told_as_the_kind_asked_about() {
        let root = Path::new("/proj");
        let mut watching = Watching::default();
        watching.register(
            Some(&asked("a", json!([{"globPattern": "**/*.rb", "kind": 5}]))),
            root,
        );
        let told = |watching: &Watching, change| watching.told_as(Path::new("/proj/a.rb"), change);
        assert_eq!(
            told(&watching, FileChange::Changed),
            Some(FileChange::Created)
        );
        assert_eq!(
            told(&watching, FileChange::Created),
            Some(FileChange::Created)
        );
        assert_eq!(
            told(&watching, FileChange::Deleted),
            Some(FileChange::Deleted)
        );
        // Asked about again, for its changes: told as what happened.
        watching.register(
            Some(&asked("b", json!([{"globPattern": "*.rb", "kind": 2}]))),
            root,
        );
        assert_eq!(
            told(&watching, FileChange::Changed),
            Some(FileChange::Changed)
        );
        assert_eq!(
            watching.told_as(Path::new("/proj/notes.txt"), FileChange::Changed),
            None
        );
    }

    /// What a server that asks for nothing is told of: Python's of its
    /// sources and settings, not of what an environment or a cache holds;
    /// clangd of C's sources and headers, and of how they are built.
    #[test]
    fn what_an_unasking_server_reads() {
        let root = Path::new("/proj");
        let python = |path: &str| python_reads(root, Path::new(path));
        assert!(python("/proj/pkg/mod.py"));
        assert!(python("/proj/stubs/mod.pyi"));
        assert!(python("/proj/pyproject.toml"));
        assert!(python("/proj/sub/pyrightconfig.json"));
        assert!(!python("/proj/notes.txt"));
        assert!(!python("/proj/.venv/lib/python3.12/site-packages/six.py"));
        assert!(!python("/proj/env/lib/site-packages/six.py"));
        assert!(!python("/proj/pkg/__pycache__/mod.py"));
        assert!(!python("/elsewhere/mod.py"));
        let c = |path: &str| c_family_reads(Path::new(path));
        assert!(c("/proj/src/util.h"));
        assert!(c("/proj/src/main.cpp"));
        assert!(c("/proj/build/compile_commands.json"));
        assert!(c("/proj/.clangd"));
        assert!(!c("/proj/README.md"));
        assert_eq!(Unasked::of("python"), Unasked::PythonSources);
        assert_eq!(Unasked::of("cpp"), Unasked::Save);
        assert_eq!(Unasked::of("swift"), Unasked::Nothing);
    }

    /// What happened to a file is read off the disk: gone, or made just
    /// now. (One long there has changed: its making is dated.)
    #[test]
    fn what_happened_to_a_file_is_read_off_the_disk() {
        let tmp = crate::testutil::TempDir::new("change-on-disk");
        let file = tmp.join("a.py");
        assert_eq!(change_on_disk(&file), FileChange::Deleted);
        std::fs::write(&file, "x = 1\n").unwrap();
        assert_eq!(change_on_disk(&file), FileChange::Created);
    }

    /// What is asked again under one id replaces what was, what is taken
    /// back is gone, and each is a change to what is watched.
    #[test]
    fn a_registration_is_replaced_and_taken_back_by_its_id() {
        let root = Path::new("/proj");
        let mut watching = Watching::default();
        watching.register(Some(&asked("a", json!([{"globPattern": "**/*.py"}]))), root);
        watching.register(
            Some(&asked("b", json!([{"globPattern": "**/*.toml"}]))),
            root,
        );
        let epoch = watching.epoch();
        assert!(
            watching
                .told_as(Path::new("/proj/a.py"), FileChange::Changed)
                .is_some()
        );
        // The same id, asking for something else.
        watching.register(
            Some(&asked("a", json!([{"globPattern": "**/*.pyi"}]))),
            root,
        );
        assert!(
            watching
                .told_as(Path::new("/proj/a.py"), FileChange::Changed)
                .is_none()
        );
        assert!(
            watching
                .told_as(Path::new("/proj/a.pyi"), FileChange::Changed)
                .is_some()
        );
        assert_ne!(watching.epoch(), epoch);
        // Taken back, in the protocol's own spelling.
        let epoch = watching.epoch();
        watching.unregister(Some(
            &json!({"unregisterations": [{"id": "a", "method": METHOD}]}),
        ));
        assert!(
            watching
                .told_as(Path::new("/proj/a.pyi"), FileChange::Changed)
                .is_none()
        );
        assert!(
            watching
                .told_as(Path::new("/proj/a.toml"), FileChange::Changed)
                .is_some()
        );
        assert_ne!(watching.epoch(), epoch);
        // One never held changes nothing.
        let epoch = watching.epoch();
        watching.unregister(Some(
            &json!({"unregisterations": [{"id": "zz", "method": METHOD}]}),
        ));
        assert_eq!(watching.epoch(), epoch);
        // Another capability is not a watch.
        watching.register(
            Some(&json!({"registrations": [{"id": "c", "method": "textDocument/formatting"}]})),
            root,
        );
        assert_eq!(watching.epoch(), epoch);
        watching.unregister(Some(
            &json!({"unregisterations": [{"id": "b", "method": METHOD}]}),
        ));
        assert!(!watching.any());
    }
}
