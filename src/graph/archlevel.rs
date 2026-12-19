//! The architecture page's levels: the project as a whole — what it is
//! made of inside its boundary, who uses it above, what it is built on
//! below — and, a click in, each of its parts drawn the same way: a group
//! the overview named, a component, a component's own parts, down to its
//! files.
//!
//! A level is read off an architecture, its [`Frame`]: the project's for
//! the system and its groups; for a component, one read from its files
//! alone ([`read_inside`]). What crosses its boundary — who uses it, what
//! it uses — is read off the frame it sits in: the imports and calls
//! between its files and theirs.

use std::collections::{HashMap, HashSet};

use crate::architecture::{self, Architecture, Kind, Link, Role};

/// What the project's architecture is read from, kept for the levels read
/// later: each a component's files alone.
#[derive(Debug, Default, Clone)]
pub struct Facts {
    /// Every file of the project, relative to its root.
    pub files: Vec<String>,
    /// Each import of one project file by another, (importer, imported).
    pub imports: Vec<(String, String)>,
    /// Each library a file imports, (importer, library).
    pub externals: Vec<(String, String)>,
    /// The AI's summary of a folder, by its path.
    pub summaries: HashMap<String, String>,
    /// The files with a program's entry point.
    pub mains: HashSet<String>,
    /// Each call between two files, (caller's file, callee's, callee as
    /// named).
    pub calls: Vec<(String, String, String)>,
    /// What each file of the project's documents is to who reads them
    /// ([`architecture::Text`]).
    pub texts: HashMap<String, architecture::Text>,
}

/// An architecture a level is drawn from: its components, the role of
/// each, and which holds each of its files.
#[derive(Debug, Clone, Default)]
pub struct Frame {
    pub arch: Architecture,
    pub roles: Vec<Role>,
    pub held: HashMap<String, usize>,
}

impl Frame {
    pub fn new(arch: Architecture, files: &[&str]) -> Frame {
        let roles = architecture::roles(&arch);
        let held = architecture::holders(&arch, files)
            .into_iter()
            .zip(files)
            .filter_map(|(h, f)| h.map(|h| (f.to_string(), h)))
            .collect();
        Frame { arch, roles, held }
    }

    /// The files component `c` holds, in order.
    pub fn files_of(&self, c: usize) -> Vec<&str> {
        let mut files: Vec<&str> = self
            .held
            .iter()
            .filter(|(_, h)| **h == c)
            .map(|(f, _)| f.as_str())
            .collect();
        files.sort_unstable();
        files
    }

    /// Whether component `c` is made of parts a level of its own can show:
    /// two source files or more.
    pub fn divisible(&self, c: usize) -> bool {
        let Some(comp) = self.arch.components.get(c) else {
            return false;
        };
        !architecture::is_other(comp)
            && self
                .held
                .iter()
                .filter(|(f, h)| **h == c && architecture::is_source(f))
                .take(MIN_FILES)
                .count()
                >= MIN_FILES
    }
}

/// The least source files a component has for a level of its own.
const MIN_FILES: usize = 2;
/// The most files a level of a component's files draws, the rest as one.
pub const MOST_FILES: usize = 14;
/// The most of those using it, or used, a level draws on either side of
/// its boundary; the rest are said as one.
pub const MOST_NEIGHBOURS: usize = 6;
/// The most libraries a level draws.
pub const MOST_LIBRARIES: usize = 5;
/// The most names an edge keeps of what it calls.
const EDGE_CALLS: usize = 8;

/// One step into the architecture, from the level before.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Step {
    /// One of the overview's groups, by its name.
    Group(String),
    /// A component of the level before's frame, by its name and folder.
    Part { name: String, rel: String },
}

/// Where a node is drawn: above the boundary (who uses what is inside),
/// inside it, or below it (what it uses).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Band {
    Above,
    Inside,
    Below,
}

/// What a node is.
#[derive(Debug, Clone, PartialEq)]
pub enum What {
    /// A component.
    Part,
    /// Components the overview grouped: their names.
    Group(Vec<String>),
    /// Whoever uses the project from outside it: the people who run its
    /// program (`program`), or the code of those who use its library.
    Outside { program: bool },
    /// A library it is built on.
    Library,
    /// The rest of those on its side of the boundary, as one: how many.
    More(usize),
}

/// One box of a level.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub name: String,
    pub band: Band,
    pub what: What,
    /// The roles it holds, the most of its files' first: a component's
    /// one, a group's each.
    pub roles: Vec<Role>,
    pub kind: Option<Kind>,
    pub language: Option<&'static str>,
    /// What it is for, in the project's words (the page prefers the
    /// overview's, in its language).
    pub about: Option<String>,
    /// Its folder (`""`: none, or the root).
    pub rel: String,
    pub files: usize,
    /// The components it holds: a group's; the packages a component is
    /// drawn for.
    pub members: usize,
    /// The file it opens at.
    pub open: Option<String>,
    /// The path to its own level, where it has one.
    pub enter: Option<Vec<Step>>,
    /// What a walkthrough of it covers.
    pub walk: Option<String>,
    /// The libraries it is built on.
    pub built_on: Vec<String>,
}

impl Node {
    /// The role it is coloured by.
    pub fn role(&self) -> Option<Role> {
        self.roles.first().copied()
    }
}

/// `from` uses `to`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
    /// How many of `from`'s imports are of `to`'s files.
    pub imports: usize,
    /// What of `to` `from` calls, the most called first.
    pub calls: Vec<String>,
    /// How many of `to`'s functions `from` calls, all told.
    pub called: usize,
    /// Only `from`'s tests and examples use it.
    pub dev_only: bool,
    /// One text refers to the other, and is not made of it
    /// ([`Architecture::is_aside`]), or loads what its document does: drawn
    /// where one of them is asked of.
    pub aside: bool,
}

/// What a level is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subject {
    System,
    Group,
    Part,
}

/// What a level's inside is made of, as its title says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Made {
    Groups,
    Packages,
    Folders,
    Files,
}

