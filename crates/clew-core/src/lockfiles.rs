//! Lock files — what a project's package manager settled on — as a table
//! of packages: each one's version, where it is from, and what asks for
//! it, which is what such a file is opened to find out and the last thing
//! its text tells.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::Arc;

use crate::jsontree::{Id, Json, Kind, ROOT};
use crate::tables::{CellKind, Table};

/// The formats read here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Cargo,
    Npm,
    Yarn,
    Pnpm,
    Bun,
    Poetry,
    Uv,
    Pdm,
    Pipfile,
    Composer,
    Gemfile,
    GoSum,
    Swift,
    Pub,
    Nuget,
}

fn format(path: &Path) -> Option<Format> {
    Some(match path.file_name()?.to_str()? {
        "Cargo.lock" => Format::Cargo,
        "package-lock.json" | "npm-shrinkwrap.json" => Format::Npm,
        "yarn.lock" => Format::Yarn,
        "pnpm-lock.yaml" => Format::Pnpm,
        "bun.lock" => Format::Bun,
        "poetry.lock" => Format::Poetry,
        "uv.lock" => Format::Uv,
        "pdm.lock" => Format::Pdm,
        "Pipfile.lock" => Format::Pipfile,
        "composer.lock" => Format::Composer,
        "Gemfile.lock" | "gems.locked" => Format::Gemfile,
        "go.sum" => Format::GoSum,
        "Package.resolved" => Format::Swift,
        "pubspec.lock" => Format::Pub,
        "packages.lock.json" => Format::Nuget,
        _ => return None,
    })
}

/// Whether `path` names a lock file read here.
pub fn is_lock(path: &Path) -> bool {
    format(path).is_some()
}

/// A package a project is locked to.
#[derive(Debug, Clone, Default)]
struct Package {
    name: String,
    version: String,
    source: String,
    line: u32,
    /// The packages it asks for, by their place.
    needs: Vec<usize>,
}

/// What is read of a lock file.
#[derive(Debug, Default)]
struct Found {
    packages: Vec<Package>,
    /// What asks for packages and is none itself — the project — by name.
    roots: Vec<(String, Vec<usize>)>,
    /// Whether the format says what asks for what.
    tells: bool,
}

impl Found {
    fn add(&mut self, name: &str, version: &str, source: &str, line: usize) -> usize {
        self.packages.push(Package {
            name: name.to_string(),
            version: version.to_string(),
            source: from(source),
            line: line as u32,
            needs: Vec::new(),
        });
        self.packages.len() - 1
    }
}

/// A lock file's packages, and those locked to several versions.
#[derive(Debug, Clone)]
pub struct Lock {
    pub packages: Table,
    /// `None` where each has one version.
    pub repeated: Option<Table>,
}

/// `text`, the file `path`'s: `None` for one it finds no package in.
pub fn read(path: &Path, text: &Arc<String>) -> Option<Lock> {
    let format = format(path)?;
    let json = || Json::read(path, text.clone());
    let project = path
        .parent()
        .and_then(Path::file_name)
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut found = match format {
        Format::Cargo => cargo(&json()?),
        Format::Npm => npm(&json()?, &project),
        Format::Yarn => yarn(text),
        Format::Pnpm => pnpm(&json()?, &project),
        // JSON with commas at its ends, under a name of its own.
        Format::Bun => bun(&Json::read(Path::new("bun.json"), text.clone())?, &project),
        Format::Poetry => poetry(&json()?),
        Format::Uv => uv(&json()?),
        Format::Pdm => pdm(&json()?),
        Format::Pipfile => pipfile(&Json::read(Path::new("Pipfile.json"), text.clone())?),
        Format::Composer => composer(&Json::read(Path::new("composer.json"), text.clone())?),
        Format::Gemfile => gemfile(text, &project),
        Format::GoSum => go_sum(text),
        Format::Swift => swift(&Json::read(Path::new("Package.json"), text.clone())?),
        Format::Pub => pubspec(&Json::read(Path::new("pubspec.yaml"), text.clone())?),
        Format::Nuget => nuget(&json()?),
    };
    if found.packages.is_empty() {
        return None;
    }
    Some(tables(&mut found))
}

/// `found` as tables, by name and version.
fn tables(found: &mut Found) -> Lock {
    let mut users: Vec<BTreeSet<&str>> = vec![BTreeSet::new(); found.packages.len()];
    for package in &found.packages {
        for &need in &package.needs {
            users[need].insert(&package.name);
        }
    }
    for (root, needs) in &found.roots {
        for &need in needs {
            users[need].insert(root);
        }
    }
    let mut order: Vec<usize> = (0..found.packages.len()).collect();
    order.sort_by(|&a, &b| {
        let (a, b) = (&found.packages[a], &found.packages[b]);
        let name = |p: &Package| p.name.to_lowercase();
        (name(a), &a.name)
            .cmp(&(name(b), &b.name))
            .then_with(|| by_version(&a.version, &b.version))
    });
    let mut versions: HashMap<&str, BTreeSet<&str>> = HashMap::new();
    for package in &found.packages {
        let of = versions.entry(&package.name).or_default();
        of.insert(&package.version);
    }
    let sourced = found.packages.iter().any(|p| !p.source.is_empty());
    let mut columns = vec!["Package", "Version"];
    if found.tells {
        columns.push("Used By");
    }
    if sourced {
        columns.push("From");
    }
    let table = |name: &str, of: &mut dyn Iterator<Item = usize>| {
        let mut table = Table::of_columns(name, &columns);
        for at in of {
            let package = &found.packages[at];
            table.push(&package.name, CellKind::Text);
            table.push(&package.version, CellKind::Text);
            if found.tells {
                table.push_with(CellKind::Text, |out| {
                    for (n, user) in users[at].iter().enumerate() {
                        out.push_str(if n > 0 { ", " } else { "" });
                        out.push_str(user);
                    }
                });
            }
            if sourced {
                table.push(&package.source, CellKind::Text);
            }
            table.end_row();
            table.numbers.push(package.line + 1);
        }
        table
    };
    let packages = table("Packages", &mut order.iter().copied());
    let several = |&at: &usize| versions[found.packages[at].name.as_str()].len() > 1;
    let mut repeated = order.iter().copied().filter(several).peekable();
    let repeated = repeated
        .peek()
        .is_some()
        .then(|| table("Several Versions", &mut repeated));
    Lock { packages, repeated }
}

