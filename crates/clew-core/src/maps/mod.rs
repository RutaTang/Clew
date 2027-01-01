//! The project's maps: what a language or a framework says about how the
//! code fits together, read from its files — a database's tables and their
//! foreign keys, a web app's routes and the handlers they reach, an OTP
//! application's supervision tree, a Go type and the interfaces it
//! satisfies without saying so.
//!
//! Each map is a [`ProjectMap`]: typed nodes, each where it is defined, and
//! labelled arrows between them. The extractors read what the code says,
//! statically, the way a reader would — a route registered at run time from
//! data, a table created by an ORM, a process started by name from a
//! config file is not seen. A map that finds nothing is not shown.
//!
//! Lives in clew-core so it builds where the files are: the client calls
//! [`build`] for a local project; clew-server answers `ProjectMaps` for a
//! remote one.

use std::collections::HashMap;
use std::path::Path;

use clew_protocol::{MapEdge, MapField, MapNode, ProjectMap};
use tree_sitter::{Node, Tree};

use crate::fs_scan::FileEntry;

pub mod cfamily;
pub mod dart;
pub mod defs;
pub mod elixir;
pub mod erlang;
pub mod frameworks;
pub mod go;
pub mod haskell;
pub mod js;
pub mod lean;
pub mod oop;
pub mod python;
pub mod routes;
pub mod ruby;
pub mod rust;
pub mod scala;
pub mod sql;
pub mod zig;
use crate::highlight::{self, Lang};

/// The largest file read for a map.
const MAX_FILE_BYTES: u64 = 2 << 20;

/// The largest SQL file read: a large application's schema dump (GitLab's
/// `structure.sql` is 3 MB) is read whole; a dump of data past this is not.
const MAX_SQL_BYTES: u64 = 16 << 20;

/// The most nodes one map keeps: past it, the map says how many it left out.
pub const MAX_NODES: usize = 4000;

/// A file of the project, read for its maps.
#[derive(Debug, Clone)]
pub struct Source {
    /// Project-relative, `/`-separated.
    pub rel: String,
    /// Its language, when it is one Clew parses.
    pub lang: Option<Lang>,
    pub text: String,
    /// Its parse tree, made once for every map that reads it.
    parsed: std::cell::OnceCell<Option<Tree>>,
    /// A component file's script, blanked around and parsed once.
    script: std::cell::OnceCell<Option<(Lang, String, Tree)>>,
    /// Its definitions, outlined once — when a name it says is looked for.
    defs: std::cell::OnceCell<Vec<defs::Def>>,
}

impl Source {
    pub fn new(rel: &str, lang: Option<Lang>, text: String) -> Source {
        Source {
            rel: rel.to_string(),
            lang,
            text,
            parsed: Default::default(),
            script: Default::default(),
            defs: Default::default(),
        }
    }

    /// The file's parse tree, for its language — parsed once.
    pub fn tree(&self) -> Option<Tree> {
        self.parsed
            .get_or_init(|| highlight::parse(&self.text, self.lang?))
            .clone()
    }

    /// The JavaScript or TypeScript the file runs, and its parse tree: a
    /// script file's own text, or a Vue, Svelte or Astro component's
    /// scripts with the rest blanked (every byte where the file has it,
    /// see [`highlight::script_view`]) — parsed once.
    pub fn script(&self) -> Option<(Lang, &str, Tree)> {
        match self.lang? {
            l @ (Lang::JavaScript | Lang::TypeScript | Lang::Tsx) => {
                Some((l, self.text.as_str(), self.tree()?))
            }
            l @ (Lang::Vue | Lang::Svelte | Lang::Astro) => {
                let (lang, text, tree) = self
                    .script
                    .get_or_init(|| {
                        let (lang, text) = highlight::script_view(&self.text, l)?;
                        let tree = highlight::parse(&text, lang)?;
                        Some((lang, text, tree))
                    })
                    .as_ref()?;
                Some((*lang, text.as_str(), tree.clone()))
            }
            _ => None,
        }
    }

