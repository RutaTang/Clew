//! Weak spots: where a reader's attention is best spent first in a project
//! — long functions, deeply nested or branchy ones, ones that can panic,
//! run text as code or swallow errors, and notes left in the code saying
//! something is wrong. Each is measured on the file's syntax tree (comments
//! and strings set aside), scored, and ranked; how often the file changes
//! is weighed in by the caller ([`rank`]), as code that is both tangled and
//! often changed is where bugs collect.
//!
//! A heuristic to read by, not a bug report: nothing here claims a defect.

use tree_sitter::Node;

use crate::highlight::{self, Lang};
use crate::outline;

mod documents;

pub use documents::document_spots;

/// One place worth a look, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spot {
    /// Project-relative path of its file.
    pub rel: String,
    /// The function's name; empty for notes in a file outside any function.
    pub name: String,
    /// What it is, as the outline names it: `function`, a document's
    /// `heading`; empty with no name.
    pub kind: String,
    /// 1-based first line.
    pub line: usize,
    /// 1-based last line.
    pub end_line: usize,
    /// How much it asks for attention: the reasons' weights summed.
    pub score: u32,
    pub reasons: Vec<Reason>,
}

/// Why a spot asks for attention.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// Its length, in lines, past [`LONG_LINES`].
    Long(usize),
    /// How deep its control flow nests, at least [`DEEP_NESTING`].
    Deep(usize),
    /// How many ways through it there are (branches, loops, arms,
    /// short-circuits), past [`MANY_BRANCHES`].
    Branchy(usize),
    /// A call or construct that can fail loudly or do harm, and how many.
    Risky(Risk, usize),
    /// Errors caught and dropped: an empty `catch`, `except: pass`.
    Swallowed(usize),
    /// `TODO`, `FIXME`, `HACK`, `XXX` or `BUG` notes in it.
    Marked(usize),
    /// Commits that changed its file (weighed in by [`rank`]).
    Churn(u32),
}

/// A kind of risky call or construct.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Risk {
    /// `unwrap()` / `expect()`: a panic where a value is missing.
    Unwrap,
    /// `panic!`, `unreachable!`, `todo!`, `unimplemented!`, Go's `panic(`.
    Panic,
    /// `unsafe` Rust.
    Unsafe,
    /// Text run as code: `eval`, `exec`, `new Function`.
    Eval,
    /// A shell command run: `os.system`, `shell=True`, `system(`.
    Shell,
    /// C string calls with no bound: `strcpy`, `strcat`, `sprintf`, `gets`.
    UnboundedCopy,
    /// Data turned back into objects: `pickle.load`, `unserialize`,
    /// `Marshal.load`.
    Deserialize,
    /// HTML written from strings: `innerHTML =`, `dangerouslySetInnerHTML`.
    RawHtml,
    /// Every exception caught: Python's bare `except:`.
    CatchAll,
    /// A proof left unfinished: Lean's `sorry` or `admit`, Dafny's
    /// `assume`, `{:axiom}` and `{:verify false}`. What it states is not
    /// proved, and everything proved from it rests on it.
    Sorry,
    /// A check turned off where it would speak: TypeScript's `as any`,
    /// `@ts-ignore` and `@ts-nocheck`, an `eslint-disable`.
    Unchecked,
    /// A table with no primary key (see [`crate::maps::sql::Issue`]).
    NoPrimaryKey,
    /// A foreign key no index leads with.
    UnindexedKey,
    /// Row-level security off where the schema's other tables have it on.
    RlsOff,
    /// A migration dropping a table or column an earlier one made.
    DropsData,
    /// A `NOT NULL` column added to an existing table with no default.
    NotNullNoDefault,
    /// A migration holding writes to an existing table while it works.
    LocksTable,
    /// Solidity's low-level calls: `.call{…}(…)`, `.delegatecall(…)` (the
    /// other contract's code run on this one's storage), `.staticcall`,
    /// `.send(…)` and `selfdestruct(…)` — a failure that only a returned
    /// `false` says, and a way back in for the contract called.
    LowLevelCall,
    /// Solidity's `tx.origin` compared: who started the transaction taken
    /// for who calls, which any contract between them can pass for.
    TxOrigin,
    /// A text refers to a label nothing in the document has: set as `??`.
    UndefinedReference,
    /// A work cited that no list of the document has: set as `[?]`.
    UndefinedCitation,
    /// A label the document has given already: what refers to it means one
    /// of the two.
    DuplicateLabel,
    /// A work listed by a key the list has already: BibTeX drops it.
    DuplicateWork,
}

impl Risk {
    /// How much one of it weighs.
    fn weight(self) -> u32 {
        match self {
            Risk::Unwrap | Risk::Unchecked => 1,
            Risk::Panic | Risk::CatchAll => 2,
            Risk::Unsafe | Risk::RawHtml | Risk::LowLevelCall | Risk::TxOrigin => 3,
            Risk::Eval | Risk::Shell | Risk::UnboundedCopy | Risk::Deserialize | Risk::Sorry => 4,
            Risk::UnindexedKey => 1,
            Risk::LocksTable => 2,
            Risk::NoPrimaryKey | Risk::DropsData | Risk::NotNullNoDefault => 3,
            Risk::RlsOff => 4,
            Risk::DuplicateWork => 2,
            Risk::DuplicateLabel => 3,
            Risk::UndefinedReference | Risk::UndefinedCitation => 4,
        }
    }
}

/// A function longer than this many lines is long.
pub const LONG_LINES: usize = 60;
/// Control flow nested this deep is deep.
pub const DEEP_NESTING: usize = 4;
/// More ways through a function than this is many.
pub const MANY_BRANCHES: usize = 12;
/// At most this many of one kind count toward a score: a file of a
/// hundred `unwrap()`s is not a hundred times worse than one of ten.
const COUNT_CAP: usize = 10;

