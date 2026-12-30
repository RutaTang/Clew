//! Raw-import extraction: the import specifiers a file writes down, read off
//! its syntax tree. Pure per file and cacheable — this is the *extraction*
//! half of the import graph; *resolution* (mapping specifiers onto the
//! project's file set) stays in the client, since it is a pure computation
//! over the file list.
//!
//! Lives in clew-core so both the client's local indexer and the server's
//! project-symbol snapshot extract identically — a remote client receives
//! these over the protocol instead of reading remote-pathed files off its
//! own disk.

use std::path::Path;

use streaming_iterator::StreamingIterator;
use tree_sitter::{Node, Query, QueryCursor, Tree};

use crate::highlight::{Lang, QueryCache, QueryError};

/// One import as written in a file, before resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawImport {
    /// The specifier text, normalized per language: a Rust `use` path
    /// (`crate::lsp::client` — a grouped `use a::{b, c}` yields one entry per
    /// path it names; a glob keeps its `::*` and a re-export is prefixed
    /// `pub `, see [`crate::rustscope::RustUse`]), a Python dotted/relative
    /// module (`os.path`, `.sibling`; `from . import views` names `.:views`,
    /// see [`PY_NAME_SEP`]), a JS/TS specifier (`./util`, `react`, including
    /// `require()` and dynamic `import()` of a literal), a Go import path, a
    /// Lean or Haskell module (`Mathlib.Data.Nat.Basic`, `Data.Map`), a Java
    /// import (`a.b.C`, `a.b.*`, a static one's member `a.b.C.m`), a C#
    /// `using`'s namespace or type (`A.B`, its alias and `static` dropped), a
    /// PHP name (`A\B\C`, one per entry of a group) or `require`d path
    /// (`x.php`; `__DIR__ . '/x.php'` is `__DIR__/x.php`), a Ruby `require`
    /// (`x`; a `require_relative` is the relative path `./x`), an Erlang
    /// module (`-behaviour`, `-import`) or header (`x.hrl`; an `-include_lib`
    /// is prefixed [`ERLANG_LIB`]), or a Zig `@import` (`x.zig`, `std`).
    pub module: String,
    /// 1-based line of the statement (for navigation).
    pub line: usize,
    /// A declaration rather than an import. Rust `mod x;` — `module` is a
    /// submodule name to resolve to a sibling file, not a scoped path. Java
    /// `package a.b;` and C# `namespace A.B` — `module` is the package or
    /// namespace the file declares itself part of (a nested C# namespace by
    /// its full name): no edge of its own, but what the importer's own Java
    /// imports and other files' C# `using`s resolve against.
    pub is_mod_decl: bool,
}

/// The language a file's imports are read as: the one its code is
/// ([`crate::highlight::detect`]), and Markdown, whose links are its
/// imports and which is no language there ([`crate::markdown`]).
pub fn language_of(path: &std::path::Path) -> Option<&'static str> {
    if crate::markdown::is_markdown(path) {
        return Some(crate::markdown::MARKDOWN);
    }
    crate::highlight::detect(path)
}

/// Extract the raw imports from one file's `source`. Returns an empty list for
/// languages without an import model or when parsing fails. Blocking; run off
/// the UI thread.
pub fn imports_of(source: &str, lang: &str) -> Vec<RawImport> {
    let Some((lang, source)) = crate::highlight::read_as(lang, source) else {
        return Vec::new();
    };
    let source = &*source;
    // Fetch (or compile) the query first, so a language without an import
    // model is not parsed at all.
    if !is_web_page_or_style(lang) && !lang.is_document() && import_query(lang).is_err() {
        return Vec::new();
    }
    let Some(tree) = crate::highlight::parse(source, lang) else {
        return Vec::new();
    };
    imports_in(&tree, source, lang)
}

/// The imports of an already-parsed file (`tree` is `source` parsed with
/// `lang`'s grammar), for callers that derive several facts from one parse.
pub fn imports_in(tree: &Tree, source: &str, lang: Lang) -> Vec<RawImport> {
    let root = tree.root_node();
    match lang {
        Lang::Html => return html_imports(root, source),
        Lang::Css | Lang::Scss | Lang::Less => return style_imports(root, source),
        Lang::Latex | Lang::Bibtex | Lang::Typst => {
            return crate::passages::read(source, tree, lang).imports;
        }
        _ => {}
    }
    let Ok(query) = import_query(lang) else {
        return Vec::new();
    };
    match lang {
        Lang::Rust => rust_imports(root, source, query, Lang::Rust),
        // Rust's `use` and `mod` lines, and what its ghost code takes from
        // AnTT ([`crate::rattle::imports`]).
        Lang::Rattle => crate::rattle::imports(root, source, query),
        Lang::Antt => crate::antt::imports(root, source),
        Lang::Python => python_imports(root, source, query),
        Lang::JavaScript | Lang::TypeScript | Lang::Tsx => js_imports(root, source, query),
        Lang::Go => path_imports(root, source, query),
        Lang::Dart => dart_imports(root, source, query),
        Lang::Lean => lean_imports(root, source, query),
        Lang::Java => java_imports(root, source, query),
        Lang::CSharp => csharp_imports(root, source, query),
        Lang::Php => php_imports(root, source, query),
        Lang::Ruby => ruby_imports(root, source, query),
        Lang::Erlang => erlang_imports(root, source, query),
        Lang::Haskell => haskell_imports(root, source, query),
        Lang::Zig => zig_imports(root, source, query),
        Lang::Kotlin => kotlin_imports(root, source, query),
        Lang::Scala => scala_imports(root, source, query),
        Lang::Elixir => elixir_imports(root, source, query),
        Lang::Dafny => dafny_imports(root, source, query),
        Lang::Solidity => crate::solidity::imports(root, source, query),
        // Read off the calls that load code ([`crate::lua::imports`]).
        Lang::Lua => crate::lua::imports(root, source),
        Lang::Swift => swift_imports(root, source, query),
        Lang::C | Lang::Cpp => c_includes(root, source, query),
        Lang::Bash => bash_imports(root, source, query),
        // Blood has no imports: a file says the namespaces it is in, and
        // names another's item by its path ([`crate::blood::imports`]).
        Lang::Blood => crate::blood::imports(root, source),
        Lang::Json
        | Lang::Yaml
        | Lang::Toml
        | Lang::Html
        | Lang::Css
        | Lang::Scss
        | Lang::Less
        | Lang::Vue
        | Lang::Svelte
        | Lang::Astro
        | Lang::Sql
        | Lang::Latex
        | Lang::Bibtex
        | Lang::Typst => Vec::new(),
    }
}

/// The import query for `lang`, compiled once per process; `Unsupported` for
/// a language without an import model.
pub fn import_query(lang: Lang) -> Result<&'static Query, QueryError> {
    static QUERIES: QueryCache = QueryCache::new("import");
    QUERIES.get(lang, || match lang {
        Lang::Rust | Lang::Rattle => Some(RUST_QUERY),
        Lang::Antt => Some(crate::antt::IMPORT_QUERY),
        Lang::Python => Some(PYTHON_QUERY),
        Lang::JavaScript => Some(JS_QUERY),
        Lang::TypeScript | Lang::Tsx => Some(TS_QUERY),
        Lang::Go => Some(GO_QUERY),
        Lang::Dart => Some(DART_QUERY),
        Lang::Lean => Some(LEAN_QUERY),
        Lang::Java => Some(JAVA_QUERY),
        Lang::CSharp => Some(CSHARP_QUERY),
        Lang::Php => Some(PHP_QUERY),
        Lang::Ruby => Some(RUBY_QUERY),
        Lang::Erlang => Some(ERLANG_QUERY),
        Lang::Haskell => Some(HASKELL_QUERY),
        Lang::Zig => Some(ZIG_QUERY),
        Lang::Kotlin => Some(KOTLIN_QUERY),
        Lang::Scala => Some(SCALA_QUERY),
        Lang::Elixir => Some(ELIXIR_QUERY),
        Lang::Dafny => Some(DAFNY_QUERY),
        Lang::Solidity => Some(crate::solidity::IMPORT_QUERY),
        Lang::Lua => Some(crate::lua::IMPORT_QUERY),
        Lang::Swift => Some(SWIFT_QUERY),
        Lang::C | Lang::Cpp => Some(C_QUERY),
        Lang::Bash => Some(BASH_QUERY),
        Lang::Blood => Some(crate::blood::IMPORT_QUERY),
        Lang::Json
        | Lang::Yaml
        | Lang::Toml
        | Lang::Html
        | Lang::Css
        | Lang::Scss
        | Lang::Less
        | Lang::Vue
        | Lang::Svelte
        | Lang::Astro
        | Lang::Sql
        | Lang::Latex
        | Lang::Bibtex
        | Lang::Typst => None,
    })
}

/// Byte cap for a project metadata file (`go.mod`, `pubspec.yaml`,
/// `composer.json`, a `.cabal` file, `package.yaml`). Each ships with the
/// repository, so its size and type are attacker-chosen, and each is read
/// automatically on every project open — a `go.mod -> /dev/zero` would
/// otherwise read until the process died. Real ones are a few KB.
const MAX_METADATA_BYTES: u64 = 1024 * 1024;

/// The `module` line from a project root's `go.mod`, if any. Shared so the
/// server can ship it to a remote client (whose resolver must not read the
/// remote-pathed file off the local disk).
///
/// Read through the bounded, plain-file-only reader: this file is part of the
/// repository (see [`MAX_METADATA_BYTES`]). A file that is a symlink, a FIFO,
/// a device, or over the cap simply reads as "no module declared", which
/// degrades import resolution instead of hanging the open.
pub fn read_go_module(root: &Path) -> Option<String> {
    let text = crate::statefile::read_capped(&root.join("go.mod"), MAX_METADATA_BYTES)?;
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("module ") {
            return Some(rest.trim().to_string());
        }
    }
    None
}

/// The package `name:` from `pubspec.yaml` — a top-level (unindented) key, so a
/// nested `name:` under `dependencies:` isn't mistaken for it. Bounded and
/// plain-file-only for the same reason as [`read_go_module`].
pub fn read_dart_package(root: &Path) -> Option<String> {
    read_pubspec_name(&root.join("pubspec.yaml"))
}

/// The package name the `pubspec.yaml` at `path` gives (`name: shelf`).
pub fn read_pubspec_name(path: &Path) -> Option<String> {
    let text = crate::statefile::read_capped(path, MAX_METADATA_BYTES)?;
    for line in text.lines() {
        if line.starts_with(char::is_whitespace) {
            continue;
        }
        if let Some(rest) = line.strip_prefix("name:") {
            let name = rest.trim().trim_matches(['"', '\'']);
            if !name.is_empty() {
                return Some(name.to_string());
            }
        }
    }
    None
}

/// The PSR-4 autoload map of the `composer.json` at `path`, `autoload` and
/// `autoload-dev` alike: each namespace prefix (`App\`, without a leading
/// backslash; empty for a fallback directory) with the directories its
/// classes live under, relative to the file's own directory, in the order
/// they are searched. The prefixes of a section come sorted, not in file
/// order: which one applies is the resolver's to decide, the longest first.
/// Bounded and plain-file-only for the same reason as [`read_go_module`]; a
/// file that is not there, not read or not JSON maps nothing.
pub fn read_composer_psr4(path: &Path) -> Vec<(String, Vec<String>)> {
    let Some(text) = crate::statefile::read_capped(path, MAX_METADATA_BYTES) else {
        return Vec::new();
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for section in ["autoload", "autoload-dev"] {
        let Some(map) = json
            .get(section)
            .and_then(|s| s.get("psr-4"))
            .and_then(|m| m.as_object())
        else {
            continue;
        };
        for (prefix, dirs) in map {
            // One directory, or several searched in order.
            let dirs: Vec<String> = match dirs {
                serde_json::Value::String(dir) => vec![dir.clone()],
                serde_json::Value::Array(dirs) => dirs
                    .iter()
                    .filter_map(|d| d.as_str().map(str::to_string))
                    .collect(),
                _ => continue,
            };
            out.push((prefix.trim_start_matches('\\').to_string(), dirs));
        }
    }
    out
}

/// Most manifests of one kind (`composer.json`, Haskell package
/// descriptions) [`source_manifests`] reads: a monorepo has one per package,
/// a pathological tree thousands. The shallowest are kept.
pub const MAX_MANIFESTS: usize = 64;

/// A Haskell package description's file name: a `.cabal` file or hpack's
/// `package.yaml`.
pub fn is_haskell_manifest(name: &str) -> bool {
    name == "package.yaml" || (name.ends_with(".cabal") && name.len() > ".cabal".len())
}

/// Whether a project file (by rel) bears on [`source_manifests`]: a manifest
/// it reads, or a source file of a language whose manifests it reads only
/// when the project has one.
pub fn bears_on_manifests(rel: &str) -> bool {
    let name = rel.rsplit(['/', '\\']).next().unwrap_or(rel);
    name == "composer.json"
        || name == "package.json"
        || name == "Cargo.toml"
        || name == "pyproject.toml"
        || name == "build.zig"
        || name == "pubspec.yaml"
        || name == crate::antt::PROJECT_FILE
        || crate::rattle::is_build_file(name)
        || is_lakefile(name)
        || is_haskell_manifest(name)
        || [".php", ".hs", ".lhs", ".lean", ".rt", ".antt"]
            .iter()
            .any(|ext| name.ends_with(ext))
}

/// What the project's package manifests, among its files `rels`, say of
/// where its sources are: each `composer.json`'s PSR-4 map when the project
/// has PHP, each Haskell package description's source directories when it
/// has Haskell — only then, as `package.yaml` is pnpm's file too; each Cargo
/// package's targets, each `pyproject.toml`'s Python source roots, and
/// the modules each `build.zig` names ([`read_zig_modules`]). The
/// shallowest [`MAX_MANIFESTS`] of each kind ([`MAX_CARGO_MANIFESTS`] of
/// Cargo's: a workspace has one per crate), read bounded and plain-file-only,
/// where the files live.
pub fn source_manifests<S: AsRef<str>>(root: &Path, rels: &[S]) -> clew_protocol::SourceManifests {
    let rels: Vec<&str> = rels.iter().map(AsRef::as_ref).collect();
    let has = |exts: &[&str]| rels.iter().any(|r| exts.iter().any(|ext| r.ends_with(ext)));
    let picked_up_to = |is_manifest: &dyn Fn(&str) -> bool, most: usize| {
        let mut found: Vec<&str> = rels
            .iter()
            .copied()
            .filter(|r| is_manifest(r.rsplit(['/', '\\']).next().unwrap_or(r)))
            .collect();
        found.sort_by_key(|r| (r.split(['/', '\\']).count(), *r));
        found.truncate(most);
        found
    };
    let picked = |is_manifest: &dyn Fn(&str) -> bool| picked_up_to(is_manifest, MAX_MANIFESTS);
    let mut out = clew_protocol::SourceManifests::default();
    if has(&[".php"]) {
        for rel in picked(&|name| name == "composer.json") {
            let map = read_composer_psr4(&root.join(rel));
            if !map.is_empty() {
                out.psr4.push((rel.to_string(), map));
            }
        }
    }
    if has(&[".hs", ".lhs"]) {
        for rel in picked(&is_haskell_manifest) {
            let path = root.join(rel);
            let dirs = match rel.ends_with("package.yaml") {
                true => read_hpack_source_dirs(&path),
                false => read_cabal_source_dirs(&path),
            };
            out.haskell.push((rel.to_string(), dirs));
        }
    }
    for rel in picked_up_to(&|name| name == "Cargo.toml", MAX_CARGO_MANIFESTS) {
        if let Some(package) = read_cargo_package(&root.join(rel)) {
            out.cargo.push((rel.to_string(), package));
        }
    }
    for rel in picked(&|name| name == "pyproject.toml") {
        let roots = read_python_source_roots(&root.join(rel));
        if !roots.is_empty() {
            out.python.push((rel.to_string(), roots));
        }
    }
    // Each Dart package's name — a pubspec is Dart's alone (or Flutter's).
    for rel in picked_up_to(&|name| name == "pubspec.yaml", MAX_CARGO_MANIFESTS) {
        if let Some(name) = read_pubspec_name(&root.join(rel)) {
            out.dart.push((rel.to_string(), name));
        }
    }
    // A build.zig is itself Zig: where there is one, there is Zig. Each is
    // listed, naming modules or not: its files see its names alone.
    for rel in picked(&|name| name == "build.zig") {
        out.zig
            .push((rel.to_string(), read_zig_modules(&root.join(rel))));
    }
    if has(&[".lean"]) {
        for rel in picked(&is_lakefile) {
            out.lean
                .push((rel.to_string(), read_lake_src_dirs(&root.join(rel))));
        }
    }
    // Read whatever the project's languages: only a JavaScript project has
    // them, and a project's first script is no reason to read them all
    // again at every save of one.
    for rel in picked_up_to(&|name| name == "package.json", MAX_CARGO_MANIFESTS) {
        if let Some(package) = read_js_package(&root.join(rel)) {
            out.js.push((rel.to_string(), package));
        }
    }
    // The files a Rattle project links into place (its own repository
    // does, by the hundred), Rust ones among them: its tools are Rust.
    if has(&[".rt", ".antt"]) {
        let listed: std::collections::HashSet<&str> = rels.iter().copied().collect();
        out.links = crate::fs_scan::file_links(root, LINKED_INTO_PLACE, &listed);
    }
    // A Bazel package is read where it holds Rattle code: a `.rt` file of
    // its own, or below its `src/` — one linked there too — and where it is
    // the nearest above a `.rt` file and its rules name a crate there (a
    // crate's root may be in a folder of its own: `root = "shapes/lib.rt"`).
    // (Bazel builds much else.)
    if has(&[".rt"]) {
        let is_build = |name: &str| crate::rattle::is_build_file(name);
        let all = picked_up_to(&is_build, usize::MAX);
        let packages: std::collections::HashSet<&str> =
            all.iter().map(|rel| folder_of(rel)).collect();
        let mut holding: std::collections::HashSet<&str> = std::collections::HashSet::new();
        let mut above: std::collections::HashSet<&str> = std::collections::HashSet::new();
        let linked = out.links.iter().map(|(place, _)| place.as_str());
        for rel in rels
            .iter()
            .copied()
            .chain(linked)
            .filter(|r| r.ends_with(".rt"))
        {
            let dir = folder_of(rel);
            holding.insert(dir);
            let mut at = dir;
            loop {
                if packages.contains(at) {
                    above.insert(at);
                    break;
                }
                if at.is_empty() {
                    break;
                }
                at = folder_of(at);
            }
            let above_src = match dir.rfind("/src") {
                Some(at) if dir[at + 4..].is_empty() || dir[at + 4..].starts_with('/') => {
                    Some(&dir[..at])
                }
                _ if dir == "src" || dir.starts_with("src/") => Some(""),
                _ => None,
            };
            holding.extend(above_src);
        }
        let held = all.into_iter().filter(|rel| {
            let dir = folder_of(rel);
            holding.contains(dir) || above.contains(dir)
        });
        for rel in held.take(MAX_RATTLE_MANIFESTS) {
            let Some(text) = crate::statefile::read_capped(&root.join(rel), MAX_METADATA_BYTES)
            else {
                continue;
            };
            let package = crate::rattle::package(&text);
            // One that is only above the code is read for the crates it
            // names there.
            let names_a_crate = !package.libraries.is_empty()
                || package.programs.iter().any(|(_, root)| root.is_some());
            if holding.contains(folder_of(rel)) || names_a_crate {
                out.rattle.push((rel.to_string(), package));
            }
        }
    }
    if has(&[".antt"]) {
        let is_project = |name: &str| name == crate::antt::PROJECT_FILE;
        let top = root.canonicalize().ok();
        for rel in picked_up_to(&is_project, MAX_RATTLE_MANIFESTS) {
            let text = crate::statefile::read_capped(&root.join(rel), MAX_METADATA_BYTES);
            if let Some(mut library) = text.as_deref().and_then(crate::antt::library) {
                for (_, path) in &mut library.mounts {
                    let real = top
                        .as_deref()
                        .and_then(|top| real_mount(root, top, folder_of(rel), path));
                    if let Some(real) = real {
                        *path = real;
                    }
                }
                out.antt.push((rel.to_string(), library));
            }
        }
    }
    out
}

/// The folder of the file at `rel`, relative as it is.
fn folder_of(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// Where a library's mount really is, for one written through a link of
/// folders: `path` as the library at `dir` (relative to `root`, whose real
/// place is `top`) writes it, given as the way from `dir` to the folder
/// the link leads to. Rattle's own repository mounts its libraries so
/// (`../../antt/lib`, where `antt` beside it is a link to the folder
/// above); the project's files are listed where they are, not through the
/// link. `None` where the way written is the way it is, where nothing is
/// there, or where it leads out of the project.
fn real_mount(root: &Path, top: &Path, dir: &str, path: &str) -> Option<String> {
    let real = root.join(dir).join(path).canonicalize().ok()?;
    let real = crate::rel_string(real.strip_prefix(top).ok()?);
    let mut written: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
    let above = written.len();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                written.pop()?;
            }
            part => written.push(part),
        }
    }
    (written.join("/") != real).then(|| format!("{}{real}", "../".repeat(above)))
}

/// What a link's name ends in for it to stand for the file it leads to
/// ([`crate::fs_scan::file_links`]): the code that is read by where it
/// stands, in a project that holds Rattle or AnTT.
const LINKED_INTO_PLACE: &[&str] = &[".rt", ".antt", ".rs"];