    /// The file as its code is read ([`highlight::read_as`]) — a component
    /// file's script, any other file's own text — its language, and the
    /// tree it is parsed to, which is kept: what a caller that holds the
    /// corpus outlines the file from (`outline::analyze_parsed`) with no
    /// parse of its own.
    pub fn code(&self) -> Option<(Lang, &str, Tree)> {
        let lang = self.lang?;
        let whole = || Some((lang, self.text.as_str(), self.tree()?));
        match lang {
            Lang::Vue | Lang::Svelte | Lang::Astro => self.script().or_else(whole),
            _ => whole(),
        }
    }

    /// The file's definitions ([`defs::of_file`]), outlined once.
    pub fn defs(&self) -> &[defs::Def] {
        self.defs.get_or_init(|| defs::of_file(self))
    }

    /// The file's name (its last path component).
    pub fn name(&self) -> &str {
        self.rel.rsplit('/').next().unwrap_or(&self.rel)
    }
}

/// The project's files, read once for every map.
#[derive(Debug, Clone, Default)]
pub struct Corpus {
    pub files: Vec<Source>,
}

impl Corpus {
    /// Read the project's text files (each at most [`MAX_FILE_BYTES`]; a
    /// binary one, with a NUL in it, skipped).
    pub fn read(files: &[FileEntry]) -> Corpus {
        let mut out = Vec::new();
        for entry in files {
            let lang = highlight::detect(&entry.abs).and_then(Lang::from_key);
            if lang.is_none() && !wanted_without_language(&entry.rel) {
                continue;
            }
            let Ok(meta) = std::fs::metadata(&entry.abs) else {
                continue;
            };
            let cap = match lang {
                Some(Lang::Sql) => MAX_SQL_BYTES,
                _ => MAX_FILE_BYTES,
            };
            if !meta.is_file() || meta.len() > cap {
                continue;
            }
            let Ok(bytes) = std::fs::read(&entry.abs) else {
                continue;
            };
            if bytes.contains(&0) {
                continue;
            }
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let lang = lang.and_then(|l| Lang::for_source(l.key(), &text));
            let rel = entry.rel.replace('\\', "/");
            if matches!(lang, Some(Lang::JavaScript | Lang::TypeScript | Lang::Tsx))
                && is_build_output(&rel, &text)
            {
                continue;
            }
            out.push(Source::new(&rel, lang, text));
        }
        out.sort_by(|a, b| a.rel.cmp(&b.rel));
        Corpus { files: out }
    }

    /// A corpus of files a caller has read already — `(rel, language key,
    /// text)`, as an Explain All pass holds a project's — held to what
    /// [`Corpus::read`] holds a file to: the graphs a pass asks about are
    /// the ones the Project Graphs draw.
    pub fn of_read<'a>(files: impl IntoIterator<Item = (&'a str, &'a str, &'a str)>) -> Corpus {
        let mut out = Vec::new();
        for (rel, key, text) in files {
            let rel = rel.replace('\\', "/");
            let lang = Lang::from_key(key);
            if lang.is_none() && !wanted_without_language(&rel) {
                continue;
            }
            let cap = match lang {
                Some(Lang::Sql) => MAX_SQL_BYTES,
                _ => MAX_FILE_BYTES,
            };
            if text.len() as u64 > cap || text.as_bytes().contains(&0) {
                continue;
            }
            let lang = lang.and_then(|l| Lang::for_source(l.key(), text));
            if matches!(lang, Some(Lang::JavaScript | Lang::TypeScript | Lang::Tsx))
                && is_build_output(&rel, text)
            {
                continue;
            }
            out.push(Source::new(&rel, lang, text.to_string()));
        }
        out.sort_by(|a, b| a.rel.cmp(&b.rel));
        Corpus { files: out }
    }

    /// A corpus of in-memory files, for tests and callers that hold the
    /// text already: `(rel, text)`, the language from the name.
    pub fn of(files: &[(&str, &str)]) -> Corpus {
        let mut out: Vec<Source> = files
            .iter()
            .map(|(rel, text)| {
                let lang =
                    highlight::detect(Path::new(rel)).and_then(|key| Lang::for_source(key, text));
                Source::new(rel, lang, text.to_string())
            })
            .collect();
        out.sort_by(|a, b| a.rel.cmp(&b.rel));
        Corpus { files: out }
    }

    /// The corpus's definitions, looked up by name (each file outlined
    /// once, when a name it says is first looked for).
    pub fn defs(&self) -> defs::Defs<'_> {
        defs::Defs::of(self)
    }

    /// The files in any of `langs`.
    pub fn in_langs<'a>(&'a self, langs: &'a [Lang]) -> impl Iterator<Item = &'a Source> + 'a {
        self.files
            .iter()
            .filter(move |s| s.lang.is_some_and(|l| langs.contains(&l)))
    }

    /// The file at `rel`.
    pub fn get(&self, rel: &str) -> Option<&Source> {
        self.files.iter().find(|s| s.rel == rel)
    }
}