/// The patterns that mark a risk in `lang`'s code, each with its kind.
/// A pattern starting with a letter must not follow an identifier
/// character (`myeval(` is no `eval(`).
fn risks(lang: Lang) -> &'static [(&'static str, Risk)] {
    match lang {
        Lang::Rust | Lang::Rattle => &[
            (".unwrap()", Risk::Unwrap),
            (".expect(", Risk::Unwrap),
            ("panic!(", Risk::Panic),
            ("unreachable!(", Risk::Panic),
            ("todo!(", Risk::Panic),
            ("unimplemented!(", Risk::Panic),
            ("unsafe ", Risk::Unsafe),
        ],
        Lang::Python => &[
            ("eval(", Risk::Eval),
            ("exec(", Risk::Eval),
            ("os.system(", Risk::Shell),
            ("shell=True", Risk::Shell),
            ("pickle.load", Risk::Deserialize),
            ("except:", Risk::CatchAll),
        ],
        Lang::JavaScript | Lang::TypeScript | Lang::Tsx => &[
            ("eval(", Risk::Eval),
            ("new Function(", Risk::Eval),
            (".innerHTML =", Risk::RawHtml),
            (".innerHTML +=", Risk::RawHtml),
            (".outerHTML =", Risk::RawHtml),
            (".insertAdjacentHTML(", Risk::RawHtml),
            ("document.write(", Risk::RawHtml),
            ("dangerouslySetInnerHTML", Risk::RawHtml),
            // Node's `child_process` (counted where the file uses it).
            ("exec(", Risk::Shell),
            ("execSync(", Risk::Shell),
            ("shell: true", Risk::Shell),
            (" as any", Risk::Unchecked),
            ("<any>", Risk::Unchecked),
        ],
        Lang::Go => &[
            ("panic(", Risk::Panic),
            ("log.Fatal", Risk::Panic),
            ("unsafe.Pointer", Risk::Unsafe),
            ("exec.Command(\"sh\"", Risk::Shell),
            ("exec.Command(\"bash\"", Risk::Shell),
            ("//nolint", Risk::Unchecked),
        ],
        Lang::C | Lang::Cpp => &[
            ("strcpy(", Risk::UnboundedCopy),
            ("strcat(", Risk::UnboundedCopy),
            ("sprintf(", Risk::UnboundedCopy),
            ("gets(", Risk::UnboundedCopy),
            ("system(", Risk::Shell),
        ],
        Lang::Php => &[
            ("eval(", Risk::Eval),
            ("shell_exec(", Risk::Shell),
            ("passthru(", Risk::Shell),
            ("system(", Risk::Shell),
            ("unserialize(", Risk::Deserialize),
        ],
        Lang::Ruby => &[
            ("eval(", Risk::Eval),
            ("instance_eval", Risk::Eval),
            ("class_eval", Risk::Eval),
            ("system(", Risk::Shell),
            ("exec(", Risk::Shell),
            ("%x(", Risk::Shell),
            ("Open3.", Risk::Shell),
            ("Marshal.load", Risk::Deserialize),
            ("YAML.load(", Risk::Deserialize),
            ("rescue Exception", Risk::CatchAll),
            ("html_safe", Risk::RawHtml),
            ("raw(", Risk::RawHtml),
        ],
        Lang::Java => &[
            ("Runtime.getRuntime().exec(", Risk::Shell),
            ("new ProcessBuilder(", Risk::Shell),
            ("new ObjectInputStream(", Risk::Deserialize),
            ("catch (Throwable", Risk::CatchAll),
            ("@SuppressWarnings(", Risk::Unchecked),
        ],
        // `!!` throws on a null; `TODO()` always throws.
        Lang::Kotlin => &[
            ("!!", Risk::Unwrap),
            ("TODO(", Risk::Panic),
            ("Runtime.getRuntime().exec(", Risk::Shell),
            ("ProcessBuilder(", Risk::Shell),
            ("ObjectInputStream(", Risk::Deserialize),
            (": Throwable)", Risk::CatchAll),
            ("@Suppress(", Risk::Unchecked),
        ],
        // `???` always throws; `.get` on an `Option` throws on `None`.
        Lang::Scala => &[
            ("???", Risk::Panic),
            (".get)", Risk::Unwrap),
            (".get.", Risk::Unwrap),
            ("asInstanceOf[", Risk::Unchecked),
            ("@unchecked", Risk::Unchecked),
            ("sys.process", Risk::Shell),
            ("Runtime.getRuntime().exec(", Risk::Shell),
            ("ObjectInputStream(", Risk::Deserialize),
            ("case _: Throwable", Risk::CatchAll),
        ],
        // `x!.y` (the null-forgiving operator) says "trust me".
        Lang::CSharp => &[
            ("Process.Start(", Risk::Shell),
            ("unsafe ", Risk::Unsafe),
            ("BinaryFormatter", Risk::Deserialize),
            ("TypeNameHandling.All", Risk::Deserialize),
            ("#pragma warning disable", Risk::Unchecked),
            ("!.", Risk::Unwrap),
            ("throw new NotImplementedException", Risk::Panic),
            ("catch (Exception)", Risk::CatchAll),
        ],
        // `x!` (the null assertion) throws on a null.
        Lang::Dart => &[
            ("!.", Risk::Unwrap),
            ("Process.run(", Risk::Shell),
            ("Process.start(", Risk::Shell),
            ("runInShell: true", Risk::Shell),
            ("// ignore:", Risk::Unchecked),
            ("throw UnimplementedError", Risk::Panic),
            ("catch (_)", Risk::CatchAll),
        ],
        // Partial functions that crash, and the unsafe escape hatches.
        Lang::Haskell => &[
            ("fromJust", Risk::Unwrap),
            ("unsafePerformIO", Risk::Unsafe),
            ("unsafeCoerce", Risk::Unsafe),
            ("undefined", Risk::Panic),
            ("callCommand", Risk::Shell),
            ("readCreateProcess", Risk::Shell),
        ],
        // `x.?` and `catch unreachable` crash where the value is not there.
        Lang::Zig => &[
            (".?", Risk::Unwrap),
            ("catch unreachable", Risk::Panic),
            ("@panic(", Risk::Panic),
            ("@ptrCast(", Risk::Unsafe),
            ("@ptrFromInt(", Risk::Unsafe),
            ("@intToPtr(", Risk::Unsafe),
            ("std.process.Child", Risk::Shell),
        ],
        // An atom made from data never leaves the atom table.
        Lang::Erlang => &[
            ("os:cmd(", Risk::Shell),
            ("binary_to_term(", Risk::Deserialize),
            ("list_to_atom(", Risk::Deserialize),
            ("erlang:halt(", Risk::Panic),
            ("_:_ ->", Risk::CatchAll),
        ],
        Lang::Elixir => &[
            ("Code.eval_string(", Risk::Eval),
            ("Code.eval_quoted(", Risk::Eval),
            ("System.shell(", Risk::Shell),
            (":os.cmd(", Risk::Shell),
            (":erlang.binary_to_term(", Risk::Deserialize),
            ("String.to_atom(", Risk::Deserialize),
            ("raw(", Risk::RawHtml),
            ("rescue _ ->", Risk::CatchAll),
        ],
        // What the verifier is told to take on trust — an `assume`, a
        // declaration marked an axiom or left unverified — and the checks
        // left to run time (`expect` halts the program where it fails).
        Lang::Dafny => &[
            ("assume ", Risk::Sorry),
            ("{:axiom}", Risk::Sorry),
            ("{:verify false}", Risk::Sorry),
            ("expect ", Risk::Panic),
            ("{:termination false}", Risk::Unchecked),
            ("{:only}", Risk::Unchecked),
        ],
        // Inline assembly sets the compiler's checks aside, as `unsafe`
        // does; `unchecked` turns its overflow checks off.
        Lang::Solidity => &[
            ("assembly {", Risk::Unsafe),
            ("assembly (", Risk::Unsafe),
            ("assembly \"evmasm\"", Risk::Unsafe),
            ("unchecked {", Risk::Unchecked),
            (".call{", Risk::LowLevelCall),
            (".call(", Risk::LowLevelCall),
            (".delegatecall{", Risk::LowLevelCall),
            (".delegatecall(", Risk::LowLevelCall),
            (".staticcall{", Risk::LowLevelCall),
            (".staticcall(", Risk::LowLevelCall),
            (".send(", Risk::LowLevelCall),
            ("selfdestruct(", Risk::LowLevelCall),
            ("tx.origin ==", Risk::TxOrigin),
            ("== tx.origin", Risk::TxOrigin),
            ("tx.origin !=", Risk::TxOrigin),
            ("!= tx.origin", Risk::TxOrigin),
        ],
        Lang::Lua => crate::lua::RISKS,
        // What lets raw pointers be read and written, and arithmetic that
        // wraps where it would trap.
        Lang::Blood => &[
            ("std.Unsafe", Risk::Unsafe),
            ("@overflow(wrap)", Risk::Unchecked),
        ],
        // A Typst function's: what stops the compiler, and text run as code.
        Lang::Typst => &[("panic(", Risk::Panic), ("eval(", Risk::Eval)],
        // `x!`, `try!` and `as!` trap where the value is not there; the
        // unsafe pointers and casts, and what turns a check off.
        Lang::Swift => &[
            ("!.", Risk::Unwrap),
            ("!)", Risk::Unwrap),
            ("!,", Risk::Unwrap),
            ("!]", Risk::Unwrap),
            ("try!", Risk::Unwrap),
            ("as!", Risk::Unwrap),
            ("unowned ", Risk::Unwrap),
            ("fatalError(", Risk::Panic),
            ("preconditionFailure(", Risk::Panic),
            ("assertionFailure(", Risk::Panic),
            ("unowned(unsafe)", Risk::Unsafe),
            ("Unsafe", Risk::Unsafe),
            ("withUnsafe", Risk::Unsafe),
            ("unsafeBitCast(", Risk::Unsafe),
            ("unsafeDowncast(", Risk::Unsafe),
            ("nonisolated(unsafe)", Risk::Unchecked),
            ("@unchecked Sendable", Risk::Unchecked),
            ("Process()", Risk::Shell),
            ("NSKeyedUnarchiver.unarchiveObject(", Risk::Deserialize),
        ],
        _ => &[],
    }
}

