//! Where a Rattle crate's imports lead, and an AnTT file's.
//!
//! A Rattle crate is a Bazel package: a folder whose `BUILD.bazel` names it,
//! with its code under `src/` (from `src/lib.rt` or `src/main.rt`), the
//! AnTT definitions its contracts use under `specs/`, the lemmas other
//! crates may use under `lemmas/` — the modules below `specs/Lemmas.antt`,
//! which lists them — and its proofs under `proofs/`. Its modules are found as Rust's are — `mod a;`
//! is `a.rt`, with its own modules in `a/` — and another crate is named by
//! its rule's name, which the folder's need not be: the layout here says
//! which crate a name means from a given file.
//!
//! An AnTT module is named from its library's name down (`std.List` is the
//! library `std`'s `src/List.antt`); a library is a folder with an
//! `antt-project.json`, which gives names to the other libraries it uses.
//! A Rattle crate's AnTT files are modules of `Rattle.<crate>`:
//! `Rattle.fast.specs.Means` is the crate `fast`'s `specs/Means.antt`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use clew_core::antt::FOLDER_MODULE;
use clew_core::imports::RawImport;
use clew_core::rattle::{SPECS, WORKSPACE_FILES};

use super::{Resolver, Target, normalize};

/// The module of a crate's `specs/` that lists its lemmas: what is
/// below it is kept in the crate's `lemmas/`.
const LEMMAS: &str = "Lemmas";

/// A folder that holds Rattle crates.
#[derive(Debug, Default, Clone, PartialEq)]
struct Package {
    /// Each library in it, by the name code calls it, with its root file.
    libraries: Vec<(String, PathBuf)>,
    /// The file its code begins at: its library's root, else its
    /// program's. What the modules made from its code (`Rattle.a.contracts`,
    /// `Rattle.a.crate.needs`) are read as.
    root: Option<PathBuf>,
    /// What its rules are built with: each label's folder, and the name of
    /// the crate it names there.
    deps: Vec<(PathBuf, String)>,
    /// Its crates that are no libraries — a program's, a project's own
    /// rule's — each by its name, with its root file where it has one.
    programs: Vec<(String, Option<PathBuf>)>,
}

/// An AnTT library.
#[derive(Debug, Default, Clone, PartialEq)]
struct Library {
    name: String,
    /// The folder its modules are in.
    src: PathBuf,
    /// Each library it gives a name to, by that library's folder.
    mounts: Vec<(String, PathBuf)>,
}

/// The project's Rattle crates and AnTT libraries.
#[derive(Debug, Default, Clone, PartialEq)]
pub(super) struct Layout {
    /// Each folder that holds Rattle crates.
    packages: HashMap<PathBuf, Package>,
    /// Each library by its name: its folders, the shallowest first.
    libraries: HashMap<String, Vec<PathBuf>>,
    /// Every crate's root file.
    pub(super) roots: Vec<PathBuf>,
    /// Each AnTT library by its folder.
    antt: HashMap<PathBuf, Library>,
    /// Each AnTT library's folder by its name, the shallowest first.
    antt_named: HashMap<String, Vec<PathBuf>>,
}

/// The name a folder's crate goes by where no rule was read for it: the
/// folder's, a `-` read as `_`.
fn folder_crate(folder: &Path) -> Option<String> {
    let name = folder.file_name()?.to_str()?;
    Some(clew_core::rattle::crate_name(name))
}

/// Paths ordered the shallowest first, then by name.
fn shallowest_first(paths: &mut [PathBuf]) {
    paths.sort_by(|a, b| {
        (a.components().count(), a.as_path()).cmp(&(b.components().count(), b.as_path()))
    });
}