/// The most Bazel packages read for their Rattle crates, and the most
/// AnTT libraries: Rattle's own repository has some 1,700 of the first, a
/// crate to a folder. Past it a crate goes by its folder's name.
pub const MAX_RATTLE_MANIFESTS: usize = 2048;

/// What the `package.json` at `path` says of the package
/// ([`clew_protocol::JsPackage`]); `None` for one with no name, which no
/// import can name.
pub fn read_js_package(path: &Path) -> Option<clew_protocol::JsPackage> {
    let text = crate::statefile::read_capped(path, MAX_METADATA_BYTES)?;
    js_package(&text)
}

fn js_package(text: &str) -> Option<clew_protocol::JsPackage> {
    use serde_json::Value;
    let json: Value = serde_json::from_str(text).ok()?;
    let name = json.get("name")?.as_str()?.trim().to_string();
    if name.is_empty() {
        return None;
    }
    // Every file a condition object (`{"types": …, "import": …}`) or an
    // array of fallbacks names, in its order.
    fn targets(value: &Value, out: &mut Vec<String>) {
        match value {
            Value::String(s) if plain_relative(s.trim_start_matches("./")) => {
                out.push(s.clone());
            }
            Value::Array(items) => items.iter().for_each(|v| targets(v, out)),
            Value::Object(map) => map.values().for_each(|v| targets(v, out)),
            _ => {}
        }
    }
    let mut exports: Vec<(String, Vec<String>)> = Vec::new();
    match json.get("exports") {
        Some(Value::Object(map)) if map.keys().any(|k| k.starts_with('.')) => {
            for (subpath, value) in map {
                let mut files = Vec::new();
                targets(value, &mut files);
                exports.push((subpath.clone(), files));
            }
        }
        Some(value @ (Value::String(_) | Value::Array(_) | Value::Object(_))) => {
            let mut files = Vec::new();
            targets(value, &mut files);
            exports.push((".".to_string(), files));
        }
        _ => {}
    }
    // The fields older tools read, after what `exports` says of `.`.
    let fields: Vec<String> = ["source", "module", "main", "types", "typings", "svelte"]
        .iter()
        .filter_map(|f| json.get(*f)?.as_str())
        .filter(|s| plain_relative(s.trim_start_matches("./")))
        .map(str::to_string)
        .collect();
    match exports.iter_mut().find(|(subpath, _)| subpath == ".") {
        Some((_, files)) => files.extend(fields),
        None if !fields.is_empty() => exports.insert(0, (".".to_string(), fields)),
        None => {}
    }
    // Its sources before what a build makes of them: a `.ts` file before a
    // `.js`, and anything before `dist/`.
    let built = |f: &str| {
        let f = f.trim_start_matches("./");
        ["dist/", "build/", "out/", "lib/", "esm/", "cjs/"]
            .iter()
            .any(|d| f.starts_with(d))
    };
    let source = |f: &str| {
        [".ts", ".tsx", ".mts", ".cts", ".vue", ".svelte"]
            .iter()
            .any(|e| f.ends_with(e))
            && !f.ends_with(".d.ts")
    };
    for (_, files) in &mut exports {
        files.dedup();
        files.sort_by_key(|f| (built(f), !source(f)));
    }
    Some(clew_protocol::JsPackage { name, exports })
}

/// Whether a file name is a Lake package's lakefile.
pub fn is_lakefile(name: &str) -> bool {
    matches!(name, "lakefile.lean" | "lakefile.toml")
}

/// The source directories the lakefile at `path` names for its libraries
/// and executables (`srcDir := "lib"`, `srcDir = "lib"`), relative to its
/// own folder; none for one that names none (its folder is the root). Read
/// as text, bounded: a `lakefile.lean` is a Lean program, not run.
pub fn read_lake_src_dirs(path: &Path) -> Vec<String> {
    let Some(text) = crate::statefile::read_capped(path, 256 * 1024) else {
        return Vec::new();
    };
    let mut dirs = Vec::new();
    for (at, _) in text.match_indices("srcDir") {
        let rest = text[at + "srcDir".len()..].trim_start();
        let rest = rest
            .strip_prefix(":=")
            .or_else(|| rest.strip_prefix('='))
            .map(str::trim_start);
        let Some(literal) = rest.and_then(|r| r.strip_prefix('"')) else {
            continue;
        };
        let Some(close) = literal.find('"') else {
            continue;
        };
        let dir = literal[..close].trim_matches('/').trim_start_matches("./");
        if !dir.is_empty() && !dir.contains("..") && !dirs.iter().any(|d| d == dir) {
            dirs.push(dir.to_string());
        }
    }
    dirs
}

/// The modules the `build.zig` at `path` names: each name code
/// `@import`s a module by (`.imports = &.{ .{ .name = "greet", .module =
/// greet } }`, `addImport("greet", greet)`, `b.addModule("greet", …)`,
/// `addAnonymousImport`, Zig 0.11's `.dependencies` and `addModule`) with
/// the module's root source file where the build gives one of the project's
/// (`b.path("src/greet.zig")`, `.{ .path = "src/greet.zig" }`), relative to
/// the build.zig's folder. A dependency's module (`dep.module("zap")`) or
/// one the build generates (`addOptions`) has no file here: not listed.
/// Read as text, bounded: a build.zig is a Zig program, not run.
pub fn read_zig_modules(path: &Path) -> Vec<(String, String)> {
    crate::statefile::read_capped(path, 256 * 1024)
        .map(|text| zig_modules(&text))
        .unwrap_or_default()
}

fn zig_modules(text: &str) -> Vec<(String, String)> {
    let text = zig_without_comments(text);
    let text = text.as_str();
    // The modules bound to a name in the build (`const greet = b.createModule(…)`).
    let mut vars: std::collections::HashMap<String, String> = Default::default();
    let mut named: Vec<(String, String)> = Vec::new();
    for keyword in ["const ", "var "] {
        for (at, _) in text.match_indices(keyword) {
            let before = text[..at].chars().next_back();
            if before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.') {
                continue;
            }
            let rest = text[at + keyword.len()..].trim_start();
            let end = rest
                .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                .unwrap_or(rest.len());
            let (var, after) = rest.split_at(end);
            // `const x: T = value;`: the value, to its `;`.
            let Some(eq) = after
                .find(['=', ';'])
                .filter(|&i| after.as_bytes()[i] == b'=')
            else {
                continue;
            };
            let value = after[eq + 1..].trim_start();
            let value = zig_statement(value);
            if let Some(file) = zig_module_file(value, &vars) {
                vars.insert(var.to_string(), file);
            }
        }
    }
    // Names given by a call: `addImport("greet", greet)`, `b.addModule("greet", .{ … })`.
    for method in [
        "addImport",
        "addModule",
        "addAnonymousImport",
        "addAnonymousModule",
    ] {
        let call = format!(".{method}(");
        for (at, _) in text.match_indices(&call) {
            let Some(args) = zig_balanced(text, at + call.len() - 1) else {
                continue;
            };
            let args = zig_split(args, b',');
            let (Some(name), Some(module)) = (args.first(), args.get(1)) else {
                continue;
            };
            let Some(name) = zig_string(name) else {
                continue;
            };
            let module = module.trim();
            let file = match zig_struct_body(module) {
                Some(body) => zig_root_file(body),
                None => zig_module_file(module, &vars),
            };
            if let Some(file) = file {
                named.push((name, file));
            }
        }
    }
    // Names given in a struct: `.{ .name = "greet", .module = greet }`.
    for (at, _) in text.match_indices(".{") {
        let Some(body) = zig_balanced(text, at + 1) else {
            continue;
        };
        let (Some(name), Some(module)) = (zig_field(body, "name"), zig_field(body, "module"))
        else {
            continue;
        };
        if let (Some(name), Some(file)) = (zig_string(name), zig_module_file(module, &vars)) {
            named.push((name, file));
        }
    }
    let mut seen = std::collections::HashSet::new();
    named.retain(|(name, _)| seen.insert(name.clone()));
    named.sort();
    named
}

/// The root file of the module `expr` is: a name bound to one, or a
/// `createModule`/`addModule` call's.
fn zig_module_file(expr: &str, vars: &std::collections::HashMap<String, String>) -> Option<String> {
    let expr = expr.trim().trim_start_matches('&');
    if expr.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return vars.get(expr).cloned();
    }
    for method in [".createModule(", ".addModule("] {
        let Some(at) = expr.find(method) else {
            continue;
        };
        // The call itself, not one somewhere in an argument.
        if !expr[..at]
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '.')
        {
            continue;
        }
        let args = zig_balanced(expr, at + method.len() - 1)?;
        let options = zig_split(args, b',').into_iter().last()?;
        return zig_root_file(zig_struct_body(options)?);
    }
    None
}

/// A module's options' root source file, if one of the project's:
/// `.root_source_file = b.path("src/x.zig")` (Zig 0.11's `.source_file`, a
/// `.{ .path = "…" }`).
fn zig_root_file(options: &str) -> Option<String> {
    let value =
        zig_field(options, "root_source_file").or_else(|| zig_field(options, "source_file"))?;
    let value = value.trim();
    let path = if let Some(body) = zig_struct_body(value) {
        zig_string(zig_field(body, "path")?)?
    } else {
        let open = value.find(".path(")? + ".path(".len() - 1;
        let prefix = &value[..open + 1 - ".path(".len()];
        if !prefix
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '.')
        {
            return None;
        }
        zig_string(zig_balanced(value, open)?)?
    };
    let path = path.trim_start_matches("./");
    (!path.is_empty() && !path.starts_with('/') && !path.split('/').any(|p| p == ".."))
        .then(|| path.to_string())
}

/// A struct literal's body (`.{ … }`, without the braces).
fn zig_struct_body(expr: &str) -> Option<&str> {
    let expr = expr.trim();
    let rest = expr.strip_prefix(".{")?;
    let body = zig_balanced(expr, 1)?;
    (rest.len() == body.len() + 1).then_some(body)
}

/// The value a struct literal's body gives `field` (`.field = value`), at
/// its own level.
fn zig_field<'a>(body: &'a str, field: &str) -> Option<&'a str> {
    zig_split(body, b',').into_iter().find_map(|part| {
        let rest = part.trim().strip_prefix('.')?.strip_prefix(field)?;
        rest.trim_start().strip_prefix('=').map(str::trim)
    })
}

/// A string literal's text (`"src/x.zig"`), when `expr` is one alone.
fn zig_string(expr: &str) -> Option<String> {
    let inner = expr.trim().strip_prefix('"')?.strip_suffix('"')?;
    (!inner.contains('"') && !inner.contains('\\')).then(|| inner.to_string())
}

/// What the bracket at `open` (`(`, `{` or `[`) holds, up to its match;
/// strings skipped.
fn zig_balanced(text: &str, open: usize) -> Option<&str> {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (i, &c) in bytes.iter().enumerate().skip(open) {
        if in_string {
            match (escaped, c) {
                (true, _) => escaped = false,
                (false, b'\\') => escaped = true,
                (false, b'"') => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            b'"' => in_string = true,
            b'(' | b'{' | b'[' => depth += 1,
            b')' | b'}' | b']' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return text.get(open + 1..i);
                }
            }
            _ => {}
        }
    }
    None
}

/// `text` up to its statement's end: the first `;` outside brackets and
/// strings, or the bracket closing around it.
fn zig_statement(text: &str) -> &str {
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    for (i, &c) in text.as_bytes().iter().enumerate() {
        if in_string {
            match (escaped, c) {
                (true, _) => escaped = false,
                (false, b'\\') => escaped = true,
                (false, b'"') => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            b'"' => in_string = true,
            b'(' | b'{' | b'[' => depth += 1,
            b')' | b'}' | b']' if depth == 0 => return &text[..i],
            b')' | b'}' | b']' => depth -= 1,
            b';' if depth == 0 => return &text[..i],
            _ => {}
        }
    }
    text
}

/// `text` split at each `sep` outside brackets and strings.
fn zig_split(text: &str, sep: u8) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    let mut start = 0;
    for (i, &c) in text.as_bytes().iter().enumerate() {
        if in_string {
            match (escaped, c) {
                (true, _) => escaped = false,
                (false, b'\\') => escaped = true,
                (false, b'"') => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            b'"' => in_string = true,
            b'(' | b'{' | b'[' => depth += 1,
            b')' | b'}' | b']' => depth -= 1,
            c if c == sep && depth == 0 => {
                parts.push(&text[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    if start < text.len() {
        parts.push(&text[start..]);
    }
    parts.retain(|p| !p.trim().is_empty());
    parts
}

/// Zig source without its `//` comments, nor its multiline string lines
/// (`\\…`), nor character literals (`'"'`), so brackets and quotes count.
fn zig_without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        if line.trim_start().starts_with("\\\\") {
            out.push('\n');
            continue;
        }
        let bytes = line.as_bytes();
        let mut in_string = false;
        let mut escaped = false;
        let mut i = 0;
        while i < bytes.len() {
            let c = bytes[i];
            if in_string {
                match (escaped, c) {
                    (true, _) => escaped = false,
                    (false, b'\\') => escaped = true,
                    (false, b'"') => in_string = false,
                    _ => {}
                }
                out.push(c as char);
                i += 1;
                continue;
            }
            match c {
                b'/' if bytes.get(i + 1) == Some(&b'/') => break,
                b'"' => in_string = true,
                b'\'' => {
                    // A character literal: skipped whole.
                    let close = line[i + 1..]
                        .char_indices()
                        .skip(1)
                        .find(|(_, ch)| *ch == '\'')
                        .map(|(at, _)| i + 1 + at + 1);
                    if let Some(close) = close {
                        out.push_str("' '");
                        i = close;
                        continue;
                    }
                }
                _ => {}
            }
            if c.is_ascii() {
                out.push(c as char);
                i += 1;
            } else {
                let ch = line[i..].chars().next().unwrap_or(' ');
                out.push(ch);
                i += ch.len_utf8();
            }
        }
        out.push('\n');
    }
    out
}

/// Most `Cargo.toml`s [`source_manifests`] reads: more than of any other
/// kind, as a workspace has one per crate and a large one hundreds.
pub const MAX_CARGO_MANIFESTS: usize = 512;

/// What the Cargo manifest at `path` says of its package's targets; `None`
/// for one with no `[package]` (a workspace's own) or none readable. Bounded
/// and plain-file-only for the same reason as [`read_go_module`].
pub fn read_cargo_package(path: &Path) -> Option<clew_protocol::CargoTargets> {
    let text = crate::statefile::read_capped(path, MAX_METADATA_BYTES)?;
    cargo_package(&text)
}

fn cargo_package(text: &str) -> Option<clew_protocol::CargoTargets> {
    let manifest: toml::Table = text.parse().ok()?;
    let name = manifest.get("package")?.get("name")?.as_str()?;
    let lib = manifest.get("lib").and_then(toml::Value::as_table);
    let lib_str = |key: &str| lib.and_then(|l| l.get(key)).and_then(toml::Value::as_str);
    let target_paths = ["bin", "example", "test", "bench"]
        .iter()
        .filter_map(|kind| manifest.get(*kind)?.as_array())
        .flatten()
        .filter_map(|target| target.get("path")?.as_str())
        .filter(|path| plain_relative(path))
        .map(str::to_string)
        .collect();
    Some(clew_protocol::CargoTargets {
        lib_name: lib_str("name").unwrap_or(name).replace('-', "_"),
        lib_path: lib_str("path")
            .filter(|path| plain_relative(path))
            .unwrap_or("src/lib.rs")
            .to_string(),
        target_paths,
    })
}

/// The Python source roots the `pyproject.toml` at `path` names, relative to
/// its directory. Bounded and plain-file-only for the same reason as
/// [`read_go_module`].
pub fn read_python_source_roots(path: &Path) -> Vec<String> {
    crate::statefile::read_capped(path, MAX_METADATA_BYTES)
        .map(|text| python_source_roots(&text))
        .unwrap_or_default()
}

/// Where a `pyproject.toml` says its Python lives, as each tool writes it:
/// setuptools' `packages.find.where` and `package-dir` root, Poetry's
/// packages' `from`, Hatch's wheel packages' folders, PDM's `package-dir`,
/// maturin's `python-source`, pytest's `pythonpath`, Pyright's (and
/// basedpyright's) `extraPaths`, and mypy's `mypy_path`. In the order
/// written, each once; `.` (the file's own folder) is left out, as the
/// project's root is looked in anyway.
fn python_source_roots(text: &str) -> Vec<String> {
    let Ok(manifest) = text.parse::<toml::Table>() else {
        return Vec::new();
    };
    let at = |path: &[&str]| -> Option<&toml::Value> {
        let mut value = manifest.get("tool")?;
        for key in path {
            value = value.get(*key)?;
        }
        Some(value)
    };
    let strings = |value: Option<&toml::Value>| -> Vec<String> {
        match value {
            Some(toml::Value::String(s)) => vec![s.clone()],
            Some(toml::Value::Array(items)) => items
                .iter()
                .filter_map(toml::Value::as_str)
                .map(str::to_string)
                .collect(),
            _ => Vec::new(),
        }
    };
    let mut roots: Vec<String> = Vec::new();
    roots.extend(strings(at(&["setuptools", "packages", "find", "where"])));
    roots.extend(strings(at(&["setuptools", "package-dir", ""])));
    if let Some(packages) = at(&["poetry", "packages"]).and_then(toml::Value::as_array) {
        roots.extend(
            packages
                .iter()
                .filter_map(|p| p.get("from")?.as_str())
                .map(str::to_string),
        );
    }
    // Hatch names each package's own folder: its root is the one it is in.
    for package in strings(at(&["hatch", "build", "targets", "wheel", "packages"])) {
        let package = package.trim_end_matches('/');
        if let Some((folder, _)) = package.rsplit_once('/') {
            roots.push(folder.to_string());
        }
    }
    roots.extend(strings(at(&["pdm", "build", "package-dir"])));
    roots.extend(strings(at(&["maturin", "python-source"])));
    // pytest's ini-style `pythonpath` may be one string of space-separated
    // folders.
    for path in strings(at(&["pytest", "ini_options", "pythonpath"])) {
        roots.extend(path.split_whitespace().map(str::to_string));
    }
    for tool in ["pyright", "basedpyright"] {
        roots.extend(strings(at(&[tool, "extraPaths"])));
    }
    for path in strings(at(&["mypy", "mypy_path"])) {
        roots.extend(
            path.split([',', ':'])
                .map(str::trim)
                .filter(|p| !p.is_empty() && !p.contains('$'))
                .map(str::to_string),
        );
    }
    let mut out: Vec<String> = Vec::new();
    for root in roots {
        let root = root.trim().trim_start_matches("./").trim_end_matches('/');
        if root.is_empty() || root == "." || !plain_relative(root) {
            continue;
        }
        if !out.iter().any(|r| r == root) {
            out.push(root.to_string());
        }
    }
    out
}

/// A path written in a manifest that names a place under the manifest's
/// own folder: relative, and never climbing out of it.
fn plain_relative(path: &str) -> bool {
    let path = Path::new(path);
    !path.has_root()
        && path.components().all(|c| {
            matches!(
                c,
                std::path::Component::Normal(_) | std::path::Component::CurDir
            )
        })
}

/// The source directories the Cabal package description at `path` names:
/// every stanza's `hs-source-dirs:`, relative to the file's own directory.
/// Bounded and plain-file-only for the same reason as [`read_go_module`].
pub fn read_cabal_source_dirs(path: &Path) -> Vec<String> {
    crate::statefile::read_capped(path, MAX_METADATA_BYTES)
        .map(|text| cabal_source_dirs(&text))
        .unwrap_or_default()
}

/// [`read_cabal_source_dirs`] over the file's text. A field's value runs on
/// over the lines indented deeper than its name (`hs-source-dirs: src` and a
/// `, lib` under it), its entries split on commas and spaces; field names are
/// case-insensitive, and the old singular `hs-source-dir:` counts too.
fn cabal_source_dirs(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let indent = line.len() - line.trim_start().len();
        let Some((name, value)) = line.trim().split_once(':') else {
            continue;
        };
        let name = name.trim().to_ascii_lowercase();
        if name != "hs-source-dirs" && name != "hs-source-dir" {
            continue;
        }
        let mut value = value.to_string();
        while let Some(next) = lines.peek() {
            let deeper = next.len() - next.trim_start().len() > indent;
            if next.trim().is_empty() || !deeper {
                break;
            }
            // A comment line inside the value is no part of it.
            if !next.trim().starts_with("--") {
                value.push(' ');
                value.push_str(next.trim());
            }
            lines.next();
        }
        out.extend(
            value
                .split(|c: char| c == ',' || c.is_whitespace())
                .map(|dir| dir.trim_matches('"'))
                .filter(|dir| !dir.is_empty())
                .map(str::to_string),
        );
    }
    out
}

/// The source directories the hpack `package.yaml` at `path` names: every
/// `source-dirs:` (the package's own, or a component's), relative to the
/// file's own directory. Bounded and plain-file-only for the same reason as
/// [`read_go_module`].
pub fn read_hpack_source_dirs(path: &Path) -> Vec<String> {
    crate::statefile::read_capped(path, MAX_METADATA_BYTES)
        .map(|text| hpack_source_dirs(&text))
        .unwrap_or_default()
}

/// [`read_hpack_source_dirs`] over the file's text: a key's value is one
/// directory (`source-dirs: src`), a flow list (`[src, lib]`), or the `- `
/// items of a block list indented under it.
fn hpack_source_dirs(text: &str) -> Vec<String> {
    // A trailing comment is no part of a value.
    let uncomment = |s: &str| s.split(" #").next().unwrap_or_default().trim().to_string();
    let unquote = |s: &str| uncomment(s).trim_matches(['"', '\'']).to_string();
    let mut out = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let indent = line.len() - line.trim_start().len();
        let Some(value) = line.trim().strip_prefix("source-dirs:") else {
            continue;
        };
        let value = uncomment(value);
        if let Some(list) = value.strip_prefix('[') {
            let list = list.trim_end_matches(']');
            out.extend(list.split(',').map(unquote).filter(|d| !d.is_empty()));
        } else if !value.is_empty() {
            out.push(unquote(&value));
        } else {
            while let Some(next) = lines.peek() {
                let deeper = next.len() - next.trim_start().len() >= indent;
                let Some(item) = next.trim().strip_prefix("- ").filter(|_| deeper) else {
                    break;
                };
                out.push(unquote(item));
                lines.next();
            }
        }
    }
    out
}

fn node_text<'a>(node: Node, src: &'a str) -> &'a str {
    src.get(node.byte_range()).unwrap_or("")
}