/// The weak spots of a project's databases, from its SQL files and Rails'
/// `db/` (each `(rel, text)`): a spot per table of a file, its reasons what
/// the schema and the migrations say of it (see
/// [`crate::maps::sql::findings`]).
pub fn schema_spots(files: &[(String, String)]) -> Vec<Spot> {
    use crate::maps::sql::Issue;
    let pairs: Vec<(&str, &str)> = files
        .iter()
        .map(|(r, t)| (r.as_str(), t.as_str()))
        .collect();
    let corpus = crate::maps::Corpus::of(&pairs);
    let mut spots: Vec<Spot> = Vec::new();
    for f in crate::maps::sql::findings(&corpus) {
        let risk = match f.issue {
            Issue::NoPrimaryKey => Risk::NoPrimaryKey,
            Issue::UnindexedForeignKey => Risk::UnindexedKey,
            Issue::RowLevelSecurityOff => Risk::RlsOff,
            Issue::DropsData => Risk::DropsData,
            Issue::NotNullWithoutDefault => Risk::NotNullNoDefault,
            Issue::LocksTable => Risk::LocksTable,
        };
        let at = spots
            .iter()
            .position(|s| s.rel == f.rel && s.name == f.table);
        let spot = match at {
            Some(i) => &mut spots[i],
            None => {
                spots.push(Spot {
                    rel: f.rel.clone(),
                    name: f.table.clone(),
                    kind: "table".to_string(),
                    line: f.line,
                    end_line: f.line,
                    score: 0,
                    reasons: Vec::new(),
                });
                spots.last_mut().expect("just pushed")
            }
        };
        spot.line = spot.line.min(f.line);
        spot.end_line = spot.end_line.max(f.line);
        let count = spot.reasons.iter_mut().find_map(|r| match r {
            Reason::Risky(k, n) if *k == risk => Some(n),
            _ => None,
        });
        match count {
            Some(n) => {
                if *n < COUNT_CAP {
                    *n += 1;
                    spot.score += risk.weight();
                }
            }
            None => {
                spot.reasons.push(Reason::Risky(risk, 1));
                spot.score += risk.weight();
            }
        }
    }
    spots
}

/// Whether a path is a test's: its findings are not the project's weak
/// spots (tests unwrap and panic by design).
pub fn is_test_path(rel: &str) -> bool {
    let rel = rel.replace('\\', "/");
    let name = rel.rsplit('/').next().unwrap_or(&rel);
    rel.split('/').any(|part| {
        matches!(
            part,
            "tests"
                | "test"
                | "__tests__"
                | "__mocks__"
                | "__fixtures__"
                | "spec"
                | "testdata"
                | "fixtures"
                | "benches"
                | "e2e"
                | "cypress"
                | "playwright"
        )
    }) || name.starts_with("test_")
        || name.contains("_test.")
        || name.contains(".test.")
        || name.contains(".spec.")
        // A JavaScript project's stories and end-to-end tests: fixtures
        // and drivers, not the app.
        || name.contains(".stories.")
        || name.contains(".story.")
        || name.contains(".cy.")
        || name.contains(".e2e.")
        || name.ends_with("_tests.rs")
        || name == "tests.rs"
        || name == "conftest.py"
        // A .NET solution's test projects (`Shop.Tests/`), a Common Test
        // suite.
        || rel.split('/').any(|part| part.ends_with(".Tests") || part.ends_with(".UnitTests"))
        || name.ends_with("_SUITE.erl")
        // Blood's tests beside the code they are of.
        || name.ends_with("_tests.blood")
        || name.ends_with("_spec.blood")
        || name == "tests.blood"
}

/// Whether a path is of code brought in from elsewhere — a vendored
/// dependency, as GitHub's linguist tells one: under a `vendor` or a
/// `third_party` folder, CocoaPods' or Bower's. Its findings are its
/// authors' to mend, not the project's: Clew's own list was half its
/// vendored window library's key tables.
pub fn is_vendored_path(rel: &str) -> bool {
    let rel = rel.replace('\\', "/");
    let Some((folders, _)) = rel.rsplit_once('/') else {
        return false;
    };
    folders.split('/').any(|part| {
        matches!(
            part,
            "vendor"
                | "vendored"
                | "third_party"
                | "third-party"
                | "thirdparty"
                | "3rdparty"
                | "bower_components"
                | "Pods"
                | "Carthage"
                | "Godeps"
        )
    })
}

/// The weak spots of one file: each function that asks for attention, and
/// notes outside any function as one spot of the file. `lang_key` is the
/// file's language ([`highlight::detect`]). Test files and test functions
/// have none, nor has code nobody here wrote: a vendored dependency, a
/// minified bundle, a generator's output — a bundled Swagger UI's one line
/// of 208 branches led a web framework's list. A document's are found in
/// all of a project's together ([`document_spots`]).
pub fn scan_file(rel: &str, source: &str, lang_key: &str) -> Vec<Spot> {
    if is_test_path(rel)
        || is_vendored_path(rel)
        || crate::stats::is_build_output(rel, source.as_bytes())
    {
        return Vec::new();
    }
    let original = source;
    let Some((lang, source)) = highlight::read_as(lang_key, source) else {
        return Vec::new();
    };
    let source = &*source;
    if lang.is_document() {
        return Vec::new();
    }
    if lang == Lang::Lean {
        return lean_spots(rel, source);
    }
    let Some(tree) = highlight::parse(source, lang) else {
        return Vec::new();
    };
    let lines: Vec<&str> = source.lines().collect();
    let tests = outline::EntryPoints::new(&lines, lang_key, rel);
    let located = outline::located_in(&tree, source, lang);
    let mut spots = Vec::new();
    // The byte ranges of the functions measured: a note outside all of
    // them is the file's.
    let mut covered: Vec<(usize, usize)> = Vec::new();
    for item in &located {
        let symbol = &item.symbol;
        if !outline::is_callable(&symbol.kind) {
            continue;
        }
        if item.body.is_none() {
            // A Dafny lemma or function stated as an axiom has no body
            // to measure, and is the weakest spot there is: everything
            // that uses it rests on what nobody proved.
            let (start, end) = item.declaration;
            let stated = source.get(start..end).unwrap_or("");
            if lang == Lang::Dafny && stated.contains("{:axiom}") {
                covered.push(item.declaration);
                spots.push(Spot {
                    rel: rel.to_string(),
                    name: symbol.name.clone(),
                    kind: symbol.kind.clone(),
                    line: item.decl_line.max(1),
                    end_line: symbol.end_line,
                    score: Risk::Sorry.weight(),
                    reasons: vec![Reason::Risky(Risk::Sorry, 1)],
                });
            }
            continue;
        }
        if tests.is_test(symbol.line, &symbol.name) {
            covered.push(item.declaration);
            continue;
        }
        let (start, end) = item.declaration;
        let Some(node) = tree
            .root_node()
            .descendant_for_byte_range(start, end.saturating_sub(1).max(start))
        else {
            continue;
        };
        // What a test module's tests share (`#[cfg(test)] mod tests { fn
        // parsed(s: &str) -> Ast { parse(s).unwrap() } … }`) is test code
        // too, with no mark of its own: its `unwrap`s were listed.
        if lang.is_rust_like() && outline::rust_in_test_module(node, source) {
            covered.push(item.declaration);
            continue;
        }
        covered.push(item.declaration);
        let (first, last) = item.body.unwrap_or((symbol.line, symbol.end_line));
        let measured = measure(node, source, lang);
        let length = last.saturating_sub(item.decl_line.min(first)) + 1;
        let (score, reasons) = judge(length, &measured);
        if score > 0 {
            spots.push(Spot {
                rel: rel.to_string(),
                name: symbol.name.clone(),
                kind: symbol.kind.clone(),
                line: item.decl_line.min(first).max(1),
                end_line: last,
                score,
                reasons,
            });
        }
    }
    // Notes, and checks turned off, outside every function: the file's
    // own — and a component's template writing raw HTML.
    let ecma = matches!(lang, Lang::JavaScript | Lang::TypeScript | Lang::Tsx);
    let mut loose = Vec::new();
    let mut unchecked = 0;
    comments(tree.root_node(), &mut |node| {
        let at = node.start_byte();
        if covered.iter().any(|&(s, e)| s <= at && at < e) {
            return;
        }
        let text = &source[node.byte_range()];
        let n = markers(text);
        let off = if ecma { checks_off(text) } else { 0 };
        if n + off > 0 {
            loose.push((node.start_position().row + 1, n));
            unchecked += off;
        }
    });
    let raw = template_raw_html(original, lang_key);
    if !loose.is_empty() || raw > 0 {
        let line = loose.first().map_or(1, |&(l, _)| l);
        let count: usize = loose.iter().map(|(_, n)| n).sum();
        let mut risks = Vec::new();
        if raw > 0 {
            risks.push((Risk::RawHtml, raw));
        }
        if unchecked > 0 {
            risks.push((Risk::Unchecked, unchecked));
        }
        let (score, reasons) = judge(
            0,
            &Measured {
                markers: count,
                risks,
                ..Measured::default()
            },
        );
        spots.push(Spot {
            rel: rel.to_string(),
            name: String::new(),
            kind: String::new(),
            line,
            end_line: loose.last().map_or(line, |&(l, _)| l),
            score,
            reasons,
        });
    }
    spots
}