impl Layout {
    /// The layout of the project at `root`, whose files are `files`, with
    /// what its manifests say. With none read, a crate is told by its
    /// files alone: a folder with `src/lib.rt` is the library of its name.
    pub(super) fn of(
        root: &Path,
        files: &HashSet<PathBuf>,
        manifests: &clew_protocol::SourceManifests,
    ) -> Layout {
        let mut layout = Layout::default();
        // The folders a rule was read for.
        let mut read: HashSet<PathBuf> = HashSet::new();
        let has = |file: &Path| files.contains(file);
        let inside = |base: &Path, path: &str| {
            let full = normalize(&base.join(path));
            full.starts_with(root).then_some(full)
        };
        let mut workspaces: Vec<&Path> = files
            .iter()
            .filter(|f| {
                f.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| WORKSPACE_FILES.contains(&n))
            })
            .filter_map(|f| f.parent())
            .collect();
        workspaces.sort_by_key(|dir| std::cmp::Reverse(dir.components().count()));
        // The first of a crate's root files there is: Rattle's, else one in
        // the Rust dialect.
        let root_of = |folder: &Path, stem: &str| {
            [format!("src/{stem}.rt"), format!("src/{stem}.rs")]
                .into_iter()
                .map(|name| folder.join(name))
                .find(|file| has(file))
        };
        for (rel, said) in &manifests.rattle {
            let Some(folder) = root.join(rel).parent().map(normalize) else {
                continue;
            };
            if !folder.starts_with(root) {
                continue;
            }
            let workspace = workspaces
                .iter()
                .find(|dir| folder.starts_with(dir))
                .copied()
                .unwrap_or(root);
            let mut package = Package::default();
            for (name, named_root) in &said.libraries {
                let file = match named_root {
                    Some(path) => inside(&folder, path).filter(|file| has(file)),
                    None => root_of(&folder, "lib"),
                };
                if let Some(file) = file {
                    layout.roots.push(file.clone());
                    package.libraries.push((name.clone(), file));
                }
            }
            // Each other crate begins at the file its rule names, else at
            // the folder's `src/main.rt`.
            let program = root_of(&folder, "main");
            for (name, named_root) in &said.programs {
                let file = match named_root {
                    Some(path) => inside(&folder, path).filter(|file| has(file)),
                    None => program.clone(),
                };
                layout.roots.extend(file.clone());
                package.programs.push((name.clone(), file));
            }
            layout.roots.extend(program.clone());
            package.root = package
                .libraries
                .first()
                .map(|(_, file)| file.clone())
                .or(program)
                .or_else(|| package.programs.iter().find_map(|(_, file)| file.clone()));
            for label in &said.deps {
                // (`@other//…` is another repository's.)
                let (base, rest) = match label.strip_prefix("//") {
                    Some(rest) => (workspace, rest),
                    None if label.starts_with('@') => continue,
                    None => (folder.as_path(), label.as_str()),
                };
                // `//library/std` is the package's rule of its own name;
                // a word alone, a rule of this package.
                let (path, target) = match rest.split_once(':') {
                    Some((path, target)) => (path, target),
                    None if label.starts_with("//") => {
                        (rest, rest.rsplit('/').next().unwrap_or(rest))
                    }
                    None => ("", rest),
                };
                let Some(dir) = inside(base, path) else {
                    continue;
                };
                package
                    .deps
                    .push((dir, clew_core::rattle::crate_name(target)));
            }
            read.insert(folder.clone());
            layout.packages.insert(folder, package);
        }
        // A folder no rule was read for, told by its files: `src/lib.rt`
        // makes it the library of its name, `src/main.rt` a program. So
        // with one whose rules name no library (a project's own rule may
        // make one): its `src/lib.rt` is one all the same.
        let mut told: Vec<&PathBuf> = files
            .iter()
            .filter(|f| {
                matches!(
                    f.file_name().and_then(|n| n.to_str()),
                    Some("lib.rt" | "main.rt")
                ) && f
                    .parent()
                    .and_then(|dir| dir.file_name())
                    .is_some_and(|dir| dir == "src")
            })
            .collect();
        told.sort();
        for file in told {
            let Some(folder) = file.parent().and_then(|src| src.parent()) else {
                continue;
            };
            layout.roots.push(file.clone());
            let package = layout.packages.entry(folder.to_path_buf()).or_default();
            // (Unless its rules were read and name a library already.)
            let named_already = read.contains(folder) && !package.libraries.is_empty();
            let library = file.file_name().is_some_and(|n| n == "lib.rt") && !named_already;
            if library && let Some(name) = folder_crate(folder) {
                package.libraries.push((name, file.clone()));
                package.root = Some(file.clone());
            } else if package.root.is_none() {
                package.root = Some(file.clone());
            }
        }
        layout.roots.sort();
        layout.roots.dedup();
        for (folder, package) in &layout.packages {
            for (name, _) in &package.libraries {
                layout
                    .libraries
                    .entry(name.clone())
                    .or_default()
                    .push(folder.clone());
            }
        }
        layout
            .libraries
            .values_mut()
            .for_each(|folders| shallowest_first(folders));
        for (rel, said) in &manifests.antt {
            let Some(folder) = root.join(rel).parent().map(normalize) else {
                continue;
            };
            let Some(src) = inside(&folder, &said.src) else {
                continue;
            };
            let mounts = said
                .mounts
                .iter()
                .filter_map(|(name, path)| Some((name.clone(), inside(&folder, path)?)))
                .collect();
            layout
                .antt_named
                .entry(said.name.clone())
                .or_default()
                .push(folder.clone());
            layout.antt.insert(
                folder,
                Library {
                    name: said.name.clone(),
                    src,
                    mounts,
                },
            );
        }
        layout
            .antt_named
            .values_mut()
            .for_each(|folders| shallowest_first(folders));
        layout
    }

    /// The folder of the crates `file` is among, with what is known of it.
    fn package_of(&self, file: &Path) -> Option<(&Path, &Package)> {
        if self.packages.is_empty() {
            return None;
        }
        file.ancestors()
            .skip(1)
            .find_map(|dir| self.packages.get_key_value(dir))
            .map(|(dir, package)| (dir.as_path(), package))
    }

    /// Whether the folder `folder` has a crate called `name` that is no
    /// library: one a rule of its names, or — no rule read for it — the
    /// folder's own.
    fn has_crate(&self, folder: &Path, name: &str) -> bool {
        self.packages
            .get(folder)
            .is_some_and(|package| package.programs.iter().any(|(n, _)| n == name))
            || folder_crate(folder).is_some_and(|own| own == name)
    }

    /// The file the crate called `name` in the folder `folder` begins at:
    /// a library's root, else a program's.
    fn crate_root(&self, folder: &Path, name: &str) -> Option<&PathBuf> {
        let package = self.packages.get(folder)?;
        let library = package.libraries.iter().find(|(n, _)| n == name);
        library.map(|(_, file)| file).or_else(|| {
            let program = package.programs.iter().find(|(n, _)| n == name);
            program.and_then(|(_, file)| file.as_ref())
        })
    }

    /// The folder of the library `from` means by `name`: one of its own
    /// folder, else one its folder's rules are built with, else the
    /// project's shallowest of that name (the library every crate is built
    /// with is named by none of them).
    fn library_folder(&self, name: &str, from: &Path) -> Option<&Path> {
        let own = self.package_of(from);
        if let Some((folder, package)) = own {
            if package.libraries.iter().any(|(n, _)| n == name) {
                return Some(folder);
            }
            let built_with = package
                .deps
                .iter()
                .filter(|(_, target)| target == name)
                .find_map(|(dir, _)| self.packages.get_key_value(dir))
                .filter(|(_, dep)| dep.libraries.iter().any(|(n, _)| n == name));
            if let Some((dir, _)) = built_with {
                return Some(dir.as_path());
            }
        }
        self.libraries.get(name)?.first().map(PathBuf::as_path)
    }

    /// The root file of the library `from` means by `name`.
    pub(super) fn library(&self, name: &str, from: &Path) -> Option<&PathBuf> {
        let folder = self.library_folder(name, from)?;
        let package = self.packages.get(folder)?;
        package
            .libraries
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, file)| file)
    }

    /// The AnTT library `file` is of: the nearest folder above it that is
    /// one.
    fn antt_library_of(&self, file: &Path) -> Option<&Library> {
        if self.antt.is_empty() {
            return None;
        }
        file.ancestors().skip(1).find_map(|dir| self.antt.get(dir))
    }

    /// The folder the modules of the library at `folder` are in: what its
    /// project file says, or `src` for one that was not read.
    fn antt_src(&self, folder: &Path) -> PathBuf {
        match self.antt.get(folder) {
            Some(library) => library.src.clone(),
            None => folder.join("src"),
        }
    }
}