fn line_of(node: Node) -> usize {
    node.start_position().row + 1
}

/// Run `query` against `root`, calling `f` once per match with that match's
/// captures resolved to `(capture_name, node)`.
fn for_each_match<'tree>(
    root: Node<'tree>,
    query: &Query,
    src: &str,
    mut f: impl FnMut(&[(&str, Node<'tree>)]),
) {
    let names = query.capture_names();
    let mut cursor = QueryCursor::new();
    // No import starts deeper: the cursor keeps a state per enclosing
    // pattern in progress, which cost depth² over a deeply nested file.
    cursor.set_max_start_depth(Some(MAX_IMPORT_DEPTH));
    let mut matches = cursor.matches(query, root, src.as_bytes());
    while let Some(m) = matches.next() {
        let caps: Vec<(&str, Node)> = m
            .captures
            .iter()
            .map(|c| (names[c.index as usize], c.node))
            .collect();
        f(&caps);
    }
}

/// Deepest an import is found at, in tree levels: real code imports at the
/// top or a few blocks down.
const MAX_IMPORT_DEPTH: u32 = 256;

fn capture<'t>(caps: &[(&str, Node<'t>)], name: &str) -> Option<Node<'t>> {
    caps.iter().find(|(n, _)| *n == name).map(|(_, node)| *node)
}

const RUST_QUERY: &str = r#"
(mod_item name: (identifier) @mod_name) @mod_item
(use_declaration argument: (_) @use_arg) @use_decl
(macro_invocation macro: (identifier) @macro_name (token_tree) @macro_body) @macro
"#;

/// How many `cfg…!` blocks deep the items inside them are read.
const MAX_CFG_MACRO_DEPTH: usize = 4;

/// Whether a macro named `name` wraps items that are compiled under a
/// condition (`cfg_if!`, salvo's `cfg_feature!`, tokio's `cfg_rt!`): what it
/// holds is the file's own `use`s and `mod`s, read as if it were not there.
/// Another macro's body is not read: one that writes code (`quote!`) holds
/// the uses of the code it writes, not of this file.
fn wraps_items(name: &str) -> bool {
    name.starts_with("cfg")
}

/// `lang` is the language `root` was read as and `query` compiled for:
/// Rust, or Rattle, whose `use` and `mod` lines are Rust's.
pub(crate) fn rust_imports(root: Node, src: &str, query: &Query, lang: Lang) -> Vec<RawImport> {
    let mut out = Vec::new();
    for_each_rust_import(root, src, query, lang, |raw, _| out.push(raw));
    out
}

/// Extract an import together with the declaration node that owns it. Keeping
/// the node until scoping avoids collapsing separate declarations on one line.
pub(crate) fn for_each_rust_import<'tree>(
    root: Node<'tree>,
    src: &str,
    query: &Query,
    lang: Lang,
    mut emit: impl FnMut(RawImport, Node<'tree>),
) {
    // What is left of the file's import budget (see `MAX_RUST_IMPORTS`).
    let mut budget = MAX_RUST_IMPORTS;
    rust_imports_under(root, src, (query, lang), &mut budget, 0, &mut emit);
}

/// [`for_each_rust_import`] under `root`, `depth` `cfg…!` blocks in, from
/// what is left of the file's `budget`.
fn rust_imports_under<'tree>(
    root: Node<'tree>,
    src: &str,
    (query, lang): (&Query, Lang),
    budget: &mut usize,
    depth: usize,
    emit: &mut dyn FnMut(RawImport, Node<'tree>),
) {
    for_each_match(root, query, src, |caps| {
        if let Some(mac) = capture(caps, "macro") {
            // Items a `cfg…!` block holds, its body read as the file is (the
            // query is of that language's grammar): each
            // import on its own line of the file, owned by the block (so
            // scoping finds the inline modules it is in).
            let (Some(name), Some(body)) =
                (capture(caps, "macro_name"), capture(caps, "macro_body"))
            else {
                return;
            };
            if depth >= MAX_CFG_MACRO_DEPTH || *budget == 0 || !wraps_items(node_text(name, src)) {
                return;
            }
            let text = node_text(body, src);
            let Some(inner) = text.get(1..text.len().saturating_sub(1)) else {
                return;
            };
            if !inner.contains("use") && !inner.contains("mod") {
                return;
            }
            let Some(tree) = crate::highlight::parse(inner, lang) else {
                return;
            };
            let rows = body.start_position().row;
            rust_imports_under(
                tree.root_node(),
                inner,
                (query, lang),
                budget,
                depth + 1,
                &mut |mut raw, _| {
                    raw.line += rows;
                    emit(raw, mac);
                },
            );
            return;
        }
        if let Some(mi) = capture(caps, "mod_item") {
            // `mod x { ... }` (has a body) is an inline module, not a file edge.
            if mi.child_by_field_name("body").is_some() {
                return;
            }
            if let Some(name) = capture(caps, "mod_name") {
                // A declaration is an import too: scoping copies the inline
                // modules around it into each one (`rustscope`).
                if *budget == 0 {
                    return;
                }
                *budget -= 1;
                // A `#[path = "…"]` says which file the module is: it goes
                // with the name (see `rustscope::PATH_ATTR`).
                let module = match path_attribute(mi, src) {
                    Some(path) => format!(
                        "{}{}{path}",
                        node_text(name, src),
                        crate::rustscope::PATH_ATTR
                    ),
                    None => node_text(name, src).to_string(),
                };
                emit(
                    RawImport {
                        module,
                        line: line_of(mi),
                        is_mod_decl: true,
                    },
                    mi,
                );
            }
            return;
        }
        if let Some(arg) = capture(caps, "use_arg") {
            // The declaration comes from the match, not `arg.parent()`:
            // tree-sitter finds a parent by walking down from the root, a
            // cost of the depth per import.
            let reexport = capture(caps, "use_decl").is_some_and(|decl| is_reexport(decl, src));
            let paths = expand_use_tree(arg, src, *budget);
            *budget -= paths.len();
            for (module, line) in paths {
                emit(
                    RawImport {
                        module: if reexport {
                            format!("{}{module}", crate::rustscope::REEXPORT)
                        } else {
                            module
                        },
                        line,
                        is_mod_decl: false,
                    },
                    arg,
                );
            }
        }
    });
}

/// The file a `#[path = "…"]` among the attributes right above a module
/// declaration names, as written; `None` without one (or one under a
/// `cfg_attr`, which may not apply).
fn path_attribute(mod_item: Node, src: &str) -> Option<String> {
    let mut at = mod_item.prev_named_sibling();
    while let Some(node) = at {
        match node.kind() {
            "attribute_item" => {
                let text: String = node_text(node, src)
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .collect();
                if let Some(rest) = text.strip_prefix("#[path=\"")
                    && let Some(path) = rest.strip_suffix("\"]")
                    && !path.is_empty()
                    && !path.contains(['"', '\\'])
                {
                    // Spaces in the path were squeezed out with the rest:
                    // read the literal itself.
                    let raw = node_text(node, src);
                    let open = raw.find('"')? + 1;
                    let close = raw.rfind('"')?;
                    return raw.get(open..close).map(str::to_string);
                }
            }
            "line_comment" | "block_comment" => {}
            _ => return None,
        }
        at = node.prev_named_sibling();
    }
    None
}

/// Whether a `use_declaration` re-exports what it names: it carries a
/// visibility wider than its own module (`pub(self)` is private).
fn is_reexport(decl: Node, src: &str) -> bool {
    let mut cursor = decl.walk();
    decl.children(&mut cursor)
        .any(|c| c.kind() == "visibility_modifier" && path_text(c, src) != "pub(self)")
}

/// Every path a `use` tree imports, in source order, each on its own line:
/// `use a::{b::c, d as e, f::*, self}` yields `a::b::c`, `a::d`, `a::f::*`
/// and `a` — a glob as the module it reads from plus its star, the path an
/// alias renames, the prefix `self` names.
///
/// A grouped import used to collapse to its common prefix, so
/// `use crate::{graph::layout, ui}` resolved to the crate ROOT rather than to
/// the two modules it actually names. The nesting is walked with an explicit
/// stack: it is repository-controlled, and deep enough nesting would
/// otherwise overflow the thread's stack.
///
/// The fan-out is bounded too: each entry of a list is its prefix plus the
/// entry, so `use <long path>::{b, b, b, …}` cost entries × prefix — tens of
/// GiB from one file within the index's size cap. The entries share their
/// prefix while queued, at most `budget` paths are returned, and a path
/// longer than [`MAX_RUST_IMPORT_LEN`] (no real one is) is left out.
fn expand_use_tree(arg: Node, src: &str, budget: usize) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    let mut stack: Vec<(Node, std::rc::Rc<str>)> = vec![(arg, "".into())];
    while let Some((node, prefix)) = stack.pop() {
        if out.len() >= budget {
            break;
        }
        if prefix.len() > MAX_RUST_IMPORT_LEN {
            continue;
        }
        match node.kind() {
            "scoped_use_list" => {
                let path = node
                    .child_by_field_name("path")
                    .map(|p| path_text(p, src))
                    .unwrap_or_default();
                if let Some(list) = node.child_by_field_name("list") {
                    push_use_list(list, join_path(&prefix, &path).into(), &mut stack);
                }
            }
            "use_list" => push_use_list(node, prefix, &mut stack),
            "use_as_clause" => {
                if let Some(path) = node.child_by_field_name("path") {
                    stack.push((path, prefix));
                }
            }
            "use_wildcard" => {
                let path = node
                    .named_child(0)
                    .map(|p| path_text(p, src))
                    .unwrap_or_default();
                let module = join_path(&prefix, &path);
                if !module.is_empty() && module.len() <= MAX_RUST_IMPORT_LEN {
                    let glob = join_path(&module, crate::rustscope::GLOB);
                    out.push((glob, line_of(node)));
                }
            }
            // `use a::{self}`: the list's own prefix.
            "self" if !prefix.is_empty() => out.push((prefix.to_string(), line_of(node))),
            "line_comment" | "block_comment" => {}
            _ => {
                let module = join_path(&prefix, &path_text(node, src));
                if !module.is_empty() && module.len() <= MAX_RUST_IMPORT_LEN {
                    out.push((module, line_of(node)));
                }
            }
        }
    }
    out
}

/// Most import paths one file yields (a real file has some dozens) — named
/// for Rust, it bounds every language's list: each entry of a Rust, Python or
/// PHP list carries the list's prefix, so their count times the prefix is
/// what one file can cost.
const MAX_RUST_IMPORTS: usize = 10_000;

/// Longest import path kept, in bytes (in every language, as above).
pub(crate) const MAX_RUST_IMPORT_LEN: usize = 1024;

/// Queue a `use_list`'s entries so they pop in source order, sharing the
/// prefix.
fn push_use_list<'t>(
    list: Node<'t>,
    prefix: std::rc::Rc<str>,
    stack: &mut Vec<(Node<'t>, std::rc::Rc<str>)>,
) {
    let mut cursor = list.walk();
    let entries: Vec<Node> = list.named_children(&mut cursor).collect();
    for entry in entries.into_iter().rev() {
        stack.push((entry, prefix.clone()));
    }
}

/// A path node's text with any whitespace inside it removed (`a :: b`).
fn path_text(node: Node, src: &str) -> String {
    node_text(node, src)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
}

fn join_path(prefix: &str, path: &str) -> String {
    match (prefix.is_empty(), path.is_empty()) {
        (true, _) => path.to_string(),
        (false, true) => prefix.to_string(),
        (false, false) => format!("{prefix}::{path}"),
    }
}

/// How `raw` reads as the statement that wrote it — for a model or a person,
/// not for the resolver: extraction's encodings decoded. A Rust re-export's
/// `pub ` and a glob's `::*` become `pub use a::b::*`, a module declaration
/// `mod x`; Python's `.:views` becomes `from . import views`; a Java or C#
/// declaration `package a.b` or `namespace A.B`, so it is not read as an
/// import; an Erlang `lib:a/x.hrl` `-include_lib("a/x.hrl")`. Other
/// languages' specifiers read as written.
pub fn statement_of(raw: &RawImport, lang: Lang) -> String {
    match lang {
        Lang::Java | Lang::Kotlin | Lang::Scala if raw.is_mod_decl => {
            format!("package {}", raw.module)
        }
        // A script run reads as its path.
        Lang::Bash => raw
            .module
            .strip_prefix(SHELL_RUN)
            .unwrap_or(&raw.module)
            .to_string(),
        Lang::CSharp if raw.is_mod_decl => format!("namespace {}", raw.module),
        Lang::Blood => crate::blood::statement(raw),
        Lang::Lua => crate::lua::statement(&raw.module),
        Lang::Dafny if raw.is_mod_decl => format!("module {}", raw.module),
        Lang::Dafny => match raw.module.strip_prefix(DAFNY_INCLUDE) {
            Some(path) => format!("include \"{path}\""),
            None => format!("import {}", dafny_import_parts(&raw.module).0),
        },
        Lang::Swift => format!("import {}", raw.module),
        Lang::Latex => crate::latex::statement(&raw.module),
        Lang::Typst => crate::typst::statement(&raw.module),
        Lang::Erlang => match raw.module.strip_prefix(ERLANG_LIB) {
            Some(path) => format!("-include_lib(\"{path}\")"),
            None => raw
                .module
                .strip_prefix(MENTION)
                .unwrap_or(&raw.module)
                .to_string(),
        },
        // A module named in the code reads as its name.
        Lang::Elixir => raw
            .module
            .strip_prefix(MENTION)
            .unwrap_or(&raw.module)
            .to_string(),
        // What ghost code takes from AnTT, as AnTT writes it.
        Lang::Rattle if crate::rattle::ghost(&raw.module).is_some() => {
            crate::rattle::antt_statement(&raw.module)
        }
        Lang::Antt if raw.is_mod_decl => format!("mod {}", raw.module),
        Lang::Antt => format!("use {}", raw.module),
        Lang::Rust | Lang::Rattle if raw.is_mod_decl => {
            match crate::rustscope::mod_decl_parts(&raw.module) {
                (name, Some(path)) => format!("#[path = \"{path}\"] mod {name}"),
                (name, None) => format!("mod {name}"),
            }
        }
        Lang::Rust | Lang::Rattle => {
            let u = crate::rustscope::RustUse::parse(&raw.module);
            let glob = match (u.glob, u.path.is_empty()) {
                (true, true) => "*",
                (true, false) => "::*",
                (false, _) => "",
            };
            let vis = if u.reexport { "pub " } else { "" };
            format!("{vis}use {}{glob}", u.path)
        }
        Lang::Python => match raw.module.split_once(PY_NAME_SEP) {
            Some((package, name)) => format!("from {package} import {name}"),
            None => raw.module.clone(),
        },
        _ => raw.module.clone(),
    }
}

/// Separates a module from a name imported out of it, for `from . import
/// views` (`.:views`), `from .. import up` (`..:up`) and `from shop import
/// payments` (`shop:payments`): the name is the package's submodule when
/// one exists, else an attribute of the module (a package's `__init__.py`).
/// Never part of a module path.
pub const PY_NAME_SEP: char = ':';

const PYTHON_QUERY: &str = r#"
(import_statement name: (dotted_name) @plain)
(import_statement name: (aliased_import name: (dotted_name) @plain))
(import_from_statement module_name: (_) @from) @stmt
"#;

fn python_imports(root: Node, src: &str, query: &Query) -> Vec<RawImport> {
    let mut out = Vec::new();
    for_each_match(root, query, src, |caps| {
        // Bounded as Rust's are (`MAX_RUST_IMPORTS`): `from <dots> import a,
        // b, …` gives each name the dots, which a file within the index's
        // size cap can make tens of GiB.
        if out.len() >= MAX_RUST_IMPORTS {
            return;
        }
        if let Some(plain) = capture(caps, "plain") {
            push_module(&mut out, node_text(plain, src).trim(), line_of(plain));
            return;
        }
        let (Some(module), Some(stmt)) = (capture(caps, "from"), capture(caps, "stmt")) else {
            return;
        };
        let text = node_text(module, src).trim();
        // `from . import views` imports the NAME `views` of the current
        // package: its submodule `views.py` when there is one, else whatever
        // its `__init__.py` defines under that name. Recording just `.` pointed
        // every such edge at the package even for a submodule; recording
        // `.views` made a name `__init__.py` defines unresolvable. `.:views`
        // (see [`PY_NAME_SEP`]) keeps both readings for the resolver. So does
        // `from shop import payments` (`shop:payments`), whose edge went to
        // `shop/__init__.py` though `shop/payments.py` is what it reads; in
        // `from shop.models import Tea` the name is no submodule, and the
        // edge is the module's.
        if !text.is_empty() {
            let mut cursor = stmt.walk();
            let names: Vec<Node> = stmt.children_by_field_name("name", &mut cursor).collect();
            for name in &names {
                let dotted = match name.kind() {
                    "aliased_import" => name.child_by_field_name("name"),
                    _ => Some(*name),
                };
                if let Some(dotted) = dotted {
                    let name = node_text(dotted, src).trim();
                    if out.len() >= MAX_RUST_IMPORTS
                        || text.len() + name.len() >= MAX_RUST_IMPORT_LEN
                    {
                        continue;
                    }
                    push_module(
                        &mut out,
                        &format!("{text}{PY_NAME_SEP}{name}"),
                        line_of(dotted),
                    );
                }
            }
            if !names.is_empty() {
                return;
            }
        }
        // `from x import y` depends on `x`; `from . import *` on the package.
        push_module(&mut out, text, line_of(module));
    });
    out
}

fn push_module(out: &mut Vec<RawImport>, module: &str, line: usize) {
    if !module.is_empty() {
        out.push(RawImport {
            module: module.to_string(),
            line,
            is_mod_decl: false,
        });
    }
}

/// The JavaScript import patterns, shared verbatim by TypeScript.
macro_rules! js_import_patterns {
    () => {
        r#"
(import_statement source: (string) @src)
(export_statement source: (string) @src)
(call_expression
  function: (identifier) @fn
  arguments: (arguments . (string) @src))
(call_expression
  function: (import)
  arguments: (arguments . (string) @src))
"#
    };
}

/// ES module imports and re-exports, CommonJS `require("…")`, and dynamic
/// `import("…")`. The two call forms used to be missed entirely, so a
/// CommonJS codebase showed no import graph at all. Only a string-literal
/// argument names a module; `require(name)` is data, not an edge.
const JS_QUERY: &str = js_import_patterns!();

/// [`JS_QUERY`] plus TypeScript's `import x = require("…")`.
const TS_QUERY: &str = concat!(
    js_import_patterns!(),
    "(import_require_clause source: (string) @src)\n"
);

fn js_imports(root: Node, src: &str, query: &Query) -> Vec<RawImport> {
    let mut out = Vec::new();
    for_each_match(root, query, src, |caps| {
        // The call form captures its callee; only `require` imports.
        if let Some(callee) = capture(caps, "fn")
            && node_text(callee, src) != "require"
        {
            return;
        }
        if let Some(node) = capture(caps, "src") {
            push_module(&mut out, strip_quotes(node_text(node, src)), line_of(node));
        }
    });
    out
}

const GO_QUERY: &str = r#"
(import_spec path: (interpreted_string_literal) @path)
(import_spec path: (raw_string_literal) @path)
"#;

// Dart `import`/`export` both carry the target as a `uri (string_literal)`,
// either directly or wrapped in a `configurable_uri` (for `if (dart.library.io)`
// conditional imports).
const DART_QUERY: &str = r#"
(library_import (import_specification (uri (string_literal) @path)))
(library_import (import_specification (configurable_uri (uri (string_literal) @path))))
(library_export (configurable_uri (uri (string_literal) @path)))
(part_directive (uri (string_literal) @part))
(part_of_directive (uri (string_literal) @part_of))
"#;

/// What a Dart part's `part of 'library.dart';` is recorded as: its library's
/// URI after this prefix — the library the part belongs to, whose imports
/// are its own, as a Rust child module reaches its parent's items. The
/// library's own `part 'x.dart';` is a declaration
/// ([`RawImport::is_mod_decl`]): the part is of it, as a Rust `mod x;`.
pub const DART_PART_OF: &str = "part of ";

/// Dart's imports and exports, a library's parts ([`RawImport::is_mod_decl`])
/// and the library a part is of ([`DART_PART_OF`]).
fn dart_imports(root: Node, src: &str, query: &Query) -> Vec<RawImport> {
    let mut out = Vec::new();
    for_each_match(root, query, src, |caps| {
        if let Some(node) = capture(caps, "path") {
            push_module(&mut out, strip_quotes(node_text(node, src)), line_of(node));
        } else if let Some(node) = capture(caps, "part") {
            let uri = strip_quotes(node_text(node, src));
            if !uri.is_empty() {
                out.push(RawImport {
                    module: uri.to_string(),
                    line: line_of(node),
                    is_mod_decl: true,
                });
            }
        } else if let Some(node) = capture(caps, "part_of") {
            let uri = strip_quotes(node_text(node, src));
            if !uri.is_empty() {
                push_module(&mut out, &format!("{DART_PART_OF}{uri}"), line_of(node));
            }
        }
    });
    out
}

