//! Rattle (<https://github.com/anthropics/rattle>): what Clew reads of a
//! `.rt` file that Rust's rules do not say.
//!
//! Rattle is written as Rust is, and its grammar is tree-sitter-rust's with
//! what the language adds, so a `.rt` file is read by Clew's rules for Rust
//! wherever those go by what is written. What is Rattle's own: a function's
//! contract after its signature (`requires { … }`, `ensures { … }`), whose
//! text is AnTT ([`crate::antt`]); `ghost` code, which exists in proofs
//! alone; and a crate, which is no Cargo package — a folder with a
//! `BUILD.bazel` naming it, its code in `src/`, the definitions its
//! contracts use in `specs/` and its proofs in `proofs/`.

/// What Clew's styles call the parts the grammar's own query leaves to the
/// node around them, laid after Rust's refinements.
pub const HIGHLIGHTS: &str = r#"
; A clause's text is drawn as the AnTT it is. The grammar's own query also
; names the whole of it, in a style of the node around: its first word,
; which begins where the text does, was drawn in that one. A name no style
; has takes it off.
(antt) @antt
"#;

use tree_sitter::{Node, Query};

use crate::imports::RawImport;

/// What begins an import that names an AnTT module and no Rust path: the
/// module a `ghost { from … use … };` block takes names from, `=` before
/// one a block takes whole (`ghost { use a.b as c };`), and [`SPECS`].
pub const ANTT: &str = "antt:";

/// The AnTT an import names, where it names any ([`ANTT`]): `None` for a
/// path of Rust's — one that begins at a crate called `antt` among them
/// (`antt::ast::Term`), as no AnTT begins with a colon.
pub fn ghost(module: &str) -> Option<&str> {
    module
        .strip_prefix(ANTT)
        .filter(|rest| !rest.starts_with(':'))
}

/// The crate's own specifications, `specs/Lib.antt`, as a clause names what
/// they export: `ensures { result ≡ specs.larger x y }`.
pub const SPECS: &str = "specs";

/// The text of `node`.
fn text<'a>(node: Node, src: &'a str) -> &'a str {
    src.get(node.byte_range()).unwrap_or("")
}

/// The module a ghost block's AnTT takes names from, as an import
/// ([`ANTT`]): `Rattle.fast.specs.Means` of `from Rattle.fast.specs.Means
/// use Develops, IsMean`. `None` for a block that is no import.
fn ghost_module(antt: &str) -> Option<String> {
    let mut words = antt.split_whitespace();
    let whole = match words.next()? {
        "from" => "",
        "use" => "=",
        _ => return None,
    };
    let path = words.next()?;
    // (The older spellings: `use a.b.{c, d}`, `use a.b.*`.)
    let path = path.split(".{").next().unwrap_or(path);
    let path = path.strip_suffix(".*").unwrap_or(path);
    let named = !path.is_empty()
        && path.len() <= crate::imports::MAX_RUST_IMPORT_LEN
        && !path.starts_with(['(', '{', '.']);
    named.then(|| format!("{ANTT}{whole}{path}"))
}

/// Whether a clause's AnTT names something of the crate's own
/// specifications: `specs.` where a name begins.
fn names_specs(antt: &str) -> bool {
    // What a name cannot hold, as AnTT's grammar has it.
    let ends_a_name = |c: char| c.is_whitespace() || "\"(),.;@{}«»⦃⦄".contains(c);
    antt.match_indices("specs.").any(|(at, _)| {
        // (After a dot it is another crate's: `Rattle.core.specs.Sets`.)
        antt[..at]
            .chars()
            .next_back()
            .is_none_or(|c| c != '.' && ends_a_name(c))
            && antt[at + "specs.".len()..]
                .chars()
                .next()
                .is_some_and(|c| !ends_a_name(c))
    })
}

/// What a `.rt` file takes from elsewhere: Rust's `use` and `mod` lines
/// ([`crate::imports::rust_imports`]), then what its ghost code takes from
/// AnTT — the module each `ghost { from … use … };` block names — and the
/// crate's own specifications, once, where a clause names something of
/// them (`specs.larger`): the code is read against what it promises.
pub fn imports(root: Node, src: &str, query: &Query) -> Vec<RawImport> {
    let mut out = crate::imports::rust_imports(root, src, query, crate::highlight::Lang::Rattle);
    let mut specs: Option<usize> = None;
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        let line = node.start_position().row + 1;
        match node.kind() {
            "ghost_import" => {
                let module = node
                    .child_by_field_name("body")
                    .and_then(|body| body.named_child(0))
                    .and_then(|antt| ghost_module(text(antt, src)));
                if let Some(module) = module {
                    out.push(RawImport {
                        module,
                        line,
                        is_mod_decl: false,
                    });
                }
                continue;
            }
            "antt" => {
                if specs.is_none() && names_specs(text(node, src)) {
                    specs = Some(line);
                }
                continue;
            }
            _ => {}
        }
        let mut cursor = node.walk();
        let children: Vec<Node> = node.named_children(&mut cursor).collect();
        stack.extend(children.into_iter().rev());
    }
    if let Some(line) = specs {
        out.push(RawImport {
            module: format!("{ANTT}{SPECS}"),
            line,
            is_mod_decl: false,
        });
    }
    out.sort_by_key(|raw| raw.line);
    out
}