/// Whether a JavaScript or TypeScript file is a test's, a story's or a
/// mock's: their routes, components and stores are fixtures, not the app's
/// (`request(app).get('/users')` in a test is no route) — and the test
/// files of a front-end project are its largest, so not parsing them for
/// the maps is most of what they cost.
pub fn is_js_test(rel: &str) -> bool {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    [".test.", ".spec.", ".stories.", ".story.", ".cy.", ".e2e."]
        .iter()
        .any(|m| name.contains(m))
        || rel.split('/').any(|d| {
            matches!(
                d,
                "__tests__"
                    | "__mocks__"
                    | "__fixtures__"
                    | "__e2e__"
                    | "fixtures"
                    | "e2e"
                    | "cypress"
            )
        })
}

/// Whether a JavaScript file is a build's output, not code anyone wrote: a
/// bundle or a minified file (`dist/js/bootstrap.bundle.js`, `*.min.js`),
/// or one a generator marked. Its routes, components and stores are its
/// sources' again, under names a reader cannot look up — and parsing a
/// few hundred KiB of it is most of what reading a project's maps costs.
fn is_build_output(rel: &str, text: &str) -> bool {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    name.contains(".min.")
        || name.contains(".bundle.")
        || name.ends_with("-min.js")
        || rel.split('/').rev().skip(1).any(|dir| dir == "dist")
        || crate::fs_scan::is_minified_source(text)
        || crate::fs_scan::is_generated_source(text.get(..text.len().min(4096)).unwrap_or(text))
}

/// Files read though Clew parses no language of theirs: what a map is
/// built from that is not code (a Rails app's routes are Ruby; these are
/// manifests and templates).
fn wanted_without_language(rel: &str) -> bool {
    let name = rel.rsplit(['/', '\\']).next().unwrap_or(rel);
    name.ends_with(".vue")
        || name.ends_with(".svelte")
        || name.ends_with(".cabal")
        || name == "pnpm-workspace.yaml"
        || name == "go.mod"
        || name.ends_with(".lean")
        || name.ends_with(".prisma")
        || is_play_routes(rel)
        || is_yesod_routes(rel)
        || sql::is_models_file(rel)
}

/// Whether `rel` is a Yesod application's routes file: `config/routes`, or
/// one named `*.yesodroutes`.
pub(crate) fn is_yesod_routes(rel: &str) -> bool {
    let rel = rel.replace('\\', "/");
    rel == "config/routes" || rel.ends_with("/config/routes") || rel.ends_with(".yesodroutes")
}

/// Whether `rel` is a Play application's routes file: `conf/routes`, or a
/// sub-router's `conf/api.routes`.
pub(crate) fn is_play_routes(rel: &str) -> bool {
    let rel = rel.replace('\\', "/");
    let name = rel.rsplit('/').next().unwrap_or(&rel);
    let in_conf = rel == format!("conf/{name}") || rel.ends_with(&format!("/conf/{name}"));
    in_conf && (name == "routes" || name.ends_with(".routes"))
}

/// Every map of `files` (under `root`), none empty.
pub fn build(_root: &Path, files: &[FileEntry]) -> Vec<ProjectMap> {
    build_from(&Corpus::read(files))
}