/// Go and Dart: one quoted path per `@path` capture.
fn path_imports(root: Node, src: &str, query: &Query) -> Vec<RawImport> {
    let mut out = Vec::new();
    for_each_match(root, query, src, |caps| {
        if let Some(node) = capture(caps, "path") {
            push_module(&mut out, strip_quotes(node_text(node, src)), line_of(node));
        }
    });
    out
}

// Lean `import A.B.C` (`public import`, `import all` and `meta import` too):
// one module, a dotted name the grammar keeps as several `module` nodes.
const LEAN_QUERY: &str = r#"
(import) @import
"#;

/// Lean: one module per `import`, read whole across its dotted parts.
fn lean_imports(root: Node, src: &str, query: &Query) -> Vec<RawImport> {
    let mut out = Vec::new();
    for_each_match(root, query, src, |caps| {
        let Some(node) = capture(caps, "import") else {
            return;
        };
        let mut cursor = node.walk();
        let parts: Vec<Node> = node.children_by_field_name("module", &mut cursor).collect();
        if let (Some(first), Some(last)) = (parts.first(), parts.last())
            && let Some(module) = src.get(first.start_byte()..last.end_byte())
        {
            push_module(&mut out, module, line_of(node));
        }
    });
    out
}

/// A declaration (see [`RawImport::is_mod_decl`]): what the file says it is
/// part of, not what it imports.
fn push_declaration(out: &mut Vec<RawImport>, module: &str, line: usize) {
    if !module.is_empty() {
        out.push(RawImport {
            module: module.to_string(),
            line,
            is_mod_decl: true,
        });
    }
}

/// A string literal's value, when the literal writes it out whole: its one
/// `string_content` (PHP, Ruby, Zig), or — in a grammar that keeps no
/// content node (Erlang) — the text between its quotes. `None` for one with
/// interpolation or escapes in it, whose value is not there as written.
fn literal_text<'a>(node: Node, src: &'a str) -> Option<&'a str> {
    match node.named_child_count() {
        0 => {
            let text = node_text(node, src).trim();
            let inner = strip_quotes(text);
            (inner.len() + 2 == text.len()).then_some(inner)
        }
        1 => node
            .named_child(0)
            .filter(|c| c.kind() == "string_content")
            .map(|c| node_text(c, src)),
        _ => None,
    }
}

// Java `package a.b;` (a declaration: see `RawImport::is_mod_decl`) and every
// `import`, static or not, a star one too. The name is read off the
// declaration's children: an annotation can come before a package's name,
// and a star import ends in an `asterisk` beside it.
const JAVA_QUERY: &str = r#"
(package_declaration) @package
(import_declaration) @import
"#;

/// Java: the file's package, as a declaration, and one specifier per import —
/// `a.b.C`, `a.b.*` for a star, `a.b.C.m` for a static member (which the
/// resolver finds through its class, as it finds a nested class).
fn java_imports(root: Node, src: &str, query: &Query) -> Vec<RawImport> {
    let mut out = Vec::new();
    for_each_match(root, query, src, |caps| {
        if out.len() >= MAX_RUST_IMPORTS {
            return;
        }
        let (decl, is_package) = match (capture(caps, "package"), capture(caps, "import")) {
            (Some(decl), _) => (decl, true),
            (None, Some(decl)) => (decl, false),
            (None, None) => return,
        };
        let mut cursor = decl.walk();
        let mut name = None;
        let mut star = false;
        for child in decl.named_children(&mut cursor) {
            match child.kind() {
                "scoped_identifier" | "identifier" => name = Some(child),
                "asterisk" => star = true,
                _ => {}
            }
        }
        // The name's line: an annotation above `package` starts the node.
        let Some(node) = name else {
            return;
        };
        let mut name = path_text(node, src);
        if name.len() > MAX_RUST_IMPORT_LEN {
            return;
        }
        if is_package {
            push_declaration(&mut out, &name, line_of(node));
            return;
        }
        if star {
            name.push_str(".*");
        }
        push_module(&mut out, &name, line_of(node));
    });
    out
}

/// Prefix of a name a Kotlin or Scala file declares at its top level, by its
/// full name (`declares:a.b.Priced`) — a declaration, as the file's package
/// is: what an import of a name no file is named after resolves against (a
/// class beside another in `Order.kt`, a top-level function). No package's
/// name begins with it.
pub const JVM_DECLARES: &str = "declares:";

/// The names a Kotlin or Scala file of `package` declares, as declarations
/// ([`JVM_DECLARES`]), each once. A file of no package declares none: no
/// import reaches the default package.
fn push_jvm_names(out: &mut Vec<RawImport>, package: Option<&str>, names: Vec<(String, usize)>) {
    let Some(package) = package else {
        return;
    };
    let mut seen: std::collections::HashSet<String> = Default::default();
    for (name, line) in names {
        let full = format!("{JVM_DECLARES}{package}.{name}");
        if out.len() < MAX_RUST_IMPORTS && full.len() <= MAX_RUST_IMPORT_LEN && seen.insert(name) {
            push_declaration(out, &full, line);
        }
    }
}

// Kotlin: the file's package, as a declaration, and one specifier per
// import, as Java's (`a.b.C`, `a.b.*`); an alias (`as D`) is the same
// import. And the names the file declares at its top level
// (`JVM_DECLARES`).
const KOTLIN_QUERY: &str = r#"
(package_header (qualified_identifier) @package)
(import (qualified_identifier) @name) @import
(source_file [
  (class_declaration name: (identifier) @declared)
  (object_declaration name: (identifier) @declared)
  (function_declaration name: (identifier) @declared)
  (type_alias type: (identifier) @declared)
  (property_declaration (variable_declaration (identifier) @declared))
])
"#;

fn kotlin_imports(root: Node, src: &str, query: &Query) -> Vec<RawImport> {
    let mut out = Vec::new();
    let mut package: Option<String> = None;
    let mut declared: Vec<(String, usize)> = Vec::new();
    for_each_match(root, query, src, |caps| {
        if let Some(name) = capture(caps, "declared") {
            if declared.len() < MAX_RUST_IMPORTS {
                declared.push((node_text(name, src).to_string(), line_of(name)));
            }
            return;
        }
        if out.len() >= MAX_RUST_IMPORTS {
            return;
        }
        if let Some(header) = capture(caps, "package") {
            let name = path_text(header, src);
            if name.len() <= MAX_RUST_IMPORT_LEN {
                push_declaration(&mut out, &name, line_of(header));
                package = Some(name);
            }
            return;
        }
        let (Some(import), Some(name)) = (capture(caps, "import"), capture(caps, "name")) else {
            return;
        };
        let mut spec = path_text(name, src);
        if spec.len() > MAX_RUST_IMPORT_LEN {
            return;
        }
        // `import a.b.*`: the star is no node of its own.
        let after = src.get(name.end_byte()..import.end_byte()).unwrap_or("");
        if after.trim_start().starts_with(".*") {
            spec.push_str(".*");
        }
        push_module(&mut out, &spec, line_of(name));
    });
    push_jvm_names(&mut out, package.as_deref(), declared);
    out
}

// Scala: the package its `package` lines chain to (`package a.b` then
// `package c` is `a.b.c`), as a declaration, and one specifier per name an
// import brings in, as Java's: `a.b.C`, `a.b.*` for a wildcard (`_` or
// `*`), each of `a.b.{C, D => E}`'s.
const SCALA_QUERY: &str = r#"
(compilation_unit (package_clause name: (package_identifier) @package))
(import_declaration) @import
"#;

fn scala_imports(root: Node, src: &str, query: &Query) -> Vec<RawImport> {
    let mut out = Vec::new();
    let mut package: Option<(String, usize)> = None;
    for_each_match(root, query, src, |caps| {
        if out.len() >= MAX_RUST_IMPORTS {
            return;
        }
        if let Some(clause) = capture(caps, "package") {
            let name = path_text(clause, src);
            package = Some(match package.take() {
                Some((before, line)) => (format!("{before}.{name}"), line),
                None => (name, line_of(clause)),
            });
            return;
        }
        let Some(import) = capture(caps, "import") else {
            return;
        };
        let mut cursor = import.walk();
        let base: Vec<&str> = import
            .children_by_field_name("path", &mut cursor)
            .filter(|p| p.is_named())
            .map(|p| node_text(p, src))
            .collect();
        let base = base.join(".");
        if base.is_empty() || base.len() > MAX_RUST_IMPORT_LEN {
            return;
        }
        let line = line_of(import);
        let mut cursor = import.walk();
        let mut named = false;
        for child in import.named_children(&mut cursor) {
            match child.kind() {
                "namespace_wildcard" => {
                    push_module(&mut out, &format!("{base}.*"), line);
                    named = true;
                }
                "namespace_selectors" => {
                    named = true;
                    let mut inner = child.walk();
                    for selector in child.named_children(&mut inner) {
                        let name = match selector.kind() {
                            "identifier" => Some(selector),
                            "arrow_renamed_identifier" | "as_renamed_identifier" => {
                                selector.child_by_field_name("name")
                            }
                            "namespace_wildcard" => {
                                push_module(&mut out, &format!("{base}.*"), line);
                                None
                            }
                            _ => None,
                        };
                        if let Some(name) = name {
                            push_module(
                                &mut out,
                                &format!("{base}.{}", node_text(name, src)),
                                line,
                            );
                        }
                    }
                }
                _ => {}
            }
        }
        if !named {
            push_module(&mut out, &base, line);
        }
    });
    let Some((name, line)) = package.filter(|(name, _)| name.len() <= MAX_RUST_IMPORT_LEN) else {
        return out;
    };
    push_declaration(&mut out, &name, line);
    // What the file declares at its top level (`JVM_DECLARES`): its classes,
    // objects, traits and enums, Scala 3's top-level definitions, and a
    // package object, whose members are imported as the package's own.
    let mut declared: Vec<(String, usize)> = Vec::new();
    let mut cursor = root.walk();
    for definition in root.named_children(&mut cursor) {
        let top = matches!(
            definition.kind(),
            "class_definition"
                | "object_definition"
                | "trait_definition"
                | "enum_definition"
                | "package_object"
                | "function_definition"
                | "val_definition"
                | "var_definition"
                | "type_definition"
                | "given_definition"
        );
        let named = definition
            .child_by_field_name("name")
            .or_else(|| definition.child_by_field_name("pattern"))
            .filter(|n| matches!(n.kind(), "identifier" | "type_identifier"));
        if let Some(named) = named.filter(|_| top && declared.len() < MAX_RUST_IMPORTS) {
            declared.push((node_text(named, src).to_string(), line_of(named)));
        }
    }
    push_jvm_names(&mut out, Some(&name), declared);
    out
}

/// Prefix of a module an Erlang or Elixir file names in its code where no
/// statement imports it — a remote call's (`shop_pricing:total_of(O)`,
/// `Shop.Pricing.total_of(order)`), a struct's (`%Shop.Order{}`), a child
/// spec's (`[Shop.Store]`, `{shop_store, start_link, []}`), a protocol's
/// and its type's (`defimpl Shop.Priced, for: Shop.Order`): how these
/// languages' modules depend on one another, with no import to say so. A
/// dependency only on a module the project has — the others are the
/// language's own at every turn (`lists`, `Enum`). No module's name begins
/// with it.
pub const MENTION: &str = "mention:";