/// One level: its subject, its boxes in their bands, and who uses whom.
#[derive(Debug, Clone, PartialEq)]
pub struct Level {
    pub title: String,
    pub subject: Subject,
    pub made: Made,
    pub kind: Option<Kind>,
    /// The part's role, as its box on the level above is coloured.
    pub role: Option<Role>,
    pub language: Option<&'static str>,
    pub files: usize,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

impl Level {
    /// Whether it is of texts, or of what sets them, and not of code.
    pub fn is_of_texts(&self) -> bool {
        use clew_core::highlight::Lang;
        self.language
            .and_then(Lang::from_key)
            .is_some_and(Lang::is_document)
    }

    /// The boxes in `band`, by index, in order.
    pub fn in_band(&self, band: Band) -> Vec<usize> {
        (0..self.nodes.len())
            .filter(|&i| self.nodes[i].band == band)
            .collect()
    }

    /// What those using `n` call of it, the most called first.
    pub fn interface(&self, n: usize) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut into: Vec<&Edge> = self.edges.iter().filter(|e| e.to == n).collect();
        into.sort_by_key(|e| std::cmp::Reverse(e.called.max(e.calls.len())));
        for e in into {
            for c in &e.calls {
                if !out.contains(c) {
                    out.push(c.clone());
                }
            }
        }
        out
    }

    /// The boxes `n` uses, the most used first.
    pub fn uses(&self, n: usize) -> Vec<usize> {
        let mut out: Vec<&Edge> = self.edges.iter().filter(|e| e.from == n).collect();
        out.sort_by_key(|e| std::cmp::Reverse(e.imports.max(e.called)));
        out.into_iter().map(|e| e.to).collect()
    }

    /// The boxes that use `n`, the most first.
    pub fn users(&self, n: usize) -> Vec<usize> {
        let mut out: Vec<&Edge> = self.edges.iter().filter(|e| e.to == n).collect();
        out.sort_by_key(|e| std::cmp::Reverse(e.imports.max(e.called)));
        out.into_iter().map(|e| e.from).collect()
    }
}

/// What the system is drawn as: each of the overview's groups — its
/// components — and each component in none.
#[derive(Debug, Clone, PartialEq)]
pub struct Unit {
    pub name: String,
    pub members: Vec<usize>,
    /// One of the overview's groups (else one component).
    pub group: bool,
}

/// Groups of components by purpose, as the overview names them: a name and
/// its members' names.
pub type Groups = [(String, Vec<String>)];

/// The component a group's member `name` stands for: of two of one name,
/// the later — one name, one component, wherever a group's members are
/// looked up.
pub fn member(frame: &Frame, name: &str) -> Option<usize> {
    frame.arch.components.iter().rposition(|c| c.name == name)
}

/// `frame`'s units, and the unit of each of its components: each group of
/// `groups` with two members or more, the rest alone.
pub fn units(frame: &Frame, groups: &Groups) -> (Vec<Unit>, Vec<usize>) {
    let comps = &frame.arch.components;
    let mut unit_of: Vec<Option<usize>> = vec![None; comps.len()];
    let mut units: Vec<Unit> = Vec::new();
    for (name, members) in groups {
        let mut held: Vec<usize> = members
            .iter()
            .filter_map(|m| member(frame, m))
            .filter(|&i| unit_of[i].is_none())
            .collect();
        held.dedup();
        if held.len() < 2 {
            continue;
        }
        for &i in &held {
            unit_of[i] = Some(units.len());
        }
        units.push(Unit {
            name: name.clone(),
            members: held,
            group: true,
        });
    }
    // The rest alone, in the architecture's order, after the groups.
    let unit_of = (0..comps.len())
        .map(|i| match unit_of[i] {
            Some(u) => u,
            None => {
                units.push(Unit {
                    name: comps[i].name.clone(),
                    members: vec![i],
                    group: false,
                });
                units.len() - 1
            }
        })
        .collect();
    (units, unit_of)
}

/// Where components are drawn: what is around the code (tests, examples)
/// above it, as what drives it; others' code kept in the project below;
/// the rest inside.
fn band_of(frame: &Frame, members: &[usize]) -> Band {
    let kind = |i: usize| frame.arch.components[i].kind;
    if members.iter().all(|&i| kind(i) == Some(Kind::Vendored)) {
        Band::Below
    } else if frame.arch.of_texts {
        // (A book's scripts and drawings are not what drives it.)
        Band::Inside
    } else if members
        .iter()
        .all(|&i| kind(i).is_some_and(|k| k.is_around() && k != Kind::Vendored))
    {
        Band::Above
    } else {
        Band::Inside
    }
}

/// What of `frame` is used from outside it, and whether as programs: its
/// programs; else the facade apps depend on; else, of its code, what none
/// of the rest uses.
fn entries(frame: &Frame) -> (Vec<usize>, bool) {
    let roles = &frame.roles;
    let n = roles.len();
    let apps: Vec<usize> = (0..n).filter(|&i| roles[i] == Role::App).collect();
    if !apps.is_empty() {
        return (apps, true);
    }
    let facades: Vec<usize> = (0..n).filter(|&i| roles[i] == Role::Facade).collect();
    if !facades.is_empty() {
        return (facades, false);
    }
    let code = |i: usize| {
        !matches!(roles[i], Role::Around | Role::Other | Role::Macros)
            && band_of(frame, &[i]) == Band::Inside
    };
    let used: HashSet<usize> = frame
        .arch
        .links
        .iter()
        .filter(|l| l.from != l.to && code(l.from) && !l.dev_only && !frame.arch.is_aside(l))
        .map(|l| l.to)
        .collect();
    let mut tops: Vec<usize> = (0..n).filter(|&i| code(i) && !used.contains(&i)).collect();
    tops.sort_by_key(|&i| std::cmp::Reverse(frame.arch.components[i].files));
    tops.truncate(3);
    (tops, false)
}

/// A level's boxes and edges as they are added: an edge between two boxes
/// added to, not drawn twice.
#[derive(Default)]
struct Builder {
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    at: HashMap<(usize, usize), usize>,
}

impl Builder {
    fn node(&mut self, node: Node) -> usize {
        self.nodes.push(node);
        self.nodes.len() - 1
    }

