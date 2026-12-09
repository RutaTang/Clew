//! Folders a language server reads that the project's own watch does not
//! see, looked at every little while.
//!
//! The project is watched, and what changes in it is told to the servers
//! that asked ([`super::watching`]). An environment's packages are outside
//! that watch — in another folder altogether, or in a `.venv` the watch
//! leaves out as noise — and are what a server most needs told of: pyright
//! went on saying of a package installed since it started that its import
//! "could not be resolved", until it was restarted.
//!
//! So those folders are read ([`FolderWatch`]) and looked at again: an
//! entry that appeared, changed or went is what the server is told. Looking
//! costs one `stat` a folder while nothing changed; a folder is listed
//! again only when its own time moved, which is what installing, upgrading
//! and removing a package do to it.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::Value;

use super::client::LspClient;
use super::watching::FileChange;

/// Most entries of one folder kept, and most changes told at once: an
/// environment is a few hundred packages.
const MAX_ENTRIES: usize = 20_000;
/// Most folders looked at for one server.
const MAX_FOLDERS: usize = 64;
const MAX_CHANGES: usize = 2_000;
/// How long past a folder's time must be before it is taken to say "nothing
/// changed since": a clock that ticks coarsely gives two changes a moment
/// apart one time, and the second, made after the folder was read, would
/// never show. A folder changed this recently is listed again instead.
const SETTLED: std::time::Duration = std::time::Duration::from_secs(2);

/// The folders Python's server reads installed packages from, by the
/// settings it was started with ([`super::langenv`]): the `extraPaths` it
/// was given — an environment inside the project is given so — and the
/// `site-packages` of the environment its interpreter is in.
pub fn python_package_dirs(settings: Option<&Value>) -> Vec<PathBuf> {
    let Some(python) = settings.and_then(|s| s.get("python")) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut add = |dir: PathBuf| {
        if dir.is_absolute() && dir.is_dir() && !dirs.contains(&dir) {
            dirs.push(dir);
        }
    };
    let extra = python
        .get("analysis")
        .and_then(|analysis| analysis.get("extraPaths"))
        .and_then(Value::as_array);
    for path in extra.into_iter().flatten().filter_map(Value::as_str) {
        add(PathBuf::from(path));
    }
    // `<env>/bin/python`, or `<env>\python.exe`: as named, not as resolved —
    // an environment's interpreter is a link out of it.
    let interpreter = python
        .get("pythonPath")
        .or_else(|| python.get("defaultInterpreterPath"))
        .and_then(Value::as_str)
        .map(PathBuf::from)
        .filter(|exe| exe.is_absolute());
    if let Some(exe) = interpreter {
        let bin = exe.parent();
        for env in [bin.and_then(Path::parent), bin].into_iter().flatten() {
            for site in super::langenv::site_paths(env) {
                add(site);
            }
        }
    }
    dirs
}

/// A folder a server asked to have watched, outside the project, and the
/// folders of packages in it: Python's library folder is asked for whole
/// (`<prefix>/lib/python3.12`), and what is installed lands one below.
pub fn outside_folders(asked: &[PathBuf]) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for base in asked {
        let within = ["site-packages", "dist-packages"].map(|name| base.join(name));
        for dir in std::iter::once(base.clone()).chain(within) {
            if dir.is_absolute() && dir.is_dir() && !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
    }
    dirs.truncate(MAX_FOLDERS);
    dirs
}

/// When each environment a project may keep for Python was made, in the
/// order [`super::langenv::project_venv_marks`] names them; `None` for one
/// not there.
pub type EnvStamp = Vec<Option<SystemTime>>;

/// When each environment the project may keep for Python was made
/// ([`super::langenv::project_venv_marks`]): one made, made again or removed
/// since Python's server started is one it was not started on.
pub fn python_env_stamp(root: &Path) -> EnvStamp {
    super::langenv::project_venv_marks(root)
        .iter()
        .map(|mark| modified(mark))
        .collect()
}

/// The folders one server reads outside the project's own watch, looked at
/// for it: those its settings name (Python's packages), and those it asked
/// to have watched.
#[derive(Debug, Default)]
pub struct Outside {
    named: Vec<PathBuf>,
    /// The server's asking the folders were last read for
    /// ([`LspClient::watch_epoch`]); `None` before the first look.
    read_for: Option<u64>,
    watch: FolderWatch,
}

impl Outside {
    /// For a server started with `settings`.
    pub fn of(settings: Option<&Value>) -> Self {
        Self::naming(python_package_dirs(settings))
    }

    /// For a server whose settings name `dirs`.
    pub fn naming(dirs: Vec<PathBuf>) -> Self {
        Self {
            named: dirs,
            ..Self::default()
        }
    }