/// Which of two versions is the older, number by number: 9 before 10.
fn by_version(a: &str, b: &str) -> std::cmp::Ordering {
    fn parts(version: &str) -> impl Iterator<Item = (u64, &str)> {
        version
            .trim_start_matches('v')
            .split(['.', '-', '+'])
            .map(|part| (part.parse().unwrap_or(0), part))
    }
    parts(a).cmp(parts(b))
}

/// Where a package is from, as short as says it: the registry's name, the
/// repository, the folder.
fn from(source: &str) -> String {
    let said = source
        .trim_start_matches("registry+")
        .trim_start_matches("sparse+");
    if said.contains("crates.io-index") || said.contains("index.crates.io") {
        return "crates.io".into();
    }
    let git = said.starts_with("git+") || said.starts_with("git@") || said.contains(".git");
    let Some((_, rest)) = said.split_once("://") else {
        return said.to_string();
    };
    // `user@host`, which a key may be in.
    let rest = match rest.split_once('/') {
        Some((host, path)) => {
            let host = host.rsplit('@').next().unwrap_or(host);
            format!("{host}/{path}")
        }
        None => rest.rsplit('@').next().unwrap_or(rest).to_string(),
    };
    let is_repository = [
        "github.com/",
        "gitlab.com/",
        "bitbucket.org/",
        "codeberg.org/",
    ]
    .iter()
    .any(|host| rest.starts_with(host));
    if git || is_repository {
        let rest = rest.split(['?', '#']).next().unwrap_or(&rest);
        return rest.trim_end_matches('/').trim_end_matches(".git").into();
    }
    // A package's own file, or an index: whose it is.
    rest.split('/').next().unwrap_or(&rest).to_string()
}

// -- Rust --------------------------------------------------------------------

fn cargo(json: &Json) -> Found {
    let mut found = Found {
        tells: true,
        ..Found::default()
    };
    let Some(list) = json.get(ROOT, "package") else {
        return found;
    };
    let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
    let mut asks: Vec<(usize, String)> = Vec::new();
    for id in json.children(list) {
        let Some(name) = json.said_at(id, "name") else {
            continue;
        };
        let version = json.said_at(id, "version").unwrap_or_default();
        let source = json.said_at(id, "source").unwrap_or_default();
        let at = found.add(&name, &version, &source, json.line(id));
        by_name.entry(name.into_owned()).or_default().push(at);
        if let Some(needs) = json.get(id, "dependencies") {
            asks.extend(
                json.children(needs)
                    .map(|n| (at, json.said(n).into_owned())),
            );
        }
    }
    for (at, ask) in asks {
        // `name`, `name version` or `name version (source)`.
        let mut parts = ask.split(' ');
        let name = parts.next().unwrap_or_default();
        let version = parts.next();
        let need = by_name.get(name).and_then(|of| {
            of.iter()
                .copied()
                .find(|&n| version.is_none_or(|v| found.packages[n].version == v))
        });
        found.packages[at].needs.extend(need);
    }
    found
}

// -- JavaScript --------------------------------------------------------------

/// The names of what the records named `kinds` of `id` ask for.
fn asked<'j>(json: &'j Json, id: Id, kinds: &[&str]) -> Vec<(String, std::borrow::Cow<'j, str>)> {
    kinds
        .iter()
        .filter_map(|kind| json.get(id, kind))
        .filter(|&of| json.kind(of) == Kind::Record)
        .flat_map(|of| json.children(of))
        .filter_map(|need| Some((json.key(need)?.into_owned(), json.said(need))))
        .collect()
}

const JS_KINDS: [&str; 4] = [
    "dependencies",
    "devDependencies",
    "optionalDependencies",
    "peerDependencies",
];