    /// `from` uses `to`, by `imports` imports, calling `calls`.
    fn edge(&mut self, from: usize, to: usize, imports: usize, calls: &[String], dev_only: bool) {
        if from == to {
            return;
        }
        let k = *self.at.entry((from, to)).or_insert_with(|| {
            self.edges.push(Edge {
                from,
                to,
                dev_only: true,
                ..Edge::default()
            });
            self.edges.len() - 1
        });
        let e = &mut self.edges[k];
        e.imports += imports;
        e.dev_only &= dev_only;
        for c in calls {
            if !e.calls.contains(c) {
                e.called += 1;
                if e.calls.len() < EDGE_CALLS {
                    e.calls.push(c.clone());
                }
            }
        }
    }

    /// A link of the frame's, between two boxes.
    fn link(&mut self, from: usize, to: usize, l: &Link) {
        self.edge(from, to, l.imports, &l.calls, l.dev_only);
        // A link's count of what it calls is past the names it keeps.
        if let Some(&k) = self.at.get(&(from, to)) {
            let e = &mut self.edges[k];
            e.called = e.called.max(l.called);
        }
    }

    /// The boxes of `band` past the `most` most used (or using), said as
    /// one: their edges go with them.
    fn cap(&mut self, band: Band, most: usize) {
        let of: Vec<usize> = (0..self.nodes.len())
            .filter(|&i| self.nodes[i].band == band && self.nodes[i].what != What::Library)
            .filter(|&i| !matches!(self.nodes[i].what, What::Outside { .. }))
            .collect();
        if of.len() <= most {
            return;
        }
        let weight = |i: usize| -> usize {
            self.edges
                .iter()
                .filter(|e| e.from == i || e.to == i)
                .map(|e| e.imports.max(1) + e.called)
                .sum()
        };
        let mut ranked = of.clone();
        ranked.sort_by_key(|&i| (std::cmp::Reverse(weight(i)), i));
        let gone: HashSet<usize> = ranked[most - 1..].iter().copied().collect();
        let files = gone.iter().map(|&i| self.nodes[i].files).sum();
        let more = Node {
            name: String::new(),
            band,
            what: What::More(gone.len()),
            roles: Vec::new(),
            kind: None,
            language: None,
            about: None,
            rel: String::new(),
            files,
            members: gone.len(),
            open: None,
            enter: None,
            walk: None,
            built_on: Vec::new(),
        };
        let mut index: Vec<Option<usize>> = Vec::with_capacity(self.nodes.len());
        let mut kept: Vec<Node> = Vec::new();
        for (i, n) in self.nodes.drain(..).enumerate() {
            if gone.contains(&i) {
                index.push(None);
            } else {
                index.push(Some(kept.len()));
                kept.push(n);
            }
        }
        kept.push(more);
        let more_at = kept.len() - 1;
        self.nodes = kept;
        let edges = std::mem::take(&mut self.edges);
        self.at.clear();
        for e in edges {
            let from = index[e.from].unwrap_or(more_at);
            let to = index[e.to].unwrap_or(more_at);
            self.edge(from, to, e.imports, &e.calls, e.dev_only);
        }
    }

    /// The libraries `of`'s boxes are built on, the most used first, each
    /// a box below with an edge from each box built on it.
    fn libraries(&mut self, of: &[usize]) {
        let mut count: Vec<(String, usize, usize)> = Vec::new();
        for &n in of {
            for lib in &self.nodes[n].built_on {
                match count.iter_mut().find(|(l, _, _)| l == lib) {
                    Some(c) => c.1 += 1,
                    None => {
                        let at = count.len();
                        count.push((lib.clone(), 1, at));
                    }
                }
            }
        }
        count.sort_by_key(|(_, n, at)| (std::cmp::Reverse(*n), *at));
        count.truncate(MOST_LIBRARIES);
        for (lib, _, _) in count {
            let node = self.node(Node {
                name: lib.clone(),
                band: Band::Below,
                what: What::Library,
                roles: Vec::new(),
                kind: None,
                language: None,
                about: None,
                rel: String::new(),
                files: 0,
                members: 0,
                open: None,
                enter: None,
                walk: None,
                built_on: Vec::new(),
            });
            for &n in of {
                if self.nodes[n].built_on.contains(&lib) {
                    self.edge(n, node, 0, &[], false);
                }
            }
        }
    }

    /// The level `frame`'s boxes make.
    fn finish(mut self, frame: &Frame, head: Head) -> Level {
        if frame.arch.of_texts {
            let part = |n: &Node| !matches!(n.what, What::Library | What::Outside { .. });
            let sets =
                |n: &Node| matches!(n.role(), Some(Role::Support | Role::Macros | Role::Data));
            let has = self
                .edges
                .iter()
                .filter(|e| e.imports > 0)
                .map(|e| (e.from, e.to));
            let has: HashSet<(usize, usize)> = has.collect();
            for e in &mut self.edges {
                let refers = e.imports == 0 && part(&self.nodes[e.from]) && part(&self.nodes[e.to]);
                // The book's own style, which each chapter loads as well.
                let shares = sets(&self.nodes[e.to])
                    && has
                        .iter()
                        .any(|(by, of)| *of == e.from && has.contains(&(*by, e.to)));
                e.aside = refers || shares;
            }
        }
        Level {
            title: head.title,
            subject: head.subject,
            made: head.made,
            kind: head.kind,
            role: head.role,
            language: head.language,
            files: head.files,
            nodes: self.nodes,
            edges: self.edges,
        }
    }
}

/// What a level says of itself.
struct Head {
    title: String,
    subject: Subject,
    made: Made,
    kind: Option<Kind>,
    role: Option<Role>,
    language: Option<&'static str>,
    files: usize,
}