/// How an import of an AnTT module reads ([`ANTT`]): as the ghost block
/// that wrote it, less the names it lists, or as the name a clause says.
pub fn antt_statement(module: &str) -> String {
    let path = ghost(module).unwrap_or(module);
    match path.strip_prefix('=') {
        Some(whole) => format!("ghost {{ use {whole} }}"),
        None if path == SPECS => SPECS.to_string(),
        None => format!("ghost {{ from {path} use … }}"),
    }
}

/// One rule of a `BUILD.bazel`, as far as Clew reads it: what is called
/// with a `name`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuildRule {
    /// What is called: `rattle_library`, `rattle_binary`, `rattle_test`, or
    /// a project's own rule.
    pub kind: String,
    /// Its `name`.
    pub name: String,
    /// The crate's root file where the rule names one (`root = "main.rt"`).
    pub root: Option<String>,
    /// The crate a test is of (`crate = ":fast"`).
    pub of: Option<String>,
    /// The labels of what it is built with: its `deps` and `test_deps`.
    pub deps: Vec<String>,
    /// The line it begins at, from 1.
    pub line: usize,
}

/// The name of a library's rule.
pub const LIBRARY: &str = "rattle_library";
/// The name of a program's rule.
pub const BINARY: &str = "rattle_binary";
/// The name of the rule that runs a crate's tests.
pub const TEST: &str = "rattle_test";

/// A word of a `BUILD.bazel`: a name, a string, or a mark.
enum Word {
    Name(String),
    Text(String),
    Mark(char),
}

/// The most words read of one `BUILD.bazel`.
const MAX_BUILD_WORDS: usize = 200_000;

/// The words of `text`, each with its line: comments left out, a string
/// as what it says (an escape taken as written — a label has none).
fn words(text: &str) -> Vec<(Word, usize)> {
    let mut out = Vec::new();
    let mut line = 1;
    let mut chars = text.char_indices().peekable();
    // Whether the two characters at `at` are both `c`: the rest of a `"""`.
    // (A pattern of the two would be met by either one: `""` is no start
    // of three.)
    let twice = |at: usize, c: char| text[at..].chars().take(2).eq([c, c]);
    while let Some((at, c)) = chars.next() {
        if out.len() >= MAX_BUILD_WORDS {
            break;
        }
        match c {
            '\n' => line += 1,
            '#' => while chars.next_if(|(_, c)| *c != '\n').is_some() {},
            '"' | '\'' => {
                let began = line;
                let triple = twice(at + 1, c);
                if triple {
                    chars.next();
                    chars.next();
                }
                let mut said = String::new();
                while let Some((at, d)) = chars.next() {
                    if d == '\\' {
                        if let Some((_, e)) = chars.next() {
                            line += usize::from(e == '\n');
                            said.push(e);
                        }
                    } else if d == c && (!triple || twice(at + 1, c)) {
                        if triple {
                            chars.next();
                            chars.next();
                        }
                        break;
                    } else if d == '\n' && !triple {
                        // A string left open ends with its line.
                        line += 1;
                        break;
                    } else {
                        line += usize::from(d == '\n');
                        said.push(d);
                    }
                }
                out.push((Word::Text(said), began));
            }
            c if c.is_alphabetic() || c == '_' => {
                let mut end = at + c.len_utf8();
                while let Some((at, d)) = chars.next_if(|(_, d)| d.is_alphanumeric() || *d == '_') {
                    end = at + d.len_utf8();
                }
                out.push((Word::Name(text[at..end].to_string()), line));
            }
            c if c.is_whitespace() => {}
            c => out.push((Word::Mark(c), line)),
        }
    }
    out
}