fn npm(json: &Json, project: &str) -> Found {
    let mut found = Found {
        tells: true,
        ..Found::default()
    };
    let Some(list) = json.get(ROOT, "packages") else {
        // The first version of the format: packages in packages.
        if let Some(top) = json.get(ROOT, "dependencies") {
            let mut places = HashMap::new();
            npm_nested(json, top, "", &mut found, &mut places);
            let asks: Vec<(usize, String, String)> = places
                .iter()
                .flat_map(|(path, &(at, id))| {
                    asked(json, id, &["requires"])
                        .into_iter()
                        .map(move |(name, _)| (at, path.clone(), name))
                })
                .collect();
            for (at, path, name) in asks {
                let need = installed(&path, &name, |p| places.get(p).map(|place| place.0));
                found.packages[at].needs.extend(need);
            }
        }
        return found;
    };
    let mut places: HashMap<String, usize> = HashMap::new();
    let mut entries = Vec::new();
    for id in json.children(list) {
        let Some(path) = json.key(id).map(|key| key.into_owned()) else {
            continue;
        };
        let inside = path.rsplit_once("node_modules/").map(|(_, name)| name);
        match inside {
            // A link to one of the project's own.
            Some(_) if json.said_at(id, "link").is_some() => {}
            Some(inside) => {
                let name = json.said_at(id, "name").unwrap_or(inside.into());
                let version = json.said_at(id, "version").unwrap_or_default();
                let source = json.said_at(id, "resolved").unwrap_or_default();
                let at = found.add(&name, &version, &source, json.line(id));
                places.insert(path.clone(), at);
                entries.push((Some(at), path, id));
            }
            None => entries.push((None, path, id)),
        }
    }
    for (at, path, id) in entries {
        let needs: Vec<usize> = asked(json, id, &JS_KINDS)
            .iter()
            .filter_map(|(name, _)| installed(&path, name, |p| places.get(p).copied()))
            .collect();
        match at {
            Some(at) => found.packages[at].needs = needs,
            None => {
                let name = json.said_at(id, "name").map(|name| name.into_owned());
                let own = path.rsplit('/').next().filter(|name| !name.is_empty());
                let name = name.or(own.map(str::to_string));
                found.roots.push((name.unwrap_or(project.into()), needs));
            }
        }
    }
    found
}

fn npm_nested(
    json: &Json,
    list: Id,
    under: &str,
    found: &mut Found,
    places: &mut HashMap<String, (usize, Id)>,
) {
    // As deep as a tree of folders goes, and no deeper.
    if under.len() > 4096 {
        return;
    }
    for id in json.children(list) {
        let Some(name) = json.key(id) else { continue };
        let version = json.said_at(id, "version").unwrap_or_default();
        let source = json.said_at(id, "resolved").unwrap_or_default();
        let at = found.add(&name, &version, &source, json.line(id));
        let path = match under.is_empty() {
            true => format!("node_modules/{name}"),
            false => format!("{under}/node_modules/{name}"),
        };
        if let Some(inner) = json.get(id, "dependencies") {
            npm_nested(json, inner, &path, found, places);
        }
        places.insert(path, (at, id));
    }
}

/// Which `name` a package at `path` is given: the nearest, its own folder
/// first, as Node looks for it.
fn installed(path: &str, name: &str, at: impl Fn(&str) -> Option<usize>) -> Option<usize> {
    let mut path = path;
    loop {
        let place = match path.is_empty() {
            true => format!("node_modules/{name}"),
            false => format!("{path}/node_modules/{name}"),
        };
        if let Some(found) = at(&place) {
            return Some(found);
        }
        if path.is_empty() {
            return None;
        }
        // Out of a package, or — a workspace's — out of its folder.
        path = match path.rfind("/node_modules/") {
            Some(at) => &path[..at],
            None => "",
        };
    }
}

/// `@scope/name@range`, taken apart.
fn name_and_range(said: &str) -> (&str, &str) {
    match said.get(1..).and_then(|rest| rest.find('@')) {
        Some(at) => (&said[..at + 1], &said[at + 2..]),
        None => (said, ""),
    }
}

/// Both of Yarn's formats: its own, and the YAML that came after it.
fn yarn(text: &str) -> Found {
    let mut found = Found {
        tells: true,
        ..Found::default()
    };
    let bare = |said: &str| said.trim().trim_matches('"').to_string();
    // Each `name@range` asked for, and the package it was settled to.
    let mut settled: HashMap<String, usize> = HashMap::new();
    let mut asks: Vec<(usize, String, String)> = Vec::new();
    let mut now: Option<usize> = None;
    let mut asking = false;
    let mut own: Vec<usize> = Vec::new();
    for (number, line) in text.lines().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let depth = line.len() - line.trim_start().len();
        let said = line.trim();
        if depth == 0 {
            let Some(head) = said.strip_suffix(':') else {
                now = None;
                continue;
            };
            if head == "__metadata" {
                now = None;
                continue;
            }
            let ranges: Vec<String> = head
                .split(", ")
                .flat_map(|part| part.trim_matches('"').split(", "))
                .map(bare)
                .collect();
            let name = ranges
                .first()
                .map_or("", |range| name_and_range(range).0)
                .to_string();
            let at = found.add(&name, "", "", number);
            for range in ranges {
                settled.insert(range.replace("@npm:", "@"), at);
            }
            now = Some(at);
            asking = false;
            continue;
        }
        let Some(at) = now else { continue };
        if depth == 2 {
            asking = matches!(said, "dependencies:" | "optionalDependencies:");
            let field = said
                .split_once(": ")
                .or_else(|| said.split_once(' '))
                .map(|(name, value)| (name, bare(value)));
            match field {
                Some(("version", version)) => found.packages[at].version = version,
                Some(("resolved", source)) => found.packages[at].source = from(&source),
                Some(("resolution", source)) => {
                    let (_, range) = name_and_range(&source);
                    match range.split_once(':') {
                        Some(("npm", _)) => found.packages[at].source = "npm".into(),
                        // The project's own: no package it is locked to.
                        Some(("workspace", _)) => own.push(at),
                        _ => found.packages[at].source = from(range),
                    }
                }
                _ => {}
            }
        } else if asking && depth >= 4 {
            let need = said
                .split_once(": ")
                .or_else(|| said.rsplit_once(' '))
                .map(|(name, range)| (bare(name), bare(range).replace("npm:", "")));
            if let Some((name, range)) = need {
                asks.push((at, name, range));
            }
        }
    }
    for (at, name, range) in asks {
        let need = settled.get(&format!("{name}@{range}")).copied();
        found.packages[at].needs.extend(need);
    }
    without(&mut found, &own);
    found
}