/// What a part is for, without the name it opens on where its words
/// repeat it — `clew-core: backend logic…` is said under `clew-core` as
/// "Backend logic…".
fn unnamed(name: &str, about: &str) -> String {
    let same = |c: char| c.to_ascii_lowercase();
    let mut chars = about.chars();
    let starts = name.chars().all(|n| {
        chars.next().is_some_and(|c| {
            same(c) == same(n) || (matches!(c, '-' | '_') && matches!(n, '-' | '_'))
        })
    });
    let rest = chars.as_str();
    let cut = starts
        .then(|| {
            rest.strip_prefix(':')
                .or_else(|| rest.strip_prefix(" —"))
                .or_else(|| rest.strip_prefix(" -"))
        })
        .flatten()
        .map(str::trim_start)
        .filter(|r| !r.is_empty());
    match cut {
        Some(r) => {
            let mut cs = r.chars();
            cs.next()
                .map(|f| f.to_uppercase().chain(cs).collect())
                .unwrap_or_default()
        }
        None => about.to_string(),
    }
}

/// Component `i` of `frame` as a box in `band`, entered by `enter` (where
/// it can be divided).
fn part_node(frame: &Frame, i: usize, band: Band, enter: Vec<Step>) -> Node {
    let c = &frame.arch.components[i];
    let other = architecture::is_other(c);
    Node {
        name: c.name.clone(),
        band,
        what: What::Part,
        roles: vec![frame.roles[i]],
        kind: c.kind,
        language: c.language,
        about: c.about.as_deref().map(|a| unnamed(&c.name, a)),
        rel: c.rel.clone(),
        files: c.files,
        members: c.members,
        open: (!other)
            .then(|| architecture::opens_component(c))
            .filter(|f| !f.is_empty()),
        enter: frame.divisible(i).then_some(enter),
        walk: (!other).then(|| {
            if c.rel.is_empty() {
                c.name.clone()
            } else {
                c.rel.clone()
            }
        }),
        built_on: c.built_on.clone(),
    }
}

/// Unit `u` of `frame` as a box in `band`: a group, entered by its name
/// from the system; a component alone, by the path `part_at`.
fn unit_node(frame: &Frame, unit: &Unit, band: Band, part_at: &[Step]) -> Node {
    if !unit.group {
        let i = unit.members[0];
        let c = &frame.arch.components[i];
        let mut path = part_at.to_vec();
        path.push(Step::Part {
            name: c.name.clone(),
            rel: c.rel.clone(),
        });
        return part_node(frame, i, band, path);
    }
    let comps = &frame.arch.components;
    // Its roles, the one of most of its files first.
    let mut by_role: Vec<(Role, usize)> = Vec::new();
    for &i in &unit.members {
        let role = frame.roles[i];
        match by_role.iter_mut().find(|(r, _)| *r == role) {
            Some(r) => r.1 += comps[i].files,
            None => by_role.push((role, comps[i].files)),
        }
    }
    by_role.sort_by_key(|(r, n)| (std::cmp::Reverse(*n), *r));
    let mut built_on: Vec<String> = Vec::new();
    for &i in &unit.members {
        for lib in &comps[i].built_on {
            if !built_on.contains(lib) {
                built_on.push(lib.clone());
            }
        }
    }
    let names: Vec<String> = unit
        .members
        .iter()
        .map(|&i| comps[i].name.clone())
        .collect();
    let rels: Vec<&str> = unit
        .members
        .iter()
        .map(|&i| comps[i].rel.as_str())
        .filter(|r| !r.is_empty())
        .collect();
    let language = unit.members.iter().find_map(|&i| comps[i].language);
    Node {
        name: unit.name.clone(),
        band,
        what: What::Group(names.clone()),
        roles: by_role.into_iter().map(|(r, _)| r).collect(),
        kind: None,
        language,
        about: None,
        rel: String::new(),
        files: unit.members.iter().map(|&i| comps[i].files).sum(),
        members: unit.members.len(),
        open: unit
            .members
            .iter()
            .map(|&i| architecture::opens_component(&comps[i]))
            .find(|f| !f.is_empty()),
        enter: Some(vec![Step::Group(unit.name.clone())]),
        walk: Some(if rels.is_empty() {
            format!("{}: {}", unit.name, names.join(", "))
        } else {
            format!("{} ({})", unit.name, rels.join(", "))
        }),
        built_on,
    }
}

/// The box of whoever uses the project from outside.
fn outside_node(program: bool) -> Node {
    Node {
        name: String::new(),
        band: Band::Above,
        what: What::Outside { program },
        roles: Vec::new(),
        kind: None,
        language: None,
        about: None,
        rel: String::new(),
        files: 0,
        members: 0,
        open: None,
        enter: None,
        walk: None,
        built_on: Vec::new(),
    }
}

/// What a frame is made of, as a level's title says it.
fn made_of(frame: &Frame) -> Made {
    let files =
        frame.arch.components.iter().all(|c| {
            architecture::is_other(c) || (c.files == 1 && c.entry.as_deref() == Some(&c.rel))
        });
    if files {
        Made::Files
    } else if frame.arch.basis == architecture::Basis::Packages {
        Made::Packages
    } else {
        Made::Folders
    }
}

/// The level of the whole project, `name`: its units inside, who uses it
/// and what drives it above, the libraries it is built on below.
pub fn system(name: &str, frame: &Frame, groups: &Groups) -> Level {
    let (units, unit_of) = units(frame, groups);
    let mut b = Builder::default();
    let unit_node_at: Vec<usize> = units
        .iter()
        .map(|u| b.node(unit_node(frame, u, band_of(frame, &u.members), &[])))
        .collect();
    let (entries, program) = entries(frame);
    if !entries.is_empty() {
        let o = b.node(outside_node(program));
        for e in entries {
            let u = unit_node_at[unit_of[e]];
            b.edge(o, u, 0, &[], false);
        }
    }
    for l in &frame.arch.links {
        let (from, to) = (unit_node_at[unit_of[l.from]], unit_node_at[unit_of[l.to]]);
        b.link(from, to, l);
    }
    let inside: Vec<usize> = (0..b.nodes.len())
        .filter(|&n| b.nodes[n].band == Band::Inside)
        .collect();
    b.libraries(&inside);
    let made = if units.iter().any(|u| u.group) {
        Made::Groups
    } else {
        made_of(frame)
    };
    let comps = &frame.arch.components;
    b.finish(
        frame,
        Head {
            title: name.to_string(),
            subject: Subject::System,
            made,
            kind: None,
            role: None,
            language: language_of(frame),
            files: comps.iter().map(|c| c.files).sum(),
        },
    )
}