// Elixir: the module each `alias`, `import`, `use` and `require` names
// (`A.B`, each of `alias A.{B, C}`'s), and each module the file defines,
// by its full name (`defmodule A do defmodule B` defines `A` and `A.B`), as
// declarations. And every other module the code names (`MENTION`).
const ELIXIR_QUERY: &str = r#"
(alias) @mention
(call
  target: (identifier) @kw
  (arguments . (alias) @module)
  (#any-of? @kw "alias" "import" "use" "require"))
(call
  target: (identifier) @kw
  (arguments . (dot left: (alias) @base right: (tuple) @group))
  (#any-of? @kw "alias" "import" "use" "require"))
(call
  target: (identifier) @kw
  (arguments . (alias) @defines)
  (#any-of? @kw "defmodule" "defprotocol")) @definition
"#;

fn elixir_imports(root: Node, src: &str, query: &Query) -> Vec<RawImport> {
    let mut out = Vec::new();
    // What each `alias` lets the file call a module: `alias Shop.Pricing`
    // makes `Pricing` it, `alias Shop.Pricing, as: P` makes `P` it.
    let mut aliases: std::collections::HashMap<String, String> = Default::default();
    let mut mentions: Vec<Node> = Vec::new();
    for_each_match(root, query, src, |caps| {
        if let Some(mention) = capture(caps, "mention") {
            if mentions.len() < MAX_RUST_IMPORTS {
                mentions.push(mention);
            }
            return;
        }
        if out.len() >= MAX_RUST_IMPORTS {
            return;
        }
        let aliasing = capture(caps, "kw").is_some_and(|kw| node_text(kw, src) == "alias");
        let last = |name: &str| name.rsplit('.').next().unwrap_or(name).to_string();
        if let Some(module) = capture(caps, "module") {
            let name = node_text(module, src);
            push_module(&mut out, name, line_of(module));
            if aliasing {
                let short = elixir_alias_as(module, src).unwrap_or_else(|| last(name));
                aliases.insert(short, name.to_string());
            }
        } else if let (Some(base), Some(group)) = (capture(caps, "base"), capture(caps, "group")) {
            let base = node_text(base, src);
            let mut cursor = group.walk();
            for member in group
                .named_children(&mut cursor)
                .filter(|m| m.kind() == "alias")
            {
                let full = format!("{base}.{}", node_text(member, src));
                push_module(&mut out, &full, line_of(member));
                if aliasing {
                    aliases.insert(last(&full), full);
                }
            }
        } else if let (Some(name), Some(definition)) =
            (capture(caps, "defines"), capture(caps, "definition"))
        {
            // Nested in another `defmodule`: named under it.
            let mut full = node_text(name, src).to_string();
            let mut node = definition.parent();
            while let Some(n) = node {
                if n.kind() == "call"
                    && n.child_by_field_name("target")
                        .is_some_and(|t| matches!(node_text(t, src), "defmodule" | "defprotocol"))
                    && let Some(outer) = n
                        .named_children(&mut n.walk())
                        .find(|c| c.kind() == "arguments")
                        .and_then(|a| a.named_child(0))
                        .filter(|a| a.kind() == "alias")
                {
                    full = format!("{}.{full}", node_text(outer, src));
                }
                node = n.parent();
            }
            if full.len() <= MAX_RUST_IMPORT_LEN {
                push_declaration(&mut out, &full, line_of(name));
            }
        }
    });
    // The modules the code names besides, by their full names — an alias
    // read back to what it stands for — each once, and none a statement of
    // the file names already.
    let mut named: std::collections::HashSet<String> = out
        .iter()
        .filter(|r| !r.is_mod_decl)
        .map(|r| r.module.clone())
        .collect();
    for mention in mentions {
        if out.len() >= MAX_RUST_IMPORTS {
            break;
        }
        // `__MODULE__.Line`, `mod.Line`: under a module no name says.
        let under_a_value = mention
            .parent()
            .is_some_and(|p| p.kind() == "dot" && p.child_by_field_name("right") == Some(mention));
        if under_a_value || in_elixir_directive(mention, src) {
            continue;
        }
        let text = node_text(mention, src);
        let (first, rest) = match text.split_once('.') {
            Some((first, rest)) => (first, Some(rest)),
            None => (text, None),
        };
        let full = match (aliases.get(first), rest) {
            (Some(base), Some(rest)) => format!("{base}.{rest}"),
            (Some(base), None) => base.clone(),
            (None, _) => text.to_string(),
        };
        if full.len() <= MAX_RUST_IMPORT_LEN && named.insert(full.clone()) {
            push_module(&mut out, &format!("{MENTION}{full}"), line_of(mention));
        }
    }
    out
}

/// The name an Elixir `alias Shop.Pricing, as: P` gives its module (`P`).
fn elixir_alias_as(module: Node, src: &str) -> Option<String> {
    let arguments = module.parent()?;
    let mut cursor = arguments.walk();
    let keywords = arguments
        .named_children(&mut cursor)
        .find(|c| c.kind() == "keywords")?;
    let mut cursor = keywords.walk();
    keywords.named_children(&mut cursor).find_map(|pair| {
        let key = pair.child_by_field_name("key")?;
        let value = pair.child_by_field_name("value")?;
        let named = node_text(key, src).trim().trim_end_matches(':') == "as";
        (named && value.kind() == "alias").then(|| node_text(value, src).to_string())
    })
}

/// Whether an Elixir module name is a statement's own — what an `alias`,
/// `import`, `use` or `require` names (its group's members and its `as:`
/// too), or the module a `defmodule` or `defprotocol` defines — and no
/// mention in the code ([`MENTION`]).
fn in_elixir_directive(name: Node, src: &str) -> bool {
    let mut node = name;
    while let Some(parent) = node.parent() {
        match parent.kind() {
            "dot" | "tuple" | "keywords" | "pair" => node = parent,
            "arguments" => {
                return parent
                    .parent()
                    .and_then(|call| call.child_by_field_name("target"))
                    .is_some_and(|target| {
                        matches!(
                            node_text(target, src),
                            "alias" | "import" | "use" | "require" | "defmodule" | "defprotocol"
                        )
                    });
            }
            _ => return false,
        }
    }
    false
}

// C# `using` directives (`global`, `static` and aliased ones too) and the
// namespaces a file declares, block-bodied or file-scoped (declarations: see
// `RawImport::is_mod_decl`).
const CSHARP_QUERY: &str = r#"
(using_directive) @using
(namespace_declaration name: (_) @name) @namespace
(file_scoped_namespace_declaration name: (_) @name) @namespace
"#;

/// C#: one specifier per `using` — the namespace or type it names, whatever
/// it is brought in as — and each namespace the file declares, by its full
/// name: `namespace A { namespace B { … } }` declares `A` and `A.B`.
fn csharp_imports(root: Node, src: &str, query: &Query) -> Vec<RawImport> {
    let mut out = Vec::new();
    // Each namespace declaration with its own name, nested ones joined to
    // their enclosing ones' below, once every declaration is in.
    let mut spaces: Vec<(Node, String)> = Vec::new();
    for_each_match(root, query, src, |caps| {
        if out.len() + spaces.len() >= MAX_RUST_IMPORTS {
            return;
        }
        if let (Some(decl), Some(name)) = (capture(caps, "namespace"), capture(caps, "name")) {
            if let Some(name) = csharp_name(&path_text(name, src)) {
                spaces.push((decl, name));
            }
            return;
        }
        let Some(using) = capture(caps, "using") else {
            return;
        };
        // What a `using` brings in is its last named child: `using X = A.B;`
        // names its alias (the `name` field) first.
        let alias = using.child_by_field_name("name");
        let mut cursor = using.walk();
        let target = using
            .named_children(&mut cursor)
            .filter(|c| Some(*c) != alias && !c.is_extra())
            .last();
        if let Some(name) = target.and_then(|t| csharp_name(&path_text(t, src))) {
            push_module(&mut out, &name, line_of(using));
        }
    });
    // The declarations enclosing one start before it and end after it: a
    // stack of the open ones, in source order, gives each its full name. One
    // whose full name grows past the length cap is left out, and so is
    // everything nested in it.
    spaces.sort_by_key(|(decl, _)| decl.start_byte());
    let mut open: Vec<(usize, Option<String>)> = Vec::new();
    for (decl, name) in spaces {
        while open
            .last()
            .is_some_and(|(end, _)| *end <= decl.start_byte())
        {
            open.pop();
        }
        let full = match open.last() {
            Some((_, Some(outer))) => Some(format!("{outer}.{name}")),
            Some((_, None)) => None,
            None => Some(name),
        }
        .filter(|full| full.len() <= MAX_RUST_IMPORT_LEN);
        if let Some(full) = &full {
            push_declaration(&mut out, full, line_of(decl));
        }
        open.push((decl.end_byte(), full));
    }
    out
}

/// A C# namespace-or-type name as the resolver reads it: `global::` and the
/// `@` of a verbatim identifier dropped, type arguments cut off (`List<int>`
/// is `List`). `None` for anything else a `using` alias can name (a pointer
/// or a tuple type, an extern alias's `X::A`).
fn csharp_name(text: &str) -> Option<String> {
    let text = text.strip_prefix("global::").unwrap_or(text);
    let name: String = text
        .split('<')
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|&c| c != '@')
        .collect();
    let valid = name.split('.').all(|segment| {
        !segment.is_empty() && segment.chars().all(|c| c.is_alphanumeric() || c == '_')
    });
    valid.then_some(name)
}

// PHP `use` declarations — a group's clauses each under the group's prefix,
// functions and constants as classes are — and `require`/`include` (their
// `_once` forms too) of a path the expression writes down.
const PHP_QUERY: &str = r#"
(namespace_use_declaration) @use
(require_expression) @require
(require_once_expression) @require
(include_expression) @require
(include_once_expression) @require
"#;

/// PHP: one qualified name per `use` clause (`A\B\C`, no leading backslash,
/// its alias dropped), and one path per `require`/`include` of one.
fn php_imports(root: Node, src: &str, query: &Query) -> Vec<RawImport> {
    let mut out = Vec::new();
    for_each_match(root, query, src, |caps| {
        if out.len() >= MAX_RUST_IMPORTS {
            return;
        }
        if let Some(decl) = capture(caps, "use") {
            php_use(decl, src, &mut out);
        } else if let Some(expr) = capture(caps, "require")
            && let Some(path) = expr.named_child(0).and_then(|arg| php_path(arg, src))
        {
            push_module(&mut out, &path, line_of(expr));
        }
    });
    out
}

/// The names one PHP `use` declaration brings in: `use A\B, C` names `A\B`
/// and `C`; `use A\B\{C, D as E}` names `A\B\C` and `A\B\D`. Bounded as a
/// Rust group is ([`MAX_RUST_IMPORTS`], [`MAX_RUST_IMPORT_LEN`]): each entry
/// of a group carries its prefix.
fn php_use(decl: Node, src: &str, out: &mut Vec<RawImport>) {
    let php_name = |node: Node| path_text(node, src).trim_start_matches('\\').to_string();
    let mut cursor = decl.walk();
    let children: Vec<Node> = decl.named_children(&mut cursor).collect();
    let prefix = children
        .iter()
        .find(|c| matches!(c.kind(), "namespace_name" | "qualified_name" | "name"))
        .map(|p| php_name(*p))
        .unwrap_or_default();
    let mut clauses = Vec::new();
    for child in children {
        match child.kind() {
            "namespace_use_clause" => clauses.push(child),
            "namespace_use_group" => {
                let mut cursor = child.walk();
                clauses.extend(
                    child
                        .named_children(&mut cursor)
                        .filter(|c| c.kind() == "namespace_use_clause"),
                );
            }
            _ => {}
        }
    }
    for clause in clauses {
        if out.len() >= MAX_RUST_IMPORTS {
            return;
        }
        let alias = clause.child_by_field_name("alias");
        let mut cursor = clause.walk();
        let Some(name) = clause.named_children(&mut cursor).find(|n| {
            Some(*n) != alias && matches!(n.kind(), "name" | "qualified_name" | "namespace_name")
        }) else {
            continue;
        };
        let name = php_name(name);
        if prefix.len() + name.len() >= MAX_RUST_IMPORT_LEN {
            continue;
        }
        let full = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}\\{name}")
        };
        push_module(out, &full, line_of(clause));
    }
}

/// The path a `require`/`include` names, when it writes one down: a string
/// literal, or one appended to the file's own directory — `__DIR__ . '/x'`
/// and `dirname(__FILE__) . '/x'` (both `__DIR__/x`), `dirname(__DIR__) .
/// '/x'` (`__DIR__/../x`). A path computed any other way is data, not an
/// edge.
fn php_path(arg: Node, src: &str) -> Option<String> {
    let mut arg = arg;
    while arg.kind() == "parenthesized_expression" {
        arg = arg.named_child(0)?;
    }
    let literal = |node: Node| {
        matches!(node.kind(), "string" | "encapsed_string")
            .then(|| literal_text(node, src))
            .flatten()
    };
    let path = match arg.kind() {
        "binary_expression" => {
            let operator = arg.child_by_field_name("operator")?;
            if node_text(operator, src) != "." {
                return None;
            }
            let dir = php_dir(arg.child_by_field_name("left")?, src)?;
            format!("{dir}{}", literal(arg.child_by_field_name("right")?)?)
        }
        _ => literal(arg)?.to_string(),
    };
    (path.len() <= MAX_RUST_IMPORT_LEN).then_some(path)
}

/// The directory a PHP path expression starts from, when it is the file's
/// own (`__DIR__`, `dirname(__FILE__)`) or its parent (`dirname(__DIR__)`).
fn php_dir(node: Node, src: &str) -> Option<&'static str> {
    match node.kind() {
        "name" if node_text(node, src) == "__DIR__" => Some("__DIR__"),
        "function_call_expression" => {
            let function = node.child_by_field_name("function")?;
            if node_text(function, src) != "dirname" {
                return None;
            }
            let args = node.child_by_field_name("arguments")?;
            if args.named_child_count() != 1 {
                return None;
            }
            match node_text(args.named_child(0)?, src).trim() {
                "__FILE__" => Some("__DIR__"),
                "__DIR__" => Some("__DIR__/.."),
                _ => None,
            }
        }
        _ => None,
    }
}

// Ruby `require`, `require_relative` and `load` of a string literal, called
// as plain methods (no receiver); which of the three it is, the callee says.
const RUBY_QUERY: &str = r#"
(call
  method: (identifier) @fn
  arguments: (argument_list . (string) @path)
  !receiver)
"#;

/// Ruby: a `require` or `load` as written (`x`, a load-path feature), a
/// `require_relative` as the relative path it is (`./x`, `../x`).
fn ruby_imports(root: Node, src: &str, query: &Query) -> Vec<RawImport> {
    let mut out = Vec::new();
    for_each_match(root, query, src, |caps| {
        if out.len() >= MAX_RUST_IMPORTS {
            return;
        }
        let (Some(callee), Some(path)) = (capture(caps, "fn"), capture(caps, "path")) else {
            return;
        };
        let Some(text) = literal_text(path, src) else {
            return;
        };
        let module = match node_text(callee, src) {
            "require" | "load" => text.to_string(),
            "require_relative" if text.starts_with('.') || text.starts_with('/') => {
                text.to_string()
            }
            "require_relative" => format!("./{text}"),
            _ => return,
        };
        push_module(&mut out, &module, line_of(path));
    });
    out
}

/// Prefix of an Erlang `-include_lib("app/include/x.hrl")`'s specifier: the
/// path's first part names an application, found wherever the project keeps
/// it (`apps/`, `deps/`, `_build/…/lib/`) or else another package's, where a
/// plain `-include`'s path is the importer's own to find. No path an
/// `-include` writes begins with it.
pub const ERLANG_LIB: &str = "lib:";

// Erlang headers (`-include`, `-include_lib`: a path in one string, or in
// several written side by side) and the modules a file names as its
// behaviour (`-behaviour`, `-behavior`) or imports functions from (`-import`).
// And the modules its code names (`MENTION`): a remote call's or a remote
// type's (`shop_pricing:total_of(O)`, `shop_order:order()`), a function's
// taken by name (`fun shop_store:save/1`), a child spec's or any other
// module, function and arguments (`{shop_store, start_link, []}`).
const ERLANG_QUERY: &str = r#"
(pp_include) @include
(pp_include_lib) @include_lib
(import_attribute module: (atom) @module)
(behaviour_attribute name: (atom) @module)
(remote module: (remote_module module: (atom) @mention))
(external_fun module: (module name: (atom) @mention))
(tuple . (atom) @mention . (atom) . (list) .)
"#;

/// Erlang: a module by name (`gen_server`, unquoted), a header by its path
/// (`x.hrl`; an `-include_lib`'s prefixed [`ERLANG_LIB`]).
fn erlang_imports(root: Node, src: &str, query: &Query) -> Vec<RawImport> {
    let mut out = Vec::new();
    // Each module the code names, once, with the line it is first named on.
    let mut mentioned: std::collections::HashSet<String> = Default::default();
    let mut mentions: Vec<(String, usize)> = Vec::new();
    for_each_match(root, query, src, |caps| {
        if out.len() >= MAX_RUST_IMPORTS {
            return;
        }
        if let Some(module) = capture(caps, "mention") {
            let name = node_text(module, src).trim().trim_matches('\'');
            if name.len() <= MAX_RUST_IMPORT_LEN && mentioned.insert(name.to_string()) {
                mentions.push((name.to_string(), line_of(module)));
            }
            return;
        }
        if let Some(module) = capture(caps, "module") {
            let name = node_text(module, src).trim().trim_matches('\'');
            push_module(&mut out, name, line_of(module));
            return;
        }
        let (attr, lib) = match (capture(caps, "include"), capture(caps, "include_lib")) {
            (Some(attr), _) => (attr, false),
            (None, Some(attr)) => (attr, true),
            (None, None) => return,
        };
        // `-include("a" "b.hrl")` is one path, its strings joined; one with a
        // macro in it (`?DIR "/x.hrl"`) is not written down.
        let mut cursor = attr.walk();
        let mut path = String::new();
        for part in attr.children_by_field_name("file", &mut cursor) {
            match (part.kind(), literal_text(part, src)) {
                ("string", Some(text)) => path.push_str(text),
                _ => return,
            }
        }
        if path.len() > MAX_RUST_IMPORT_LEN {
            return;
        }
        if lib && !path.is_empty() {
            path.insert_str(0, ERLANG_LIB);
        }
        push_module(&mut out, &path, line_of(attr));
    });
    // None an attribute of the file names already (its behaviour, a module
    // it imports from).
    for (name, line) in mentions {
        if out.len() < MAX_RUST_IMPORTS && !out.iter().any(|stated| stated.module == name) {
            push_module(&mut out, &format!("{MENTION}{name}"), line);
        }
    }
    out
}

// Haskell `import`s — `qualified`, aliased, with an import list or a package
// name (`import "pkg" A.B`) alike. The module imported is the `module` field;
// an alias is a module node too, under another field.
const HASKELL_QUERY: &str = r#"
(import module: (module) @module)
"#;

/// Haskell: one module per `import` (`Data.Map`).
fn haskell_imports(root: Node, src: &str, query: &Query) -> Vec<RawImport> {
    let mut out = Vec::new();
    for_each_match(root, query, src, |caps| {
        if out.len() < MAX_RUST_IMPORTS
            && let Some(module) = capture(caps, "module")
        {
            push_module(&mut out, &path_text(module, src), line_of(module));
        }
    });
    out
}

// Zig `@import` of a string literal — a file (`x.zig`) or a package (`std`,
// `builtin`, a `build.zig.zon` dependency); another builtin (`@embedFile`)
// is not an import.
const ZIG_QUERY: &str = r#"
(builtin_function (builtin_identifier) @fn (arguments . (string) @path))
"#;

/// Zig: what each `@import` names, as written.
fn zig_imports(root: Node, src: &str, query: &Query) -> Vec<RawImport> {
    let mut out = Vec::new();
    for_each_match(root, query, src, |caps| {
        if out.len() >= MAX_RUST_IMPORTS {
            return;
        }
        let (Some(callee), Some(path)) = (capture(caps, "fn"), capture(caps, "path")) else {
            return;
        };
        if node_text(callee, src) == "@import"
            && let Some(text) = literal_text(path, src)
        {
            push_module(&mut out, text, line_of(path));
        }
    });
    out
}

// Swift: each module a file imports.
const SWIFT_QUERY: &str = "(import_declaration) @import";

/// Swift: each module a file imports, by its name — `import Foundation`,
/// `@testable import Shop`; of a declaration imported alone (`import
/// struct Foundation.URL`), its path (`Foundation.URL`): the module is its
/// first name.
fn swift_imports(root: Node, src: &str, query: &Query) -> Vec<RawImport> {
    let mut out = Vec::new();
    for_each_match(root, query, src, |caps| {
        if out.len() >= MAX_RUST_IMPORTS {
            return;
        }
        let Some(import) = capture(caps, "import") else {
            return;
        };
        let mut cursor = import.walk();
        let name = import
            .named_children(&mut cursor)
            .find(|c| c.kind() == "identifier")
            .map(|id| node_text(id, src).split_whitespace().collect::<String>());
        if let Some(name) = name.filter(|n| n.len() <= MAX_RUST_IMPORT_LEN) {
            push_module(&mut out, &name, line_of(import));
        }
    });
    out
}

/// Prefix of the file a Dafny `include` names (`include:../util/Seq.dfy`),
/// where an `import` names a module.
pub const DAFNY_INCLUDE: &str = "include:";

/// Separates the module a Dafny `import` names from the module it is
/// written in: `Seq@Collections.Lists` is `import Seq` inside `module
/// Collections.Lists`. Dafny looks a name up from the module that says it
/// outward, so `Seq` there is `Collections.Lists.Seq`, `Collections.Seq` or
/// `Seq`, the first there is. Never part of a module's name.
pub const DAFNY_WITHIN: char = '@';

/// A Dafny import's specifier as the module it names and the module it is
/// written in (empty at a file's top level): see [`DAFNY_WITHIN`].
pub fn dafny_import_parts(module: &str) -> (&str, &str) {
    module.split_once(DAFNY_WITHIN).unwrap_or((module, ""))
}

// Dafny: the files a file includes, the modules it declares and the
// modules those import, refine or replace.
const DAFNY_QUERY: &str = r#"
(include_directive (string_literal) @include)
(module_definition name: (qualified_name) @name) @module
(module_import) @import
"#;

/// Dafny: each `include`d file as written ([`DAFNY_INCLUDE`]); each module
/// the file declares, by its full name (declarations, see
/// `RawImport::is_mod_decl`): `module A { module B { … } }` declares `A`
/// and `A.B`, and so does `module A.B { … }`; and each module one of them
/// imports (`import opened M`, `import L = Std.Collections.Seq`), refines
/// or replaces, with the module that says so ([`DAFNY_WITHIN`]) — a module
/// refined is looked up from where the refining one is declared.
fn dafny_imports(root: Node, src: &str, query: &Query) -> Vec<RawImport> {
    let mut out = Vec::new();
    // Each module declaration with its own name and what it refines or
    // replaces; each import with the module it names and the name it
    // gives it (`import S = Std.Seq`).
    let mut modules: Vec<(Node, String, Option<String>)> = Vec::new();
    let mut imports: Vec<(Node, String, Option<String>)> = Vec::new();
    let name_of = |node: Node| {
        let name: String = node_text(node, src).split_whitespace().collect();
        (!name.is_empty() && name.len() <= MAX_RUST_IMPORT_LEN).then_some(name)
    };
    for_each_match(root, query, src, |caps| {
        if out.len() + modules.len() + imports.len() >= MAX_RUST_IMPORTS {
            return;
        }
        if let Some(include) = capture(caps, "include") {
            if let Some(path) = dafny_string(node_text(include, src))
                && path.len() <= MAX_RUST_IMPORT_LEN
            {
                push_module(
                    &mut out,
                    &format!("{DAFNY_INCLUDE}{path}"),
                    line_of(include),
                );
            }
            return;
        }
        if let (Some(decl), Some(name)) = (capture(caps, "module"), capture(caps, "name")) {
            let mut cursor = decl.walk();
            let base = decl
                .named_children(&mut cursor)
                .find(|c| matches!(c.kind(), "refines_clause" | "replaces_clause"))
                .and_then(|c| c.named_child(0))
                .and_then(name_of);
            if let Some(name) = name_of(name) {
                modules.push((decl, name, base));
            }
            return;
        }
        if let Some(import) = capture(caps, "import") {
            let mut cursor = import.walk();
            let target = import
                .named_children(&mut cursor)
                .find(|c| c.kind() == "qualified_name")
                .and_then(name_of);
            let alias = import.child_by_field_name("name").and_then(name_of);
            if let Some(target) = target {
                imports.push((import, target, alias));
            }
        }
    });
    // The declarations enclosing one start before it and end after it: a
    // stack of the open ones, in source order, gives each its full name (as
    // C#'s namespaces are read).
    modules.sort_by_key(|(decl, ..)| decl.start_byte());
    let mut open: Vec<(usize, String)> = Vec::new();
    let mut spans: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    let within = |name: &str, scope: &str| match scope.is_empty() {
        true => name.to_string(),
        false => format!("{name}{DAFNY_WITHIN}{scope}"),
    };
    let mut declared: std::collections::HashSet<String> = Default::default();
    // What is named, from which module, on which line; and the names the
    // imports bind, each in its module: `import S = Std.Seq` binds `S`,
    // `import Std.Seq` binds `Seq`.
    let mut named: Vec<(String, String, usize)> = Vec::new();
    let mut bound: Vec<(String, String, String)> = Vec::new();
    for (decl, name, base) in modules {
        while open
            .last()
            .is_some_and(|(end, _)| *end <= decl.start_byte())
        {
            open.pop();
        }
        let outer = open
            .last()
            .map_or("", |(_, outer)| outer.as_str())
            .to_string();
        let full = match outer.is_empty() {
            true => name,
            false => format!("{outer}.{name}"),
        };
        if full.len() > MAX_RUST_IMPORT_LEN {
            continue;
        }
        // `module A.B.C` declares `A` and `A.B` on its way to `A.B.C`.
        let own = full.len() - outer.len();
        for (at, _) in full
            .match_indices('.')
            .filter(|(at, _)| *at > full.len() - own)
            .chain([(full.len(), "")])
        {
            if declared.insert(full[..at].to_string()) {
                push_declaration(&mut out, &full[..at], line_of(decl));
            }
        }
        if let Some(base) = base {
            // Looked up from the module the refining one is in: its
            // name's own parent (`module A.B.C refines X` reads `X` in
            // `A.B`).
            let parent = full.rsplit_once('.').map_or("", |(parent, _)| parent);
            named.push((base, parent.to_string(), line_of(decl)));
        }
        spans.push((decl.byte_range(), full.clone()));
        open.push((decl.end_byte(), full));
    }
    for (import, target, alias) in imports {
        // The innermost module holding the import: the last one, in source
        // order, that does.
        let scope = spans
            .iter()
            .rev()
            .find(|(span, _)| span.start <= import.start_byte() && import.end_byte() <= span.end)
            .map_or("", |(_, name)| name.as_str());
        let last = target.rsplit('.').next().unwrap_or(&target);
        let name = alias.unwrap_or_else(|| last.to_string());
        if name != target {
            bound.push((scope.to_string(), name, target.clone()));
        }
        named.push((target, scope.to_string(), line_of(import)));
    }
    for (target, scope, line) in named {
        // A path that begins with a name an import bound is that import's
        // module's (`import Small = Large.Small` after `import Large =
        // Uint16Seq`), read from where the import stands.
        let (mut target, mut scope) = (target, scope);
        for _ in 0..DAFNY_ALIAS_HOPS {
            let first = target.split('.').next().unwrap_or("");
            let mut around = Some(scope.as_str());
            let mut found = None;
            while let Some(module) = around {
                found = bound
                    .iter()
                    .find(|(at, name, to)| at == module && name == first && *to != target);
                if found.is_some() {
                    break;
                }
                around = match module.rsplit_once('.') {
                    Some((outer, _)) => Some(outer),
                    None => (!module.is_empty()).then_some(""),
                };
            }
            let Some((at, _, to)) = found else { break };
            target = format!("{to}{}", &target[first.len()..]);
            scope = at.clone();
        }
        if target.len() <= MAX_RUST_IMPORT_LEN {
            push_module(&mut out, &within(&target, &scope), line);
        }
    }
    out.sort_by_key(|raw| raw.line);
    out
}

/// Most imports' names a Dafny path is read through: a name bound to a
/// path that begins with another bound name, and so on.
const DAFNY_ALIAS_HOPS: usize = 4;

/// What a Dafny string literal says, when it writes a path out: a plain
/// one's text with its escaped backslashes and quotes read, a verbatim
/// one's (`@"…"`) with its doubled quotes.
fn dafny_string(literal: &str) -> Option<String> {
    let literal = literal.trim();
    if let Some(verbatim) = literal.strip_prefix("@\"") {
        return Some(verbatim.strip_suffix('"')?.replace("\"\"", "\""));
    }
    let inner = literal.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.push(chars.next()?),
            c => out.push(c),
        }
    }
    Some(out)
}

// A shell script's commands: the ones that read another script are picked
// out by their words in `bash_imports`.
const BASH_QUERY: &str = r#"
(command name: (command_name) @name) @command
"#;

/// Prefix of a script a shell script runs (`./build.sh`, `bash
/// "$HERE/build.sh"`) where a `source` reads one into itself: a dependency
/// only on a file the project has. No path a `source` writes begins with it.
pub const SHELL_RUN: &str = "run:";

/// The extensions a shell script goes by.
pub const SHELL_EXTENSIONS: [&str; 4] = [".sh", ".bash", ".zsh", ".ksh"];

/// Shell: the script each `source x.sh` and `. x.sh` reads, as written with
/// its quotes off (`$HERE/../lib/x.sh`, `$(dirname "$0")/x.sh`), and each
/// script run by its path or handed to a shell ([`SHELL_RUN`]). A path that
/// is a variable alone (`. "$1"`), or has one after its start
/// (`"lib/$name.sh"`), names no file as written.
fn bash_imports(root: Node, src: &str, query: &Query) -> Vec<RawImport> {
    let mut out = Vec::new();
    for_each_match(root, query, src, |caps| {
        if out.len() >= MAX_RUST_IMPORTS {
            return;
        }
        let (Some(name), Some(command)) = (capture(caps, "name"), capture(caps, "command")) else {
            return;
        };
        let name = shell_word(node_text(name, src));
        let mut cursor = command.walk();
        let mut arguments = command
            .children_by_field_name("argument", &mut cursor)
            .map(|a| shell_word(node_text(a, src)));
        let script = |path: &String| {
            let (_, rest) = shell_path(path);
            SHELL_EXTENSIONS.iter().any(|e| rest.ends_with(e))
        };
        let run = match name.as_str() {
            "source" | "." => {
                if let Some(path) = arguments.next().filter(|p| names_a_shell_path(p)) {
                    push_module(&mut out, &path, line_of(command));
                }
                return;
            }
            // The script a shell is handed: its first word that is no option.
            "bash" | "sh" | "zsh" | "ksh" | "dash" | "exec" => {
                arguments.find(|a| !a.starts_with('-'))
            }
            _ => name.contains('/').then_some(name),
        };
        if let Some(path) = run.filter(|p| names_a_shell_path(p) && script(p)) {
            push_module(&mut out, &format!("{SHELL_RUN}{path}"), line_of(command));
        }
    });
    out
}