/// Take `own` — the project's own packages, which it is not locked to — out
/// of what is found: they only ask.
fn without(found: &mut Found, own: &[usize]) {
    if own.is_empty() {
        return;
    }
    let mut place = vec![None; found.packages.len()];
    let mut kept = Vec::new();
    let all = std::mem::take(&mut found.packages);
    let mut roots = Vec::new();
    for (at, package) in all.into_iter().enumerate() {
        match own.contains(&at) {
            true => roots.push((package.name, package.needs)),
            false => {
                place[at] = Some(kept.len());
                kept.push(package);
            }
        }
    }
    let moved = |needs: Vec<usize>| needs.into_iter().filter_map(|n| place[n]).collect();
    for package in &mut kept {
        package.needs = moved(std::mem::take(&mut package.needs));
    }
    found.packages = kept;
    let roots = roots.into_iter().map(|(name, needs)| (name, moved(needs)));
    found.roots.extend(roots);
}

fn pnpm(json: &Json, project: &str) -> Found {
    let mut found = Found {
        tells: true,
        ..Found::default()
    };
    /// `/name@1.0.0(peer@2)`, `/name/1.0.0_peer@2`: its name and version.
    fn key_of(key: &str) -> Option<(&str, &str)> {
        let key = key.trim_start_matches('/');
        let key = key.split('(').next()?;
        // The name's own folders, then the version as one more.
        let scope = match key.starts_with('@') {
            true => key.find('/')? + 1,
            false => 0,
        };
        let name = scope + key[scope..].find(['/', '@'])?;
        Some((&key[..name], key[name + 1..].split('_').next()?))
    }
    let mut by: HashMap<(String, String), usize> = HashMap::new();
    let Some(list) = json.get(ROOT, "packages") else {
        return found;
    };
    for id in json.children(list) {
        let Some(key) = json.key(id) else { continue };
        let Some((name, version)) = key_of(&key) else {
            continue;
        };
        let place = (name.to_string(), version.to_string());
        if let std::collections::hash_map::Entry::Vacant(free) = by.entry(place) {
            free.insert(found.packages.len());
            found.add(name, version, "", json.line(id));
        }
    }
    let need = |name: &str, said: &str| {
        // Another package under this name: `npm:other@1`, `/other@1`.
        let said = said.split('(').next().unwrap_or(said);
        let said = said.split('_').next().unwrap_or(said);
        by.get(&(name.to_string(), said.to_string()))
            .or_else(|| {
                let (name, version) = key_of(said)?;
                by.get(&(name.to_string(), version.to_string()))
            })
            .copied()
    };
    let asking = json.get(ROOT, "snapshots").unwrap_or(list);
    for id in json.children(asking) {
        let Some(key) = json.key(id) else { continue };
        let Some(at) = key_of(&key).and_then(|(name, version)| need(name, version)) else {
            continue;
        };
        let needs = asked(json, id, &["dependencies", "optionalDependencies"]);
        let needs = needs.iter().filter_map(|(name, said)| need(name, said));
        found.packages[at].needs.extend(needs);
    }
    let mut root = |name: &str, id: Id| {
        let needs = JS_KINDS
            .iter()
            .filter_map(|kind| json.get(id, kind))
            .flat_map(|of| json.children(of))
            .filter_map(|of| {
                let name = json.key(of)?;
                let version = match json.kind(of).holds() {
                    true => json.said_at(of, "version")?,
                    false => json.said(of),
                };
                need(&name, &version)
            })
            .collect();
        found.roots.push((name.to_string(), needs));
    };
    match json.get(ROOT, "importers") {
        Some(all) => {
            for id in json.children(all) {
                let name = json.key(id).unwrap_or_default();
                root(if name == "." { project } else { &name }, id);
            }
        }
        None => root(project, ROOT),
    }
    found
}