/// The language most of `frame`'s files are in — of a text, its own, and not
/// that of the scripts and the pages beside it.
fn language_of(frame: &Frame) -> Option<&'static str> {
    use clew_core::highlight::Lang;
    let is_text = |lang: &str| Lang::from_key(lang).is_some_and(Lang::is_document);
    let comps = frame.arch.components.iter();
    let comps = comps.filter(|c| !frame.arch.of_texts || c.language.is_some_and(is_text));
    main_language(comps.map(|c| (c.language, c.files)))
}

/// The most used of the languages `of` are written in, by their files.
fn main_language(of: impl Iterator<Item = (Option<&'static str>, usize)>) -> Option<&'static str> {
    let mut count: Vec<(&'static str, usize)> = Vec::new();
    for (lang, files) in of {
        let Some(lang) = lang else { continue };
        match count.iter_mut().find(|(l, _)| *l == lang) {
            Some(c) => c.1 += files,
            None => count.push((lang, files)),
        }
    }
    count.into_iter().max_by_key(|(_, n)| *n).map(|(l, _)| l)
}

/// The level of the overview's group `name` of the system: its components
/// inside; the rest of the system that uses them above, and that they use
/// below, with the libraries they are built on. `None` where it is no
/// group of the system's.
pub fn group(frame: &Frame, groups: &Groups, name: &str) -> Option<Level> {
    let (units, unit_of) = units(frame, groups);
    let g = units.iter().position(|u| u.group && u.name == name)?;
    let here = [Step::Group(name.to_string())];
    let mut b = Builder::default();
    let mut member_at: HashMap<usize, usize> = HashMap::new();
    for &i in &units[g].members {
        let c = &frame.arch.components[i];
        let path = vec![
            here[0].clone(),
            Step::Part {
                name: c.name.clone(),
                rel: c.rel.clone(),
            },
        ];
        member_at.insert(i, b.node(part_node(frame, i, Band::Inside, path)));
    }
    let (entries, program) = entries(frame);
    let reached: Vec<usize> = entries
        .iter()
        .filter_map(|e| member_at.get(e).copied())
        .collect();
    if !reached.is_empty() {
        let o = b.node(outside_node(program));
        for n in reached {
            b.edge(o, n, 0, &[], false);
        }
    }
    let mut unit_at: HashMap<usize, usize> = HashMap::new();
    // Those using it first: one that is used as well is drawn as a user.
    for l in &frame.arch.links {
        if let (None, Some(&to)) = (member_at.get(&l.from), member_at.get(&l.to)) {
            let u = unit_of[l.from];
            let n = *unit_at
                .entry(u)
                .or_insert_with(|| b.node(unit_node(frame, &units[u], Band::Above, &[])));
            b.link(n, to, l);
        }
    }
    for l in &frame.arch.links {
        match (member_at.get(&l.from), member_at.get(&l.to)) {
            (Some(&from), Some(&to)) => b.link(from, to, l),
            (Some(&from), None) => {
                let u = unit_of[l.to];
                let n = *unit_at
                    .entry(u)
                    .or_insert_with(|| b.node(unit_node(frame, &units[u], Band::Below, &[])));
                b.link(from, n, l);
            }
            _ => {}
        }
    }
    let inside: Vec<usize> = member_at.values().copied().collect::<Vec<_>>();
    let mut inside = inside;
    inside.sort_unstable();
    b.libraries(&inside);
    b.cap(Band::Above, MOST_NEIGHBOURS);
    b.cap(Band::Below, MOST_NEIGHBOURS);
    let comps = &frame.arch.components;
    let members = &units[g].members;
    Some(b.finish(
        frame,
        Head {
            title: name.to_string(),
            subject: Subject::Group,
            made: made_of(frame),
            kind: None,
            role: None,
            language: main_language(members.iter().map(|&i| (comps[i].language, comps[i].files))),
            files: members.iter().map(|&i| comps[i].files).sum(),
        },
    ))
}

/// The architecture of `frame`'s component `c`, read from its files alone
/// (and the manifest it is under, for what it is built on): its own
/// packages or folders — or, divided by neither, its files. `None` where
/// it has fewer than two source files.
pub fn read_inside(
    facts: &Facts,
    frame: &Frame,
    c: usize,
    read: &dyn Fn(&str) -> Option<String>,
) -> Option<Frame> {
    if !frame.divisible(c) {
        return None;
    }
    let comp = &frame.arch.components[c];
    let mut files: Vec<&str> = frame.files_of(c);
    let set: HashSet<&str> = files.iter().copied().collect();
    // The manifest it is under, where it has none of its own: what says
    // which libraries are the package's.
    let manifests = ["Cargo.toml", "package.json", "pyproject.toml", "go.mod"];
    let own = files
        .iter()
        .any(|f| manifests.iter().any(|m| f.rsplit('/').next() == Some(m)));
    if !own {
        let mut dir = comp.rel.as_str();
        'up: loop {
            dir = dir.rsplit_once('/').map_or("", |(d, _)| d);
            for m in manifests {
                let path = if dir.is_empty() {
                    m.to_string()
                } else {
                    format!("{dir}/{m}")
                };
                if let Some(f) = facts.files.iter().find(|f| **f == path) {
                    files.push(f.as_str());
                    break 'up;
                }
            }
            if dir.is_empty() {
                break;
            }
        }
    }
    let inputs = architecture::Inputs {
        files: files.clone(),
        imports: facts
            .imports
            .iter()
            .filter(|(a, _)| set.contains(a.as_str()))
            .cloned()
            .collect(),
        externals: facts
            .externals
            .iter()
            .filter(|(a, _)| set.contains(a.as_str()))
            .cloned()
            .collect(),
        read,
        summaries: facts
            .summaries
            .iter()
            .filter(|(k, _)| architecture::within(k, &comp.rel))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
        mains: facts
            .mains
            .iter()
            .filter(|m| set.contains(m.as_str()))
            .cloned()
            .collect(),
        texts: facts
            .texts
            .iter()
            .filter(|(rel, _)| set.contains(rel.as_str()))
            .map(|(rel, text)| (rel.clone(), text.clone()))
            .collect(),
    };
    let mut arch = architecture::read(&inputs);
    let code = arch
        .components
        .iter()
        .filter(|c| !c.kind.is_some_and(|k| k.is_around()) && !architecture::is_other(c))
        .count();
    if code < 2 {
        arch = architecture::read_files(&inputs, MOST_FILES);
    }
    if arch.components.len() < 2 {
        return None;
    }
    let calls: Vec<(String, String, String)> = facts
        .calls
        .iter()
        .filter(|(a, b, _)| set.contains(a.as_str()) && set.contains(b.as_str()))
        .cloned()
        .collect();
    architecture::name_calls(&mut arch, &files, &calls);
    Some(Frame::new(arch, &files))
}

/// The level of `parent`'s component `c`, its frame `inner` read from its
/// files ([`read_inside`]), at `path`: its parts inside; the others of
/// `parent` that use it above, joined to the parts they use; those it uses
/// below, with the libraries its parts are built on. Those outside the
/// project use it, above, where `outside` reaches it.
pub fn part(
    parent: &Frame,
    c: usize,
    inner: &Frame,
    facts: &Facts,
    path: &[Step],
    outside: bool,
) -> Level {
    let mut b = Builder::default();
    let comps = &inner.arch.components;
    let sub_at: Vec<usize> = (0..comps.len())
        .map(|i| {
            let mut to = path.to_vec();
            to.push(Step::Part {
                name: comps[i].name.clone(),
                rel: comps[i].rel.clone(),
            });
            b.node(part_node(inner, i, band_of(inner, &[i]), to))
        })
        .collect();
    if outside {
        let (entries, program) = entries(inner);
        if !entries.is_empty() {
            let o = b.node(outside_node(program));
            for e in entries {
                b.edge(o, sub_at[e], 0, &[], false);
            }
        }
    }
    for l in &inner.arch.links {
        b.link(sub_at[l.from], sub_at[l.to], l);
    }
    // The others of the parent: a box each, above where it uses this one
    // (as a user, where it is used as well), below where only used.
    let sibling_path = &path[..path.len().saturating_sub(1)];
    let mut sibling_at: HashMap<usize, usize> = HashMap::new();
    let dev = |x: usize, y: usize| {
        parent
            .arch
            .links
            .iter()
            .any(|l| l.from == x && l.to == y && l.dev_only)
    };
    let mut sibling = |b: &mut Builder, x: usize, band: Band| -> usize {
        *sibling_at.entry(x).or_insert_with(|| {
            let mut to = sibling_path.to_vec();
            to.push(Step::Part {
                name: parent.arch.components[x].name.clone(),
                rel: parent.arch.components[x].rel.clone(),
            });
            b.node(part_node(parent, x, band, to))
        })
    };
    let held = |frame: &Frame, f: &str| frame.held.get(f).copied();
    let mut users: Vec<(usize, usize, usize)> = Vec::new();
    let mut used: Vec<(usize, usize, usize)> = Vec::new();
    for (a, z) in &facts.imports {
        let (Some(x), Some(y)) = (held(parent, a), held(parent, z)) else {
            continue;
        };
        if x != c && y == c {
            if let Some(sub) = held(inner, z) {
                users.push((x, sub, 1));
            }
        } else if x == c
            && y != c
            && let Some(sub) = held(inner, a)
        {
            used.push((sub, y, 1));
        }
    }
    let mut user_calls: HashMap<(usize, usize), Vec<String>> = HashMap::new();
    let mut used_calls: HashMap<(usize, usize), Vec<String>> = HashMap::new();
    for (a, z, name) in &facts.calls {
        let (Some(x), Some(y)) = (held(parent, a), held(parent, z)) else {
            continue;
        };
        if x != c && y == c {
            if let Some(sub) = held(inner, z) {
                user_calls.entry((x, sub)).or_default().push(name.clone());
            }
        } else if x == c
            && y != c
            && let Some(sub) = held(inner, a)
        {
            used_calls.entry((sub, y)).or_default().push(name.clone());
        }
    }
    for (&(x, sub), _) in user_calls.iter() {
        users.push((x, sub, 0));
    }
    for (&(sub, y), _) in used_calls.iter() {
        used.push((sub, y, 0));
    }
    users.sort_unstable();
    used.sort_unstable();
    for (x, sub, imports) in users {
        let n = sibling(&mut b, x, Band::Above);
        let calls = most_called(user_calls.get(&(x, sub)));
        b.edge(n, sub_at[sub], imports, &calls, dev(x, c));
    }
    for (sub, y, imports) in used {
        let n = sibling(&mut b, y, Band::Below);
        let calls = most_called(used_calls.get(&(sub, y)));
        b.edge(sub_at[sub], n, imports, &calls, dev(c, y));
    }
    let inside: Vec<usize> = (0..comps.len())
        .map(|i| sub_at[i])
        .filter(|&n| b.nodes[n].band == Band::Inside)
        .collect();
    b.libraries(&inside);
    b.cap(Band::Above, MOST_NEIGHBOURS);
    b.cap(Band::Below, MOST_NEIGHBOURS);
    let comp = &parent.arch.components[c];
    b.finish(
        inner,
        Head {
            title: comp.name.clone(),
            subject: Subject::Part,
            made: made_of(inner),
            kind: comp.kind,
            role: Some(parent.roles[c]),
            language: comp.language,
            files: comp.files,
        },
    )
}

/// `names`, each called once per call, the most called first.
fn most_called(names: Option<&Vec<String>>) -> Vec<String> {
    let Some(names) = names else {
        return Vec::new();
    };
    let mut count: Vec<(&String, usize)> = Vec::new();
    for n in names {
        match count.iter_mut().find(|(c, _)| *c == n) {
            Some(c) => c.1 += 1,
            None => count.push((n, 1)),
        }
    }
    count.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    count.into_iter().map(|(n, _)| n.clone()).collect()
}

/// Whether the outside of the project reaches the component `c` of
/// `frame`, a level it reaches: it is one of what the frame is used by
/// from outside.
pub fn reaches(frame: &Frame, c: usize) -> bool {
    entries(frame).0.contains(&c)
}

/// The component of `frame` a step names.
pub fn find(frame: &Frame, name: &str, rel: &str) -> Option<usize> {
    frame
        .arch
        .components
        .iter()
        .position(|c| c.name == name && c.rel == rel)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A workspace of four crates: `web` (the facade, using the rest),
    /// `auth-jwt` and `auth-basic` (using `core`), and `core` (two
    /// folders of its own); `examples` using `web`.
    fn workspace() -> (Facts, Frame, HashMap<String, String>) {
        let texts: Vec<(&str, &str)> = vec![
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"crates/*\", \"examples\"]\n",
            ),
            (
                "crates/web/Cargo.toml",
                "[package]\nname = \"web\"\n[dependencies]\ncore = { path = \"../core\" }\nauth-jwt = { path = \"../auth-jwt\" }\nauth-basic = { path = \"../auth-basic\" }\ntokio = \"1\"\n",
            ),
            ("crates/web/src/lib.rs", "//! The web framework.\n"),
            ("crates/web/src/serve.rs", ""),
            (
                "crates/auth-jwt/Cargo.toml",
                "[package]\nname = \"auth-jwt\"\n[dependencies]\ncore = { path = \"../core\" }\n",
            ),
            ("crates/auth-jwt/src/lib.rs", "//! JWT auth.\n"),
            (
                "crates/auth-basic/Cargo.toml",
                "[package]\nname = \"auth-basic\"\n[dependencies]\ncore = { path = \"../core\" }\n",
            ),
            ("crates/auth-basic/src/lib.rs", "//! Basic auth.\n"),
            (
                "crates/core/Cargo.toml",
                "[package]\nname = \"core\"\n[dependencies]\nhyper = \"1\"\ntokio = \"1\"\n",
            ),
            ("crates/core/src/lib.rs", "//! The core.\n"),
            ("crates/core/src/routing/mod.rs", ""),
            ("crates/core/src/routing/router.rs", ""),
            ("crates/core/src/http/mod.rs", ""),
            ("crates/core/src/http/request.rs", ""),
            (
                "examples/Cargo.toml",
                "[package]\nname = \"examples\"\n[dependencies]\nweb = { path = \"../crates/web\" }\n",
            ),
            ("examples/src/main.rs", "fn main() {}\n"),
        ];
        let imports: Vec<(String, String)> = [
            ("crates/web/src/lib.rs", "crates/core/src/lib.rs"),
            ("crates/web/src/serve.rs", "crates/core/src/http/request.rs"),
            ("crates/web/src/lib.rs", "crates/auth-jwt/src/lib.rs"),
            ("crates/web/src/lib.rs", "crates/auth-basic/src/lib.rs"),
            (
                "crates/auth-jwt/src/lib.rs",
                "crates/core/src/http/request.rs",
            ),
            (
                "crates/auth-basic/src/lib.rs",
                "crates/core/src/http/request.rs",
            ),
            ("crates/core/src/lib.rs", "crates/core/src/routing/mod.rs"),
            (
                "crates/core/src/routing/router.rs",
                "crates/core/src/http/request.rs",
            ),
            ("examples/src/main.rs", "crates/web/src/lib.rs"),
        ]
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
        let externals: Vec<(String, String)> = [
            ("crates/core/src/http/request.rs", "hyper"),
            ("crates/core/src/routing/router.rs", "tokio"),
            ("crates/web/src/serve.rs", "tokio"),
        ]
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
        let calls: Vec<(String, String, String)> = vec![(
            "crates/auth-jwt/src/lib.rs".into(),
            "crates/core/src/http/request.rs".into(),
            "Request::header".into(),
        )];
        let text: HashMap<String, String> = texts
            .iter()
            .map(|(f, t)| (f.to_string(), t.to_string()))
            .collect();
        let facts = Facts {
            files: texts.iter().map(|(f, _)| f.to_string()).collect(),
            imports,
            externals,
            summaries: HashMap::new(),
            mains: ["examples/src/main.rs".to_string()].into(),
            calls,
            texts: HashMap::new(),
        };
        let files: Vec<&str> = facts.files.iter().map(String::as_str).collect();
        let read = |rel: &str| text.get(rel).cloned();
        let mut arch = architecture::read(&architecture::Inputs {
            files: files.clone(),
            imports: facts.imports.clone(),
            externals: facts.externals.clone(),
            read: &read,
            summaries: HashMap::new(),
            mains: facts.mains.clone(),
            texts: HashMap::new(),
        });
        architecture::name_calls(&mut arch, &files, &facts.calls);
        let frame = Frame::new(arch, &files);
        (facts, frame, text)
    }

    fn named(level: &Level, name: &str) -> Option<usize> {
        level.nodes.iter().position(|n| n.name == name)
    }

    fn groups() -> Vec<(String, Vec<String>)> {
        vec![(
            "Auth".to_string(),
            vec!["auth-jwt".to_string(), "auth-basic".to_string()],
        )]
    }

    /// The system: the overview's group as one box, the rest alone, the
    /// examples above with whoever uses the library, the libraries below.
    #[test]
    fn the_system_is_its_groups_inside_its_users_above_its_libraries_below() {
        let (_, frame, _) = workspace();
        let level = system("demo", &frame, &groups());
        assert_eq!(level.subject, Subject::System);
        assert_eq!(level.made, Made::Groups);
        let auth = named(&level, "Auth").expect("the group is a box");
        assert_eq!(level.nodes[auth].band, Band::Inside);
        assert_eq!(
            level.nodes[auth].what,
            What::Group(vec!["auth-jwt".into(), "auth-basic".into()])
        );
        assert_eq!(
            level.nodes[auth].enter,
            Some(vec![Step::Group("Auth".into())])
        );
        assert!(named(&level, "auth-jwt").is_none(), "its members are in it");
        let core = named(&level, "core").unwrap();
        let web = named(&level, "web").unwrap();
        let examples = named(&level, "examples").unwrap();
        assert_eq!(level.nodes[examples].band, Band::Above);
        assert!(level.edges.iter().any(|e| e.from == auth && e.to == core));
        assert!(level.edges.iter().any(|e| e.from == web && e.to == auth));
        // Its calls are the link's: what the group's code calls of core.
        assert!(
            level
                .interface(core)
                .contains(&"Request::header".to_string())
        );
        // Whoever uses the library comes in at its facade.
        let outside = level
            .nodes
            .iter()
            .position(|n| matches!(n.what, What::Outside { .. }))
            .expect("the outside");
        assert!(level.edges.iter().any(|e| e.from == outside && e.to == web));
        let hyper = named(&level, "hyper").expect("a library below");
        assert_eq!(level.nodes[hyper].band, Band::Below);
        assert!(level.edges.iter().any(|e| e.from == core && e.to == hyper));
    }

    /// A group: its members inside, the rest of the system on either side
    /// of its boundary as it uses them or they it.
    #[test]
    fn a_group_is_its_members_between_its_users_and_what_it_uses() {
        let (_, frame, _) = workspace();
        let level = group(&frame, &groups(), "Auth").expect("a group");
        let jwt = named(&level, "auth-jwt").unwrap();
        assert_eq!(level.nodes[jwt].band, Band::Inside);
        let web = named(&level, "web").expect("its user");
        assert_eq!(level.nodes[web].band, Band::Above);
        let core = named(&level, "core").expect("what it uses");
        assert_eq!(level.nodes[core].band, Band::Below);
        assert!(level.edges.iter().any(|e| e.from == web && e.to == jwt));
        assert!(level.edges.iter().any(|e| e.from == jwt && e.to == core));
        // A box beside it enters at its own level, from the system.
        assert_eq!(
            level.nodes[core].enter,
            Some(vec![Step::Part {
                name: "core".into(),
                rel: "crates/core".into()
            }])
        );
        assert!(group(&frame, &groups(), "Nothing").is_none());
    }

    /// A component, read from its own files: its folders inside, the
    /// crates that use them above, joined to the folder they import.
    #[test]
    fn a_component_is_read_from_its_own_files() {
        let (facts, frame, text) = workspace();
        let read = |rel: &str| text.get(rel).cloned();
        let c = find(&frame, "core", "crates/core").unwrap();
        let inner = read_inside(&facts, &frame, c, &read).expect("core divides");
        let path = vec![Step::Part {
            name: "core".into(),
            rel: "crates/core".into(),
        }];
        let level = part(&frame, c, &inner, &facts, &path, false);
        assert_eq!(level.subject, Subject::Part);
        let http = named(&level, "http").expect("its http folder");
        let routing = named(&level, "routing").expect("its routing folder");
        assert_eq!(level.nodes[http].band, Band::Inside);
        assert!(
            level
                .edges
                .iter()
                .any(|e| e.from == routing && e.to == http),
            "routing uses http: {:?}",
            level.edges
        );
        let jwt = named(&level, "auth-jwt").expect("a crate that uses it");
        assert_eq!(level.nodes[jwt].band, Band::Above);
        let edge = level
            .edges
            .iter()
            .find(|e| e.from == jwt && e.to == http)
            .expect("joined to the folder it imports");
        assert_eq!(edge.calls, vec!["Request::header".to_string()]);
        // Built on what its manifest names.
        assert!(named(&level, "hyper").is_some());
        // Its folders enter further, under it.
        let mut deeper = path.clone();
        deeper.push(Step::Part {
            name: "routing".into(),
            rel: "crates/core/src/routing".into(),
        });
        assert_eq!(level.nodes[routing].enter, Some(deeper));
    }

    /// A component no folder divides is drawn as its files.
    #[test]
    fn a_component_of_files_alone_is_its_files() {
        let (facts, frame, text) = workspace();
        let read = |rel: &str| text.get(rel).cloned();
        let c = find(&frame, "web", "crates/web").unwrap();
        let inner = read_inside(&facts, &frame, c, &read).expect("two files");
        let level = part(&frame, c, &inner, &facts, &[], true);
        assert_eq!(level.made, Made::Files);
        assert!(named(&level, "lib.rs").is_some());
        assert!(named(&level, "serve.rs").is_some());
        let tokio = named(&level, "tokio").expect("built on tokio");
        assert_eq!(level.nodes[tokio].band, Band::Below);
        // A crate of one file has no level of its own.
        let jwt = find(&frame, "auth-jwt", "crates/auth-jwt").unwrap();
        assert!(read_inside(&facts, &frame, jwt, &read).is_none());
    }

    /// Past the most a side of the boundary shows, the rest are one box.
    #[test]
    fn the_least_used_neighbours_are_said_as_one() {
        let mut b = Builder::default();
        let inside = b.node(outside_node(false));
        b.nodes[inside].band = Band::Inside;
        b.nodes[inside].what = What::Part;
        for k in 0..9 {
            let mut n = outside_node(false);
            n.what = What::Part;
            n.name = format!("user{k}");
            let n = b.node(n);
            b.edge(n, inside, k + 1, &[], false);
        }
        b.cap(Band::Above, 4);
        let above: Vec<&Node> = b.nodes.iter().filter(|n| n.band == Band::Above).collect();
        assert_eq!(above.len(), 4);
        assert!(above.iter().any(|n| n.what == What::More(6)));
        assert!(
            above.iter().any(|n| n.name == "user8"),
            "the most used kept"
        );
        assert_eq!(b.edges.len(), 4);
    }

    /// A part's words that open on its name say what it is for without it.
    #[test]
    fn an_about_drops_the_name_it_opens_on() {
        assert_eq!(
            unnamed("clew-core", "clew-core: backend logic shared."),
            "Backend logic shared."
        );
        assert_eq!(unnamed("clew_core", "Clew-core — the core."), "The core.");
        assert_eq!(unnamed("ui", "UI code: toolbar."), "UI code: toolbar.");
        assert_eq!(unnamed("ui", "ui:"), "ui:");
    }
}