/// Every map of `corpus`, none empty, in the order they are listed.
pub fn build_from(corpus: &Corpus) -> Vec<ProjectMap> {
    let extractors: &[fn(&Corpus) -> Vec<ProjectMap>] = &[
        sql::maps,
        routes::maps,
        frameworks::maps,
        python::maps,
        go::maps,
        js::maps,
        rust::maps,
        cfamily::maps,
        oop::maps,
        erlang::maps,
        elixir::maps,
        haskell::maps,
        scala::maps,
        zig::maps,
        ruby::maps,
        dart::maps,
        lean::maps,
    ];
    extractors
        .iter()
        .flat_map(|extract| {
            // How long each took, for a reader of a live run
            // (`CLEW_TEST_MAP_TIMES`).
            #[cfg(test)]
            let started = std::time::Instant::now();
            let maps = extract(corpus);
            #[cfg(test)]
            if std::env::var_os("CLEW_TEST_MAP_TIMES").is_some() {
                let ids: Vec<&str> = maps.iter().map(|m| m.id.as_str()).collect();
                println!("{ids:?}: {:?}", started.elapsed());
            }
            maps
        })
        .filter(|map| !map.nodes.is_empty())
        .collect()
}

// -- building a map -------------------------------------------------------------

/// A map being built: nodes found by a key (each node once, however often it
/// is met), edges once each.
pub struct MapBuilder {
    map: ProjectMap,
    by_key: HashMap<(String, String), usize>,
    edges: std::collections::HashSet<(usize, usize, String)>,
    /// Nodes left out past [`MAX_NODES`].
    dropped: usize,
}

impl MapBuilder {
    pub fn new(id: &str, title: &str, description: &str) -> MapBuilder {
        MapBuilder {
            map: ProjectMap {
                id: id.into(),
                title: title.into(),
                description: description.into(),
                nodes: Vec::new(),
                edges: Vec::new(),
            },
            by_key: HashMap::new(),
            edges: Default::default(),
            dropped: 0,
        }
    }

    /// The node of `kind` known as `key`, made if new — `label` what it
    /// shows. A node met first only by name (a referenced table) takes the
    /// place it is defined at, when it is met there.
    pub fn node(&mut self, kind: &str, key: &str, label: &str) -> Option<usize> {
        let id = (kind.to_string(), key.to_string());
        if let Some(&at) = self.by_key.get(&id) {
            return Some(at);
        }
        if self.map.nodes.len() >= MAX_NODES {
            self.dropped += 1;
            return None;
        }
        self.map.nodes.push(MapNode {
            label: label.into(),
            kind: kind.into(),
            ..Default::default()
        });
        let at = self.map.nodes.len() - 1;
        self.by_key.insert(id, at);
        Some(at)
    }

    /// The node `at`'s place: `file` and `line`, when it has none yet.
    pub fn place(&mut self, at: Option<usize>, file: &str, line: usize) {
        if let Some(node) = at.and_then(|at| self.map.nodes.get_mut(at))
            && node.file.is_empty()
        {
            node.file = file.into();
            node.line = line;
        }
    }

    /// The node `at`'s detail, replaced.
    pub fn detail(&mut self, at: Option<usize>, detail: impl Into<String>) {
        if let Some(node) = at.and_then(|at| self.map.nodes.get_mut(at)) {
            node.detail = detail.into();
        }
    }

    /// A line added to the node `at`'s detail.
    pub fn add_detail(&mut self, at: Option<usize>, line: &str) {
        if let Some(node) = at.and_then(|at| self.map.nodes.get_mut(at)) {
            if !node.detail.is_empty() {
                node.detail.push('\n');
            }
            node.detail.push_str(line);
        }
    }

    /// The map named for whose it is: `Database schema (db/tenant)`.
    pub fn title_for(&mut self, whose: &str) {
        self.map.title = format!("{} ({whose})", self.map.title);
    }

    /// The node `at`'s fields, replaced.
    pub fn fields(&mut self, at: Option<usize>, fields: Vec<MapField>) {
        if let Some(node) = at.and_then(|at| self.map.nodes.get_mut(at)) {
            node.fields = fields;
        }
    }