fn bun(json: &Json, project: &str) -> Found {
    let mut found = Found {
        tells: true,
        ..Found::default()
    };
    let mut places: HashMap<String, usize> = HashMap::new();
    let mut asks: Vec<(usize, String, Id)> = Vec::new();
    let Some(list) = json.get(ROOT, "packages") else {
        return found;
    };
    for id in json.children(list) {
        // `"name": ["name@1.0.0", registry, { dependencies }, "sha512-…"]`
        let (Some(key), Some(first)) = (json.key(id), json.children(id).next()) else {
            continue;
        };
        let said = json.said(first);
        let (name, version) = name_and_range(&said);
        if version.starts_with("workspace:") {
            continue;
        }
        let source = match version.contains(':') {
            true => version,
            false => "npm",
        };
        let at = found.add(name, version, source, json.line(id));
        places.insert(key.to_string(), at);
        let held = json.children(id).find(|&c| json.kind(c) == Kind::Record);
        asks.extend(held.map(|held| (at, key.into_owned(), held)));
    }
    // `a/b` is the `b` that `a` is given; else the one all are.
    let need = |path: &str, name: &str| {
        let mut path = path;
        loop {
            if let Some(&at) = places.get(&format!("{path}/{name}")) {
                return Some(at);
            }
            match path.rfind('/') {
                Some(at) => path = &path[..at],
                None => return places.get(name).copied(),
            }
        }
    };
    for (at, key, held) in asks {
        let needs = asked(json, held, &["dependencies", "optionalDependencies"]);
        let needs = needs.iter().filter_map(|(name, _)| need(&key, name));
        found.packages[at].needs.extend(needs);
    }
    if let Some(all) = json.get(ROOT, "workspaces") {
        for id in json.children(all) {
            let name = json.said_at(id, "name").unwrap_or(project.into());
            let needs = asked(json, id, &JS_KINDS);
            let needs = needs
                .iter()
                .filter_map(|(dep, _)| need(&name, dep))
                .collect();
            found.roots.push((name.into_owned(), needs));
        }
    }
    found
}

// -- Python ------------------------------------------------------------------

/// A Python package's name as tools compare it.
fn normal(name: &str) -> String {
    name.to_lowercase().replace(['_', '.'], "-")
}

/// A file of `[[package]]` tables, with `needs` reading what each asks for:
/// names, and versions where it says them.
fn python(
    json: &Json,
    source: impl Fn(Id) -> String,
    needs: impl Fn(Id) -> Vec<(String, Option<String>)>,
) -> Found {
    let mut found = Found {
        tells: true,
        ..Found::default()
    };
    let Some(list) = json.get(ROOT, "package") else {
        return found;
    };
    let mut by: HashMap<String, Vec<usize>> = HashMap::new();
    let mut asks = Vec::new();
    for id in json.children(list) {
        let Some(name) = json.said_at(id, "name") else {
            continue;
        };
        let version = json.said_at(id, "version").unwrap_or_default();
        let at = found.add(&name, &version, &source(id), json.line(id));
        by.entry(normal(&name)).or_default().push(at);
        asks.extend(needs(id).into_iter().map(|need| (at, need)));
    }
    for (at, (name, version)) in asks {
        let of = by.get(&normal(&name)).map_or(&[][..], |of| of);
        let needs = of.iter().copied().filter(|&n| {
            let is = &found.packages[n].version;
            version.as_ref().is_none_or(|version| version == is)
        });
        let needs: Vec<usize> = needs.collect();
        found.packages[at].needs.extend(needs);
    }
    found
}

fn poetry(json: &Json) -> Found {
    python(
        json,
        |id| {
            let source = json.get(id, "source");
            let url = source.and_then(|source| json.said_at(source, "url"));
            url.map(|url| url.into_owned()).unwrap_or_default()
        },
        |id| {
            let needs = asked(json, id, &["dependencies"]);
            needs.into_iter().map(|(name, _)| (name, None)).collect()
        },
    )
}

fn uv(json: &Json) -> Found {
    python(
        json,
        |id| {
            let source = json.get(id, "source");
            let said = source.and_then(|source| json.children(source).next());
            said.map(|said| json.said(said).into_owned())
                .unwrap_or_default()
        },
        |id| {
            let mut lists: Vec<Id> = json.get(id, "dependencies").into_iter().collect();
            for groups in ["dev-dependencies", "optional-dependencies"] {
                lists.extend(
                    json.get(id, groups)
                        .into_iter()
                        .flat_map(|g| json.children(g)),
                );
            }
            lists
                .into_iter()
                .flat_map(|list| json.children(list))
                .filter_map(|need| {
                    let version = json.said_at(need, "version");
                    Some((
                        json.said_at(need, "name")?.into_owned(),
                        version.map(|version| version.into_owned()),
                    ))
                })
                .collect()
        },
    )
}

fn pdm(json: &Json) -> Found {
    python(
        json,
        |id| {
            let said = json.said_at(id, "git").or(json.said_at(id, "path"));
            said.map(|said| said.into_owned()).unwrap_or_default()
        },
        |id| {
            let list = json.get(id, "dependencies");
            list.into_iter()
                .flat_map(|list| json.children(list))
                .map(|need| {
                    // `name[extra]>=1.0; marker`
                    let said = json.said(need);
                    let end = said
                        .find(|c: char| !(c.is_alphanumeric() || "-_.".contains(c)))
                        .unwrap_or(said.len());
                    (said[..end].to_string(), None)
                })
                .collect()
        },
    )
}

fn pipfile(json: &Json) -> Found {
    let mut found = Found::default();
    for group in ["default", "develop"] {
        let Some(list) = json.get(ROOT, group) else {
            continue;
        };
        for id in json.children(list) {
            let Some(name) = json.key(id) else { continue };
            let version = json.said_at(id, "version").unwrap_or_default();
            let source = json.said_at(id, "git").or(json.said_at(id, "index"));
            found.add(
                &name,
                version.trim_start_matches("=="),
                &source.unwrap_or_default(),
                json.line(id),
            );
        }
    }
    found
}

// -- the rest ----------------------------------------------------------------