    /// Look at the folders, and tell `client` what appeared, changed or
    /// went there since the last look; returned, for a holder that reads
    /// more into a change. The first look — and the first after the server
    /// asks for other folders — reads them as they are: what is there
    /// already is no news.
    pub fn look(&mut self, client: &LspClient) -> Vec<(PathBuf, FileChange)> {
        let epoch = client.watch_epoch();
        if self.read_for != Some(epoch) {
            let mut dirs = self.named.clone();
            dirs.extend(outside_folders(&client.watched_outside()));
            self.watch = FolderWatch::over(dirs);
            self.read_for = Some(epoch);
            return Vec::new();
        }
        let changes = self.watch.changes();
        client.did_change_watched_files(&changes);
        changes
    }

    /// Whether what changed is read by Python only as it starts: a `.pth`
    /// file, which says what an environment adds to the import path (an
    /// editable install writes one).
    pub fn read_at_start(changes: &[(PathBuf, FileChange)]) -> bool {
        changes
            .iter()
            .any(|(path, _)| path.extension().is_some_and(|ext| ext == "pth"))
    }
}

/// Folders as last read.
#[derive(Debug, Default)]
pub struct FolderWatch {
    dirs: Vec<Watched>,
}

#[derive(Debug)]
struct Watched {
    dir: PathBuf,
    /// The folder's own time when its entries were read, once it can be
    /// trusted ([`SETTLED`]): `None` has the folder listed again.
    stamp: Option<SystemTime>,
    entries: BTreeMap<OsString, Option<SystemTime>>,
}

impl FolderWatch {
    /// A watch over `dirs`, read as they are now.
    pub fn over(dirs: Vec<PathBuf>) -> Self {
        let mut seen: Vec<PathBuf> = Vec::new();
        for dir in dirs {
            if !seen.contains(&dir) {
                seen.push(dir);
            }
        }
        let dirs = seen
            .into_iter()
            .take(MAX_FOLDERS)
            .map(|dir| Watched {
                stamp: settled(modified(&dir)),
                entries: entries_of(&dir),
                dir,
            })
            .collect();
        Self { dirs }
    }

    /// Whether there is nothing to look at.
    pub fn is_empty(&self) -> bool {
        self.dirs.is_empty()
    }