    /// The node `at`, as it is now.
    pub fn get(&self, at: usize) -> Option<&MapNode> {
        self.map.nodes.get(at)
    }

    /// The nodes of `kind` that share a label, each told from the others
    /// by where its file is, as two components of one name are
    /// ([`js::components::labels`]): `PAGE / (web)` and `PAGE / (admin)`.
    /// One defined in no file keeps its label: nothing tells it apart.
    pub fn tell_apart(&mut self, kind: &str) {
        let at: Vec<usize> = (0..self.map.nodes.len())
            .filter(|&i| self.map.nodes[i].kind == kind && !self.map.nodes[i].file.is_empty())
            .collect();
        let named: Vec<(&str, &str)> = at
            .iter()
            .map(|&i| {
                let node = &self.map.nodes[i];
                (node.label.as_str(), node.file.as_str())
            })
            .collect();
        let labels = js::components::labels(&named);
        for (&i, label) in at.iter().zip(labels) {
            self.map.nodes[i].label = label;
        }
    }

    /// An arrow `from` → `to`, once.
    pub fn edge(&mut self, from: Option<usize>, to: Option<usize>, label: &str) {
        self.edge_joining(from, to, label, Vec::new());
    }

    /// An arrow `from` → `to` joining `fields` (each `(from's, to's)`, by
    /// index), once; a pair naming a field its node does not have is left
    /// out.
    pub fn edge_joining(
        &mut self,
        from: Option<usize>,
        to: Option<usize>,
        label: &str,
        fields: Vec<(usize, usize)>,
    ) {
        let (Some(from), Some(to)) = (from, to) else {
            return;
        };
        let (n_from, n_to) = (
            self.map.nodes[from].fields.len(),
            self.map.nodes[to].fields.len(),
        );
        let fields = fields
            .into_iter()
            .filter(|&(a, b)| a < n_from && b < n_to)
            .collect();
        if self.edges.insert((from, to, label.to_string())) {
            self.map.edges.push(MapEdge {
                from,
                to,
                label: label.into(),
                fields,
            });
        }
    }

    pub fn is_empty(&self) -> bool {
        self.map.nodes.is_empty()
    }

    /// The map — none when it found nothing. Nodes are left in the order
    /// they were found.
    pub fn finish(mut self) -> Option<ProjectMap> {
        if self.map.nodes.is_empty() {
            return None;
        }
        if self.dropped > 0 {
            self.map.description = format!(
                "{} (showing the first {MAX_NODES} of {})",
                self.map.description,
                MAX_NODES + self.dropped
            );
        }
        Some(self.map)
    }
}

// -- reading code ----------------------------------------------------------------

/// The text of `node` in `source`.
pub fn text<'a>(node: Node<'_>, source: &'a str) -> &'a str {
    source.get(node.byte_range()).unwrap_or("")
}

/// The 1-based line `node` starts on.
pub fn line(node: Node<'_>) -> usize {
    node.start_position().row + 1
}

/// The 1-based line of byte `offset` in `source`.
pub fn line_at(source: &str, offset: usize) -> usize {
    source
        .get(..offset.min(source.len()))
        .map_or(0, |s| s.bytes().filter(|b| *b == b'\n').count())
        + 1
}

/// Every node under `root` (itself included), depth first, in source order.
pub fn walk(root: Node<'_>, mut each: impl FnMut(Node<'_>)) {
    let mut cursor = root.walk();
    loop {
        each(cursor.node());
        if cursor.goto_first_child() {
            continue;
        }
        loop {
            if cursor.goto_next_sibling() {
                break;
            }
            if !cursor.goto_parent() || cursor.node() == root {
                return;
            }
        }
    }
}

/// The nodes of `kind` under `root`.
pub fn all_of<'t>(root: Node<'t>, kind: &str) -> Vec<Node<'t>> {
    let mut out = Vec::new();
    let mut cursor = root.walk();
    loop {
        let node = cursor.node();
        if node.kind() == kind {
            out.push(node);
        }
        if cursor.goto_first_child() {
            continue;
        }
        loop {
            if cursor.goto_next_sibling() {
                break;
            }
            if !cursor.goto_parent() || cursor.node() == root {
                return out;
            }
        }
    }
}