/// A Lean file's weak spots: each declaration with a proof left unfinished
/// (`sorry`, `admit`), a long one, or notes left in it; and the notes and
/// unfinished proofs outside every declaration, as one spot of the file.
/// Read from the text, as Lean's own outline is read (`crate::lean`): its
/// comments and strings set aside.
fn lean_spots(rel: &str, source: &str) -> Vec<Spot> {
    let code = lean_code(source);
    let unfinished = |range: std::ops::Range<usize>| {
        let text = &code.0[range];
        ["sorry", "admit"]
            .iter()
            .map(|w| lean_words(text, w))
            .sum::<usize>()
    };
    let notes = |range: std::ops::Range<usize>| -> usize {
        code.1
            .iter()
            .filter(|c| range.start <= c.start && c.start < range.end)
            .map(|c| markers(&source[c.clone()]))
            .sum()
    };
    let located = outline::extract_located(source, "lean");
    let mut spots = Vec::new();
    let mut covered: Vec<(usize, usize)> = Vec::new();
    for item in &located {
        let symbol = &item.symbol;
        if matches!(symbol.kind.as_str(), "module" | "field" | "constructor") {
            continue;
        }
        let (start, end) = item.declaration;
        let end = end.min(source.len());
        if start >= end || covered.iter().any(|&(s, e)| s <= start && end <= e) {
            continue;
        }
        covered.push((start, end));
        let measured = Measured {
            risks: match unfinished(start..end) {
                0 => Vec::new(),
                n => vec![(Risk::Sorry, n)],
            },
            markers: notes(start..end),
            ..Measured::default()
        };
        let length = symbol.end_line.saturating_sub(symbol.line) + 1;
        let (score, reasons) = judge(length, &measured);
        if score > 0 {
            spots.push(Spot {
                rel: rel.to_string(),
                name: symbol.name.clone(),
                kind: symbol.kind.clone(),
                line: symbol.line,
                end_line: symbol.end_line,
                score,
                reasons,
            });
        }
    }
    // Outside every declaration: the file's.
    let outside = |at: usize| !covered.iter().any(|&(s, e)| s <= at && at < e);
    let loose_notes: Vec<&std::ops::Range<usize>> = code
        .1
        .iter()
        .filter(|c| outside(c.start) && markers(&source[(*c).clone()]) > 0)
        .collect();
    let loose_sorries: Vec<usize> = ["sorry", "admit"]
        .iter()
        .flat_map(|w| lean_word_starts(&code.0, w))
        .filter(|&at| outside(at))
        .collect();
    if !loose_notes.is_empty() || !loose_sorries.is_empty() {
        let line_of = |at: usize| source[..at].matches('\n').count() + 1;
        let lines: Vec<usize> = loose_notes
            .iter()
            .map(|c| line_of(c.start))
            .chain(loose_sorries.iter().map(|&at| line_of(at)))
            .collect();
        let measured = Measured {
            risks: match loose_sorries.len() {
                0 => Vec::new(),
                n => vec![(Risk::Sorry, n)],
            },
            markers: loose_notes
                .iter()
                .map(|c| markers(&source[(*c).clone()]))
                .sum(),
            ..Measured::default()
        };
        let (score, reasons) = judge(0, &measured);
        spots.push(Spot {
            rel: rel.to_string(),
            name: String::new(),
            kind: String::new(),
            line: lines.iter().copied().min().unwrap_or(1),
            end_line: lines.iter().copied().max().unwrap_or(1),
            score,
            reasons,
        });
    }
    spots
}

/// Lean `source` with its comments and string literals blanked (newlines
/// kept, so every position is its own), and the comments' byte ranges.
fn lean_code(source: &str) -> (String, Vec<std::ops::Range<usize>>) {
    let b = source.as_bytes();
    let mut code = b.to_vec();
    let mut comments = Vec::new();
    let mut i = 0;
    let blank = |code: &mut [u8], range: std::ops::Range<usize>| {
        for c in &mut code[range] {
            if *c != b'\n' {
                *c = b' ';
            }
        }
    };
    while i < b.len() {
        if b[i..].starts_with(b"--") {
            let end = b[i..]
                .iter()
                .position(|&c| c == b'\n')
                .map_or(b.len(), |n| i + n);
            comments.push(i..end);
            blank(&mut code, i..end);
            i = end;
        } else if b[i..].starts_with(b"/-") {
            let mut depth = 0usize;
            let mut j = i;
            while j < b.len() {
                if b[j..].starts_with(b"/-") {
                    depth += 1;
                    j += 2;
                } else if b[j..].starts_with(b"-/") {
                    depth -= 1;
                    j += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    j += 1;
                }
            }
            comments.push(i..j.min(b.len()));
            blank(&mut code, i..j.min(b.len()));
            i = j;
        } else if b[i] == b'\''
            && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_'))
            && let Some(close) = b[i + 1..(i + 7).min(b.len())]
                .iter()
                .skip(1)
                .position(|&c| c == b'\'')
        {
            // A character literal (`'"'`, `'\n'`): no string's start.
            i += close + 3;
        } else if b[i] == b'"' {
            let mut j = i + 1;
            while j < b.len() && b[j] != b'"' {
                j += if b[j] == b'\\' { 2 } else { 1 };
            }
            let end = (j + 1).min(b.len());
            blank(&mut code, i..end);
            i = end;
        } else {
            i += 1;
        }
    }
    (String::from_utf8_lossy(&code).into_owned(), comments)
}

/// Where `word` stands in Lean `code` as a word of its own: not part of a
/// longer name (`sorryAx`, `my_sorry`, `Foo.sorry`).
fn lean_word_starts(code: &str, word: &str) -> Vec<usize> {
    let part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '\'' | '.' | '!' | '?');
    code.match_indices(word)
        .filter(|&(at, _)| {
            !code[..at].chars().next_back().is_some_and(part)
                && !code[at + word.len()..].chars().next().is_some_and(part)
        })
        .map(|(at, _)| at)
        .collect()
}

fn lean_words(code: &str, word: &str) -> usize {
    lean_word_starts(code, word).len()
}

/// What a function's syntax says of it.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Measured {
    depth: usize,
    branches: usize,
    risks: Vec<(Risk, usize)>,
    swallowed: usize,
    markers: usize,
}

/// A function's score and its reasons, from its length in lines and what
/// was measured in it.
fn judge(length: usize, m: &Measured) -> (u32, Vec<Reason>) {
    let mut score = 0u32;
    let mut reasons = Vec::new();
    if length > LONG_LINES {
        score += 2 + ((length - LONG_LINES) / 15) as u32;
        reasons.push(Reason::Long(length));
    }
    if m.depth >= DEEP_NESTING {
        score += 3 * (m.depth + 1 - DEEP_NESTING) as u32;
        reasons.push(Reason::Deep(m.depth));
    }
    if m.branches > MANY_BRANCHES {
        score += 1 + ((m.branches - MANY_BRANCHES) / 3) as u32;
        reasons.push(Reason::Branchy(m.branches));
    }
    for &(risk, count) in &m.risks {
        score += risk.weight() * count.min(COUNT_CAP) as u32;
        reasons.push(Reason::Risky(risk, count));
    }
    if m.swallowed > 0 {
        score += 4 * m.swallowed.min(COUNT_CAP) as u32;
        reasons.push(Reason::Swallowed(m.swallowed));
    }
    if m.markers > 0 {
        score += 3 * m.markers.min(COUNT_CAP) as u32;
        reasons.push(Reason::Marked(m.markers));
    }
    (score, reasons)
}