/// The rules of a `BUILD.bazel`: each call at the file's top that gives a
/// `name`, with the strings its `root`, `crate`, `deps` and `test_deps`
/// are given. What is computed (a `select`, a list added to another) is
/// read for the strings in it; a name that is no plain string names no
/// rule.
pub fn build_rules(text: &str) -> Vec<BuildRule> {
    let words = words(text);
    let mark = |at: usize, c: char| matches!(words.get(at), Some((Word::Mark(m), _)) if *m == c);
    let mut out = Vec::new();
    let mut at = 0;
    while at < words.len() {
        let (Word::Name(kind), line) = &words[at] else {
            at += 1;
            continue;
        };
        if !mark(at + 1, '(') {
            at += 1;
            continue;
        }
        let mut rule = BuildRule {
            kind: kind.clone(),
            line: *line,
            ..BuildRule::default()
        };
        let mut name: Option<String> = None;
        // The argument being read, and whether a new one may begin.
        let mut key: Option<&str> = None;
        let mut begins = true;
        let mut depth = 1;
        at += 2;
        while at < words.len() && depth > 0 {
            match &words[at].0 {
                Word::Name(k)
                    if depth == 1 && begins && mark(at + 1, '=') && !mark(at + 2, '=') =>
                {
                    key = Some(k.as_str());
                    begins = false;
                    // A name is one plain string: one that is computed
                    // names no rule.
                    if k == "name"
                        && name.is_none()
                        && let Some((Word::Text(said), _)) = words.get(at + 2)
                        && (mark(at + 3, ',') || mark(at + 3, ')'))
                    {
                        name = Some(said.clone());
                    }
                    at += 2;
                    continue;
                }
                // (What a `select` chooses by is no label of the rule's.)
                Word::Text(_) if mark(at + 1, ':') => {}
                Word::Text(said) => match key {
                    Some("root") if depth == 1 => rule.root = Some(said.clone()),
                    Some("crate") if depth == 1 => rule.of = Some(said.clone()),
                    Some("deps" | "test_deps") => rule.deps.push(said.clone()),
                    _ => {}
                },
                Word::Mark('(' | '[' | '{') => depth += 1,
                Word::Mark(')' | ']' | '}') => depth -= 1,
                Word::Mark(',') if depth == 1 => {
                    key = None;
                    begins = true;
                    at += 1;
                    continue;
                }
                _ => {}
            }
            begins = false;
            at += 1;
        }
        if let Some(name) = name.filter(|n| !n.is_empty()) {
            rule.name = name;
            out.push(rule);
        }
    }
    out
}

/// The name code calls the crate of a rule named `rule` by: the rule's
/// name up to its first dot (`stack_depth.proved` is `stack_depth` once
/// more), a `-` read as `_`.
pub fn crate_name(rule: &str) -> String {
    rule.split('.').next().unwrap_or(rule).replace('-', "_")
}

/// What a `BUILD.bazel` says of the Rattle crates in its folder
/// ([`clew_protocol::RattlePackage`]): its libraries, its other crates —
/// each by its name, with the root file its rule names — and what any of
/// its rules is built with. A project's own rules too (`program_test(name
/// = …, deps = […])`), whose crates are in the folder as a program's are;
/// a test's rule is of another's crate, and none of its own.
pub fn package(text: &str) -> clew_protocol::RattlePackage {
    let mut out = clew_protocol::RattlePackage::default();
    for rule in build_rules(text) {
        match rule.kind.as_str() {
            LIBRARY => {
                let name = crate_name(&rule.name);
                if !out.libraries.iter().any(|(n, _)| *n == name) {
                    out.libraries.push((name, rule.root));
                }
            }
            TEST => {}
            _ => {
                let name = crate_name(&rule.name);
                match out.programs.iter_mut().find(|(n, _)| *n == name) {
                    Some((_, root)) => *root = root.take().or(rule.root),
                    None => out.programs.push((name, rule.root)),
                }
            }
        }
        for dep in rule.deps {
            if !out.deps.contains(&dep) {
                out.deps.push(dep);
            }
        }
    }
    out
}

/// The files a Bazel workspace begins at: a label (`//tools/tracer`) is
/// read from the folder of the nearest one above.
pub const WORKSPACE_FILES: [&str; 3] = ["MODULE.bazel", "WORKSPACE.bazel", "WORKSPACE"];

/// Whether `path` is a file of exactly that name: on a disk that tells no
/// capital from a small letter, a script called `build` is no `BUILD`.
fn is_file_named(path: &std::path::Path) -> bool {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return false;
    };
    path.is_file()
        && (name.to_string_lossy().contains('.')
            || std::fs::read_dir(dir).is_ok_and(|mut entries| {
                entries.any(|entry| entry.is_ok_and(|entry| entry.file_name() == name))
            }))
}

/// The Bazel package `file` is in: the folder Bazel is run in (its
/// workspace's, or `root` where none is marked), the package as a label
/// names it (`//tools/tracer`), its folder, and its rules. Both are looked
/// for above the project's folder too: Bazel reads a label from its
/// workspace's top, wherever under it the project was opened.
fn bazel_package(
    root: &std::path::Path,
    file: &std::path::Path,
) -> Option<(
    std::path::PathBuf,
    String,
    std::path::PathBuf,
    Vec<BuildRule>,
)> {
    let (folder, build) = file.ancestors().skip(1).find_map(|dir| {
        let build = ["BUILD.bazel", "BUILD"]
            .iter()
            .map(|name| dir.join(name))
            .find(|path| is_file_named(path))?;
        Some((dir.to_path_buf(), build))
    })?;
    let workspace = folder
        .ancestors()
        .find(|dir| {
            WORKSPACE_FILES
                .iter()
                .any(|name| is_file_named(&dir.join(name)))
        })
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(|| match folder.starts_with(root) {
            true => root.to_path_buf(),
            false => folder.clone(),
        });
    let path = folder.strip_prefix(&workspace).ok()?;
    let label = format!("//{}", path.to_string_lossy().replace('\\', "/"));
    let text = crate::statefile::read_capped(&build, 1 << 20)?;
    Some((workspace, label, folder, build_rules(&text)))
}