/// The first ancestor of `node` of any of `kinds`.
pub fn ancestor<'t>(node: Node<'t>, kinds: &[&str]) -> Option<Node<'t>> {
    let mut at = node.parent();
    while let Some(n) = at {
        if kinds.contains(&n.kind()) {
            return Some(n);
        }
        at = n.parent();
    }
    None
}

/// A string literal's text without its quotes (and a Python/JS prefix),
/// escapes left as written; `None` for what is not a plain literal.
pub fn unquote(literal: &str) -> Option<String> {
    let s = literal.trim();
    let s = s.trim_start_matches(['r', 'b', 'u', 'R', 'B', 'U', 'f', 'F', '@']);
    for quote in ["\"\"\"", "'''", "\"", "'", "`"] {
        if let Some(inner) = s.strip_prefix(quote).and_then(|r| r.strip_suffix(quote))
            && !(quote == "`" && inner.contains("${"))
        {
            return Some(inner.to_string());
        }
    }
    None
}

/// The last name of a qualified one (`a.b::C` → `C`).
pub fn last_name(reference: &str) -> String {
    reference
        .rsplit(['.', ':', '\\', '/'])
        .next()
        .unwrap_or(reference)
        .trim()
        .to_string()
}

/// A word of identifier characters and dashes (a kebab-case tag), at the
/// front of `s`.
pub fn ident_dash(s: &str) -> &str {
    let end = s
        .char_indices()
        .find(|(_, c)| !(c.is_alphanumeric() || *c == '_' || *c == '-'))
        .map_or(s.len(), |(i, _)| i);
    &s[..end]
}