/// Measure the function at `node`: how deep its control flow nests, how
/// many ways through it there are, its risky calls (in code, not comments
/// or strings), the errors it swallows and the notes left in it.
fn measure(node: Node, source: &str, lang: Lang) -> Measured {
    let mut m = Measured::default();
    walk(node, 0, &mut m, source);
    // The function's text with comments and strings blanked, so that a
    // pattern in either is not counted.
    let range = node.byte_range();
    let mut code: Vec<u8> = source.as_bytes()[range.clone()].to_vec();
    blank(node, range.start, &mut code);
    let code = String::from_utf8_lossy(&code);
    let mut counts: Vec<(Risk, usize)> = Vec::new();
    let ecma = matches!(lang, Lang::JavaScript | Lang::TypeScript | Lang::Tsx);
    // `exec(` is a shell's only in a file that has Node's `child_process`
    // (a `RegExp`'s `.exec(` is no call of it either way).
    let shell_here = source.contains("child_process");
    for &(pattern, risk) in risks(lang) {
        if ecma && risk == Risk::Shell && !shell_here {
            continue;
        }
        let mut n = occurrences(&code, pattern);
        // Dafny's `assume {:axiom} P;` is one assumption, not two.
        if lang == Lang::Dafny && pattern == "{:axiom}" {
            n -= occurrences(&code, "assume {:axiom}");
        }
        if n == 0 {
            continue;
        }
        match counts.iter_mut().find(|(r, _)| *r == risk) {
            Some((_, c)) => *c += n,
            None => counts.push((risk, n)),
        }
    }
    let mut unchecked = 0;
    comments(node, &mut |c| {
        m.markers += markers(&source[c.byte_range()]);
        if ecma {
            unchecked += checks_off(&source[c.byte_range()]);
        }
    });
    if unchecked > 0 {
        match counts.iter_mut().find(|(r, _)| *r == Risk::Unchecked) {
            Some((_, c)) => *c += unchecked,
            None => counts.push((Risk::Unchecked, unchecked)),
        }
    }
    // Lua's `load(code)`: text run as code, where it is no literal; its
    // `and` and `or`, more ways through.
    if lang == Lang::Lua {
        m.branches += crate::lua::short_circuits(node);
        let n = crate::lua::computed_loads(&code);
        if n > 0 {
            counts.push((Risk::Eval, n));
        }
    }
    // Blood's `if`s, loops and `match`es, its `catch`'s arms and its `&&`
    // and `||`: under names of its grammar's own, some of them another
    // grammar's for other things ([`crate::blood::decisions`]).
    if lang == Lang::Blood {
        let (branches, depth) = crate::blood::decisions(node);
        m.branches += branches;
        m.depth = m.depth.max(depth);
    }
    m.risks = counts;
    m
}

/// How many checks a comment turns off: `@ts-ignore`, `@ts-nocheck`,
/// `eslint-disable` (and its `-line`/`-next-line` forms). `@ts-expect-error`
/// is not counted: it fails the build the day there is no error to expect.
fn checks_off(comment: &str) -> usize {
    ["@ts-ignore", "@ts-nocheck", "eslint-disable"]
        .iter()
        .map(|w| comment.matches(w).count())
        .sum()
}

/// How many times a component's template writes raw HTML: Vue's `v-html`,
/// Svelte's `{@html …}`, Astro's `set:html`.
fn template_raw_html(source: &str, lang_key: &str) -> usize {
    let directives: &[&str] = match lang_key {
        "vue" => &["v-html="],
        "svelte" => &["{@html "],
        "astro" => &["set:html="],
        _ => &[],
    };
    directives.iter().map(|d| source.matches(d).count()).sum()
}

/// Count `node`'s decisions and track the deepest nesting of its control
/// structures, `depth` deep already.
fn walk(node: Node, depth: usize, m: &mut Measured, source: &str) {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        let kind = child.kind();
        let mut inner = depth;
        if let Some(nests) = decision(kind) {
            m.branches += 1;
            // `else if` goes on the same level as its `if`.
            let chained = is_if(kind)
                && child
                    .parent()
                    .is_some_and(|p| p.kind().contains("else") || is_if(p.kind()));
            if nests && !chained {
                inner = depth + 1;
                m.depth = m.depth.max(inner);
            }
        } else if short_circuit(child, source) {
            m.branches += 1;
        }
        if is_catch(kind) && swallows(child) {
            m.swallowed += 1;
        }
        // A Swift `do`'s `catch`: one more way through, and an empty one
        // drops what it caught. (Kotlin's `catch_block` is a `try`'s.)
        if kind == "catch_block" && node.kind() == "do_statement" {
            m.branches += 1;
            let mut cursor = child.walk();
            if !child
                .named_children(&mut cursor)
                .any(|c| c.kind() == "statements")
            {
                m.swallowed += 1;
            }
        }
        if kind == "call_expression" && swallowing_catch(child, source) {
            m.swallowed += 1;
        }
        // A function inside is measured as its own, not as part of this
        // one's nesting: its body still counts toward this one's branches.
        walk(child, inner, m, source);
    }
}

/// Whether a node of `kind` is a decision: `Some(true)` for a structure
/// whose body nests (an `if`, a loop, a `match`), `Some(false)` for one
/// more way through that does not (an arm, a `catch`, a ternary).
fn decision(kind: &str) -> Option<bool> {
    const NESTS: &[&str] = &[
        "if_statement",
        "if_expression",
        "if_let_expression",
        "for_statement",
        "for_expression",
        "for_in_statement",
        "for_of_statement",
        "enhanced_for_statement",
        "foreach_statement",
        "while_statement",
        "while_expression",
        "while_let_expression",
        "do_statement",
        "do_while_statement",
        "loop_expression",
        // Swift's.
        "guard_statement",
        "repeat_while_statement",
        "match_expression",
        "match_statement",
        "switch_statement",
        "switch_expression",
        "expression_switch_statement",
        "type_switch_statement",
        "select_statement",
        "try_statement",
        "try_with_resources_statement",
        "if",
        "unless",
        "while",
        "until",
        "for",
        "case",
        // Lua's `repeat … until`.
        "repeat_statement",
    ];
    const BRANCHES: &[&str] = &[
        "match_arm",
        "case_clause",
        "switch_case",
        "switch_section",
        "switch_block_statement_group",
        "expression_case",
        "type_case",
        "communication_case",
        "catch_clause",
        "except_clause",
        "elif_clause",
        "case_stmt_clause",
        "case_expr_clause",
        "conditional_expression",
        "ternary_expression",
        "when",
        "rescue",
        // Lua's `elseif`, beside its `if`.
        "elseif_statement",
        // A Swift `switch`'s `case`.
        "switch_entry",
    ];
    if NESTS.contains(&kind) {
        Some(true)
    } else if BRANCHES.contains(&kind) {
        Some(false)
    } else {
        None
    }
}

fn is_if(kind: &str) -> bool {
    matches!(
        kind,
        "if_statement" | "if_expression" | "if_let_expression" | "if" | "unless"
    )
}

fn is_catch(kind: &str) -> bool {
    matches!(kind, "catch_clause" | "except_clause" | "rescue")
}

/// Whether `node` is `&&` / `||` (`and` / `or` in Python): one more way
/// through.
fn short_circuit(node: Node, source: &str) -> bool {
    match node.kind() {
        "boolean_operator" => true,
        "binary_expression" => node
            .child_by_field_name("operator")
            .and_then(|op| source.get(op.byte_range()))
            .is_some_and(|op| op == "&&" || op == "||"),
        _ => false,
    }
}

/// Whether a `catch` / `except` / `rescue` drops what it caught: its body
/// holds nothing but `pass` and comments.
fn swallows(clause: Node) -> bool {
    let body = clause.child_by_field_name("body").or_else(|| {
        let mut cursor = clause.walk();
        clause
            .named_children(&mut cursor)
            .filter(|c| matches!(c.kind(), "block" | "statement_block" | "body_statement"))
            .last()
    });
    let Some(body) = body else {
        // Ruby's `rescue` with no statements has no body node at all.
        return clause.kind() == "rescue" && clause.named_child_count() <= 2;
    };
    let mut cursor = body.walk();
    body.named_children(&mut cursor)
        .all(|s| s.kind().contains("comment") || s.kind() == "pass_statement")
}