impl Resolver {
    /// The library a Rust or Rattle file means by `name`: for a file of a
    /// Rattle crate, the Rattle library of that name; else a Cargo
    /// package's.
    pub(super) fn rust_lib(&self, name: &str, from: &Path) -> Option<&PathBuf> {
        match self.of_rattle(from) {
            true => self.rattle.library(name, from),
            false => self.rust_libs.get(name),
        }
    }

    /// Whether `from` is of a Rattle crate: a Rattle file below one's
    /// folder is; a file in Rust's dialect is where no Cargo package is
    /// nearer above it — a repository builds its tools with Cargo beside
    /// its Rattle, and theirs are Cargo's crates (`use core::fmt` there is
    /// not Rattle's `core`).
    fn of_rattle(&self, from: &Path) -> bool {
        let Some((folder, _)) = self.rattle.package_of(from) else {
            return false;
        };
        from.extension().is_some_and(|e| e == "rt")
            || !from
                .ancestors()
                .skip(1)
                .take_while(|dir| dir.starts_with(folder))
                .any(|dir| self.has_file(&dir.join("Cargo.toml")))
    }

    /// The module file `segs` name under `base`, the longest beginning of
    /// them that is one (what follows names something in it): `a/b.antt`,
    /// or the folder's own module `a/b/Lib.antt`. With `whole`, `base`'s
    /// own module where no beginning is a file.
    fn antt_under(&self, base: &Path, segs: &[&str], whole: bool) -> Option<PathBuf> {
        for k in (1..=segs.len()).rev() {
            let (last, dirs) = segs[..k].split_last()?;
            let dir = dirs.iter().fold(base.to_path_buf(), |dir, s| dir.join(s));
            let flat = dir.join(format!("{last}.antt"));
            if self.has_file(&flat) {
                return Some(flat);
            }
            let nested = dir.join(last).join(FOLDER_MODULE);
            if self.has_file(&nested) {
                return Some(nested);
            }
        }
        let own = base.join(FOLDER_MODULE);
        (whole && self.has_file(&own)).then_some(own)
    }