/// A word made of identifier characters, starting at the front of `s`.
pub fn ident(s: &str) -> &str {
    let end = s
        .char_indices()
        .find(|(_, c)| !(c.is_alphanumeric() || *c == '_'))
        .map_or(s.len(), |(i, _)| i);
    &s[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every map of a real project (`CLEW_TEST_PROJECT=path`) as Clew builds
    /// it, printed for a reader to check against the project: each map's
    /// nodes with their places and its arrows, and how long each took.
    #[test]
    #[ignore = "reads a project (CLEW_TEST_PROJECT=path); run explicitly"]
    fn live_a_projects_maps() {
        let root = std::path::PathBuf::from(
            std::env::var("CLEW_TEST_PROJECT").expect("CLEW_TEST_PROJECT names a folder"),
        );
        let only = std::env::var("CLEW_TEST_MAP").unwrap_or_default();
        let scanned = crate::fs_scan::scan(root);
        let started = std::time::Instant::now();
        let corpus = Corpus::read(&scanned.files);
        println!(
            "read {} files in {:?}",
            scanned.files.len(),
            started.elapsed()
        );
        let started = std::time::Instant::now();
        let built = build_from(&corpus);
        println!("built {} maps in {:?}", built.len(), started.elapsed());
        // Built again, each is the same, its nodes in the same order: where
        // its drawing starts them out.
        for _ in 0..3 {
            for (again, first) in build_from(&corpus).iter().zip(&built) {
                assert!(again == first, "{} came out another way", first.id);
            }
        }
        for m in &built {
            assert!(m.is_well_formed(), "{}", m.id);
            println!(
                "== {} ({}): {} nodes, {} arrows",
                m.title,
                m.id,
                m.nodes.len(),
                m.edges.len()
            );
            if !only.is_empty() && !m.id.starts_with(&only) {
                continue;
            }
            for n in m.nodes.iter().take(80) {
                println!("  [{}] {} ({}:{})", n.kind, n.label, n.file, n.line);
                for line in n.detail.lines().take(4) {
                    println!("      - {line}");
                }
            }
            for e in m.edges.iter().take(120) {
                println!(
                    "  {} -> {} : {}",
                    m.nodes[e.from].label, m.nodes[e.to].label, e.label
                );
            }
        }
    }

    #[test]
    fn a_map_holds_each_node_and_edge_once() {
        let mut map = MapBuilder::new("t", "Test", "how to read it");
        let users = map.node("table", "users", "users");
        let orders = map.node("table", "orders", "orders");
        assert_eq!(
            map.node("table", "users", "users"),
            users,
            "found again by key"
        );
        let other = map.node("view", "users", "users");
        assert_ne!(other, users, "a key is per kind");
        map.place(users, "db.sql", 3);
        map.place(users, "other.sql", 9);
        map.edge(orders, users, "user_id");
        map.edge(orders, users, "user_id");
        map.edge(orders, users, "buyer_id");
        map.edge(orders, None, "nowhere");
        map.add_detail(users, "id");
        map.add_detail(users, "name");
        let map = map.finish().unwrap();
        assert_eq!(map.nodes.len(), 3);
        assert_eq!(
            (map.nodes[0].file.as_str(), map.nodes[0].line),
            ("db.sql", 3),
            "the first place stays"
        );
        assert_eq!(map.nodes[0].detail, "id\nname");
        assert_eq!(map.edges.len(), 2);
        assert!(map.is_well_formed());
        assert!(MapBuilder::new("e", "Empty", "").finish().is_none());
    }

    #[test]
    fn a_map_past_its_cap_says_how_much_it_left_out() {
        let mut map = MapBuilder::new("big", "Big", "nodes");
        for i in 0..MAX_NODES + 5 {
            map.node("n", &i.to_string(), "n");
        }
        let map = map.finish().unwrap();
        assert_eq!(map.nodes.len(), MAX_NODES);
        assert!(
            map.description.contains(&format!("of {}", MAX_NODES + 5)),
            "{}",
            map.description
        );
    }

    #[test]
    fn the_corpus_reads_text_files_and_leaves_the_rest() {
        let dir = crate::testutil::TempDir::new("maps-corpus");
        std::fs::write(dir.join("a.sql"), "create table t (id int);").unwrap();
        std::fs::write(dir.join("b.bin"), b"\x00\x01").unwrap();
        std::fs::write(dir.join("c.py"), "x = 1\x00").unwrap();
        std::fs::write(dir.join("App.vue"), "<template><Child/></template>").unwrap();
        std::fs::write(dir.join("notes.txt"), "plain").unwrap();
        let entries: Vec<FileEntry> = ["a.sql", "b.bin", "c.py", "App.vue", "notes.txt", "gone.rs"]
            .iter()
            .map(|rel| FileEntry {
                abs: dir.join(rel),
                rel: rel.to_string(),
            })
            .collect();
        let corpus = Corpus::read(&entries);
        let rels: Vec<&str> = corpus.files.iter().map(|s| s.rel.as_str()).collect();
        assert_eq!(rels, ["App.vue", "a.sql"]);
        assert_eq!(corpus.get("a.sql").unwrap().lang, Some(Lang::Sql));
        assert_eq!(corpus.get("App.vue").unwrap().lang, Some(Lang::Vue));
    }

    #[test]
    fn code_is_read_by_its_parse_tree() {
        let corpus = Corpus::of(&[("a.py", "def f():\n    return g('x')\n")]);
        let source = &corpus.files[0];
        let tree = source.tree().unwrap();
        let calls = all_of(tree.root_node(), "call");
        assert_eq!(calls.len(), 1);
        assert_eq!(text(calls[0], &source.text), "g('x')");
        assert_eq!(line(calls[0]), 2);
        let def = ancestor(calls[0], &["function_definition"]).unwrap();
        assert_eq!(line(def), 1);
        let mut kinds = 0;
        walk(tree.root_node(), |_| kinds += 1);
        assert!(kinds > 5);
        assert_eq!(line_at("a\nb\nc", 2), 2);
        assert_eq!(unquote("'x'").as_deref(), Some("x"));
        assert_eq!(unquote("r\"a\\b\"").as_deref(), Some("a\\b"));
        assert_eq!(unquote("`/u/${id}`"), None);
        assert_eq!(unquote("name"), None);
        assert_eq!(ident("user_id) x"), "user_id");
    }
}