/// A shell word with its quotes off, a command substitution's own kept
/// (`"$(dirname "$0")/x.sh"` is `$(dirname "$0")/x.sh`).
fn shell_word(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut depth = 0usize;
    let mut previous = '\0';
    for c in text.chars() {
        match c {
            '(' if previous == '$' || depth > 0 => depth += 1,
            ')' if depth > 0 => depth -= 1,
            '"' | '\'' if depth == 0 => {
                previous = c;
                continue;
            }
            _ => {}
        }
        out.push(c);
        previous = c;
    }
    out
}

/// Whether a shell word names a file as written: a path, after at most one
/// expansion at its start.
fn names_a_shell_path(word: &str) -> bool {
    let (_, rest) = shell_path(word);
    !rest.is_empty()
        && rest != "/"
        && !word.starts_with(['<', '>', '-'])
        && !rest.contains(['$', '`', '*', '?', '<', '>', ' '])
}

/// A shell path as its leading expansion and the rest: `$HERE/lib/x.sh` is
/// `$HERE` and `/lib/x.sh`, `$(dirname "$0")/x.sh` and `${ROOT}/x.sh` so too,
/// `lib/x.sh` has none. An expansion a name runs on from (`$prefix.sh`) is
/// part of the name: no leading folder, and the rest is the whole word.
pub fn shell_path(word: &str) -> (Option<&str>, &str) {
    let closing = |open: char, close: char, from: usize| {
        let mut depth = 0usize;
        word[from..].char_indices().find_map(|(i, c)| {
            if c == open {
                depth += 1;
            } else if c == close {
                depth -= 1;
            }
            (depth == 0).then_some(from + i + 1)
        })
    };
    let end = if word.starts_with("$(") {
        closing('(', ')', 1)
    } else if word.starts_with("${") {
        closing('{', '}', 1)
    } else if let Some(rest) = word.strip_prefix('`') {
        rest.find('`').map(|at| at + 2)
    } else if let Some(rest) = word.strip_prefix('$') {
        let name = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(rest.len());
        (name > 0).then_some(name + 1)
    } else {
        None
    };
    match end {
        Some(end) if word[end..].starts_with('/') || end == word.len() => {
            (Some(&word[..end]), &word[end..])
        }
        _ => (None, word),
    }
}

// C's and C++'s `#include "cart.hpp"` and `#include <vector>`; an include
// of a macro (`#include CONFIG_H`) names no file as written.
const C_QUERY: &str = r#"
(preproc_include path: [(string_literal) (system_lib_string)] @path)
"#;

/// C and C++: each `#include`, a quoted one as its path (`cart.hpp`), an
/// angle-bracketed one with its brackets (`<vector>`), which the resolver
/// looks for in the include path only, never beside the includer.
fn c_includes(root: Node, src: &str, query: &Query) -> Vec<RawImport> {
    let mut out = Vec::new();
    for_each_match(root, query, src, |caps| {
        if out.len() >= MAX_RUST_IMPORTS {
            return;
        }
        let Some(path) = capture(caps, "path") else {
            return;
        };
        let module = match path.kind() {
            "system_lib_string" => Some(node_text(path, src).trim()),
            _ => literal_text(path, src).map(str::trim),
        };
        if let Some(module) = module.filter(|m| !matches!(*m, "" | "<>")) {
            push_module(&mut out, module, line_of(path));
        }
    });
    out
}

/// Strip a single pair of surrounding `"`, `'` or backtick quotes.
fn strip_quotes(s: &str) -> &str {
    let s = s.trim();
    let bytes = s.as_bytes();
    if bytes.len() >= 2 {
        let first = bytes[0];
        let last = bytes[bytes.len() - 1];
        if (first == b'"' || first == b'\'' || first == b'`') && first == last {
            return &s[1..s.len() - 1];
        }
    }
    s
}