    /// The folders the modules `file` holds may be in: its own for a
    /// folder's module (`Lib.antt`), else the folder of its name beside
    /// it — and then, for a Rattle crate's `specs/Lemmas.antt` and every
    /// module below it, the same way below the crate's `lemmas/`
    /// ([`Resolver::lemmas_kept`]).
    fn antt_children(&self, file: &Path) -> Vec<PathBuf> {
        let parent = file.parent().unwrap_or(&self.root);
        if file.file_name().is_some_and(|n| n == FOLDER_MODULE) {
            return vec![parent.to_path_buf()];
        }
        let beside = parent.join(file.file_stem().unwrap_or_default());
        let kept = self.lemmas_kept(&beside);
        std::iter::once(beside).chain(kept).collect()
    }

    /// Where a Rattle crate keeps the modules of `listed`, a folder at or
    /// below its `specs/Lemmas`: the same way below its `lemmas/`. The
    /// lemmas other crates may use are the modules below
    /// `specs/Lemmas.antt`, which lists them, and their files are in
    /// `lemmas/` (`specs/Lemmas/Folds.antt` says `pub mod Extremes`, the
    /// file is `lemmas/Folds/Extremes.antt`).
    fn lemmas_kept(&self, listed: &Path) -> Option<PathBuf> {
        listed.ancestors().find_map(|at| {
            let specs = at.parent()?;
            if at.file_name()? != LEMMAS || specs.file_name()? != SPECS {
                return None;
            }
            let lemmas = specs.parent()?.join("lemmas");
            let below = listed.strip_prefix(at).ok()?;
            self.dirs.contains(&lemmas).then(|| lemmas.join(below))
        })
    }

    /// The module file `segs` name among those `file` holds.
    fn antt_held(&self, file: &Path, segs: &[&str]) -> Option<PathBuf> {
        self.antt_children(file)
            .iter()
            .find_map(|dir| self.antt_under(dir, segs, false))
    }

    /// What `rest` names in the Rattle crate at `folder`, after
    /// `Rattle.<crate>`: a module of its `specs/` (`specs.Means`), a lemma
    /// (`specs.Lemmas.Sums`, in `lemmas/`), one of its `proofs/`
    /// (`crate.proofs.Events`), or a
    /// module made from its code (`contracts`, `types`, `crate.needs`),
    /// which is read as the file its code begins at — the crate `named`'s
    /// among the folder's several, else the folder's first.
    fn antt_in_crate(&self, folder: &Path, named: Option<&str>, rest: &[&str]) -> Option<PathBuf> {
        let code = || {
            named
                .and_then(|name| self.rattle.crate_root(folder, name))
                .cloned()
                .or_else(|| {
                    self.rattle
                        .packages
                        .get(folder)
                        .and_then(|p| p.root.clone())
                })
        };
        match rest {
            [first, rest @ ..] if *first == SPECS => {
                // The modules below `specs/Lemmas.antt` are in `lemmas/`.
                let lemma = match rest {
                    [lemmas, below @ ..] if *lemmas == LEMMAS && !below.is_empty() => {
                        self.antt_under(&folder.join("lemmas"), below, false)
                    }
                    _ => None,
                };
                lemma
                    .or_else(|| self.antt_under(&folder.join("specs"), rest, false))
                    .or_else(|| self.antt_under(&folder.join("specs"), &[], true))
                    .or_else(code)
            }
            ["crate", "proofs", rest @ ..] => self
                .antt_under(&folder.join("proofs"), rest, true)
                .or_else(code),
            _ => code(),
        }
    }