/// What `label` finds for `file` where it is built: at each place it is
/// linked into under `root`, then where it is — the first answer, else the
/// first refusal. (Rattle's own repository keeps the code it took from
/// elsewhere apart, and links each file into its crate: the crate is the
/// place's.)
fn where_built<T>(
    root: &std::path::Path,
    file: &std::path::Path,
    label: impl Fn(&std::path::Path, &std::path::Path) -> Result<T, String>,
) -> Result<T, String> {
    let places = crate::fs_scan::places_of(root, file, &[".rt", ".rs"]);
    let mut refused: Option<String> = None;
    for at in places.iter().map(|place| place.as_path()).chain([file]) {
        match label(root, at) {
            Ok(found) => return Ok(found),
            Err(why) => {
                refused.get_or_insert(why);
            }
        }
    }
    Err(refused.unwrap_or_default())
}

/// A file's name, as a refusal names it.
fn named(file: &std::path::Path) -> String {
    file.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// What `bazel run` is given to run the program `file` starts — the
/// folder to run it in, and the rule's label (`//tools/tracer:tracer`):
/// the package's `rattle_binary` whose root the file is (`src/main.rt`
/// where the rule names none); else, for a project's own rule, the one
/// named as the package's folder is, as `bazel run //tests/programs/cat`
/// names it.
pub fn run_label(
    root: &std::path::Path,
    file: &std::path::Path,
) -> Result<(std::path::PathBuf, String), String> {
    where_built(root, file, run_label_at)
}

/// [`run_label`] of the file as it stands at `file`.
fn run_label_at(
    root: &std::path::Path,
    file: &std::path::Path,
) -> Result<(std::path::PathBuf, String), String> {
    let (workspace, label, folder, rules) = bazel_package(root, file)
        .ok_or_else(|| crate::langtests::no_program("BUILD.bazel", file))?;
    let rooted = |rule: &BuildRule| match &rule.root {
        Some(path) => folder.join(path) == file,
        None => ["src/main.rt", "src/main.rs"]
            .iter()
            .any(|path| folder.join(path) == file),
    };
    let own = named(&folder);
    let rule = rules
        .iter()
        .find(|rule| rule.kind == BINARY && rooted(rule))
        .or_else(|| {
            rules
                .iter()
                .find(|rule| rule.kind != LIBRARY && rule.name == own)
        })
        .ok_or_else(|| {
            let name = named(file);
            format!(
                "No rattle_binary in its BUILD.bazel builds {name}, so it has no program to run."
            )
        })?;
    Ok((workspace, format!("{label}:{}", rule.name)))
}

/// What `bazel test` is given to run the tests of the crate `file` is of —
/// the folder to run it in, and the label of the package's `rattle_test`
/// (`//tests/runner/stack:stack_test`). One rule runs a crate's every
/// test: Rattle's runner has no way to ask for one. Of several, the one
/// whose crate this file is the root of, else the one whose crate's files
/// — beside its root, under `src/` where its rule names none — hold it the
/// most closely; else the first.
pub fn test_label(
    root: &std::path::Path,
    file: &std::path::Path,
) -> Result<(std::path::PathBuf, String), String> {
    where_built(root, file, test_label_at)
}

/// [`test_label`] of the file as it stands at `file`.
fn test_label_at(
    root: &std::path::Path,
    file: &std::path::Path,
) -> Result<(std::path::PathBuf, String), String> {
    let (workspace, label, folder, rules) = bazel_package(root, file)
        .ok_or_else(|| crate::langtests::no_manifest("BUILD.bazel", file))?;
    // How closely a test's crate holds the file: as its root, then by
    // how deep the folder its files are in is — its root's.
    let held = |test: &BuildRule| -> Option<(bool, usize)> {
        let of = test.of.as_deref()?;
        let of = of.rsplit(':').next().unwrap_or(of);
        let of = rules
            .iter()
            .find(|rule| rule.kind != TEST && rule.name == of)?;
        let unnamed = match of.kind == BINARY {
            true => "src/main.rt",
            false => "src/lib.rt",
        };
        let crate_root = folder.join(of.root.as_deref().unwrap_or(unnamed));
        let dir = crate_root.parent()?;
        let own =
            crate_root == file || (of.root.is_none() && crate_root.with_extension("rs") == file);
        file.starts_with(dir)
            .then(|| (own, dir.components().count()))
    };
    let tests: Vec<&BuildRule> = rules.iter().filter(|rule| rule.kind == TEST).collect();
    let mut best: Option<(&BuildRule, (bool, usize))> = None;
    for test in &tests {
        if let Some(how) = held(test)
            && best.is_none_or(|(_, most)| how > most)
        {
            best = Some((test, how));
        }
    }
    let rule = best
        .map(|(rule, _)| rule)
        .or(tests.first().copied())
        .ok_or_else(|| {
            let name = named(file);
            format!("No rattle_test in its BUILD.bazel runs the tests of {name}.")
        })?;
    Ok((workspace, format!("{label}:{}", rule.name)))
}

/// Whether a file of this name is a Bazel package's description.
pub fn is_build_file(name: &str) -> bool {
    matches!(name, "BUILD.bazel" | "BUILD")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::highlight::{HIGHLIGHT_NAMES, Lang, detect, highlight_lines};

    const SAMPLE: &str = include_str!("../tests/fixtures/langs/a.rt");

    /// A Rattle file's outline is as a Rust file's: its types with their
    /// fields — a ghost one among them — and variants, its traits, each
    /// method and function, whose body runs on past its contract, its
    /// modules and its tests; an `impl` by what it gives to what, the name
    /// it is given left out.
    #[test]
    fn the_outline_of_a_rattle_file_is_as_rusts() {
        let located = crate::outline::extract_located(SAMPLE, "rattle");
        let got: Vec<(usize, &str, &str)> = located
            .iter()
            .map(|l| {
                (
                    l.symbol.line,
                    l.symbol.kind.as_str(),
                    l.symbol.name.as_str(),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                (9, "constant", "RATE"),
                (13, "struct", "Cart"),
                (14, "field", "items"),
                (15, "field", "total"),
                (17, "field", "adds_up"),
                (28, "method", "new"),
                (35, "method", "total"),
                (47, "trait", "Priced"),
                (48, "method", "price"),
                (52, "method", "price"),
                (57, "enum", "Kind"),
                (58, "variant", "One"),
                (59, "variant", "Two"),
                (62, "function", "tax"),
                (69, "module", "tests"),
                (71, "function", "it_taxes"),
            ]
        );
        let of = |line: usize| located.iter().find(|l| l.symbol.line == line).unwrap();
        assert_eq!(of(35).body, Some((35, 44)), "past `where` and its clauses");
        assert_eq!(of(62).body, Some((62, 66)));
        assert_eq!(of(48).body, None, "a signature");
        let impls: Vec<(usize, usize, String)> = crate::outline::rattle_impl_blocks(SAMPLE)
            .into_iter()
            .map(|b| (b.line, b.end_line, b.label))
            .collect();
        let label = |s: &str| s.to_string();
        assert_eq!(
            impls,
            [
                (20, 23, label("Model for Cart<T>")),
                (25, 45, label("Cart<T>")),
                (51, 55, label("Priced for Cart<u32>")),
            ]
        );
        // Its docs are Rust's: the `///` lines above, the `//!` at its top.
        let symbols = crate::outline::extract(SAMPLE, "rattle");
        let docs = crate::docs::extract(SAMPLE, "rattle", &symbols);
        let doc = |line: usize| docs.get(&line).map(String::as_str);
        assert_eq!(doc(9), Some("A tenth, in hundredths."));
        assert_eq!(doc(13), Some("What is in the cart."));
        assert_eq!(doc(35), Some("Its lines with the tax on them."));
        assert_eq!(doc(62), None);
        assert_eq!(
            crate::apidoc::module_doc(SAMPLE, "rattle"),
            "A cart, and what its lines come to."
        );
    }

    /// What a Rattle file takes from elsewhere: Rust's `use`s and `mod`s,
    /// the AnTT module each ghost block names, and — once — the crate's
    /// own specifications where a contract names something of them. Not
    /// another crate's, nor a name that only ends so.
    #[test]
    fn a_rattle_file_takes_from_rust_and_from_antt() {
        let taken = |src: &str| -> Vec<(usize, String, bool)> {
            crate::imports::imports_of(src, "rattle")
                .into_iter()
                .map(|r| (r.line, r.module, r.is_mod_decl))
                .collect()
        };
        let one = |line: usize, module: &str| (line, module.to_string(), false);
        assert_eq!(
            taken(SAMPLE),
            [
                one(3, "core::marker::Model"),
                one(4, "crate::store::LIMIT"),
                one(4, "crate::store::Store"),
                one(6, "antt:Rattle.shop.specs.Totals"),
                one(39, "antt:specs"),
            ]
        );
        let other = "\
ghost { use std.List as list };
ghost { use a.b.{c, d} };
ghost { from x.y use z };
ghost { open Sets };
mod inner;
fn f(n: u8) -> u8
    ensures { result ≡ Rattle.core.specs.Sets.size n + nospecs.size n }
{
    n
}
fn g(n: u8) -> u8
    ensures { result ≡ (specs.twice n) }
    requires { specs.small n }
{
    n
}
";
        assert_eq!(
            taken(other),
            [
                one(1, "antt:=std.List"),
                one(2, "antt:=a.b"),
                one(3, "antt:x.y"),
                (5, "inner".to_string(), true),
                one(12, "antt:specs"),
            ]
        );
        // As each reads where the graph lists it.
        assert_eq!(
            antt_statement("antt:Rattle.shop.specs.Totals"),
            "ghost { from Rattle.shop.specs.Totals use … }"
        );
        assert_eq!(antt_statement("antt:=std.List"), "ghost { use std.List }");
        assert_eq!(antt_statement("antt:specs"), "specs");
        // A Rust path that begins at a crate called `antt` is none of it.
        assert_eq!(ghost("antt:Rattle.a.specs"), Some("Rattle.a.specs"));
        assert_eq!(ghost("antt:=std.List"), Some("=std.List"));
        assert_eq!(ghost("antt::ast::Term"), None);
        assert_eq!(ghost("crate::antt"), None);
        let rust = "mod inner {\n    use antt::ast::Term;\n}\nuse antt::check;\n";
        let taken: Vec<String> = crate::imports::imports_of(rust, "rust")
            .into_iter()
            .map(|r| r.module)
            .collect();
        assert_eq!(taken, ["antt::ast::Term", "antt::check"]);
    }

    /// Rattle is drawn as Rust is, with what it adds: its own words, and a
    /// contract's or a ghost block's text as the AnTT it is.
    #[test]
    fn rattle_is_drawn_as_rust_with_its_contracts_as_antt() {
        let words: Vec<(String, &'static str)> = highlight_lines(SAMPLE, Some("rattle"))
            .into_iter()
            .flat_map(|l| l.spans)
            .filter(|(t, _)| !t.trim().is_empty())
            .map(|(t, s)| {
                (
                    t.trim().to_string(),
                    s.map_or("-", |i| HIGHLIGHT_NAMES[i as usize]),
                )
            })
            .collect();
        let styles = |word: &str| -> Vec<&'static str> {
            words
                .iter()
                .filter(|(t, _)| t == word)
                .map(|(_, s)| *s)
                .collect()
        };
        let style = |word: &str| *styles(word).first().unwrap_or_else(|| panic!("no {word}"));
        for keyword in [
            "ghost", "ensures", "requires", "level", "logic", "where", "pub", "fn", "impl",
            "struct", "trait", "enum", "const", "use", "mod", "let",
        ] {
            assert_eq!(style(keyword), "keyword", "{keyword}");
        }
        // Rust's.
        assert_eq!(style("RATE"), "constant");
        assert_eq!(style("it_taxes"), "function.definition");
        assert_eq!(style("u32"), "type.builtin");
        assert_eq!(style("One"), "constructor");
        assert_eq!(style("cents"), "variable.parameter");
        assert_eq!(style("//! A cart, and what its lines come to."), "comment");
        // A ghost block's and a contract's AnTT: its words, a module's
        // path, a type, a name, its signs and numbers.
        assert_eq!(styles("from"), ["keyword"]);
        assert_eq!(style("Rattle"), "module");
        assert_eq!(style(".Totals"), "module");
        assert_eq!(style("IsTotal"), "type");
        assert_eq!(style("with_tax"), "variable");
        assert_eq!(style("result"), "variable");
        assert_eq!(style("λ"), "keyword");
        assert_eq!(style("≡"), "operator");
        assert_eq!(style("×"), "operator");
        assert_eq!(style("ℕ"), "type");
        // (The first is a contract's, the others Rust's.)
        assert_eq!(
            styles("100"),
            ["number", "constant.builtin", "constant.builtin"]
        );
    }

    /// A `BUILD.bazel`'s rules, as far as Clew reads them: each call that
    /// gives a name, with its root, the crate a test is of and what it is
    /// built with — a `select`'s choices among them, its keys not — past
    /// comments, `load` lines and what is no call.
    #[test]
    fn a_build_file_names_its_crates() {
        let text = r#"# The tracer.
load("//bazel:rules.bzl", "rattle_binary", "rattle_library", "rattle_test")

rattle_library(
    name = "stack-depth.proved",
    root = "lib.rt",
    deps = [
        "//library/global",
        ":fast",  # name = "not this"
    ] + select({"//conditions:default": ["//extra:one"]}),
    test_deps = ["//library/std"],
)

rattle_binary(
    name = "tracer",
    srcs = glob(["src/**/*.rt"]),
    deps = [":stack-depth.proved"],
)

rattle_test(name = "tracer_test", crate = ":tracer")

NAMES = ["a", "b"]

program_test(name = 'cat', root = "cat.rt")
"#;
        let rules = build_rules(text);
        // Each rule: what is called, its name, its root, its crate, its line.
        type Read<'a> = (&'a str, &'a str, Option<&'a str>, Option<&'a str>, usize);
        let got: Vec<Read> = rules
            .iter()
            .map(|r| {
                (
                    r.kind.as_str(),
                    r.name.as_str(),
                    r.root.as_deref(),
                    r.of.as_deref(),
                    r.line,
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                (LIBRARY, "stack-depth.proved", Some("lib.rt"), None, 4),
                (BINARY, "tracer", None, None, 14),
                (TEST, "tracer_test", None, Some(":tracer"), 20),
                ("program_test", "cat", Some("cat.rt"), None, 24),
            ]
        );
        assert_eq!(
            rules[0].deps,
            ["//library/global", ":fast", "//extra:one", "//library/std"]
        );
        // A crate is called by its rule's name up to the first dot, `-`
        // read as `_`.
        assert_eq!(crate_name("stack-depth.proved"), "stack_depth");
        let package = package(text);
        assert_eq!(
            package.libraries,
            [("stack_depth".to_string(), Some("lib.rt".to_string()))]
        );
        assert_eq!(
            package.programs,
            [
                ("tracer".to_string(), None),
                ("cat".to_string(), Some("cat.rt".to_string()))
            ]
        );
        assert_eq!(
            package.deps,
            [
                "//library/global",
                ":fast",
                "//extra:one",
                "//library/std",
                ":stack-depth.proved"
            ]
        );
        // A name that is computed names no rule, nor does an empty one.
        assert!(build_rules("rattle_library(name = NAME + \"x\")\n").is_empty());
        assert!(build_rules("rattle_library(name = \"\")\n").is_empty());
        // An empty string is no start of a string over lines: what follows
        // it is read.
        let after = "rattle_library(name = \"a\", strip = \"\", root = 'a.rt')\n\
                     rattle_library(name = '', root = \"x.rt\")\n\
                     rattle_binary(\n    name = \"\"\"b\"\"\",\n    doc = '''two\nlines \"\" here''',\n    root = \"b.rt\",\n)\n";
        let got: Vec<(String, Option<String>, usize)> = build_rules(after)
            .into_iter()
            .map(|r| (r.name, r.root, r.line))
            .collect();
        assert_eq!(
            got,
            [
                ("a".to_string(), Some("a.rt".to_string()), 1),
                ("b".to_string(), Some("b.rt".to_string()), 3),
            ]
        );
    }

    /// What Bazel is asked for a file: its program by the `rattle_binary`
    /// it is the root of, its tests by the `rattle_test` of the crate its
    /// folder is — each as a label read from the workspace's top, where
    /// Bazel is run.
    #[test]
    fn a_file_is_run_by_its_packages_rules() {
        let tmp = crate::testutil::TempDir::new("rattle-labels");
        let root = tmp.path().to_path_buf();
        let write = |rel: &str, text: &str| {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
            path
        };
        write("ws/MODULE.bazel", "");
        write(
            "ws/tools/tracer/BUILD.bazel",
            "rattle_library(name = \"shapes\", root = \"shapes/lib.rt\")\n\
             rattle_test(name = \"shapes_test\", crate = \":shapes\")\n\
             rattle_binary(name = \"tracer\")\n\
             rattle_test(name = \"tracer_test\", crate = \":tracer\")\n",
        );
        let main = write("ws/tools/tracer/src/main.rt", "fn main() {}\n");
        let part = write("ws/tools/tracer/src/rays/cast.rt", "pub fn cast() {}\n");
        let shapes = write("ws/tools/tracer/shapes/lib.rt", "pub fn area() {}\n");
        let ws = root.join("ws");
        let label = |name: &str| Ok((ws.clone(), format!("//tools/tracer:{name}")));
        assert_eq!(run_label(&root, &main), label("tracer"));
        // Each crate's tests by its own rule, from any file of it.
        assert_eq!(test_label(&root, &main), label("tracer_test"));
        assert_eq!(test_label(&root, &part), label("tracer_test"));
        assert_eq!(test_label(&root, &shapes), label("shapes_test"));

        // A package with a library alone has no program, and no test rule.
        write("ws/lib/geo/BUILD.bazel", "rattle_library(name = \"geo\")\n");
        let geo = write("ws/lib/geo/src/lib.rt", "pub fn unit() {}\n");
        assert_eq!(
            run_label(&root, &geo),
            Err(
                "No rattle_binary in its BUILD.bazel builds lib.rt, so it has no program to run."
                    .to_string()
            )
        );
        assert_eq!(
            test_label(&root, &geo),
            Err("No rattle_test in its BUILD.bazel runs the tests of lib.rt.".to_string())
        );
        // A project's own rule, named as its folder is, is the folder's
        // program.
        write("ws/tests/cat/BUILD.bazel", "program_test(name = \"cat\")\n");
        let cat = write("ws/tests/cat/cat.rt", "fn main() {}\n");
        assert_eq!(
            run_label(&root, &cat),
            Ok((ws.clone(), "//tests/cat:cat".to_string()))
        );
        // No package above it, nothing to run it; no workspace marked, the
        // project's folder is where labels are read from.
        let loose = write("ws/loose.rt", "fn main() {}\n");
        assert!(run_label(&root, &loose).is_err() && test_label(&root, &loose).is_err());
        write(
            "bare/BUILD",
            "rattle_binary(name = \"bare\", root = \"main.rt\")\n",
        );
        let bare = write("bare/main.rt", "fn main() {}\n");
        assert_eq!(
            run_label(&root, &bare),
            Ok((root.clone(), "//bare:bare".to_string()))
        );
        // A project opened inside its workspace: the label is still read
        // from the workspace's top, where Bazel is run.
        assert_eq!(run_label(&ws.join("tools"), &main), label("tracer"));
        // A library and a program side by side under `src/`, each with its
        // tests: a root's are its own crate's, another file's the first's.
        write(
            "ws/both/BUILD.bazel",
            "rattle_library(name = \"both\")\n\
             rattle_test(name = \"both_test\", crate = \":both\")\n\
             rattle_binary(name = \"tool\")\n\
             rattle_test(name = \"tool_test\", crate = \":tool\")\n",
        );
        let lib = write("ws/both/src/lib.rt", "");
        let tool = write("ws/both/src/main.rt", "fn main() {}\n");
        let shared = write("ws/both/src/shared.rt", "");
        let both = |name: &str| Ok((ws.clone(), format!("//both:{name}")));
        assert_eq!(test_label(&root, &lib), both("both_test"));
        assert_eq!(test_label(&root, &tool), both("tool_test"));
        assert_eq!(test_label(&root, &shared), both("both_test"));
        // The deeper of two crates that hold a file is the file's.
        write(
            "ws/deep/BUILD.bazel",
            "rattle_library(name = \"outer\", root = \"lib.rt\")\n\
             rattle_test(name = \"outer_test\", crate = \":outer\")\n\
             rattle_library(name = \"inner\", root = \"sub/lib.rt\")\n\
             rattle_test(name = \"inner_test\", crate = \":inner\")\n",
        );
        write("ws/deep/lib.rt", "");
        write("ws/deep/sub/lib.rt", "");
        let in_sub = write("ws/deep/sub/part.rt", "");
        assert_eq!(
            test_label(&root, &in_sub),
            Ok((ws.clone(), "//deep:inner_test".to_string()))
        );
    }

    /// A file kept in one place and linked into its crate is run and
    /// tested as the crate's: by the package above where it is linked.
    #[cfg(unix)]
    #[test]
    fn a_linked_file_is_run_by_the_package_it_is_linked_into() {
        let tmp = crate::testutil::TempDir::new("rattle-linked-labels");
        let root = tmp.path().canonicalize().unwrap();
        let write = |rel: &str, text: &str| {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
            path
        };
        write("MODULE.bazel", "");
        write(
            "alloc/BUILD.bazel",
            "rattle_library(name = \"alloc\")\nrattle_test(name = \"alloc_test\", crate = \":alloc\")\n",
        );
        write("alloc/src/lib.rt", "pub mod vec;\n");
        let kept = write("third_party/rust/vec.rt", "#[test]\nfn grows() {}\n");
        std::os::unix::fs::symlink(
            "../../third_party/rust/vec.rt",
            root.join("alloc/src/vec.rt"),
        )
        .unwrap();
        assert_eq!(
            test_label(&root, &kept),
            Ok((root.clone(), "//alloc:alloc_test".to_string()))
        );
        // One linked nowhere has no package above it.
        let alone = write("third_party/rust/alone.rt", "#[test]\nfn t() {}\n");
        assert!(test_label(&root, &alone).is_err());
    }

    /// Runs the query `RATTLE_QUERY` over the Rattle or AnTT file
    /// `RATTLE_DUMP` names and prints what each capture takes.
    #[test]
    #[ignore = "runs the query RATTLE_QUERY over the file RATTLE_DUMP names"]
    fn run_a_query() {
        use tree_sitter::StreamingIterator;
        let (Ok(path), Ok(said)) = (std::env::var("RATTLE_DUMP"), std::env::var("RATTLE_QUERY"))
        else {
            return;
        };
        let key = detect(std::path::Path::new(&path)).expect("a .rt or .antt file");
        let lang = Lang::from_key(key).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let tree = crate::highlight::parse(&text, lang).unwrap();
        let query = tree_sitter::Query::new(&lang.grammar(), &said).unwrap();
        let mut cursor = tree_sitter::QueryCursor::new();
        let mut captures = cursor.captures(&query, tree.root_node(), text.as_bytes());
        while let Some((m, index)) = captures.next() {
            let c = m.captures[*index];
            println!(
                "{}:{} pattern {} @{} {}",
                c.node.start_position().row + 1,
                c.node.start_position().column + 1,
                m.pattern_index,
                query.capture_names()[c.index as usize],
                text[c.node.byte_range()].lines().next().unwrap_or("")
            );
        }
    }

    /// Prints what Clew reads of the Rattle or AnTT file `RATTLE_DUMP`
    /// names: its outline, what it takes from elsewhere, and — with
    /// `RATTLE_WORDS` set — each of its words in the style it is drawn in.
    #[test]
    #[ignore = "prints what is read of the file RATTLE_DUMP names"]
    fn print_what_a_file_says() {
        let Ok(path) = std::env::var("RATTLE_DUMP") else {
            return;
        };
        let key = detect(std::path::Path::new(&path)).expect("a .rt or .antt file");
        let lang = Lang::from_key(key).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        for l in &crate::outline::extract_located(&text, key) {
            println!(
                "{:>4} {:<11} {:<30} in {:?} body {:?}",
                l.symbol.line, l.symbol.kind, l.symbol.name, l.owner.member_of, l.body
            );
        }
        for raw in crate::imports::imports_of(&text, key) {
            println!(
                "takes {:>4} {:<40} {}",
                raw.line,
                raw.module,
                crate::imports::statement_of(&raw, lang)
            );
        }
        if std::env::var("RATTLE_WORDS").is_ok() {
            for line in highlight_lines(&text, Some(key)) {
                let words: Vec<String> = line
                    .spans
                    .iter()
                    .filter(|(text, _)| !text.trim().is_empty())
                    .map(|(text, style)| match style {
                        Some(style) => format!("{}‹{}›", text, HIGHLIGHT_NAMES[*style as usize]),
                        None => text.clone(),
                    })
                    .collect();
                println!("{}", words.join(" "));
            }
        }
    }
}
