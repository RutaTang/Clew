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

/// Most names of one folder read before the first of them are kept: a
/// bound on what a listing holds at once.
const MAX_NAMES: usize = 10 * MAX_ENTRIES;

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

    /// For a server whose settings name `dirs`: read as they are now, as
    /// the server is about to read them. What is installed while it starts
    /// is news to it by the first look.
    pub fn naming(dirs: Vec<PathBuf>) -> Self {
        Self {
            watch: FolderWatch::over(dirs.clone()),
            named: dirs,
            read_for: None,
        }
    }

    /// Look at the folders, and tell `client` what appeared, changed or
    /// went there since they were last read; returned, for a holder that
    /// reads more into a change. A folder the server has asked about since
    /// is read as it is: what is there already is no news. Of the folders
    /// its settings name it is told everything; of those it asked about,
    /// what it asked to be told ([`LspClient::files_changed`]).
    pub fn look(&mut self, client: &LspClient) -> Vec<(PathBuf, FileChange)> {
        let epoch = client.watch_epoch();
        if self.read_for != Some(epoch) {
            let mut dirs = self.named.clone();
            dirs.extend(outside_folders(&client.watched_outside()));
            self.watch.cover(dirs);
            self.read_for = Some(epoch);
        }
        let changes = self.watch.changes();
        let (named, asked): (Vec<_>, Vec<_>) = changes.iter().cloned().partition(|(path, _)| {
            path.parent()
                .is_some_and(|dir| self.named.iter().any(|d| d == dir))
        });
        client.did_change_watched_files(&named);
        client.files_changed(&asked);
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

impl Watched {
    /// `dir`, read as it is now.
    fn read(dir: PathBuf) -> Self {
        Self {
            stamp: settled(modified(&dir)),
            entries: entries_of(&dir),
            dir,
        }
    }
}

impl FolderWatch {
    /// A watch over `dirs`, read as they are now.
    pub fn over(dirs: Vec<PathBuf>) -> Self {
        Self {
            dirs: Self::unread(dirs).into_iter().map(Watched::read).collect(),
        }
    }

    /// Watch `dirs` and no others. A folder watched already keeps what was
    /// read of it, so that what changed there since is still told; one new
    /// to the watch is read as it is now.
    pub fn cover(&mut self, dirs: Vec<PathBuf>) {
        let mut before = std::mem::take(&mut self.dirs);
        for watched in Self::unread(dirs) {
            let kept = before.iter().position(|w| w.dir == watched);
            self.dirs.push(match kept {
                Some(at) => before.swap_remove(at),
                None => Watched::read(watched),
            });
        }
    }

    /// `dirs`, each once, as many as are watched at most.
    fn unread(dirs: Vec<PathBuf>) -> Vec<PathBuf> {
        let mut seen: Vec<PathBuf> = Vec::new();
        for dir in dirs {
            if !seen.contains(&dir) {
                seen.push(dir);
            }
        }
        seen.truncate(MAX_FOLDERS);
        seen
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
/// ([`SETTLED`]). One ahead of this machine's clock (a folder on another
/// machine's disk) is compared against as it is: it would never be far
/// enough past, and the folder was listed again at every look.
fn settled(stamp: Option<SystemTime>) -> Option<SystemTime> {
    stamp.filter(|at| at.elapsed().is_ok_and(|age| age >= SETTLED) || at.elapsed().is_err())
}

/// A folder's entries and when each last changed: packages, their
/// `dist-info`, `.pth` files and single-file modules. Not what an
/// interpreter or an installer leaves there in passing.
fn entries_of(dir: &Path) -> BTreeMap<OsString, Option<SystemTime>> {
    entries_within(dir, MAX_ENTRIES, MAX_NAMES)
}

/// [`entries_of`], keeping `most` entries of a folder of `read` names at
/// most.
fn entries_within(dir: &Path, most: usize, read: usize) -> BTreeMap<OsString, Option<SystemTime>> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return BTreeMap::new();
    };
    let mut names: Vec<OsString> = entries
        .flatten()
        .map(|entry| entry.file_name())
        .filter(|name| {
            let name = name.to_string_lossy();
            // Hidden, pip's half-removed `~ackage`, compiled caches.
            !(name.starts_with('.')
                || name.starts_with('~')
                || name == "__pycache__"
                || name.ends_with(".pyc")
                || name.ends_with(".tmp"))
        })
        .take(read + 1)
        .collect();
    // Past what is read of one folder there is no telling which entries
    // were read: such a folder is not looked at.
    if names.len() > read {
        return BTreeMap::new();
    }
    // A folder is listed in no order of its own: of one with more entries
    // than are kept, the same ones are kept at every listing, the first by
    // name. Kept as they came, each listing kept others, and entries that
    // had not changed were told as made and gone.
    names.sort_unstable();
    names.truncate(most);
    names
        .into_iter()
        .map(|name| {
            let at = modified(&dir.join(&name));
            (name, at)
        })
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

    /// A folder whose time is ahead of this machine's clock — one on
    /// another machine's disk — is trusted as it is: it was never far
    /// enough past, and was listed again at every look.
    #[test]
    fn a_folder_dated_ahead_of_the_clock_is_not_listed_at_every_look() {
        let tmp = crate::testutil::TempDir::new("package-ahead");
        let site = tmp.join("site-packages");
        std::fs::create_dir_all(site.join("requests")).unwrap();
        let ahead = SystemTime::now() + std::time::Duration::from_secs(3600);
        // Through the helper that opens a folder as Windows requires —
        // write-attributes access with backup semantics; a read-only
        // handle there cannot set a directory's time (access denied).
        crate::statefile::set_modified(&site, ahead).unwrap();
        let mut watch = FolderWatch::over(vec![site.clone()]);
        assert_eq!(watch.dirs[0].stamp, modified(&site));
        assert!(watch.dirs[0].stamp.is_some());
        // Not looked into while its time stands…
        watch.dirs[0].entries.clear();
        assert_eq!(watch.changes(), []);
        // …and looked into when it moves.
        std::fs::create_dir_all(site.join("numpy")).unwrap();
        let told: Vec<PathBuf> = watch.changes().into_iter().map(|(path, _)| path).collect();
        assert_eq!(told, [site.join("numpy"), site.join("requests")]);
    }

    /// Of a folder with more entries than are kept, the same ones are kept
    /// at every listing: the first by name. And one with more names than
    /// are read is not looked at.
    #[test]
    fn the_entries_kept_of_a_large_folder_are_the_same_each_time() {
        let tmp = crate::testutil::TempDir::new("package-many");
        let site = tmp.join("site-packages");
        std::fs::create_dir_all(&site).unwrap();
        for name in ["d", "b", "e", "a", "c", "__pycache__", ".hidden"] {
            std::fs::create_dir_all(site.join(name)).unwrap();
        }
        let kept = |most, read| -> Vec<String> {
            entries_within(&site, most, read)
                .into_keys()
                .map(|name| name.to_string_lossy().into_owned())
                .collect()
        };
        assert_eq!(kept(3, 100), ["a", "b", "c"]);
        assert_eq!(kept(3, 100), ["a", "b", "c"]);
        assert_eq!(kept(100, 100), ["a", "b", "c", "d", "e"]);
        // One more makes the last kept another, and no other.
        std::fs::create_dir_all(site.join("aa")).unwrap();
        assert_eq!(kept(3, 100), ["a", "aa", "b"]);
        // More names than are read.
        assert_eq!(kept(3, 5), Vec::<String>::new());
        assert_eq!(kept(3, 6), ["a", "aa", "b"]);
    }

    /// A watch made to cover other folders keeps what it read of those it
    /// watched already — what changed there since is still told — and
    /// reads a new one as it is.
    #[test]
    fn a_watch_keeps_what_it_read_of_a_folder_it_goes_on_watching() {
        let tmp = crate::testutil::TempDir::new("package-cover");
        let (named, asked) = (tmp.join("named"), tmp.join("asked"));
        std::fs::create_dir_all(named.join("six")).unwrap();
        std::fs::create_dir_all(asked.join("there-already")).unwrap();
        let mut watch = FolderWatch::over(vec![named.clone()]);
        // Installed before the watch is made to cover another folder.
        std::fs::create_dir_all(named.join("numpy")).unwrap();
        watch.cover(vec![named.clone(), asked.clone(), named.clone()]);
        assert_eq!(watch.dirs.len(), 2);
        assert_eq!(
            watch.changes(),
            [(named.join("numpy"), FileChange::Created)]
        );
        // And a folder no longer covered is no longer looked at.
        watch.cover(vec![asked.clone()]);
        std::fs::create_dir_all(named.join("flask")).unwrap();
        std::fs::create_dir_all(asked.join("new")).unwrap();
        assert_eq!(watch.changes(), [(asked.join("new"), FileChange::Created)]);
    }
}