/// Whether a call is a promise's `.catch(…)` that drops what it caught:
/// `.catch(() => {})`, `.catch(() => null)`, `.catch(noop)`.
fn swallowing_catch(call: Node, source: &str) -> bool {
    let is_catch = call
        .child_by_field_name("function")
        .filter(|f| f.kind() == "member_expression")
        .and_then(|f| f.child_by_field_name("property"))
        .and_then(|p| source.get(p.byte_range()))
        == Some("catch");
    if !is_catch {
        return false;
    }
    let Some(handler) = call
        .child_by_field_name("arguments")
        .and_then(|a| a.named_child(0))
    else {
        return false;
    };
    match handler.kind() {
        "identifier" => matches!(source.get(handler.byte_range()), Some("noop" | "_noop")),
        "arrow_function" | "function_expression" | "function" => {
            let Some(body) = handler.child_by_field_name("body") else {
                return false;
            };
            match body.kind() {
                "statement_block" => {
                    let mut cursor = body.walk();
                    body.named_children(&mut cursor)
                        .all(|s| s.kind().contains("comment"))
                }
                "null" | "undefined" => true,
                _ => false,
            }
        }
        _ => false,
    }
}

/// Call `each` on every comment node under `node`.
fn comments(node: Node, each: &mut impl FnMut(Node)) {
    if node.kind().contains("comment") {
        each(node);
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        comments(child, each);
    }
}

/// Blank out, in `code` (the source from byte `base`), every comment and
/// string under `node`.
fn blank(node: Node, base: usize, code: &mut [u8]) {
    let kind = node.kind();
    if kind.contains("comment") || kind.contains("string") || kind == "char_literal" {
        for b in &mut code[node.start_byte() - base..node.end_byte() - base] {
            if *b != b'\n' {
                *b = b' ';
            }
        }
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        blank(child, base, code);
    }
}

/// Times `pattern` occurs in `code` as a whole token: one starting with an
/// identifier character must not follow one.
fn occurrences(code: &str, pattern: &str) -> usize {
    let word_start = pattern
        .chars()
        .next()
        .is_some_and(|c| c.is_alphanumeric() || c == '_');
    code.match_indices(pattern)
        .filter(|&(at, _)| {
            !word_start
                || !code[..at]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.')
        })
        .count()
}

/// How many `TODO`, `FIXME`, `HACK`, `XXX` or `BUG` notes a comment holds.
fn markers(comment: &str) -> usize {
    const WORDS: [&str; 5] = ["TODO", "FIXME", "HACK", "XXX", "BUG"];
    let word = |c: char| c.is_alphanumeric() || c == '_';
    WORDS
        .iter()
        .map(|w| {
            comment
                .match_indices(w)
                .filter(|&(at, _)| {
                    !comment[..at].chars().next_back().is_some_and(word)
                        && !comment[at + w.len()..].chars().next().is_some_and(word)
                })
                .count()
        })
        .sum()
}

/// The spots of many files, ranked: each file's churn (`churn(rel)`, the
/// commits that changed it) weighed in — a tangled function in a file that
/// changes often is where bugs collect — and the `limit` that score
/// highest kept, highest first (ties by path, then line).
pub fn rank(mut spots: Vec<Spot>, churn: impl Fn(&str) -> Option<u32>, limit: usize) -> Vec<Spot> {
    for spot in &mut spots {
        if let Some(commits) = churn(&spot.rel).filter(|&c| c >= 3) {
            spot.score += spot.score * commits.min(30) / 15;
            spot.reasons.push(Reason::Churn(commits));
        }
    }
    spots.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.rel.cmp(&b.rel))
            .then_with(|| a.line.cmp(&b.line))
    });
    spots.truncate(limit);
    spots
}

#[cfg(test)]
mod lean_tests {
    use super::*;