/// JSON with comments (`//`, `/* */`) and trailing commas → strict JSON, the
/// dialect tsconfig files are written in. String contents are left alone.
pub fn strip_jsonc(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut last = 0; // start of the pending verbatim run
    let mut in_string = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            match b {
                b'\\' => i += 1,
                b'"' => in_string = false,
                _ => {}
            }
            i += 1;
            continue;
        }
        match b {
            b'"' => {
                in_string = true;
                i += 1;
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                out.push_str(&text[last..i]);
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                last = i;
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                out.push_str(&text[last..i]);
                i += 2;
                while i < bytes.len() && !(bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/')) {
                    i += 1;
                }
                i = (i + 2).min(bytes.len());
                last = i;
            }
            b',' => {
                // A comma whose next significant character closes the
                // container is a trailing comma: drop it.
                let mut j = i + 1;
                loop {
                    while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if bytes.get(j) == Some(&b'/') && bytes.get(j + 1) == Some(&b'/') {
                        while j < bytes.len() && bytes[j] != b'\n' {
                            j += 1;
                        }
                    } else if bytes.get(j) == Some(&b'/') && bytes.get(j + 1) == Some(&b'*') {
                        j += 2;
                        while j < bytes.len()
                            && !(bytes[j] == b'*' && bytes.get(j + 1) == Some(&b'/'))
                        {
                            j += 1;
                        }
                        j = (j + 2).min(bytes.len());
                    } else {
                        break;
                    }
                }
                if matches!(bytes.get(j), Some(b'}' | b']')) {
                    out.push_str(&text[last..i]);
                    last = i + 1;
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    out.push_str(&text[last..]);
    out
}

#[cfg(test)]
mod extraction_tests {
    use super::*;

    /// A19: the explain prompt's import list reads as the code wrote it —
    /// none of the extraction's encodings (`pub `, `::*`, `.:name`) reach the
    /// model as if they were syntax.
    #[test]
    fn an_import_reads_as_the_statement_that_wrote_it() {
        let raw = |module: &str, is_mod_decl: bool| RawImport {
            module: module.into(),
            line: 1,
            is_mod_decl,
        };
        assert_eq!(
            statement_of(&raw("pub app::model::*", false), Lang::Rust),
            "pub use app::model::*"
        );
        assert_eq!(
            statement_of(&raw("super::*", false), Lang::Rust),
            "use super::*"
        );
        assert_eq!(
            statement_of(&raw("crate::a::B", false), Lang::Rust),
            "use crate::a::B"
        );
        assert_eq!(statement_of(&raw("model", true), Lang::Rust), "mod model");
        assert_eq!(
            statement_of(&raw(".:views", false), Lang::Python),
            "from . import views"
        );
        assert_eq!(
            statement_of(&raw("..:up", false), Lang::Python),
            "from .. import up"
        );
        assert_eq!(
            statement_of(&raw("os.path", false), Lang::Python),
            "os.path"
        );
        assert_eq!(
            statement_of(&raw("./util", false), Lang::TypeScript),
            "./util"
        );
    }

    fn modules(src: &str, lang: &str) -> Vec<String> {
        imports_of(src, lang)
            .into_iter()
            .map(|i| i.module)
            .collect()
    }

    /// A Lean `import` names one module, its dotted name whole, whatever
    /// comes before it (`public`, `meta`) or after `import` (`all`).
    #[test]
    fn a_lean_import_names_its_whole_module() {
        let src = "module\n\nimport Mathlib.Data.Nat.Basic\npublic import Std.Data.HashMap\nimport Init\n\ndef x := 1\n";
        assert_eq!(
            modules(src, "lean"),
            ["Mathlib.Data.Nat.Basic", "Std.Data.HashMap", "Init"]
        );
        let lines: Vec<usize> = imports_of(src, "lean").iter().map(|i| i.line).collect();
        assert_eq!(lines, [3, 4, 5]);
    }

    /// Every import query compiles, once, for exactly the languages that have
    /// an import model.
    #[test]
    fn import_queries_compile_for_every_language_with_an_import_model() {
        for &lang in Lang::ALL {
            match import_query(lang) {
                Ok(_) => {}
                Err(QueryError::Unsupported) => assert!(
                    matches!(
                        lang,
                        Lang::C
                            | Lang::Cpp
                            | Lang::Json
                            | Lang::Yaml
                            | Lang::Toml
                            | Lang::Html
                            | Lang::Css
                            | Lang::Scss
                            | Lang::Less
                            | Lang::Vue
                            | Lang::Svelte
                            | Lang::Astro
                            | Lang::Sql
                            | Lang::Latex
                            | Lang::Bibtex
                            | Lang::Typst
                    ),
                    "{lang:?} lost its import model"
                ),
                Err(e) => panic!("{lang:?}: {e}"),
            }
        }
        // Compiled once: the same query object comes back.
        let a = import_query(Lang::Rust).unwrap() as *const Query;
        let b = import_query(Lang::Rust).unwrap() as *const Query;
        assert_eq!(a, b);
    }

    /// A grouped `use` names every path in it. Collapsing it to the common
    /// prefix sent `use crate::{a::b, c}` to the crate root.
    #[test]
    fn a_grouped_rust_use_yields_every_path_it_names() {
        let src = "use crate::{a::b, c, d::{self, e as f}, g::*};\n\
                   use std::collections::HashMap;\n\
                   use ::std::fs;\n\
                   use super::gamma::{\n    x,\n    y,\n};\n\
                   use self::inner::*;\n\
                   mod alpha;\nmod inline { use crate::z; }\n";
        let imports = imports_of(src, "rust");
        let uses: Vec<(&str, usize)> = imports
            .iter()
            .filter(|i| !i.is_mod_decl)
            .map(|i| (i.module.as_str(), i.line))
            .collect();
        assert_eq!(
            uses,
            vec![
                ("crate::a::b", 1),
                ("crate::c", 1),
                ("crate::d", 1),
                ("crate::d::e", 1),
                ("crate::g::*", 1),
                ("std::collections::HashMap", 2),
                ("::std::fs", 3),
                ("super::gamma::x", 5),
                ("super::gamma::y", 6),
                ("self::inner::*", 8),
                ("crate::z", 10),
            ]
        );
        let mods: Vec<&str> = imports
            .iter()
            .filter(|i| i.is_mod_decl)
            .map(|i| i.module.as_str())
            .collect();
        assert_eq!(mods, vec!["alpha"], "an inline `mod x {{}}` is not a file");
    }

    /// A `use` records whether it re-exports and whether it is a glob in the
    /// specifier itself, so the index cache and the wire carry both unchanged
    /// (the import graph needs them to tell a facade from a dependency).
    /// A module declaration carries the file its `#[path]` names, past its
    /// other attributes and comments; one under `cfg_attr` does not.
    #[test]
    fn a_rust_module_declaration_keeps_its_path_attribute() {
        let src = "#[path = \"sys/my win.rs\"]\n#[cfg(windows)]\n// The backend.\nmod windows;\nmod plain;\n#[cfg_attr(unix, path = \"u.rs\")]\nmod maybe;\n";
        let got = imports_of(src, "rust");
        let modules: Vec<&str> = got.iter().map(|r| r.module.as_str()).collect();
        assert_eq!(modules, ["windows=sys/my win.rs", "plain", "maybe"]);
        assert_eq!(
            statement_of(&got[0], Lang::Rust),
            "#[path = \"sys/my win.rs\"] mod windows"
        );
        assert_eq!(statement_of(&got[1], Lang::Rust), "mod plain");
    }

    #[test]
    fn rust_uses_record_reexports_and_globs() {
        let src = "pub use a::b;\npub(crate) use c::*;\npub(self) use d::e;\n\
                   use f::{g, h::*};\npub(in crate::x) use i::{j, k as l};\n\
                   #[cfg(test)]\npub(super) use m;\nmod n;\n";
        assert_eq!(
            modules(src, "rust"),
            [
                "pub a::b", "pub c::*", "d::e", "f::g", "f::h::*", "pub i::j", "pub i::k", "pub m",
                "n"
            ]
        );
        let u = crate::rustscope::RustUse::parse("pub c::*");
        assert!(u.glob && u.reexport && u.path == "c");
    }

    /// What a `cfg…!` block holds is the file's own: its uses and modules
    /// are read, each on its line, as salvo's facade re-exports its crates
    /// (`cfg_feature! { pub use salvo_cache as cache; }`). A macro that
    /// writes code holds that code's uses, not the file's.
    #[test]
    fn rust_uses_inside_a_cfg_block_are_read() {
        let src = "use a::b;\n\
                   cfg_feature! {\n    #![feature = \"cache\"]\n    pub use salvo_cache as cache;\n}\n\
                   cfg_if! {\n    if #[cfg(unix)] {\n        mod unix;\n    }\n}\n\
                   quote! { use generated::Thing; }\n\
                   cfg_rt! { cfg_net! { use tokio::net; } }\n";
        let got = imports_of(src, "rust");
        let said: Vec<(&str, usize)> = got.iter().map(|r| (r.module.as_str(), r.line)).collect();
        assert_eq!(
            said,
            [
                ("a::b", 1),
                ("pub salvo_cache", 4),
                ("unix", 8),
                ("tokio::net", 12)
            ]
        );
    }

    /// Deeply nested groups must not overflow the stack: the nesting is the
    /// repository's.
    #[test]
    fn deeply_nested_use_groups_do_not_recurse() {
        const DEPTH: usize = 5_000;
        let src = format!("use {}x{};\n", "a::{".repeat(DEPTH), "}".repeat(DEPTH));
        std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || {
                // A path that long is no real one: it is left out.
                assert!(imports_of(&src, "rust").is_empty());
            })
            .unwrap()
            .join()
            .expect("expanding the use tree must not overflow the stack");
        // One nested within the length cap is kept whole.
        let src = format!("use {}x{};\n", "a::{".repeat(100), "}".repeat(100));
        let imports = imports_of(&src, "rust");
        assert_eq!(imports.len(), 1);
        assert_eq!(imports[0].module.matches("::").count(), 100);
    }

    /// A list's entries share its prefix: a long prefix over many entries
    /// costs neither entries × prefix of memory nor more than the per-file
    /// cap of paths.
    #[test]
    fn a_wide_use_list_is_bounded() {
        let prefix = "a".repeat(1000);
        let src = format!("use {prefix}::{{{}}};\n", vec!["b"; 100_000].join(","));
        let imports = imports_of(&src, "rust");
        assert_eq!(imports.len(), MAX_RUST_IMPORTS);
        assert!(imports.iter().all(|i| i.module == format!("{prefix}::b")));
        // A prefix over the length cap yields nothing.
        let src = format!("use {}::{{b, c}};\n", "a".repeat(2000));
        assert!(imports_of(&src, "rust").is_empty());
        // Declarations count too: scoping copies their modules into each.
        let src = "mod m;\n".repeat(MAX_RUST_IMPORTS + 10);
        assert_eq!(imports_of(&src, "rust").len(), MAX_RUST_IMPORTS);
    }

    /// Python's relative form gives each name the dots it imports from, so
    /// it is bounded as a Rust list is: no more than the per-file cap of
    /// paths, and none over the length cap.
    #[test]
    fn a_wide_relative_python_import_is_bounded() {
        let names = vec!["b"; 100_000].join(", ");
        let src = format!("from {} import {names}\n", ".".repeat(1000));
        let imports = imports_of(&src, "python");
        assert_eq!(imports.len(), MAX_RUST_IMPORTS);
        assert!(imports.iter().all(|i| i.module.len() < MAX_RUST_IMPORT_LEN));
        let src = format!("from {} import b, c\n", ".".repeat(2000));
        assert!(imports_of(&src, "python").is_empty());
    }

    /// `from . import views` names `views` OF the package (a submodule or an
    /// attribute of its `__init__.py`), not the package itself; so does
    /// `from .pkg import x`, of `.pkg`, and `from mod import y`, of `mod`. A
    /// star import names the module alone.
    #[test]
    fn python_relative_from_import_names_each_submodule() {
        let src = "import os\nimport a.b.c as x\nfrom . import views, models as m\n\
                   from .. import (up)\nfrom . import *\nfrom .pkg import thing\nfrom mod import y\n\
                   from mod import *\n";
        assert_eq!(
            modules(src, "python"),
            vec![
                "os",
                "a.b.c",
                ".:views",
                ".:models",
                "..:up",
                ".",
                ".pkg:thing",
                "mod:y",
                "mod"
            ]
        );
    }

    /// CommonJS and dynamic imports are edges too; a computed specifier and a
    /// method called `require` are not.
    #[test]
    fn js_require_and_dynamic_import_are_extracted() {
        let src = "import a from './a';\nexport { b } from '../b';\n\
                   const c = require('./c');\nconst lazy = import('./lazy');\n\
                   require(name);\nloader.require('./not-an-import');\nimport 'side-effect';\n";
        for lang in ["javascript", "typescript", "tsx"] {
            assert_eq!(
                modules(src, lang),
                vec!["./a", "../b", "./c", "./lazy", "side-effect"],
                "{lang}"
            );
        }
        let ts = "import fs = require('fs');\nimport type { T } from './types';\n";
        assert_eq!(modules(ts, "typescript"), vec!["fs", "./types"]);
    }

    #[test]
    fn go_imports_in_every_form() {
        let src = "package p\n\nimport (\n\t\"fmt\"\n\tx \"example.com/a/b\"\n\t. \"example.com/c\"\n\t_ \"example.com/d\"\n)\n\
                   import \"os\"\nimport `raw/path`\n";
        let imports = imports_of(src, "go");
        let got: Vec<(&str, usize)> = imports
            .iter()
            .map(|i| (i.module.as_str(), i.line))
            .collect();
        assert_eq!(
            got,
            vec![
                ("fmt", 4),
                ("example.com/a/b", 5),
                ("example.com/c", 6),
                ("example.com/d", 7),
                ("os", 9),
                ("raw/path", 10),
            ]
        );
    }

    #[test]
    fn dart_imports_and_exports() {
        let src = "import 'dart:async';\nimport 'src/p.dart' as p;\nexport 'src/q.dart' show Q;\n";
        assert_eq!(
            modules(src, "dart"),
            vec!["dart:async", "src/p.dart", "src/q.dart"]
        );
        // A library's parts are declarations of it; a part names its library.
        let library = "import 'package:bloc/bloc.dart';\npart 'cart_state.dart';\n";
        let parts: Vec<(String, bool)> = imports_of(library, "dart")
            .into_iter()
            .map(|r| (r.module, r.is_mod_decl))
            .collect();
        assert_eq!(
            parts,
            [
                ("package:bloc/bloc.dart".to_string(), false),
                ("cart_state.dart".to_string(), true)
            ]
        );
        assert_eq!(
            modules("part of 'cart_bloc.dart';\n", "dart"),
            vec![format!("{DART_PART_OF}cart_bloc.dart")]
        );
        // (An old part names its library by name, which no file is.)
        assert!(modules("part of cart.bloc;\n", "dart").is_empty());
    }

    #[test]
    fn languages_without_an_import_model_extract_nothing() {
        assert!(imports_of("{\"a\": 1}\n", "json").is_empty());
        assert!(imports_of("include: ./lib.yml\n", "yaml").is_empty());
        assert!(imports_of("x", "klingon").is_empty());
    }

    /// The module of each import, and whether it is a declaration.
    fn entries(src: &str, lang: &str) -> Vec<(String, bool)> {
        imports_of(src, lang)
            .into_iter()
            .map(|i| (i.module, i.is_mod_decl))
            .collect()
    }

    fn uses(modules: &[&str]) -> Vec<(String, bool)> {
        modules.iter().map(|m| (m.to_string(), false)).collect()
    }

    /// A Java file declares its package (no import: what its own imports
    /// resolve under) and imports a class, a package's every class, or a
    /// class's static member.
    #[test]
    fn java_imports_and_the_package_they_resolve_from() {
        let src = "@Deprecated\npackage com.acme.app;\n\nimport com.acme.util.Strings;\n\
                   import java.util.*;\nimport static org.junit.Assert.assertEquals;\n\
                   import static com.acme.Consts.*;\nclass A {}\n";
        let mut want = vec![("com.acme.app".to_string(), true)];
        want.extend(uses(&[
            "com.acme.util.Strings",
            "java.util.*",
            "org.junit.Assert.assertEquals",
            "com.acme.Consts.*",
        ]));
        assert_eq!(entries(src, "java"), want);
        let lines: Vec<usize> = imports_of(src, "java").iter().map(|i| i.line).collect();
        assert_eq!(lines, [2, 4, 5, 6, 7]);
    }

    /// Kotlin's imports are Java's — a star, an alias the same import —
    /// and so is its package; Scala's chained packages are one, a selector
    /// group names each of its members, a wildcard (`_` or `*`) the
    /// package; Elixir's `alias`, `import`, `use` and `require` each name
    /// a module (`alias A.{B, C}` two), and a file declares each module it
    /// defines, a nested one by its full name.
    #[test]
    fn kotlin_scala_and_elixir_imports() {
        let kt = "package com.acme.shop\n\nimport kotlin.math.max\nimport com.acme.model.*\n\
                  import com.acme.repo.OrderRepository as Repo\n\nclass A {\n  fun inner() = 1\n}\n\
                  interface Priced\nobject Registry\ntypealias Cents = Int\nval rate = 10\n\
                  fun totalOf(a: A): Int = 1\nfun totalOf(a: A, b: A): Int = 2\n";
        let mut want = vec![("com.acme.shop".to_string(), true)];
        want.extend(uses(&[
            "kotlin.math.max",
            "com.acme.model.*",
            "com.acme.repo.OrderRepository",
        ]));
        // What the file declares at its top level, each name once: what an
        // import of a name no file is named after resolves against.
        for name in ["A", "Priced", "Registry", "Cents", "rate", "totalOf"] {
            want.push((format!("declares:com.acme.shop.{name}"), true));
        }
        let mut got = entries(kt, "kotlin");
        let declared = got.split_off(want.len() - 6);
        let mut sorted = (declared, want.split_off(want.len() - 6));
        sorted.0.sort();
        sorted.1.sort();
        assert_eq!(got, want);
        assert_eq!(sorted.0, sorted.1);
        // A file of no package declares nothing an import could name.
        assert!(entries("class A\n", "kotlin").is_empty());
        let scala = "package com.acme\npackage shop\n\nimport scala.util.{Try, Success => Ok}\n\
                     import com.acme.model._\nimport com.acme.repo.OrderRepository\n\
                     import cats.implicits.*\n\nclass A {\n  def inner = 1\n}\ntrait Priced\n\
                     object Registry\npackage object pricing {\n  def totalOf(a: A): Int = 1\n}\n";
        let mut want = uses(&[
            "scala.util.Try",
            "scala.util.Success",
            "com.acme.model.*",
            "com.acme.repo.OrderRepository",
            "cats.implicits.*",
        ]);
        want.push(("com.acme.shop".to_string(), true));
        // A package object's members are imported as its package's: the
        // object is what the file declares.
        for name in ["A", "Priced", "Registry", "pricing"] {
            want.push((format!("declares:com.acme.shop.{name}"), true));
        }
        assert_eq!(entries(scala, "scala"), want);
        let ex = "defmodule Shop.Checkout do\n  alias Shop.{Order, Repo}\n  alias Shop.Pricing.Tax\n\
                  alias Shop.Billing, as: B\n  import Ecto.Query, only: [from: 2]\n  use GenServer\n\
                  require Logger\n  @behaviour Shop.Runner\n\n\
                  defmodule Error do\n    defexception [:message]\n  end\n\n\
                  def run(id) do\n    order = %Order{id: id}\n    Shop.Store.save(order)\n\
                  Shop.Store.flush()\n    B.charge(order)\n    B.Card.check(order)\n    Tax.of(order)\n\
                  Enum.map([], & &1)\n    __MODULE__.Error\n    [Shop.Worker]\n  end\nend\n\n\
                  defimpl Shop.Priced, for: Shop.Order do\n  def price(o), do: o.id\nend\n";
        let mut got = entries(ex, "elixir");
        got.sort();
        let mut want = uses(&[
            "Shop.Order",
            "Shop.Repo",
            "Shop.Pricing.Tax",
            "Shop.Billing",
            "Ecto.Query",
            "GenServer",
            "Logger",
            // Named in the code with no statement to import them, each
            // once and in full — an alias read back to its module; one a
            // statement names already (`%Order{}`, `B.charge`) is not
            // named again.
            "mention:Shop.Runner",
            "mention:Shop.Store",
            "mention:Shop.Billing.Card",
            "mention:Enum",
            "mention:Shop.Worker",
            "mention:Shop.Priced",
        ]);
        want.push(("Shop.Checkout".to_string(), true));
        want.push(("Shop.Checkout.Error".to_string(), true));
        want.sort();
        assert_eq!(got, want);
    }

    /// A C# `using` names a namespace or a type, however it is written —
    /// `global`, `static`, aliased, with type arguments — and a file declares
    /// every namespace it opens, a nested one by its full name.
    #[test]
    fn csharp_usings_and_the_namespaces_a_file_declares() {
        let src = "global using Acme.Core;\nusing static Acme.Util.Strings;\n\
                   using Map = System.Collections.Generic.Dictionary<string, int>;\n\
                   using global::System.Text;\nusing System;\n\
                   namespace Acme.App {\n  using Acme.Data;\n  namespace Web { class C {} }\n}\n\
                   namespace Acme.Other { }\n";
        let mut want = uses(&[
            "Acme.Core",
            "Acme.Util.Strings",
            "System.Collections.Generic.Dictionary",
            "System.Text",
            "System",
            "Acme.Data",
        ]);
        want.extend([
            ("Acme.App".to_string(), true),
            ("Acme.App.Web".to_string(), true),
            ("Acme.Other".to_string(), true),
        ]);
        assert_eq!(entries(src, "csharp"), want);
        // A file-scoped namespace declares the file's one namespace.
        assert_eq!(
            entries(
                "namespace Acme.Lib;\nusing Acme.Core;\nclass X {}\n",
                "csharp"
            ),
            [
                ("Acme.Core".to_string(), false),
                ("Acme.Lib".to_string(), true)
            ]
        );
    }

    /// A PHP `use` names each class (function, constant) it brings in, a
    /// group's under its prefix; `require`/`include` name the path a literal
    /// writes down, also when it is appended to the file's own directory —
    /// not one computed any other way.
    #[test]
    fn php_uses_and_required_paths() {
        let src = "<?php\nnamespace App\\Http;\nuse App\\Models\\User;\n\
                   use App\\Support\\{Str, Arr as A};\nuse function App\\Helpers\\format_date;\n\
                   use \\Psr\\Log\\LoggerInterface as Log, Monolog\\Logger;\n\
                   class K { use SomeTrait; }\n\
                   require 'config.php';\nrequire_once __DIR__ . '/lib/a.php';\n\
                   include(\"views/b.php\");\ninclude_once dirname(__FILE__) . '/c.php';\n\
                   require dirname(__DIR__) . '/vendor/autoload.php';\n\
                   require $path;\ninclude \"x$y.php\";\n";
        assert_eq!(
            modules(src, "php"),
            [
                "App\\Models\\User",
                "App\\Support\\Str",
                "App\\Support\\Arr",
                "App\\Helpers\\format_date",
                "Psr\\Log\\LoggerInterface",
                "Monolog\\Logger",
                "config.php",
                "__DIR__/lib/a.php",
                "views/b.php",
                "__DIR__/c.php",
                "__DIR__/../vendor/autoload.php",
            ]
        );
    }

    /// Ruby's `require` and `load` name a feature on the load path, a
    /// `require_relative` a path relative to the file; only a plain string
    /// is an import, and only as a call of the file's own (no receiver).
    #[test]
    fn ruby_requires_of_a_literal() {
        let src = "require \"json\"\nrequire 'acme/widget' unless defined?(Acme)\n\
                   require_relative 'support/helper'\nrequire_relative \"../lib/x\"\n\
                   load \"tasks/setup.rb\"\nrequire(\"set\")\nrequire \"a#{b}\"\n\
                   Kernel.require 'not_this'\nrequire name\n";
        assert_eq!(
            modules(src, "ruby"),
            [
                "json",
                "acme/widget",
                "./support/helper",
                "../lib/x",
                "tasks/setup.rb",
                "set"
            ]
        );
    }

    /// Erlang headers by path (an `-include_lib`'s marked as such) and the
    /// modules a file implements or imports from; then each module its
    /// code names besides — a remote call's, a function's taken by name, a
    /// child spec's — once, as a mention.
    #[test]
    fn erlang_includes_behaviours_and_imports() {
        let src = "-module(m).\n-include(\"m.hrl\").\n-include_lib(\"kernel/include/file.hrl\").\n\
                   -include(\"inc/\" \"defs.hrl\").\n-include(?DIR \"x.hrl\").\n\
                   -behaviour(gen_server).\n-behavior('my_behaviour').\n\
                   -import(lists, [map/2]).\nf() -> io:format(\"x\").\n\
                   g(X) -> lists:reverse(X), io:nl(), F = fun shop_store:save/1,\n\
                   ?MODULE:f(), X:run(), #{start => {shop_sup, start_link, []}},\n\
                   {ok, error, []}.\n";
        assert_eq!(
            modules(src, "erlang"),
            [
                "m.hrl",
                "lib:kernel/include/file.hrl",
                "inc/defs.hrl",
                "gen_server",
                "my_behaviour",
                "lists",
                "mention:io",
                "mention:shop_store",
                "mention:shop_sup",
                "mention:ok"
            ]
        );
        let lib = &imports_of(src, "erlang")[1];
        assert_eq!(
            statement_of(lib, Lang::Erlang),
            "-include_lib(\"kernel/include/file.hrl\")"
        );
    }

    /// A Haskell import names its module, whatever qualifies it; an alias is
    /// no import.
    #[test]
    fn haskell_imports_name_their_module() {
        let src = "module Main where\nimport qualified Data.Map as M\nimport Foo.Bar (x)\n\
                   import \"text\" Data.Text\nimport Data.List hiding (sort)\nmain = pure ()\n";
        assert_eq!(
            modules(src, "haskell"),
            ["Data.Map", "Foo.Bar", "Data.Text", "Data.List"]
        );
    }

    /// Zig's `@import` names a file or a package; no other builtin imports.
    /// C's and C++'s includes: a quoted one by its path, an angle one with
    /// its brackets; an include of a macro, and one in a comment, by none.
    #[test]
    fn c_and_cpp_includes() {
        let src = "#include <stdio.h>\n#include \"util/x.h\"\n#include CONFIG_H\n\
                   // #include \"no.h\"\n#if 1\n#  include <sys/stat.h>\n#endif\n";
        assert_eq!(modules(src, "c"), ["<stdio.h>", "util/x.h", "<sys/stat.h>"]);
        let cpp = "#include <vector>\n#include \"cart.hpp\"\nint main() {}\n";
        assert_eq!(modules(cpp, "cpp"), ["<vector>", "cart.hpp"]);
    }

    #[test]
    fn zig_imports_files_and_packages() {
        let src = "const std = @import(\"std\");\nconst x = @import(\"util/x.zig\");\n\
                   const F = @import(\"../f.zig\").Foo;\nconst e = @embedFile(\"a.txt\");\n";
        assert_eq!(modules(src, "zig"), ["std", "util/x.zig", "../f.zig"]);
    }

    /// Swift: each module by its name, `@testable` or `@_exported` too,
    /// and a declaration's path where one alone is imported.
    #[test]
    fn swift_imports_name_modules() {
        let src = include_str!("../tests/fixtures/langs/a.swift");
        assert_eq!(
            modules(src, "swift"),
            ["Foundation", "Foundation.URL", "XCTest", "Testing"]
        );
        let src = "@testable import Shop\n@_exported import Other\nimport func Darwin.sqrt\n";
        assert_eq!(modules(src, "swift"), ["Shop", "Other", "Darwin.sqrt"]);
        let raw = &imports_of(src, "swift")[0];
        assert_eq!(statement_of(raw, Lang::Swift), "import Shop");
    }

    /// A PHP group gives each entry its prefix, and a nested C# namespace its
    /// enclosing ones' names: both are bounded as a Rust group is — no more
    /// than the per-file cap of entries, none over the length cap.
    #[test]
    fn wide_php_groups_and_deep_csharp_namespaces_are_bounded() {
        let prefix = vec!["A"; 400].join("\\");
        let src = format!(
            "<?php\nuse {prefix}\\{{{}}};\n",
            vec!["B"; 100_000].join(", ")
        );
        let imports = imports_of(&src, "php");
        assert_eq!(imports.len(), MAX_RUST_IMPORTS);
        assert!(imports.iter().all(|i| i.module == format!("{prefix}\\B")));
        let long = format!("<?php\nuse {}\\{{B, C}};\n", "A".repeat(2000));
        assert!(imports_of(&long, "php").is_empty());
        // Each level adds 11 bytes (`.Abcdefghij`): 93 levels fit the cap,
        // and the 7 nested deeper are left out.
        let depth = 100;
        let src = format!(
            "{}class C {{}}{}",
            "namespace Abcdefghij {".repeat(depth),
            "}".repeat(depth)
        );
        let spaces = imports_of(&src, "csharp");
        assert_eq!(spaces.len(), 93);
        assert!(
            spaces
                .iter()
                .all(|i| i.is_mod_decl && i.module.len() <= MAX_RUST_IMPORT_LEN)
        );
    }

    /// The model reads a Java or C# declaration as one, not as an import.
    #[test]
    fn a_declaration_reads_as_one() {
        let decl = |module: &str| RawImport {
            module: module.into(),
            line: 1,
            is_mod_decl: true,
        };
        assert_eq!(statement_of(&decl("a.b"), Lang::Java), "package a.b");
        assert_eq!(statement_of(&decl("A.B"), Lang::CSharp), "namespace A.B");
    }
}

#[cfg(test)]
mod metadata_tests {
    use super::*;

    /// A build.zig's module names, as each Zig writes them: a module bound
    /// to a name and given in `.imports`, by `addImport`, `b.addModule`,
    /// inline, anonymously, Zig 0.11's `.dependencies` and `addModule`; a
    /// dependency's or a generated module, a path out of the project, a
    /// commented-out line: none.
    #[test]
    fn a_build_zig_names_its_modules_and_their_files() {
        let build = r#"
const std = @import("std");
// const old = b.createModule(.{ .root_source_file = b.path("src/old.zig") });

pub fn build(b: *std.Build) void {
    const target = b.standardTargetOptions(.{});
    const greet = b.createModule(.{
        .root_source_file = b.path("src/greet.zig"),
        .target = target,
    });
    const util: *std.Build.Module = b.addModule("shop-util", .{ .root_source_file = b.path("./lib/util.zig") });
    const zap = b.dependency("zap", .{});
    const options = b.addOptions();
    const exe = b.addExecutable(.{
        .name = "shop",
        .root_module = b.createModule(.{
            .root_source_file = b.path("src/main.zig"),
            .target = target,
            .imports = &.{
                .{ .name = "greet", .module = greet },
                .{ .name = "util", .module = util },
                .{ .name = "zap", .module = zap.module("zap") },
                .{ .name = "inline", .module = b.createModule(.{ .root_source_file = b.path("src/inline.zig") }) },
            },
        }),
    });
    exe.root_module.addImport("strings", b.createModule(.{ .root_source_file = b.path("src/strings.zig") }));
    exe.root_module.addImport("again", greet);
    exe.root_module.addOptions("config", options);
    exe.root_module.addAnonymousImport("assets", .{ .root_source_file = b.path("assets/index.zig") });
    exe.root_module.addImport("outside", b.createModule(.{ .root_source_file = b.path("../x.zig") }));
    const sep = '"';
    _ = sep;
    // Zig 0.11
    const old = b.createModule(.{ .source_file = .{ .path = "src/legacy.zig" } });
    exe.addModule("legacy", old);
    const lib = b.addStaticLibrary(.{ .name = "x", .root_source_file = .{ .path = "src/lib.zig" } });
    _ = lib;
    const dep_mod = b.createModule(.{ .source_file = .{ .path = "src/dep.zig" }, .dependencies = &.{ .{ .name = "legacy2", .module = old } } });
    _ = dep_mod;
}
"#;
        let got = zig_modules(build);
        let want: Vec<(String, String)> = [
            ("again", "src/greet.zig"),
            ("assets", "assets/index.zig"),
            ("greet", "src/greet.zig"),
            ("inline", "src/inline.zig"),
            ("legacy", "src/legacy.zig"),
            ("legacy2", "src/legacy.zig"),
            ("shop-util", "lib/util.zig"),
            ("strings", "src/strings.zig"),
            ("util", "lib/util.zig"),
        ]
        .iter()
        .map(|(n, f)| (n.to_string(), f.to_string()))
        .collect();
        assert_eq!(got, want);
        assert!(bears_on_manifests("pkg/build.zig"));
        assert!(!bears_on_manifests("src/main.zig"));
    }

    /// The manifests are read only for a project in their language —
    /// `package.yaml` is pnpm's too — the shallowest first, and
    /// [`bears_on_manifests`] says which changes ask for them again.
    #[test]
    fn manifests_are_read_for_their_language_shallowest_first() {
        let dir = dir("source-manifests");
        std::fs::create_dir_all(dir.join("pkgs/a")).unwrap();
        std::fs::write(dir.join("package.yaml"), "source-dirs: src\n").unwrap();
        std::fs::write(
            dir.join("pkgs/a/a.cabal"),
            "library\n  hs-source-dirs: lib\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("composer.json"),
            r#"{"autoload":{"psr-4":{"App\\":"app/"}}}"#,
        )
        .unwrap();
        let without = [
            "package.yaml",
            "pkgs/a/a.cabal",
            "composer.json",
            "web/app.ts",
        ];
        assert!(source_manifests(&dir, &without).is_empty());
        let with = [
            "pkgs/a/a.cabal",
            "package.yaml",
            "composer.json",
            "app/A.php",
            "Main.hs",
        ];
        let read = source_manifests(&dir, &with);
        assert_eq!(read.psr4[0].0, "composer.json");
        assert_eq!(
            read.haskell,
            [
                ("package.yaml".to_string(), vec!["src".to_string()]),
                ("pkgs/a/a.cabal".to_string(), vec!["lib".to_string()])
            ]
        );
        for rel in [
            "composer.json",
            "x/pkg.cabal",
            "package.yaml",
            "a/B.php",
            "M.hs",
            "L.lhs",
        ] {
            assert!(bears_on_manifests(rel), "{rel}");
        }
        assert!(bears_on_manifests("packages/api/package.json"));
        for rel in ["src/lib.rs", ".cabal", "src/app.ts"] {
            assert!(!bears_on_manifests(rel), "{rel}");
        }
    }

    /// A `package.json`'s name and exports — a subpath map, conditions,
    /// one file — its sources tried before its build, and `main` and
    /// `types` where `exports` says nothing of the package itself.
    #[test]
    fn a_js_package_says_its_name_and_exports() {
        let p = js_package(
            r#"{"name":"@acme/api","exports":{".":{"types":"./dist/index.d.ts","default":"./src/index.ts"},"./client":"./src/client.ts","./*":"./src/*.ts"}}"#,
        )
        .unwrap();
        assert_eq!(p.name, "@acme/api");
        assert_eq!(
            p.exports,
            [
                (
                    ".".to_string(),
                    vec![
                        "./src/index.ts".to_string(),
                        "./dist/index.d.ts".to_string()
                    ]
                ),
                ("./*".to_string(), vec!["./src/*.ts".to_string()]),
                ("./client".to_string(), vec!["./src/client.ts".to_string()]),
            ]
        );
        let p = js_package(r#"{"name":"ui","main":"dist/index.js","types":"dist/index.d.ts","source":"src/index.tsx"}"#)
            .unwrap();
        assert_eq!(
            p.exports,
            [(
                ".".to_string(),
                vec![
                    "src/index.tsx".to_string(),
                    "dist/index.js".to_string(),
                    "dist/index.d.ts".to_string()
                ]
            )]
        );
        assert_eq!(
            js_package(r#"{"name":"x","exports":"./index.js"}"#)
                .unwrap()
                .exports[0]
                .1,
            ["./index.js"]
        );
        assert!(
            js_package(r#"{"private":true}"#).is_none(),
            "no name: none can import it"
        );
        assert!(js_package("not json").is_none());
        assert!(
            js_package(r#"{"name":"x","main":"../../etc/passwd"}"#)
                .unwrap()
                .exports
                .is_empty(),
            "nothing outside its folder"
        );
    }

    fn dir(name: &str) -> crate::testutil::TempDir {
        crate::testutil::TempDir::new(name)
    }

    /// A Cargo manifest says what its package's library is called in code
    /// (`[lib] name`, else the package's name with `-` as `_`), where it is,
    /// and where its other targets are; a workspace's own manifest has no
    /// package; a path that leaves the package is not taken.
    #[test]
    fn a_cargo_manifest_names_its_library_and_targets() {
        let plain = cargo_package("[package]\nname = \"my-core\"\nversion = \"0.1.0\"\n").unwrap();
        assert_eq!(plain.lib_name, "my_core");
        assert_eq!(plain.lib_path, "src/lib.rs");
        assert!(plain.target_paths.is_empty());
        let own = cargo_package(
            "[package]\nname = \"wire\"\n\n[lib]\nname = \"wire_proto\"\npath = \"lib/wire.rs\"\n\n\
             [[bin]]\nname = \"gen\"\npath = \"tools/gen.rs\"\n\n[[bin]]\nname = \"plain\"\n\n\
             [[example]]\nname = \"demo\"\npath = \"../outside/demo.rs\"\n\n\
             [[test]]\nname = \"it\"\npath = \"checks/it.rs\"\n",
        )
        .unwrap();
        assert_eq!(own.lib_name, "wire_proto");
        assert_eq!(own.lib_path, "lib/wire.rs");
        assert_eq!(own.target_paths, ["tools/gen.rs", "checks/it.rs"]);
        let escaping =
            cargo_package("[package]\nname = \"x\"\n[lib]\npath = \"/etc/lib.rs\"\n").unwrap();
        assert_eq!(escaping.lib_path, "src/lib.rs");
        assert_eq!(
            cargo_package("[workspace]\nmembers = [\"crates/*\"]\n"),
            None
        );
        assert_eq!(cargo_package("not toml ["), None);
    }

    /// Each tool's way of saying where a project's Python lives is read, in
    /// the order written, each root once; the project's own folder and a
    /// path out of it are left out.
    #[test]
    fn a_pyproject_names_its_python_source_roots() {
        let roots = |text: &str| python_source_roots(text);
        assert_eq!(
            roots("[tool.setuptools.packages.find]\nwhere = [\"src\"]\n"),
            ["src"]
        );
        assert_eq!(
            roots("[tool.setuptools.package-dir]\n\"\" = \"lib\"\n"),
            ["lib"]
        );
        assert_eq!(
            roots(
                "[tool.poetry]\npackages = [{ include = \"acme\", from = \"src\" }, \
                 { include = \"extra\" }]\n"
            ),
            ["src"]
        );
        assert_eq!(
            roots("[tool.hatch.build.targets.wheel]\npackages = [\"src/acme\", \"tools/\"]\n"),
            ["src"]
        );
        assert_eq!(
            roots("[tool.maturin]\npython-source = \"python\"\n"),
            ["python"]
        );
        assert_eq!(
            roots("[tool.pdm.build]\npackage-dir = \"pkgs\"\n"),
            ["pkgs"]
        );
        assert_eq!(
            roots("[tool.pytest.ini_options]\npythonpath = \"src tests/helpers\"\n"),
            ["src", "tests/helpers"]
        );
        assert_eq!(
            roots(
                "[tool.pytest.ini_options]\npythonpath = [\".\", \"./src/\"]\n\
                 [tool.pyright]\nextraPaths = [\"src\", \"vendor\", \"../shared\"]\n\
                 [tool.mypy]\nmypy_path = \"stubs:$MYPY_CONFIG_FILE_DIR/x, extra\"\n"
            ),
            ["src", "vendor", "stubs", "extra"]
        );
        assert!(roots("[project]\nname = \"plain\"\n").is_empty());
        assert!(roots("not toml [").is_empty());
    }

    /// A Rattle project's: each `BUILD.bazel` whose folder holds Rattle code
    /// — one linked there too — with its crates, each AnTT library's project
    /// file, and the files linked into place; a Bazel package of something
    /// else is not read. Their changes ask for them again.
    #[cfg(unix)]
    #[test]
    fn a_rattle_projects_packages_libraries_and_links_are_read() {
        let dir = dir("rattle-manifests");
        let write = |rel: &str, text: &str| {
            let path = dir.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write("MODULE.bazel", "");
        write(
            "shop/BUILD.bazel",
            "rattle_library(name = \"shop\", deps = [\"//rates\"])\n\
             rattle_binary(name = \"till\", root = \"till/main.rt\")\n",
        );
        write("shop/src/lib.rt", "");
        write("shop/till/main.rt", "fn main() {}\n");
        write("tools/BUILD.bazel", "sh_binary(name = \"run\")\n");
        write("tools/run.sh", "");
        write("tools/notes/draft.rt", "");
        // A crate whose root is in a folder of its own.
        write(
            "kit/BUILD.bazel",
            "rattle_library(name = \"shapes\", root = \"shapes/lib.rt\")\n",
        );
        write("kit/shapes/lib.rt", "");
        write("linked/BUILD.bazel", "rattle_library(name = \"linked\")\n");
        write("third_party/x/lib.rt", "");
        std::fs::create_dir_all(dir.join("linked/src")).unwrap();
        std::os::unix::fs::symlink("../../third_party/x/lib.rt", dir.join("linked/src/lib.rt"))
            .unwrap();
        // (One library mounted where nothing is, one through a link of
        // folders: the second is given as where the link leads.)
        write(
            "lib/antt-project.json",
            r#"{"name": "std", "mounts": {"native": "../native", "base": "near/base"}}"#,
        );
        write("far/base/antt-project.json", r#"{"name": "base"}"#);
        write("far/base/src/Lib.antt", "");
        std::os::unix::fs::symlink("../far", dir.join("lib/near")).unwrap();
        write("lib/src/Lib.antt", "");
        write("nameless/antt-project.json", "{}");
        let rels = [
            "MODULE.bazel",
            "shop/BUILD.bazel",
            "shop/src/lib.rt",
            "shop/till/main.rt",
            "tools/BUILD.bazel",
            "tools/run.sh",
            "tools/notes/draft.rt",
            "kit/BUILD.bazel",
            "kit/shapes/lib.rt",
            "linked/BUILD.bazel",
            "third_party/x/lib.rt",
            "lib/antt-project.json",
            "lib/src/Lib.antt",
            "far/base/antt-project.json",
            "far/base/src/Lib.antt",
            "nameless/antt-project.json",
        ];
        let read = source_manifests(&dir, &rels);
        let word = |s: &str| s.to_string();
        assert_eq!(
            read.links,
            [(word("linked/src/lib.rt"), word("third_party/x/lib.rt"))]
        );
        assert_eq!(
            read.rattle,
            [
                (
                    word("kit/BUILD.bazel"),
                    clew_protocol::RattlePackage {
                        libraries: vec![(word("shapes"), Some(word("shapes/lib.rt")))],
                        ..Default::default()
                    }
                ),
                (
                    word("linked/BUILD.bazel"),
                    clew_protocol::RattlePackage {
                        libraries: vec![(word("linked"), None)],
                        ..Default::default()
                    }
                ),
                (
                    word("shop/BUILD.bazel"),
                    clew_protocol::RattlePackage {
                        libraries: vec![(word("shop"), None)],
                        programs: vec![(word("till"), Some(word("till/main.rt")))],
                        deps: vec![word("//rates")],
                    }
                ),
            ]
        );
        assert_eq!(
            read.antt,
            [
                (
                    word("lib/antt-project.json"),
                    clew_protocol::AnttLibrary {
                        name: word("std"),
                        src: word("src"),
                        mounts: vec![
                            (word("base"), word("../far/base")),
                            (word("native"), word("../native")),
                        ],
                    }
                ),
                (
                    word("far/base/antt-project.json"),
                    clew_protocol::AnttLibrary {
                        name: word("base"),
                        src: word("src"),
                        mounts: Vec::new(),
                    }
                ),
            ]
        );
        // With no Rattle and no AnTT, none of it is read.
        let other = ["tools/BUILD.bazel", "tools/run.sh", "lib/antt-project.json"];
        assert!(source_manifests(&dir, &other).is_empty());
        for changed in [
            "shop/BUILD.bazel",
            "BUILD",
            "lib/antt-project.json",
            "shop/src/new.rt",
            "lib/src/New.antt",
        ] {
            assert!(bears_on_manifests(changed), "{changed}");
        }
    }

    /// The Cargo and pyproject manifests are read with the others, and their
    /// changes ask for them again.
    #[test]
    fn cargo_and_pyproject_manifests_are_read_with_the_others() {
        let dir = dir("cargo-pyproject-manifests");
        std::fs::create_dir_all(dir.join("crates/core")).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/*\"]\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("crates/core/Cargo.toml"),
            "[package]\nname = \"acme-core\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("pyproject.toml"),
            "[tool.setuptools.packages.find]\nwhere = [\"src\"]\n",
        )
        .unwrap();
        let read = source_manifests(
            &dir,
            &["crates/core/Cargo.toml", "Cargo.toml", "pyproject.toml"],
        );
        assert_eq!(read.cargo.len(), 1, "the workspace's own has no package");
        assert_eq!(read.cargo[0].0, "crates/core/Cargo.toml");
        assert_eq!(read.cargo[0].1.lib_name, "acme_core");
        assert_eq!(
            read.python,
            [("pyproject.toml".to_string(), vec!["src".to_string()])]
        );
        for rel in ["Cargo.toml", "crates/x/Cargo.toml", "pyproject.toml"] {
            assert!(bears_on_manifests(rel), "{rel}");
        }
    }

    /// `go.mod` and `pubspec.yaml` ship with the repository, so their type and
    /// size are attacker-chosen — and both are read automatically on every
    /// project open. A link to an endless device must read as "absent", not
    /// hang the open.
    #[test]
    fn project_metadata_reads_are_bounded_and_plain_file_only() {
        let d = dir("imports-metadata");
        std::fs::write(d.join("go.mod"), "module example.com/m\n").unwrap();
        assert_eq!(read_go_module(&d).as_deref(), Some("example.com/m"));
        std::fs::write(d.join("pubspec.yaml"), "name: demo\n").unwrap();
        assert_eq!(read_dart_package(&d).as_deref(), Some("demo"));

        #[cfg(unix)]
        {
            let evil = dir("imports-metadata-evil");
            std::os::unix::fs::symlink("/dev/zero", evil.join("go.mod")).unwrap();
            assert!(
                read_go_module(&evil).is_none(),
                "a go.mod pointing at an endless device must not be read"
            );
            std::os::unix::fs::symlink("/dev/zero", evil.join("pubspec.yaml")).unwrap();
            assert!(read_dart_package(&evil).is_none());
        }

        // Over the cap: refused rather than pulled into memory.
        let big = dir("imports-metadata-big");
        let mut text = String::from("module example.com/m\n");
        text.push_str(&"# pad\n".repeat(MAX_METADATA_BYTES as usize / 6 + 16));
        std::fs::write(big.join("go.mod"), &text).unwrap();
        assert!(read_go_module(&big).is_none());
    }

    /// composer.json's PSR-4 map (both sections, one directory or several),
    /// a Cabal file's `hs-source-dirs` (every stanza's, continued over lines)
    /// and package.yaml's `source-dirs` (every form YAML writes a list in) —
    /// each read through the same bounded, plain-file-only reader.
    #[test]
    fn php_and_haskell_metadata_reads_are_bounded_and_plain_file_only() {
        let d = dir("imports-metadata-langs");
        let composer = d.join("composer.json");
        std::fs::write(
            &composer,
            r#"{"name": "acme/app",
                "autoload": {"psr-4": {"App\\": "app/", "Acme\\Lib\\": ["src/", "lib/"]}},
                "autoload-dev": {"psr-4": {"Tests\\": "tests/", "": "fallback/"}}}"#,
        )
        .unwrap();
        assert_eq!(
            read_composer_psr4(&composer),
            [
                (
                    "Acme\\Lib\\".to_string(),
                    vec!["src/".to_string(), "lib/".to_string()]
                ),
                ("App\\".to_string(), vec!["app/".to_string()]),
                (String::new(), vec!["fallback/".to_string()]),
                ("Tests\\".to_string(), vec!["tests/".to_string()]),
            ]
        );
        let cabal = d.join("acme.cabal");
        std::fs::write(
            &cabal,
            "name: acme\nlibrary\n  exposed-modules: Acme\n  hs-source-dirs:   src\n\
             \x20                 , gen\n  -- a comment\n\
             executable acme\n  main-is: Main.hs\n  Hs-Source-Dirs: app\n",
        )
        .unwrap();
        assert_eq!(read_cabal_source_dirs(&cabal), ["src", "gen", "app"]);
        let hpack = d.join("package.yaml");
        std::fs::write(
            &hpack,
            "name: acme\nlibrary:\n  source-dirs: src # the library\n\
             executables:\n  acme:\n    source-dirs: [app, \"cli\"]\n\
             tests:\n  spec:\n    source-dirs:\n    - test\n    - 'test-util'\n    main: Spec.hs\n",
        )
        .unwrap();
        assert_eq!(
            read_hpack_source_dirs(&hpack),
            ["src", "app", "cli", "test", "test-util"]
        );

        #[cfg(unix)]
        {
            let evil = dir("imports-metadata-langs-evil");
            for name in ["composer.json", "acme.cabal", "package.yaml"] {
                std::os::unix::fs::symlink("/dev/zero", evil.join(name)).unwrap();
            }
            assert!(read_composer_psr4(&evil.join("composer.json")).is_empty());
            assert!(read_cabal_source_dirs(&evil.join("acme.cabal")).is_empty());
            assert!(read_hpack_source_dirs(&evil.join("package.yaml")).is_empty());
        }

        let big = dir("imports-metadata-langs-big");
        let mut text = String::from("library\n  hs-source-dirs: src\n");
        text.push_str(&"-- pad\n".repeat(MAX_METADATA_BYTES as usize / 7 + 16));
        std::fs::write(big.join("big.cabal"), &text).unwrap();
        assert!(read_cabal_source_dirs(&big.join("big.cabal")).is_empty());
    }
}

/// Whether `lang` is a page's or a stylesheet's, whose imports are read off
/// the tree without a query: HTML's scripts and stylesheets, CSS's, SCSS's
/// and Less's `@import`s.
fn is_web_page_or_style(lang: Lang) -> bool {
    matches!(lang, Lang::Html | Lang::Css | Lang::Scss | Lang::Less)
}

/// What a page loads as code: a `<script src>`, and a `<link>` to a
/// stylesheet or a preloaded module or style (`rel="stylesheet"`,
/// `modulepreload`, `preload` as a script or style) — Vite's `index.html`
/// and its `/src/main.ts`. Each URL as written; the resolver tells the
/// project's files from the web's.
fn html_imports(root: Node, source: &str) -> Vec<RawImport> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
        if !matches!(node.kind(), "start_tag" | "self_closing_tag") {
            continue;
        }
        let mut cursor = node.walk();
        let children: Vec<Node> = node.named_children(&mut cursor).collect();
        let Some(tag) = children
            .iter()
            .find(|c| c.kind() == "tag_name")
            .and_then(|t| source.get(t.byte_range()))
        else {
            continue;
        };
        let attr = |name: &str| -> Option<String> {
            children
                .iter()
                .filter(|c| c.kind() == "attribute")
                .find_map(|a| {
                    let mut cursor = a.walk();
                    let parts: Vec<Node> = a.named_children(&mut cursor).collect();
                    let key = parts.first().and_then(|k| source.get(k.byte_range()))?;
                    if !key.eq_ignore_ascii_case(name) {
                        return None;
                    }
                    let value = parts.get(1)?;
                    let value = match value.kind() {
                        "quoted_attribute_value" => value.named_child(0)?,
                        _ => *value,
                    };
                    source.get(value.byte_range()).map(|v| v.trim().to_string())
                })
        };
        let url = match tag.to_ascii_lowercase().as_str() {
            "script" => attr("src"),
            "link" => {
                let rel = attr("rel").unwrap_or_default().to_ascii_lowercase();
                let kind = attr("as").unwrap_or_default().to_ascii_lowercase();
                let loads = rel.split_whitespace().any(|r| {
                    matches!(r, "stylesheet" | "modulepreload")
                        || (r == "preload" && matches!(kind.as_str(), "script" | "style"))
                });
                loads.then(|| attr("href")).flatten()
            }
            _ => None,
        };
        if let Some(url) = url.filter(|u| !u.is_empty() && !u.starts_with("data:")) {
            out.push(RawImport {
                module: url,
                line: node.start_position().row + 1,
                is_mod_decl: false,
            });
        }
    }
    out.sort_by_key(|r| r.line);
    out
}

/// A stylesheet's imports: CSS's `@import "x.css"` and `@import url(x.css)`,
/// SCSS's `@use`, `@forward` and `@import "a", "b"`, Less's `@import
/// (reference) "x"`. A `@use … with (…)`'s values are no imports: a `@use`
/// or `@forward` names one, its first string.
fn style_imports(root: Node, source: &str) -> Vec<RawImport> {
    fn strings<'t>(node: Node<'t>, out: &mut Vec<Node<'t>>) {
        match node.kind() {
            "string_value" => out.push(node),
            // `url(x.css)`: its argument, quoted or not.
            "call_expression" => {
                if let Some(arguments) = node
                    .named_children(&mut node.walk())
                    .find(|c| c.kind() == "arguments")
                    && let Some(first) = arguments.named_child(0)
                {
                    out.push(first);
                }
            }
            // A `@use`'s `with (…)` and Less's `(reference)`: no paths.
            "parenthesized_value" => {}
            _ => {
                let mut cursor = node.walk();
                for child in node.named_children(&mut cursor) {
                    strings(child, out);
                }
            }
        }
    }
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        let kind = node.kind();
        if !matches!(
            kind,
            "import_statement" | "use_statement" | "forward_statement"
        ) {
            let mut cursor = node.walk();
            stack.extend(node.named_children(&mut cursor));
            continue;
        }
        let mut found = Vec::new();
        strings(node, &mut found);
        if kind != "import_statement" {
            found.truncate(1);
        }
        for s in found {
            let text = source.get(s.byte_range()).unwrap_or("").trim();
            let path = text.trim_matches(['"', '\'']).trim();
            if !path.is_empty() {
                out.push(RawImport {
                    module: path.to_string(),
                    line: s.start_position().row + 1,
                    is_mod_decl: false,
                });
            }
        }
    }
    out.sort_by_key(|r| r.line);
    out
}

#[cfg(test)]
mod web_tests {
    use super::*;

    fn modules(src: &str, lang: &str) -> Vec<(String, usize)> {
        imports_of(src, lang)
            .into_iter()
            .map(|r| (r.module, r.line))
            .collect()
    }

    fn m(s: &str, line: usize) -> (String, usize) {
        (s.to_string(), line)
    }

    /// A stylesheet's `@import`, `@use` and `@forward`, a comment's
    /// aside, a `@use`'s `with (…)` values and Less's options aside.
    #[test]
    fn stylesheet_imports() {
        let css =
            "@import url(\"a.css\") screen;\n@import 'b.css';\n/* @import 'c.css'; */\n.x {}\n";
        assert_eq!(modules(css, "css"), [m("a.css", 1), m("b.css", 2)]);
        let scss = "@use 'sass:math';\n@use \"theme\" as t with ($a: \"x\");\n@forward 'src/list';\n@import 'a', 'b';\n// @import 'z';\n";
        assert_eq!(
            modules(scss, "scss"),
            [
                m("sass:math", 1),
                m("theme", 2),
                m("src/list", 3),
                m("a", 4),
                m("b", 4)
            ]
        );
        let less = "@import (reference) \"foo.less\";\n@import 'bar';\n";
        assert_eq!(modules(less, "less"), [m("foo.less", 1), m("bar", 2)]);
    }

    /// What a page loads: its scripts and stylesheets, a preloaded module;
    /// not its images, links or icons.
    #[test]
    fn a_pages_scripts_and_stylesheets() {
        let html = "<!doctype html>\n<html><head>\n<link rel=\"stylesheet\" href=\"/style.css\">\n<link rel=\"icon\" href=\"/favicon.ico\">\n<link rel=\"modulepreload\" href=\"./vendor.js\">\n</head><body>\n<img src=\"logo.png\">\n<script type=\"module\" src=\"/src/main.ts\"></script>\n<script>inline()</script>\n<script src=\"https://cdn.example.com/x.js\"></script>\n</body></html>\n";
        assert_eq!(
            modules(html, "html"),
            [
                m("/style.css", 3),
                m("./vendor.js", 5),
                m("/src/main.ts", 8),
                m("https://cdn.example.com/x.js", 10)
            ]
        );
    }
}

#[cfg(test)]
mod shell_tests {
    use super::*;

    fn modules(src: &str) -> Vec<String> {
        imports_of(src, "bash")
            .into_iter()
            .map(|i| i.module)
            .collect()
    }

    /// A script's `source` and `.` name the file they read, quotes off and
    /// the folder variable kept; a variable alone, a process substitution
    /// and a name built from a variable name no file.
    #[test]
    fn a_shell_script_sources_the_files_it_names() {
        let src = r#"#!/usr/bin/env bash
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$HERE/../lib/pricing.sh"
. "$(dirname "$0")/../lib/store.sh"
. ./lib/log.sh
source lib/plain.sh
source "${ROOT}/lib/braced.sh"
source `dirname $0`/ticks.sh
source ~/.bashrc
. /etc/os-release
. "$1"
source "$HERE/lib/$name.sh"
source <(kubectl completion bash)
[ -f .env ] && source .env
"#;
        assert_eq!(
            modules(src),
            [
                "$HERE/../lib/pricing.sh",
                "$(dirname \"$0\")/../lib/store.sh",
                "./lib/log.sh",
                "lib/plain.sh",
                "${ROOT}/lib/braced.sh",
                "`dirname $0`/ticks.sh",
                "~/.bashrc",
                "/etc/os-release",
                ".env",
            ]
        );
    }

    /// A script run by its path, or handed to a shell, is named apart from a
    /// sourced one; a program that is no shell script is none.
    #[test]
    fn a_shell_script_names_the_scripts_it_runs() {
        let src = r#"#!/bin/sh
./scripts/build.sh --release
"$HERE/deploy.sh" "$@"
bash -eu scripts/test.sh
exec "$(dirname "$0")/serve.sh"
sh -c "cd x && ./run.sh"
./configure --prefix=/usr
/usr/bin/env python3 tool.py
echo scripts/build.sh
"#;
        assert_eq!(
            modules(src),
            [
                "run:./scripts/build.sh",
                "run:$HERE/deploy.sh",
                "run:scripts/test.sh",
                "run:$(dirname \"$0\")/serve.sh",
            ]
        );
    }

    #[test]
    fn a_shell_path_is_its_leading_folder_and_the_rest() {
        assert_eq!(shell_path("$HERE/lib/x.sh"), (Some("$HERE"), "/lib/x.sh"));
        assert_eq!(
            shell_path("$(dirname \"$0\")/x.sh"),
            (Some("$(dirname \"$0\")"), "/x.sh")
        );
        assert_eq!(
            shell_path("${BASH_SOURCE%/*}/x.sh"),
            (Some("${BASH_SOURCE%/*}"), "/x.sh")
        );
        assert_eq!(shell_path("lib/x.sh"), (None, "lib/x.sh"));
        assert_eq!(shell_path("$prefix.sh"), (None, "$prefix.sh"));
        assert_eq!(shell_path("$1"), (Some("$1"), ""));
    }
}

#[cfg(test)]
mod probe {
    /// Prints a file's syntax tree and the imports read off it: `TREE_LANG`
    /// names the language, `TREE_FILE` the file. A tool for whoever extends
    /// an extractor, not a check.
    #[test]
    #[ignore = "a probe: set TREE_LANG and TREE_FILE"]
    fn probe_the_tree_of_a_file() {
        let (Ok(lang), Ok(file)) = (std::env::var("TREE_LANG"), std::env::var("TREE_FILE")) else {
            return;
        };
        let source = std::fs::read_to_string(&file).expect("the file reads");
        let (lang, source) = crate::highlight::read_as(&lang, &source).expect("a language");
        let tree = crate::highlight::parse(&source, lang).expect("it parses");
        println!("{}", tree.root_node().to_sexp());
        for import in super::imports_in(&tree, &source, lang) {
            println!(
                "{}: {} (declares: {})",
                import.line, import.module, import.is_mod_decl
            );
        }
    }
}