fn composer(json: &Json) -> Found {
    let mut found = Found {
        tells: true,
        ..Found::default()
    };
    let mut by: HashMap<String, usize> = HashMap::new();
    let mut asks = Vec::new();
    for group in ["packages", "packages-dev"] {
        let Some(list) = json.get(ROOT, group) else {
            continue;
        };
        for id in json.children(list) {
            let Some(name) = json.said_at(id, "name") else {
                continue;
            };
            let version = json.said_at(id, "version").unwrap_or_default();
            let source = json.get(id, "source").or(json.get(id, "dist"));
            let source = source.and_then(|source| json.said_at(source, "url"));
            let at = found.add(&name, &version, &source.unwrap_or_default(), json.line(id));
            by.insert(name.into_owned(), at);
            let needs = asked(json, id, &["require"]);
            asks.extend(needs.into_iter().map(|(need, _)| (at, need)));
        }
    }
    for (at, need) in asks {
        found.packages[at].needs.extend(by.get(&need));
    }
    found
}

fn gemfile(text: &str, project: &str) -> Found {
    let mut found = Found {
        tells: true,
        ..Found::default()
    };
    let mut by: HashMap<String, usize> = HashMap::new();
    let mut asks: Vec<(usize, &str)> = Vec::new();
    let mut top: Vec<&str> = Vec::new();
    let (mut section, mut remote) = ("", "");
    for (number, line) in text.lines().enumerate() {
        let said = line.trim();
        let depth = line.len() - line.trim_start().len();
        if said.is_empty() {
            continue;
        }
        let name = said.split([' ', '!']).next().unwrap_or(said);
        match depth {
            0 => {
                section = said;
                remote = "";
            }
            2 if section == "DEPENDENCIES" => top.push(name),
            2 => remote = said.strip_prefix("remote: ").unwrap_or(remote),
            4 => {
                let version = said.split_once('(').map_or("", |(_, version)| version);
                let at = found.add(name, version.trim_end_matches(')'), remote, number);
                by.entry(name.to_string()).or_insert(at);
            }
            _ => {
                if let Some(at) = found.packages.len().checked_sub(1) {
                    asks.push((at, name));
                }
            }
        }
    }
    for (at, need) in asks {
        found.packages[at].needs.extend(by.get(need));
    }
    let needs = top.iter().filter_map(|name| by.get(*name).copied());
    found.roots.push((project.to_string(), needs.collect()));
    found
}

fn go_sum(text: &str) -> Found {
    let mut found = Found::default();
    let lines = || {
        text.lines().enumerate().filter_map(|(number, line)| {
            let mut parts = line.split_whitespace();
            Some((number, parts.next()?, parts.next()?))
        })
    };
    // Two lines a module, one of its `go.mod` alone: a module of only the
    // second was looked at, and is not in the program.
    for (number, name, version) in lines().filter(|line| !line.2.ends_with("/go.mod")) {
        found.add(name, version, "", number);
    }
    found
}

fn swift(json: &Json) -> Found {
    let mut found = Found::default();
    let holder = json.get(ROOT, "object").unwrap_or(ROOT);
    let Some(pins) = json.get(holder, "pins") else {
        return found;
    };
    for id in json.children(pins) {
        let name = json.said_at(id, "identity").or(json.said_at(id, "package"));
        let source = json
            .said_at(id, "location")
            .or(json.said_at(id, "repositoryURL"));
        let state = json.get(id, "state");
        let version = state.and_then(|state| {
            json.said_at(state, "version")
                .or(json.said_at(state, "branch"))
                .or(json.said_at(state, "revision"))
        });
        found.add(
            &name.unwrap_or_default(),
            &version.unwrap_or_default(),
            &source.unwrap_or_default(),
            json.line(id),
        );
    }
    found
}

fn pubspec(json: &Json) -> Found {
    let mut found = Found::default();
    let Some(list) = json.get(ROOT, "packages") else {
        return found;
    };
    for id in json.children(list) {
        let Some(name) = json.key(id) else { continue };
        let url = json
            .get(id, "description")
            .and_then(|of| json.said_at(of, "url"));
        let source = url.or(json.said_at(id, "source")).unwrap_or_default();
        let version = json.said_at(id, "version").unwrap_or_default();
        found.add(&name, &version, &source, json.line(id));
    }
    found
}