    /// A Lean declaration with a proof left unfinished, or a note, is a
    /// weak spot: `sorry` and `admit` as words of their own, not in a
    /// comment or a string, nor a longer name's part.
    #[test]
    fn lean_unfinished_proofs_and_notes_are_weak_spots() {
        let src = "/-- Doc saying sorry. -/\ntheorem gap : 1 = 1 := by\n  sorry\n\n\
                   theorem done : 2 = 2 := rfl\n\n\
                   -- TODO: prove it properly\ntheorem later (h : True) : True := by admit\n\n\
                   def name := \"sorry\"\ndef sorryAx' := 1\ndef q := '\"'\n\n\
                   example : True := sorry\n";
        let spots = scan_file("Proofs.lean", src, "lean");
        let found: Vec<(&str, &Vec<Reason>)> = spots
            .iter()
            .map(|s| (s.name.as_str(), &s.reasons))
            .collect();
        assert_eq!(
            found,
            [
                ("gap", &vec![Reason::Risky(Risk::Sorry, 1)]),
                ("later", &vec![Reason::Risky(Risk::Sorry, 1)]),
                ("example", &vec![Reason::Risky(Risk::Sorry, 1)]),
                ("", &vec![Reason::Marked(1)]),
            ],
            "{spots:#?}"
        );
        assert_eq!(spots[0].line, 2);
        assert_eq!(spots[3].line, 7);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reasons(spots: &[Spot], name: &str) -> Vec<Reason> {
        spots
            .iter()
            .find(|s| s.name == name)
            .map(|s| s.reasons.clone())
            .unwrap_or_default()
    }

    /// Dafny's weak spots are what the verifier takes on trust: an
    /// `assume` (one, with its `{:axiom}`), a lemma stated as an axiom
    /// with no body, a method left unverified — and not the word in a
    /// comment, nor a proved lemma, nor a test's `expect`.
    #[test]
    fn dafny_spots_are_what_the_verifier_takes_on_trust() {
        let src = "lemma {:axiom} Trusted(x: int)\n  ensures x * x >= 0\n\nlemma Proved(x: int)\n  ensures x + 0 == x\n{\n  // assume nothing here\n}\n\nmethod {:verify false} Skipped() returns (r: int)\n  ensures r > 0\n{\n  r := 0;\n}\n\nmethod Pay(due: int) returns (r: int)\n{\n  assume {:axiom} due >= 0;\n  assume due < 9;\n  match due {\n    case 0 => r := 1;\n    case _ => r := due;\n  }\n}\n\nmethod {:test} Checks() {\n  expect 1 + 1 == 2;\n}\n";
        let spots = scan_file("src/pay.dfy", src, "dafny");
        assert_eq!(
            reasons(&spots, "Trusted"),
            [Reason::Risky(Risk::Sorry, 1)],
            "{spots:?}"
        );
        assert_eq!(reasons(&spots, "Proved"), []);
        assert_eq!(reasons(&spots, "Skipped"), [Reason::Risky(Risk::Sorry, 1)]);
        assert_eq!(reasons(&spots, "Pay"), [Reason::Risky(Risk::Sorry, 2)]);
        assert_eq!(
            reasons(&spots, "Checks"),
            [],
            "a test's checks are its work"
        );
    }

    #[test]
    fn rust_panics_unsafe_and_nesting_are_found_in_code_only() {
        let src = r#"
fn load(path: &str) -> Config {
    // TODO: report a missing file instead of panicking
    let text = std::fs::read_to_string(path).unwrap();
    let s = "this .unwrap() is in a string";
    if a {
        for x in xs {
            while b {
                match c {
                    1 => if d { e(); } else if f { g(); },
                    _ => {}
                }
            }
        }
    }
    unsafe { std::mem::transmute(text) }
}

fn fine(a: u32) -> u32 {
    a + 1
}

#[test]
fn a_test() {
    let v: Option<u8> = None;
    v.unwrap();
}
"#;
        let spots = scan_file("src/config.rs", src, "rust");
        let load = reasons(&spots, "load");
        assert!(load.contains(&Reason::Risky(Risk::Unwrap, 1)), "{load:?}");
        assert!(load.contains(&Reason::Risky(Risk::Unsafe, 1)), "{load:?}");
        assert!(load.contains(&Reason::Marked(1)), "{load:?}");
        // if > for > while > match > if: five deep, the else-if on its
        // if's level.
        assert!(load.contains(&Reason::Deep(5)), "{load:?}");
        assert!(reasons(&spots, "fine").is_empty(), "nothing to say of it");
        assert!(
            spots.iter().all(|s| s.name != "a_test"),
            "a test unwraps by design"
        );
        assert!(scan_file("tests/config.rs", src, "rust").is_empty());
    }

    /// Lua's own risks: text loaded and run as code (not a literal's),
    /// a shell command, the `debug` library's hooks and upvalues; its
    /// `elseif`s, `repeat`s, `and`s and `or`s more ways through. A
    /// `require`, a `rawset` and a literal `load` are none.
    #[test]
    fn lua_loads_shells_and_debug_hooks() {
        let mut src = String::from(
            "local M = {}\nfunction M.run(code, cmd)\n  local f = load(code)\n  local g = load(\"return 1\")\n  os.execute(cmd)\n  local p = io.popen(\"ls\")\n  debug.sethook(print, \"l\")\n  rawset(M, \"x\", 1)\n  -- TODO: check cmd\n",
        );
        for i in 0..6 {
            src.push_str(&format!(
                "  if code == {i} and cmd then return {i}\n  elseif cmd == {i} or code then return 0 end\n"
            ));
        }
        src.push_str("  repeat code = code - 1 until code < 0\n  return f, g, p\nend\nfunction M.fine() return require(\"x\") end\nreturn M\n");
        let spots = scan_file("src/run.lua", &src, "lua");
        let run = reasons(&spots, "run");
        assert!(run.contains(&Reason::Risky(Risk::Eval, 1)), "{run:?}");
        assert!(run.contains(&Reason::Risky(Risk::Shell, 2)), "{run:?}");
        assert!(run.contains(&Reason::Risky(Risk::Unsafe, 1)), "{run:?}");
        assert!(run.contains(&Reason::Marked(1)), "{run:?}");
        // 6 ifs, 6 elseifs, 12 `and`s and `or`s, the repeat.
        assert!(run.contains(&Reason::Branchy(25)), "{run:?}");
        assert!(reasons(&spots, "fine").is_empty());
        assert!(scan_file("spec/run_spec.lua", &src, "lua").is_empty());
    }

    #[test]
    fn python_swallowed_errors_eval_and_branches() {
        let mut src =
            String::from("def risky(x):\n    try:\n        eval(x)\n    except:\n        pass\n");
        for i in 0..14 {
            src.push_str(&format!("    if x == {i} and x:\n        return {i}\n"));
        }
        src.push_str("    return None\n\ndef myeval(x):\n    return x\n");
        let spots = scan_file("app/run.py", &src, "python");
        let risky = reasons(&spots, "risky");
        assert!(risky.contains(&Reason::Swallowed(1)), "{risky:?}");
        assert!(risky.contains(&Reason::Risky(Risk::Eval, 1)), "{risky:?}");
        assert!(
            risky.contains(&Reason::Risky(Risk::CatchAll, 1)),
            "{risky:?}"
        );
        // 14 ifs, 14 `and`s, the try and its except.
        assert!(risky.contains(&Reason::Branchy(30)), "{risky:?}");
        assert!(reasons(&spots, "myeval").is_empty(), "a name is no call");
    }

    /// Each language's own risks, in its code — never in a string: a
    /// Kotlin `!!`, Scala's `???`, C#'s `!.`, `Process.Start` and
    /// `BinaryFormatter`, Dart's `!.`, Haskell's `fromJust` and
    /// `unsafePerformIO`, Zig's `.?` and `catch unreachable`, Erlang's
    /// `os:cmd` and `list_to_atom`, Elixir's `Code.eval_string` and
    /// `String.to_atom`, Go's `unsafe.Pointer`, Java's
    /// `ObjectInputStream`, Ruby's backtick-free shells.
    #[test]
    fn each_languages_own_risks() {
        let cases: &[(&str, &str, &str, &str, &[Risk])] = &[
            (
                "kotlin",
                "src/main/kotlin/Cart.kt",
                "fun total(c: Cart?): Int {\n    val s = \"!!\"\n    TODO()\n    return c!!.sum\n}\n",
                "total",
                &[Risk::Unwrap, Risk::Panic],
            ),
            (
                "scala",
                "src/main/scala/Cart.scala",
                "object Cart {\n  def total(c: Option[Int]): Int = {\n    val x = c.get\n    ???\n  }\n}\n",
                "total",
                &[Risk::Panic],
            ),
            (
                "csharp",
                "src/Cart.cs",
                "class Cart {\n  void Run(string x) {\n    var p = Process.Start(x);\n    var n = p!.Id;\n    var f = new BinaryFormatter();\n  }\n}\n",
                "Run",
                &[Risk::Shell, Risk::Unwrap, Risk::Deserialize],
            ),
            (
                "dart",
                "lib/cart.dart",
                "int total(Cart? c) {\n  Process.run('ls', []);\n  return c!.sum;\n}\n",
                "total",
                &[Risk::Shell, Risk::Unwrap],
            ),
            (
                "haskell",
                "src/Cart.hs",
                "total :: Maybe Int -> Int\ntotal m = fromJust m + unsafePerformIO (pure 1)\n",
                "total",
                &[Risk::Unwrap, Risk::Unsafe],
            ),
            (
                "zig",
                "src/cart.zig",
                "fn total(c: ?u32) u32 {\n    const x = parse() catch unreachable;\n    return c.? + x;\n}\n",
                "total",
                &[Risk::Panic, Risk::Unwrap],
            ),
            (
                "erlang",
                "src/cart.erl",
                "-module(cart).\nrun(X) ->\n    os:cmd(X),\n    list_to_atom(X).\n",
                "run",
                &[Risk::Shell, Risk::Deserialize],
            ),
            (
                "elixir",
                "lib/cart.ex",
                "defmodule Cart do\n  def run(x) do\n    Code.eval_string(x)\n    String.to_atom(x)\n  end\nend\n",
                "run",
                &[Risk::Eval, Risk::Deserialize],
            ),
            (
                "dafny",
                "src/cart.dfy",
                "method Pay(due: int) returns (r: int)\n{\n  assume {:axiom} due >= 0;\n  expect due < 100, \"too much\";\n  r := due;\n}\n",
                "Pay",
                &[Risk::Sorry, Risk::Panic],
            ),
            (
                "go",
                "cart/cart.go",
                "package cart\n\nfunc Raw(p *int) {\n\t_ = unsafe.Pointer(p)\n}\n",
                "Raw",
                &[Risk::Unsafe],
            ),
            (
                "swift",
                "Sources/Shop/Cart.swift",
                "func load(_ p: String?) -> Int {\n    let s = \"x!.\"\n    let d = try! read(p!)\n    do { try go() } catch {}\n    return unsafeBitCast(d, to: Int.self)\n}\n",
                "load",
                &[Risk::Unwrap, Risk::Unsafe],
            ),
            (
                "blood",
                "src/cart.blood",
                "namespace shop\n\n@overflow(wrap)\npub fn raw(p: u64) -> u64 {\n    provide { std.Unsafe } { p + 1 }\n}\n",
                "raw",
                &[Risk::Unsafe, Risk::Unchecked],
            ),
            (
                "java",
                "src/main/java/Cart.java",
                "class Cart {\n  Object load(InputStream in) throws Exception {\n    return new ObjectInputStream(in).readObject();\n  }\n}\n",
                "load",
                &[Risk::Deserialize],
            ),
        ];
        for (lang, rel, src, name, risks) in cases {
            let spots = scan_file(rel, src, lang);
            let found = reasons(&spots, name);
            for risk in *risks {
                assert!(
                    found
                        .iter()
                        .any(|r| matches!(r, Reason::Risky(k, _) if k == risk)),
                    "{lang} {name}: {risk:?} in {found:?}"
                );
            }
        }
        // Kotlin's `!!` in a string is no `!!`.
        let spots = scan_file("a.kt", "fun s() = \"wow!!\"\n", "kotlin");
        assert!(reasons(&spots, "s").is_empty(), "{spots:?}");
        // A Swift `catch {}` drops what it caught; `!=` unwraps nothing.
        let spots = scan_file(
            "Sources/A/a.swift",
            "func f(a: Int) {\n    if a != 1 { print(a) }\n    do { try g() } catch {}\n}\n",
            "swift",
        );
        assert_eq!(reasons(&spots, "f"), [Reason::Swallowed(1)], "{spots:?}");
    }

    #[test]
    fn a_long_function_and_a_files_loose_notes() {
        let mut src = String::from("// FIXME: this module leaks\nfunction big() {\n");
        for i in 0..70 {
            src.push_str(&format!("  console.log({i});\n"));
        }
        src.push_str("}\n");
        let spots = scan_file("web/big.js", &src, "javascript");
        assert!(
            reasons(&spots, "big").contains(&Reason::Long(72)),
            "{spots:?}"
        );
        let file = spots
            .iter()
            .find(|s| s.name.is_empty())
            .expect("the file's note");
        assert_eq!(file.line, 1);
        assert_eq!(file.reasons, [Reason::Marked(1)]);
        // TODOLIST is no TODO.
        assert_eq!(markers("// TODOLIST, XXXL, BUGS"), 0);
        assert_eq!(markers("// TODO(ann): x; FIXME"), 2);
    }

    #[test]
    fn churn_raises_a_spot_and_the_list_is_cut_to_the_highest() {
        let spot = |rel: &str, score| Spot {
            rel: rel.into(),
            name: "f".into(),
            kind: "function".into(),
            line: 1,
            end_line: 2,
            score,
            reasons: Vec::new(),
        };
        let ranked = rank(
            vec![spot("a.rs", 10), spot("b.rs", 8), spot("c.rs", 1)],
            |rel| (rel == "b.rs").then_some(30),
            2,
        );
        assert_eq!(ranked.len(), 2);
        assert_eq!(ranked[0].rel, "b.rs", "8 doubled by its churn");
        assert_eq!(ranked[0].score, 24);
        assert_eq!(ranked[0].reasons, [Reason::Churn(30)]);
        assert_eq!(ranked[1].rel, "a.rs");
        // A file changed twice is not churn.
        let calm = rank(vec![spot("a.rs", 10)], |_| Some(2), 5);
        assert!(calm[0].reasons.is_empty());
    }

    /// What a Rust test module's tests share is test code, as they are: a
    /// helper there that unwraps is no weak spot. The same function outside
    /// the module is one.
    #[test]
    fn a_test_modules_helpers_have_no_weak_spots() {
        let risky = "    let a = read(s).unwrap();\n    let b = read(s).unwrap();\n    \
                     let c = read(s).unwrap();\n    let d = read(s).unwrap();\n    \
                     if a > b { panic!(\"no\") }\n    unsafe { go(c, d) }\n";
        let source = format!(
            "pub fn shipped(s: &str) -> u32 {{\n{risky}}}\n\n\
             #[cfg(test)]\nmod tests {{\n    use super::*;\n\n    \
             fn parsed(s: &str) -> u32 {{\n{risky}    }}\n\n    \
             mod deeper {{\n        fn again(s: &str) -> u32 {{\n{risky}        }}\n    }}\n\n    \
             #[test]\n    fn reads() {{\n        parsed(\"1\");\n    }}\n}}\n"
        );
        let spots = scan_file("src/read.rs", &source, "rust");
        let names: Vec<&str> = spots.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["shipped"], "{spots:?}");
    }