    /// Where the AnTT module path `path` leads from `from`, an AnTT file
    /// or a Rattle one.
    fn antt_path(&self, path: &str, from: &Path) -> Target {
        let segs: Vec<&str> = path.split('.').filter(|s| !s.is_empty()).collect();
        let Some((&head, rest)) = segs.split_first() else {
            return Target::Unresolved(path.to_string());
        };
        let found = |file: Option<PathBuf>| match file {
            Some(file) => Target::Internal(file),
            None => Target::Unresolved(path.to_string()),
        };
        // The library at `folder`: its modules — or, where the project
        // holds nothing of the folder they are kept in (one a build lays
        // out, a checkout beside this one), a library from elsewhere.
        let in_library = |folder: &Path| {
            let src = self.rattle.antt_src(folder);
            match self.dirs.contains(&src) {
                true => found(self.antt_under(&src, rest, true)),
                false => Target::External(head.to_string()),
            }
        };
        // The file's own library, or one that library gives a name to.
        if let Some(library) = self.rattle.antt_library_of(from) {
            if head == library.name {
                return found(self.antt_under(&library.src, rest, true));
            }
            if let Some((_, folder)) = library.mounts.iter().find(|(name, _)| name == head) {
                return in_library(folder);
            }
        }
        // A module the file itself holds (`mod File`, then `from File use …`).
        let antt = from.extension().is_some_and(|e| e == "antt");
        if antt && let Some(file) = self.antt_held(from, &segs) {
            return Target::Internal(file);
        }
        // A Rattle crate's: `Rattle.<crate>.…`, and from inside one its own
        // (`crate.proofs.Events`, `specs.Means`).
        let own = self.rattle.package_of(from).map(|(folder, _)| folder);
        match (head, rest, own) {
            ("Rattle", [name, rest @ ..], _) => {
                // A name that is no library's is a crate of the file's own
                // folder where it has one so called — a program's proofs
                // name it — and else a crate the project does not hold.
                let own = own.filter(|folder| self.rattle.has_crate(folder, name));
                let folder = self.rattle.library_folder(name, from).or(own);
                return match folder {
                    Some(folder) => found(self.antt_in_crate(folder, Some(name), rest)),
                    None => Target::External(format!("Rattle.{name}")),
                };
            }
            ("crate", _, Some(folder)) => {
                return found(self.antt_in_crate(folder, None, &segs));
            }
            (head, _, Some(folder)) if head == SPECS => {
                return found(self.antt_in_crate(folder, None, &segs));
            }
            _ => {}
        }
        // Another library of the project, by its name.
        if let Some(folder) = self.rattle.antt_named.get(head).and_then(|f| f.first()) {
            return in_library(folder);
        }
        // One word that is none of these is a name in scope (`from List
        // use map`, after `use std.List as List`): nothing of another file.
        match rest.is_empty() {
            true => Target::Internal(from.to_path_buf()),
            false => Target::External(head.to_string()),
        }
    }

    /// Where an AnTT file's import leads: the module a `from … use` or a
    /// `use` names, or the file a `mod B` says is a module of this one.
    pub(super) fn resolve_antt(&self, raw: &RawImport, from: &Path) -> Target {
        if raw.is_mod_decl {
            return match self.antt_held(from, &[raw.module.as_str()]) {
                Some(file) => Target::Internal(file),
                None => Target::Unresolved(raw.module.clone()),
            };
        }
        self.antt_path(&raw.module, from)
    }

    /// Where what a Rattle file takes from AnTT leads
    /// ([`clew_core::rattle::ANTT`]).
    pub(super) fn resolve_ghost(&self, raw: &RawImport, from: &Path) -> Target {
        let path = clew_core::rattle::ghost(&raw.module).unwrap_or(&raw.module);
        self.antt_path(path.strip_prefix('=').unwrap_or(path), from)
    }
}