fn nuget(json: &Json) -> Found {
    let mut found = Found {
        tells: true,
        ..Found::default()
    };
    let Some(all) = json.get(ROOT, "dependencies") else {
        return found;
    };
    let mut by: HashMap<(String, String), usize> = HashMap::new();
    let mut asks = Vec::new();
    for framework in json.children(all) {
        let mut here: HashMap<String, usize> = HashMap::new();
        let mut wants = Vec::new();
        for id in json.children(framework) {
            let Some(name) = json.key(id) else { continue };
            let version = json.said_at(id, "resolved").unwrap_or_default();
            let line = json.line(id);
            let at = *by
                .entry((name.to_string(), version.to_string()))
                .or_insert_with(|| found.add(&name, &version, "", line));
            here.insert(name.to_lowercase(), at);
            let needs = asked(json, id, &["dependencies"]);
            wants.extend(needs.into_iter().map(|(need, _)| (at, need)));
        }
        for (at, need) in wants {
            asks.extend(here.get(&need.to_lowercase()).map(|&need| (at, need)));
        }
    }
    for (at, need) in asks {
        found.packages[at].needs.push(need);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lock(name: &str, text: &str) -> Lock {
        read(&Path::new("/shop").join(name), &Arc::new(text.to_string())).expect(name)
    }

    fn rows(table: &Table) -> Vec<String> {
        (0..table.row_count())
            .map(|row| {
                let cells = (0..table.column_count()).map(|column| table.cell(row, column).text);
                let cells: Vec<&str> = cells.collect();
                format!("{} {}", table.numbers[row], cells.join(" | "))
            })
            .collect()
    }

    #[test]
    fn cargo_says_what_uses_what_and_what_is_there_twice() {
        let lock = lock(
            "Cargo.lock",
            "\
version = 4

[[package]]
name = \"app\"
version = \"0.1.0\"
dependencies = [
 \"rand 0.9.1\",
 \"serde\",
]

[[package]]
name = \"rand\"
version = \"0.10.0\"
source = \"registry+https://github.com/rust-lang/crates.io-index\"

[[package]]
name = \"rand\"
version = \"0.9.1\"
source = \"git+https://github.com/rust-random/rand?rev=a#b\"

[[package]]
name = \"serde\"
version = \"1.0.0\"
source = \"registry+https://github.com/rust-lang/crates.io-index\"
dependencies = [
 \"rand 0.10.0\",
]
",
        );
        assert_eq!(
            rows(&lock.packages),
            [
                "3 app | 0.1.0 |  | ",
                "16 rand | 0.9.1 | app | github.com/rust-random/rand",
                "11 rand | 0.10.0 | serde | crates.io",
                "21 serde | 1.0.0 | app | crates.io",
            ]
        );
        assert_eq!(lock.repeated.unwrap().row_count(), 2);
    }

    #[test]
    fn npm_looks_for_a_package_where_node_does() {
        let new = r#"{
  "name": "shop", "lockfileVersion": 3,
  "packages": {
    "": {"name": "shop", "dependencies": {"a": "^1", "b": "^2"}},
    "node_modules/a": {"version": "1.0.0", "resolved": "https://registry.npmjs.org/a/-/a-1.0.0.tgz", "dependencies": {"b": "^1"}},
    "node_modules/a/node_modules/b": {"version": "1.5.0", "resolved": "https://registry.npmjs.org/b/-/b-1.5.0.tgz"},
    "node_modules/b": {"version": "2.0.0", "resolved": "https://registry.npmjs.org/b/-/b-2.0.0.tgz"},
    "node_modules/ui": {"resolved": "packages/ui", "link": true},
    "packages/ui": {"version": "0.0.1", "dependencies": {"a": "*"}}
  }
}"#;
        let lock = lock("package-lock.json", new);
        assert_eq!(
            rows(&lock.packages),
            [
                "5 a | 1.0.0 | shop, ui | registry.npmjs.org",
                "6 b | 1.5.0 | a | registry.npmjs.org",
                "7 b | 2.0.0 | shop | registry.npmjs.org",
            ]
        );
        assert_eq!(lock.repeated.unwrap().row_count(), 2);
        let old = r#"{"dependencies": {
  "a": {"version": "1.0.0", "requires": {"b": "^1"}, "dependencies": {"b": {"version": "1.5.0"}}},
  "b": {"version": "2.0.0"}}}"#;
        let lock = self::lock("package-lock.json", old);
        assert_eq!(
            rows(&lock.packages),
            ["2 a | 1.0.0 | ", "2 b | 1.5.0 | a", "3 b | 2.0.0 | "]
        );
    }

    #[test]
    fn both_of_yarns_formats_are_read() {
        let old = "\
# yarn lockfile v1


\"@x/a@^1.0.0\", \"@x/a@^1.1.0\":
  version \"1.2.0\"
  resolved \"https://registry.yarnpkg.com/@x/a/-/a-1.2.0.tgz#abc\"
  dependencies:
    b \"^2.0.0\"

b@^2.0.0:
  version \"2.0.1\"
  resolved \"https://registry.yarnpkg.com/b/-/b-2.0.1.tgz#abc\"
";
        assert_eq!(
            rows(&lock("yarn.lock", old).packages),
            [
                "4 @x/a | 1.2.0 |  | registry.yarnpkg.com",
                "10 b | 2.0.1 | @x/a | registry.yarnpkg.com",
            ]
        );
        let new = "\
__metadata:
  version: 8

\"@x/a@npm:^1.0.0, @x/a@npm:^1.1.0\":
  version: 1.2.0
  resolution: \"@x/a@npm:1.2.0\"
  dependencies:
    b: \"npm:^2.0.0\"
  languageName: node

\"b@npm:^2.0.0\":
  version: 2.0.1
  resolution: \"b@npm:2.0.1\"

\"shop@workspace:.\":
  version: 0.0.0-use.local
  resolution: \"shop@workspace:.\"
  dependencies:
    \"@x/a\": \"npm:^1.1.0\"
";
        assert_eq!(
            rows(&lock("yarn.lock", new).packages),
            ["4 @x/a | 1.2.0 | shop | npm", "11 b | 2.0.1 | @x/a | npm"]
        );
    }

    #[test]
    fn pnpm_is_read_in_each_of_its_versions() {
        let nine = "\
lockfileVersion: '9.0'
importers:
  .:
    dependencies:
      a:
        specifier: ^1.0.0
        version: 1.0.0(b@2.0.0)
  web:
    devDependencies:
      b:
        specifier: ^2.0.0
        version: 2.0.0
packages:
  a@1.0.0:
    resolution: {integrity: sha512-x}
  b@2.0.0:
    resolution: {integrity: sha512-y}
snapshots:
  a@1.0.0(b@2.0.0):
    dependencies:
      b: 2.0.0
  b@2.0.0: {}
";
        assert_eq!(
            rows(&lock("pnpm-lock.yaml", nine).packages),
            ["14 a | 1.0.0 | shop", "16 b | 2.0.0 | a, web"]
        );
        let five = "\
lockfileVersion: 5.4
dependencies:
  '@x/a': 1.0.0_b@2.0.0
packages:
  /@x/a/1.0.0_b@2.0.0:
    dependencies:
      b: 2.0.0
  /b/2.0.0:
    dev: false
";
        assert_eq!(
            rows(&lock("pnpm-lock.yaml", five).packages),
            ["5 @x/a | 1.0.0 | shop", "8 b | 2.0.0 | @x/a"]
        );
    }

    #[test]
    fn bun_gives_a_package_its_own_where_it_has_one() {
        let text = r#"{
  "lockfileVersion": 1,
  "workspaces": {"": {"name": "shop", "dependencies": {"a": "^1", "b": "^2"}}},
  "packages": {
    "a": ["a@1.0.0", "", {"dependencies": {"b": "^1"}}, "sha512-x"],
    "b": ["b@2.0.0", "", {}, "sha512-y"],
    "a/b": ["b@1.0.0", "", {}, "sha512-z"],
  },
}"#;
        assert_eq!(
            rows(&lock("bun.lock", text).packages),
            [
                "5 a | 1.0.0 | shop | npm",
                "7 b | 1.0.0 | a | npm",
                "6 b | 2.0.0 | shop | npm",
            ]
        );
    }

    #[test]
    fn pythons_lock_files_are_read() {
        let poetry = "\
[[package]]
name = \"Flask\"
version = \"3.0.0\"

[package.dependencies]
click = \">=8\"
typing_extensions = {version = \"*\", python = \"<3.10\"}

[[package]]
name = \"click\"
version = \"8.1.0\"

[[package]]
name = \"typing-extensions\"
version = \"4.0.0\"
";
        assert_eq!(
            rows(&lock("poetry.lock", poetry).packages),
            [
                "9 click | 8.1.0 | Flask",
                "1 Flask | 3.0.0 | ",
                "13 typing-extensions | 4.0.0 | Flask",
            ]
        );
        let uv = "\
version = 1

[[package]]
name = \"shop\"
version = \"0.1.0\"
source = { editable = \".\" }
dependencies = [
    { name = \"numpy\", version = \"2.0.0\", marker = \"x\" },
]

[[package]]
name = \"numpy\"
version = \"1.26.0\"
source = { registry = \"https://pypi.org/simple\" }

[[package]]
name = \"numpy\"
version = \"2.0.0\"
source = { registry = \"https://pypi.org/simple\" }
";
        assert_eq!(
            rows(&lock("uv.lock", uv).packages),
            [
                "11 numpy | 1.26.0 |  | pypi.org",
                "16 numpy | 2.0.0 | shop | pypi.org",
                "3 shop | 0.1.0 |  | .",
            ]
        );
        let pipfile = r#"{"_meta": {}, "default": {"flask": {"index": "pypi", "version": "==3.0.0"}}, "develop": {}}"#;
        assert_eq!(
            rows(&lock("Pipfile.lock", pipfile).packages),
            ["1 flask | 3.0.0 | pypi"]
        );
    }

    #[test]
    fn the_others_are_read() {
        let gems = "\
GEM
  remote: https://rubygems.org/
  specs:
    actionpack (7.1.0)
      rack (>= 2.2)
    rack (3.0.0)

PLATFORMS
  ruby

DEPENDENCIES
  actionpack (~> 7.1)
";
        assert_eq!(
            rows(&lock("Gemfile.lock", gems).packages),
            [
                "4 actionpack | 7.1.0 | shop | rubygems.org",
                "6 rack | 3.0.0 | actionpack | rubygems.org",
            ]
        );
        let go = "\
golang.org/x/net v0.1.0 h1:x=
golang.org/x/net v0.1.0/go.mod h1:y=
golang.org/x/sys v0.2.0/go.mod h1:z=
";
        assert_eq!(
            rows(&lock("go.sum", go).packages),
            ["1 golang.org/x/net | v0.1.0"]
        );
        let swift = r#"{"pins": [{"identity": "nio", "location": "https://github.com/apple/swift-nio.git", "state": {"revision": "abc", "version": "2.0.0"}}], "version": 2}"#;
        assert_eq!(
            rows(&lock("Package.resolved", swift).packages),
            ["1 nio | 2.0.0 | github.com/apple/swift-nio"]
        );
        let composer = r#"{"packages": [{"name": "a/a", "version": "1.0", "require": {"php": ">=8", "b/b": "^2"}}], "packages-dev": [{"name": "b/b", "version": "2.0"}]}"#;
        assert_eq!(
            rows(&lock("composer.lock", composer).packages),
            ["1 a/a | 1.0 | ", "1 b/b | 2.0 | a/a"]
        );
        assert!(read(Path::new("Cargo.lock"), &Arc::new("version = 4\n".into())).is_none());
        assert!(!is_lock(Path::new("flake.lock")));
    }
}