    #[test]
    fn test_paths_are_known() {
        for rel in [
            "tests/a.rs",
            "src/foo_test.go",
            "pkg/test_util.py",
            "web/app.test.ts",
            "web/__tests__/x.js",
            "src/app/tests.rs",
            "src/Button.stories.tsx",
            "cypress/e2e/login.cy.ts",
            "src/__mocks__/api.ts",
            "Shop.Tests/CartTests.cs",
            "test/cart_SUITE.erl",
        ] {
            assert!(is_test_path(rel), "{rel}");
        }
        for rel in ["src/testing_tools.rs", "src/attest.rs", "contest/main.go"] {
            assert!(!is_test_path(rel), "{rel}");
        }
    }

    /// Code brought in from elsewhere, and a tool's output, have no weak
    /// spots: a vendored crate, a minified bundle, a generated file. A
    /// file only named for a vendor is the project's own.
    #[test]
    fn vendored_and_generated_code_has_no_weak_spots() {
        for rel in [
            "vendor/iced_winit/src/lib.rs",
            "backend/vendor/github.com/x/y.go",
            "third_party/zlib/inflate.c",
            "ios/Pods/Alamofire/Source/Session.swift",
        ] {
            assert!(is_vendored_path(rel), "{rel}");
        }
        for rel in [
            "vendor.rs",
            "src/vendor.rs",
            "src/vendors/mod.rs",
            "vendoring/a.go",
        ] {
            assert!(!is_vendored_path(rel), "{rel}");
        }
        let tangled =
            "fn f(a: Option<u8>) -> u8 {\n    a.unwrap();\n    a.unwrap();\n    a.unwrap()\n}\n";
        assert!(!scan_file("src/lib.rs", tangled, "rust").is_empty());
        assert!(scan_file("vendor/dep/src/lib.rs", tangled, "rust").is_empty());
        let generated = format!("// @generated by a tool. Do not edit.\n{tangled}");
        assert!(scan_file("src/bindings.rs", &generated, "rust").is_empty());
        let line = "function f(a){if(a){return eval(a)}return eval(a+1)};";
        let bundle = line.repeat(1200);
        assert!(scan_file("static/app.js", &bundle, "javascript").is_empty());
    }

    /// A JavaScript or TypeScript function's risks: raw HTML written,
    /// `child_process` run, a promise's error dropped, checks turned off —
    /// in code only, and the shell's `exec` only where `child_process` is.
    #[test]
    fn javascript_raw_html_shell_dropped_errors_and_checks_off() {
        let src = "import { exec } from 'node:child_process';\n\
export function render(el, html) {\n\
  el.innerHTML += html;\n\
  el.insertAdjacentHTML('beforeend', html);\n\
  exec(`rm -rf ${html}`);\n\
  fetch('/x').catch(() => {});\n\
  const data = JSON.parse(html) as any;\n\
  // @ts-ignore\n\
  data.nope();\n\
  const s = 'el.innerHTML = x; exec(y)';\n\
}\n\
export function matches(re, s) {\n\
  return re.exec(s);\n\
}\n";
        let spots = scan_file("src/render.ts", src, "typescript");
        let got = reasons(&spots, "render");
        for want in [
            Reason::Risky(Risk::RawHtml, 2),
            Reason::Risky(Risk::Shell, 1),
            Reason::Risky(Risk::Unchecked, 2),
            Reason::Swallowed(1),
        ] {
            assert!(got.contains(&want), "{want:?} in {got:?}");
        }
        assert!(reasons(&spots, "matches").is_empty(), "a RegExp's exec");
        // Without `child_process`, `exec(` is someone's own function.
        let plain = "export function run(q) {\n  return exec(q);\n}\n";
        assert!(reasons(&scan_file("src/db.ts", plain, "typescript"), "run").is_empty());
    }

    /// A file-wide `@ts-nocheck` and a component template's raw HTML are
    /// the file's own spot.
    #[test]
    fn a_files_checks_off_and_a_templates_raw_html() {
        let ts = "// @ts-nocheck\n/* eslint-disable */\nexport const x = 1;\n";
        let spots = scan_file("src/legacy.ts", ts, "typescript");
        assert_eq!(reasons(&spots, ""), [Reason::Risky(Risk::Unchecked, 2)]);
        let vue = "<template>\n  <div v-html=\"post.body\" />\n</template>\n<script setup lang=\"ts\">\nconst post = { body: '' }\n</script>\n";
        let spots = scan_file("src/Post.vue", vue, "vue");
        assert_eq!(reasons(&spots, ""), [Reason::Risky(Risk::RawHtml, 1)]);
        let svelte = "<script>\n  export let html = '';\n</script>\n{@html html}\n";
        let spots = scan_file("src/Raw.svelte", svelte, "svelte");
        assert_eq!(reasons(&spots, ""), [Reason::Risky(Risk::RawHtml, 1)]);
    }
}