    /// What appeared, changed and went in the folders since they were last
    /// read — nothing, at the cost of a `stat` each, while their own times
    /// stand.
    pub fn changes(&mut self) -> Vec<(PathBuf, FileChange)> {
        let mut out = Vec::new();
        for watched in &mut self.dirs {
            let stamp = modified(&watched.dir);
            if watched.stamp.is_some() && stamp == watched.stamp {
                continue;
            }
            let now = entries_of(&watched.dir);
            for (name, at) in &now {
                let change = match watched.entries.get(name) {
                    None => FileChange::Created,
                    Some(before) if before != at => FileChange::Changed,
                    Some(_) => continue,
                };
                out.push((watched.dir.join(name), change));
            }
            for name in watched.entries.keys().filter(|n| !now.contains_key(*n)) {
                out.push((watched.dir.join(name), FileChange::Deleted));
            }
            watched.stamp = settled(stamp);
            watched.entries = now;
        }
        out.truncate(MAX_CHANGES);
        out
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// A folder's time, once it is far enough past to be compared against
/// ([`SETTLED`]).
fn settled(stamp: Option<SystemTime>) -> Option<SystemTime> {
    stamp.filter(|at| at.elapsed().is_ok_and(|age| age >= SETTLED))
}

/// A folder's entries and when each last changed: packages, their
/// `dist-info`, `.pth` files and single-file modules. Not what an
/// interpreter or an installer leaves there in passing.
fn entries_of(dir: &Path) -> BTreeMap<OsString, Option<SystemTime>> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return BTreeMap::new();
    };
    entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            // Hidden, pip's half-removed `~ackage`, compiled caches.
            !(name.starts_with('.')
                || name.starts_with('~')
                || name == "__pycache__"
                || name.ends_with(".pyc")
                || name.ends_with(".tmp"))
        })
        .take(MAX_ENTRIES)
        .map(|entry| (entry.file_name(), modified(&entry.path())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Installing, upgrading and removing a package are each told once, by
    /// the entry that appeared, changed or went — and nothing is told while
    /// the folder stands as it was.
    #[test]
    fn what_is_installed_and_removed_is_told_once() {
        let tmp = crate::testutil::TempDir::new("package-watch");
        let site = tmp.join("site-packages");
        std::fs::create_dir_all(site.join("requests")).unwrap();
        std::fs::write(site.join("six.py"), "x = 1\n").unwrap();
        let mut watch = FolderWatch::over(vec![site.clone()]);
        assert!(!watch.is_empty());
        assert_eq!(watch.changes(), []);

        // Installed: its folder and its `dist-info`.
        std::fs::create_dir_all(site.join("numpy")).unwrap();
        std::fs::create_dir_all(site.join("numpy-2.0.dist-info")).unwrap();
        // What an interpreter leaves in passing is nobody's news.
        std::fs::create_dir_all(site.join("__pycache__")).unwrap();
        std::fs::write(site.join(".lock"), "").unwrap();
        assert_eq!(
            watch.changes(),
            [
                (site.join("numpy"), FileChange::Created),
                (site.join("numpy-2.0.dist-info"), FileChange::Created),
            ]
        );
        assert_eq!(watch.changes(), [], "told once");

        // Removed.
        std::fs::remove_dir_all(site.join("requests")).unwrap();
        assert_eq!(
            watch.changes(),
            [(site.join("requests"), FileChange::Deleted)]
        );

        // The folder itself gone, and back: every entry went, and came.
        std::fs::remove_dir_all(&site).unwrap();
        let gone = watch.changes();
        assert_eq!(gone.len(), 3, "{gone:?}");
        assert!(
            gone.iter()
                .all(|(_, change)| *change == FileChange::Deleted)
        );
        std::fs::create_dir_all(site.join("flask")).unwrap();
        assert_eq!(watch.changes(), [(site.join("flask"), FileChange::Created)]);
    }

    /// The folders are those the server was told to read: the extra paths
    /// an environment inside the project is given by, and the
    /// `site-packages` of the environment the interpreter named is in.
    #[test]
    fn the_folders_are_those_the_server_reads() {
        let tmp = crate::testutil::TempDir::new("package-dirs");
        let inside = tmp.join("proj/.venv/lib/python3.12/site-packages");
        let outside = tmp.join("envs/data/lib/python3.11/site-packages");
        std::fs::create_dir_all(&inside).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::create_dir_all(tmp.join("envs/data/bin")).unwrap();
        let exe = tmp.join("envs/data/bin/python");
        std::fs::write(&exe, "").unwrap();
        let settings = json!({"python": {
            "pythonPath": exe,
            "analysis": {"extraPaths": [inside, tmp.join("proj/missing"), "relative"]},
        }});
        assert_eq!(python_package_dirs(Some(&settings)), [inside, outside]);
        // No Python settings: the server finds its own, and nothing is watched.
        assert_eq!(python_package_dirs(None), Vec::<PathBuf>::new());
        assert_eq!(
            python_package_dirs(Some(&json!({"rust": {}}))),
            Vec::<PathBuf>::new()
        );
        assert!(FolderWatch::over(Vec::new()).is_empty());
    }

    /// A folder asked for outside the project is looked at with the
    /// folders of packages in it.
    #[test]
    fn a_library_folder_is_looked_at_with_its_packages() {
        let tmp = crate::testutil::TempDir::new("outside-folders");
        let lib = tmp.join("opt/lib/python3.12");
        std::fs::create_dir_all(lib.join("site-packages")).unwrap();
        std::fs::create_dir_all(tmp.join("plain")).unwrap();
        assert_eq!(
            outside_folders(&[
                lib.clone(),
                tmp.join("plain"),
                tmp.join("missing"),
                lib.clone(),
                PathBuf::from("relative"),
            ]),
            [lib.clone(), lib.join("site-packages"), tmp.join("plain")]
        );
        // One named twice is read once.
        let mut watch = FolderWatch::over(vec![lib.clone(), lib.clone()]);
        std::fs::create_dir_all(lib.join("json")).unwrap();
        assert_eq!(watch.changes(), [(lib.join("json"), FileChange::Created)]);
    }

    /// A folder whose time is well past is not listed again while it
    /// stands: one `stat` says so. Changed a moment ago, it is — a coarse
    /// clock gives the next change the same time.
    #[test]
    fn a_folder_long_unchanged_is_not_listed_again() {
        let tmp = crate::testutil::TempDir::new("package-settled");
        let site = tmp.join("site-packages");
        std::fs::create_dir_all(site.join("requests")).unwrap();
        let mut watch = FolderWatch::over(vec![site.clone()]);
        assert_eq!(watch.dirs[0].stamp, None, "changed just now");
        // As read long ago: the folder's own time, trusted.
        let at = modified(&site);
        watch.dirs[0].stamp = at;
        // What the listing would show is not looked at…
        watch.dirs[0].entries.clear();
        assert_eq!(watch.changes(), []);
        // …until the folder's time moves.
        watch.dirs[0].stamp = at.map(|t| t - std::time::Duration::from_secs(60));
        assert_eq!(
            watch.changes(),
            [(site.join("requests"), FileChange::Created)]
        );
    }
}
