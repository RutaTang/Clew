//! Code statistics — lines of code by language, counted with the `tokei`
//! library's per-language parsers (embedded, so no external binary is
//! required).
//!
//! Lives in clew-core so the computation runs where the files live: the
//! client calls [`compute`] directly for a local project, and clew-server
//! answers the `Stats` request with it for a remote one (the report types are
//! clew-protocol's, re-exported here).
//!
//! The files counted are the SCANNER's ([`crate::fs_scan`]): the same
//! `.gitignore` handling, the same pruned noise directories, the same
//! symlink refusal as the tree the reader sees. Tokei's own directory walker
//! is not used — it kept a separate (and drifted) exclusion list, followed no
//! confinement rules, and read every file whole, so one multi-gigabyte `.sql`
//! dump in a remote tree was read into memory on every Stats request. Each
//! file here is read through the scanner's confined, size-capped read, and
//! the ones that are too large or unreadable are counted in
//! [`StatsReport::skipped`] rather than silently left out.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use tokei::LanguageType;

use crate::fs_scan::FileEntry;

/// How many of the largest files to surface.
const TOP_FILES: usize = 12;

/// Largest file counted. Far above any hand-written source file; what lies
/// beyond it is generated data (dumps, bundles, fixtures) whose line count
/// says nothing about the code base.
pub const MAX_STATS_FILE_BYTES: u64 = 8 * 1024 * 1024;

// The report types are protocol wire types (clew-server answers `Stats` with
// one), defined in clew-protocol so the build fingerprint covers their shape;
// the counting that fills them in stays here.
pub use clew_protocol::{FileStat, LangStat, StatsReport, Totals};

/// Scan `root` and count lines by language. Blocking (I/O + CPU-bound); run
/// via `spawn_blocking`.
pub fn compute(root: &Path) -> StatsReport {
    let scan = crate::fs_scan::scan(root.to_path_buf());
    compute_files(root, &scan.files)
}

/// Count lines by language over an existing scan's `files` (every read
/// confined to `root` and capped at [`MAX_STATS_FILE_BYTES`]). Per-language
/// and total counts are summed from the same per-file counts the file list is
/// built from, so the totals, the language bar, and the file list are always
/// internally consistent.
pub fn compute_files(root: &Path, files: &[FileEntry]) -> StatsReport {
    compute_files_capped(root, files, MAX_STATS_FILE_BYTES)
}

/// One counted file.
struct Counted {
    lang: LanguageType,
    /// The language's name where tokei has none for it ([`own_language`]).
    named: Option<&'static str>,
    rel: String,
    code: usize,
    comments: usize,
    blanks: usize,
}

/// A file's lines of code, of comments and blank ones, with the lines tokei
/// reads as another language inside the file — which it counts apart, so
/// they were in none of the three: a `///` doc comment's lines (Markdown to
/// it, in Rust and in what is counted as Rust) and an HTML page's scripts
/// and styles.
///
/// A doc comment's lines are comment lines, all of them: the example in
/// one is no code of the file, and the empty `///` between two paragraphs
/// no blank line. They are what is left of the file's lines, since tokei
/// drops the blank ends of each comment as it cuts it out. What is
/// embedded as code (a page's script) is counted as tokei counts it.
fn lines_by_kind(
    lang: LanguageType,
    bytes: &[u8],
    config: &tokei::Config,
) -> (usize, usize, usize) {
    let stats = lang.parse_from_slice(bytes, config);
    if stats.blobs.is_empty() {
        return (stats.code, stats.comments, stats.blanks);
    }
    if lang == LanguageType::Rust {
        let rest = line_count(bytes).saturating_sub(stats.code + stats.blanks);
        return (stats.code, rest.max(stats.comments), stats.blanks);
    }
    let whole = stats.summarise();
    (whole.code, whole.comments, whole.blanks)
}

/// How many lines `bytes` are: an end of line ends a line, and what
/// follows the last one is a line too.
fn line_count(bytes: &[u8]) -> usize {
    let ended = bytes.iter().filter(|b| **b == b'\n').count();
    ended + usize::from(bytes.last().is_some_and(|b| *b != b'\n'))
}

fn compute_files_capped(root: &Path, files: &[FileEntry], max_bytes: u64) -> StatsReport {
    let config = tokei::Config::default();
    let next = AtomicUsize::new(0);
    let skipped = AtomicUsize::new(0);
    let counted: Mutex<Vec<Counted>> = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(1, 8);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                let mut mine = Vec::new();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(file) = files.get(i) else { break };
                    let own = own_language(&file.abs);
                    let lang = match own {
                        Some((_, like)) => Some(Some(like)),
                        None => language_of(&file.abs),
                    };
                    let Some(lang) = lang else {
                        continue;
                    };
                    // A package manager's lockfile is its record, not code
                    // anyone wrote: `package-lock.json` alone outweighed
                    // many a project's own JavaScript.
                    if is_lockfile(&file.rel) {
                        continue;
                    }
                    // Prose is no code: a README's paragraphs were counted
                    // as one more code file's comments.
                    if lang.is_some_and(is_prose) {
                        continue;
                    }
                    let Some(bytes) =
                        crate::fs_scan::read_confined_bytes_capped(root, &file.abs, max_bytes)
                    else {
                        // A file of a language counted, left out. One without
                        // an extension was read only to see whether a shebang
                        // makes it code: a data blob past the cap is no
                        // skipped code.
                        if lang.is_some() {
                            skipped.fetch_add(1, Ordering::Relaxed);
                        }
                        continue;
                    };
                    let Some(lang) = lang.or_else(|| language_from_shebang(&bytes)) else {
                        continue;
                    };
                    if is_build_output(&file.rel, &bytes) {
                        continue;
                    }
                    let lang = match is_latex_class(&file.abs, &bytes) {
                        true => LanguageType::Tex,
                        false => lang,
                    };
                    let (code, comments, blanks) = lines_by_kind(lang, &bytes, &config);
                    mine.push(Counted {
                        lang,
                        named: own
                            .map(|(name, _)| name)
                            .filter(|name| *name != lang.name()),
                        rel: file.rel.clone(),
                        code,
                        comments,
                        blanks,
                    });
                }
                counted
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .extend(mine);
            });
        }
    });
    let counted = counted.into_inner().unwrap_or_else(|e| e.into_inner());

    // Code by language, and the data and configuration files beside it, each
    // to its own list: only code is in the totals and the largest files.
    let mut by_lang: HashMap<(LanguageType, Option<&str>), LangStat> = HashMap::new();
    let mut by_data: HashMap<(LanguageType, Option<&str>), LangStat> = HashMap::new();
    let mut top: Vec<FileStat> = Vec::with_capacity(counted.len());
    for c in counted {
        let name = c.named.unwrap_or(c.lang.name()).to_string();
        let data = is_data(c.lang) || c.named == Some(BIBTEX);
        let into = if data { &mut by_data } else { &mut by_lang };
        let lang = into.entry((c.lang, c.named)).or_insert_with(|| LangStat {
            name: name.clone(),
            files: 0,
            code: 0,
            comments: 0,
            blanks: 0,
        });
        lang.files += 1;
        lang.code += c.code;
        lang.comments += c.comments;
        lang.blanks += c.blanks;
        if data {
            continue;
        }
        top.push(FileStat {
            rel: c.rel,
            lang: name,
            code: c.code,
            lines: c.code + c.comments + c.blanks,
        });
    }

    let mut langs: Vec<LangStat> = by_lang.into_values().collect();
    let mut totals = Totals::default();
    for l in &langs {
        totals.files += l.files;
        totals.code += l.code;
        totals.comments += l.comments;
        totals.blanks += l.blanks;
    }
    let mut data: Vec<LangStat> = by_data.into_values().collect();
    // Languages by code (desc), then name for a stable tie-break; the data
    // formats so too.
    for list in [&mut langs, &mut data] {
        list.sort_by(|a, b| b.code.cmp(&a.code).then_with(|| a.name.cmp(&b.name)));
    }
    // Largest files by total lines (desc), then path for a stable tie-break.
    top.sort_by(|a, b| b.lines.cmp(&a.lines).then_with(|| a.rel.cmp(&b.rel)));
    top.truncate(TOP_FILES);

    StatsReport {
        totals,
        langs,
        data,
        top_files: top,
        skipped: skipped.into_inner(),
    }
}

/// Whether `rel` is a package manager's lockfile.
fn is_lockfile(rel: &str) -> bool {
    let name = rel.rsplit(['/', '\\']).next().unwrap_or(rel);
    matches!(
        name,
        "package-lock.json"
            | "npm-shrinkwrap.json"
            | "pnpm-lock.yaml"
            | "yarn.lock"
            | "bun.lock"
            | "deno.lock"
            | "Cargo.lock"
            | "composer.lock"
            | "Gemfile.lock"
            | "poetry.lock"
            | "Pipfile.lock"
            | "uv.lock"
            | "pdm.lock"
            | "go.sum"
            | "flake.lock"
            | "pubspec.lock"
            | "mix.lock"
            | "Package.resolved"
            | "packages.lock.json"
    )
}

/// Whether a file is a tool's output, not code anyone wrote: a minified or
/// bundled script or stylesheet (`*.min.js`, `*.bundle.js`, what a `dist/`
/// folder holds), or a file a generator marked (`@generated`, "do not
/// edit") — the same files the symbol index leaves out. Counted, Bootstrap's
/// committed `dist/` doubled its JavaScript.
pub(crate) fn is_build_output(rel: &str, bytes: &[u8]) -> bool {
    let rel = rel.replace('\\', "/");
    let name = rel.rsplit('/').next().unwrap_or(&rel);
    let web = [".js", ".mjs", ".cjs", ".css"]
        .iter()
        .any(|ext| name.ends_with(ext));
    if web
        && (name.contains(".min.")
            || name.contains(".bundle.")
            || rel.split('/').rev().skip(1).any(|dir| dir == "dist"))
    {
        return true;
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(8 * 1024)]);
    crate::fs_scan::is_machine_written(std::path::Path::new(name), &head)
        || (web && crate::fs_scan::is_minified_source(&String::from_utf8_lossy(bytes)))
}

/// Whether `lang` is written prose or its markup (a README, notes, a
/// manual), not code: left out of the counts.
fn is_prose(lang: LanguageType) -> bool {
    matches!(
        lang,
        LanguageType::Markdown
            | LanguageType::Text
            | LanguageType::ReStructuredText
            | LanguageType::AsciiDoc
            | LanguageType::Org
    )
}

/// Whether `lang` is a data or configuration format (JSON, YAML, TOML, XML,
/// SVG…), not a language code is written in: counted apart from the code,
/// as GitHub's language bar leaves such formats out of a repository's
/// languages. Counted with them, a project's translation catalogs were a
/// sixth of its "code", its second language after Rust.
fn is_data(lang: LanguageType) -> bool {
    matches!(
        lang,
        LanguageType::Json
            | LanguageType::Yaml
            | LanguageType::Toml
            | LanguageType::Xml
            | LanguageType::Svg
            | LanguageType::Ini
            | LanguageType::RON
            | LanguageType::Edn
            | LanguageType::Po
            | LanguageType::Hex
            | LanguageType::IntelHex
            | LanguageType::DotNetResource
            | LanguageType::NuGetConfig
            | LanguageType::VisualStudioProject
            | LanguageType::VisualStudioSolution
            | LanguageType::XcodeConfig
            | LanguageType::UnrealPlugin
            | LanguageType::UnrealProject
    )
}

/// A language tokei has no entry for, by `path`'s extension: its name, and
/// the tokei language its lines are counted as — one whose comments and
/// strings are written the same way. Dafny's are Kotlin's: `//`, a
/// `/* … */` that nests, strings in double quotes.
fn own_language(path: &Path) -> Option<(&'static str, LanguageType)> {
    match path.extension()?.to_str()? {
        "dfy" => Some(("Dafny", LanguageType::Kotlin)),
        // Blood's are Rust's: `//` and `///`, strings in double quotes and
        // raw ones between `r#"` and `"#`.
        "blood" => Some(("Blood", LanguageType::Rust)),
        // So are Rattle's. AnTT's are Haskell's: `--`, a `{- … -}` that
        // nests, strings in double quotes.
        "rt" => Some(("Rattle", LanguageType::Rust)),
        // (Not what AnTT's kernel keeps of what it has checked,
        // `x.core.antt`: no one wrote it.)
        "antt" if !path.to_string_lossy().ends_with(".core.antt") => {
            Some(("AnTT", LanguageType::Haskell))
        }
        // TeX's under its other extensions; `.cls` is told by what the file
        // says ([`is_latex_class`]).
        "ltx" | "latex" | "clo" | "dtx" | "ins" | "bbx" | "cbx" | "lbx" | "tikz" => {
            Some(("TeX", LanguageType::Tex))
        }
        "bib" => Some((BIBTEX, LanguageType::Tex)),
        _ => None,
    }
}

/// A bibliography's lines: a document's data, counted apart from its text
/// as a data format is ([`is_data`]).
const BIBTEX: &str = "BibTeX";

/// Whether the `.cls` file at `path` is a LaTeX class: tokei counts every
/// one as Visual Basic's.
fn is_latex_class(path: &Path, bytes: &[u8]) -> bool {
    path.extension().is_some_and(|e| e == "cls")
        && std::str::from_utf8(bytes)
            .is_ok_and(|text| crate::highlight::read_as("latex", text).is_some())
}

/// The tokei language of `path` from its NAME alone: `Some(Some(lang))` for a
/// known filename or extension, `Some(None)` for a file without an extension
/// (decided by its shebang once read), `None` for a file tokei does not count.
///
/// Tokei's own `from_path` falls back to opening the file to read a shebang —
/// by path, following symlinks, blocking on a FIFO, reading an unbounded first
/// line — so it is handed a path that cannot be opened (same name, nonexistent
/// directory) and the shebang is read from the capped bytes instead.
fn language_of(path: &Path) -> Option<Option<LanguageType>> {
    let name = path.file_name()?;
    let probe = Path::new("/nonexistent-clew-stats-probe").join(name);
    if let Some(lang) = LanguageType::from_path(&probe, &tokei::Config::default()) {
        return Some(Some(lang));
    }
    path.extension().is_none().then_some(None)
}

/// The language a `#!` line names, for extension-less scripts: the common
/// interpreters, mapped onto the extension tokei keys each language by.
fn language_from_shebang(bytes: &[u8]) -> Option<LanguageType> {
    let first = bytes.split(|&b| b == b'\n').next()?;
    let line = std::str::from_utf8(first.get(..first.len().min(256))?).ok()?;
    let mut words = line.strip_prefix("#!")?.split_whitespace();
    let mut interpreter = words.next()?.rsplit('/').next()?;
    if interpreter == "env" {
        interpreter = words.find(|w| !w.starts_with('-'))?;
    }
    let ext = match interpreter.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.') {
        "python" => "py",
        "sh" | "dash" | "ksh" => "sh",
        "bash" => "bash",
        "zsh" => "zsh",
        "fish" => "fish",
        "node" | "nodejs" => "js",
        "deno" | "ts-node" => "ts",
        "ruby" => "rb",
        "perl" => "pl",
        "php" => "php",
        "lua" => "lua",
        "tclsh" => "tcl",
        _ => return None,
    };
    LanguageType::from_file_extension(ext)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    /// A Dafny file is counted under its own name — tokei has none for
    /// it — its `//` lines and nested `/* */` blocks as comments.
    #[test]
    fn dafny_is_counted_under_its_own_name() {
        let dir = TempDir::new("stats-dafny");
        std::fs::write(
            dir.join("shop.dfy"),
            "// A shop.\n/* One /* nested */ note. */\nmodule Shop {\n\n  const s := \"// no comment\"\n}\n",
        )
        .unwrap();
        std::fs::write(dir.join("a.kt"), "fun main() {}\n").unwrap();
        let report = compute(dir.path());
        let of = |name: &str| {
            report
                .langs
                .iter()
                .find(|l| l.name == name)
                .unwrap_or_else(|| panic!("{name}: {:?}", report.langs))
        };
        let dafny = of("Dafny");
        assert_eq!(
            (dafny.files, dafny.code, dafny.comments, dafny.blanks),
            (1, 3, 2, 1)
        );
        assert_eq!(of("Kotlin").files, 1);
        assert_eq!(report.top_files[0].lang, "Dafny");
    }

    /// A doc comment's lines are comment lines: every line of the file is
    /// code, a comment or blank, in Blood and in Rust alike. (tokei reads a
    /// `///` comment as Markdown inside the file and counts it apart, so
    /// those lines were in none of the three: a file of 782 lines was shown
    /// as 741.)
    #[test]
    fn a_doc_comments_lines_are_comment_lines() {
        let dir = TempDir::new("stats-docs");
        let text = "/// A line of an order.\n///\n/// ```\n/// let l = Line { qty: 1 }\n/// ```\npub struct Line {\n    // How many.\n    qty: u64,\n}\n\n/// Its total.\npub fn total(l: Line) -> u64 { l.qty }\n";
        std::fs::write(dir.join("shop.blood"), text).unwrap();
        std::fs::write(dir.join("shop.rs"), text).unwrap();
        std::fs::write(
            dir.join("plain.rs"),
            "// No docs.\nfn main() {}\n\nfn other() {}",
        )
        .unwrap();
        std::fs::write(
            dir.join("page.html"),
            "<html>\n<script>\nlet a = 1;\nlet b = 2;\n</script>\n</html>\n",
        )
        .unwrap();
        let report = compute(dir.path());
        let of = |name: &str| {
            report
                .langs
                .iter()
                .find(|l| l.name == name)
                .unwrap_or_else(|| panic!("{name}: {:?}", report.langs))
        };
        let blood = of("Blood");
        assert_eq!(
            (blood.files, blood.code, blood.comments, blood.blanks),
            (1, 4, 7, 1),
            "the example and the empty `///` are the comment's lines"
        );
        let rust = of("Rust");
        assert_eq!(
            (rust.files, rust.code, rust.comments, rust.blanks),
            (2, 6, 8, 2)
        );
        let lines = |name: &str| {
            let file = report.top_files.iter().find(|f| f.rel == name);
            file.unwrap_or_else(|| panic!("{name}: {:?}", report.top_files))
                .lines
        };
        assert_eq!(lines("shop.blood"), 12);
        assert_eq!(lines("plain.rs"), 4, "a last line with no end is a line");
        assert!(of("HTML").code >= 4, "a page's script is its code");
    }

    /// Rattle and AnTT are counted under their own names, each line of
    /// theirs code, a comment or blank: Rattle's comments are Rust's, a
    /// contract's lines code; AnTT's are `--` to the line's end and
    /// `{- … -}` over lines.
    #[test]
    fn rattle_and_antt_are_counted_under_their_own_names() {
        let dir = TempDir::new("stats-rattle");
        std::fs::write(
            dir.join("cart.rt"),
            "/// A cart.\npub struct Cart {\n    // How many.\n    n: u32,\n}\n\nfn one() -> u32\n    ensures { result ≡ 1 }\n{\n    1\n}\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("Totals.antt"),
            "-- A price.\nprice : ℕ → ℕ\nprice n = n\n\n{- Many\n   lines. -}\nsum : ℕ\nsum = 0\n",
        )
        .unwrap();
        let report = compute(dir.path());
        let of = |name: &str| {
            report
                .langs
                .iter()
                .find(|l| l.name == name)
                .unwrap_or_else(|| panic!("{name}: {:?}", report.langs))
        };
        let rattle = of("Rattle");
        assert_eq!(
            (rattle.files, rattle.code, rattle.comments, rattle.blanks),
            (1, 8, 2, 1)
        );
        let antt = of("AnTT");
        assert_eq!(
            (antt.files, antt.code, antt.comments, antt.blanks),
            (1, 4, 3, 1)
        );
        assert!(report.langs.iter().all(|l| l.name != "Rust"));
        assert!(report.langs.iter().all(|l| l.name != "Haskell"));
        // What AnTT's kernel keeps of a checked file is no source.
        std::fs::write(dir.join("Totals.core.antt"), "price : N\nprice = 1\n").unwrap();
        let again = compute(dir.path());
        let antt = again.langs.iter().find(|l| l.name == "AnTT").unwrap();
        assert_eq!((antt.files, antt.code), (1, 4));
    }

    /// A LaTeX class is TeX, not Visual Basic, under one row with the rest
    /// of it; a bibliography is the document's data; Typst has its own name.
    #[test]
    fn a_documents_files_are_counted_as_what_they_are() {
        let dir = TempDir::new("stats-documents");
        for (rel, text) in [
            (
                "main.tex",
                "% A paper.\n\\documentclass{thesis}\n\n\\begin{document}\nHello.\n\\end{document}\n",
            ),
            ("thesis.cls", "\\ProvidesClass{thesis}\n\\LoadClass{book}\n"),
            (
                "Form1.cls",
                "VERSION 1.0 CLASS\nAttribute VB_Name = \"Form1\"\n",
            ),
            ("refs.bib", "@book{knuth84,\n  title = {TeX},\n}\n"),
            ("notes.typ", "// Notes.\n= One\nHello.\n"),
        ] {
            std::fs::write(dir.join(rel), text).unwrap();
        }
        let report = compute(dir.path());
        let tex: Vec<_> = report.langs.iter().filter(|l| l.name == "TeX").collect();
        assert_eq!(tex.len(), 1, "{:?}", report.langs);
        assert_eq!((tex[0].files, tex[0].code, tex[0].comments), (2, 6, 1));
        assert!(report.langs.iter().any(|l| l.name == "Typst"));
        assert!(report.langs.iter().any(|l| l.name == "VB6/VBA"));
        let data: Vec<&str> = report.data.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(data, ["BibTeX"]);
        assert_eq!(report.totals.files, 4);
    }

    #[test]
    fn compute_counts_by_language_and_ranks_files() {
        let dir = TempDir::new("stats-count");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        // A big Rust file, a small Rust file, and a Python file.
        std::fs::write(
            dir.join("src/big.rs"),
            "// a comment\nfn a() {}\nfn b() {}\n\nfn c() {}\n",
        )
        .unwrap();
        std::fs::write(dir.join("src/small.rs"), "fn tiny() {}\n").unwrap();
        std::fs::write(dir.join("app.py"), "# c\nprint('hi')\n").unwrap();

        let report = compute(&dir);

        // Two languages, ranked with Rust (more code) first.
        assert_eq!(report.langs.len(), 2);
        assert_eq!(report.langs[0].name, "Rust");
        assert_eq!(report.langs[0].files, 2);
        assert!(report.langs[0].comments >= 1, "the comment line is counted");

        // Totals are the sum across languages.
        let summed: usize = report.langs.iter().map(|l| l.code).sum();
        assert_eq!(report.totals.code, summed);
        assert_eq!(report.totals.files, 3);

        // The largest file is ranked first and its path is project-relative.
        assert_eq!(report.top_files[0].rel, "src/big.rs");
        assert!(report.top_files[0].lines >= report.top_files[1].lines);
        assert!(!Path::new(&report.top_files[0].rel).is_absolute());
        assert_eq!(report.skipped, 0);
    }

    /// Prose — a README, notes — is not counted as code: README.md was one
    /// more "code file" with 0 code lines and its paragraphs as comments.
    #[test]
    fn prose_is_not_counted_as_code() {
        let dir = TempDir::new("stats-prose");
        std::fs::write(dir.join("README.md"), "# Teashop\n\nSells tea.\n").unwrap();
        std::fs::write(dir.join("NOTES.txt"), "remember the milk\n").unwrap();
        std::fs::write(dir.join("guide.rst"), "Guide\n=====\n").unwrap();
        std::fs::write(dir.join("app.py"), "print('hi')\n").unwrap();
        let report = compute(&dir);
        assert_eq!(report.totals.files, 1, "{:?}", report.langs);
        assert_eq!(report.langs.len(), 1);
        assert_eq!(report.langs[0].name, "Python");
        assert_eq!(report.totals.comments, 0);
    }

    /// Data and configuration — a translation catalog, a manifest, a CI
    /// workflow — are counted apart from the code: in their own list, in
    /// neither the totals nor the largest files. Clew's locale catalogs
    /// were 17% of its "code".
    #[test]
    fn data_and_config_are_counted_apart_from_code() {
        let dir = TempDir::new("stats-data");
        std::fs::write(dir.join("main.rs"), "fn main() {}\n").unwrap();
        let catalog = format!("{{\n{}}}\n", "  \"k\": \"v\",\n".repeat(50));
        std::fs::write(dir.join("zh.json"), catalog).unwrap();
        std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"a\"\n").unwrap();
        std::fs::write(dir.join("ci.yml"), "on: push\n").unwrap();
        let report = compute(&dir);
        let names = |l: &[LangStat]| l.iter().map(|l| l.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&report.langs), ["Rust"]);
        assert_eq!(names(&report.data), ["JSON", "TOML", "YAML"]);
        assert_eq!((report.totals.files, report.totals.code), (1, 1));
        let top: Vec<&str> = report.top_files.iter().map(|f| f.rel.as_str()).collect();
        assert_eq!(top, ["main.rs"]);
        assert!(!report.is_empty());
    }

    /// A file past the cap is never read whole — it is skipped and counted,
    /// and the rest of the report is unaffected.
    #[test]
    fn an_over_cap_file_is_skipped_not_read() {
        let dir = TempDir::new("stats-cap");
        std::fs::write(
            dir.join("dump.sql"),
            "INSERT INTO t VALUES (1);\n".repeat(100),
        )
        .unwrap();
        std::fs::write(dir.join("main.rs"), "fn main() {}\n").unwrap();
        // Read only for a shebang, a large file without an extension is no
        // code left out.
        std::fs::write(dir.join("blob"), "x".repeat(4096)).unwrap();
        let files = crate::fs_scan::scan(dir.to_path_buf()).files;
        let report = compute_files_capped(&dir, &files, 1024);
        assert_eq!(report.skipped, 1);
        assert_eq!(
            report
                .langs
                .iter()
                .map(|l| l.name.as_str())
                .collect::<Vec<_>>(),
            ["Rust"]
        );
        // Under the real cap the dump is counted.
        assert!(compute(&dir).langs.iter().any(|l| l.name == "SQL"));
    }

    /// The same noise directories as the file tree, and no symlinks: the
    /// counts describe the project the reader sees.
    #[test]
    fn counts_follow_the_scanners_rules() {
        let dir = TempDir::new("stats-noise");
        for noise in [
            "venv/lib",
            "__pycache__",
            ".dart_tool",
            "node_modules/x",
            "target",
        ] {
            std::fs::create_dir_all(dir.join(noise)).unwrap();
            std::fs::write(dir.join(noise).join("junk.py"), "x = 1\n").unwrap();
        }
        std::fs::write(dir.join("real.py"), "x = 1\n").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("/etc/hosts", dir.join("hosts.py")).unwrap();
        let report = compute(&dir);
        assert_eq!(report.totals.files, 1, "{:?}", report.top_files);
        assert_eq!(report.top_files[0].rel, "real.py");
    }

    /// Lockfiles, minified and bundled scripts, a `dist/` folder's output
    /// and generated files are no one's code: not counted.
    #[test]
    fn lockfiles_and_build_output_are_not_code() {
        let dir = TempDir::new("stats-output");
        std::fs::create_dir_all(dir.join("dist/js")).unwrap();
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/app.js"), "export const a = 1;\n").unwrap();
        std::fs::write(
            dir.join("package-lock.json"),
            "{\n  \"lockfileVersion\": 3\n}\n",
        )
        .unwrap();
        std::fs::write(dir.join("pnpm-lock.yaml"), "lockfileVersion: '9.0'\n").unwrap();
        std::fs::write(dir.join("dist/js/app.js"), "export const a = 1;\n").unwrap();
        std::fs::write(dir.join("src/vendor.min.js"), "var a=1;\n").unwrap();
        std::fs::write(
            dir.join("src/api.gen.ts"),
            "// Code generated by openapi-generator. DO NOT EDIT.\nexport type A = 1;\n",
        )
        .unwrap();
        let bundle = format!("{}\n", "a=1;".repeat(20_000));
        std::fs::write(dir.join("src/chunk.js"), bundle).unwrap();
        let report = compute(&dir);
        let counted: Vec<&str> = report.top_files.iter().map(|f| f.rel.as_str()).collect();
        assert_eq!(counted, ["src/app.js"]);
        assert_eq!(report.skipped, 0, "left out, not skipped");
    }

    #[test]
    fn extensionless_scripts_are_classified_by_their_shebang() {
        assert_eq!(
            language_from_shebang(b"#!/usr/bin/env python3\nprint(1)\n"),
            Some(LanguageType::Python)
        );
        assert_eq!(
            language_from_shebang(b"#!/bin/bash\necho\n"),
            Some(LanguageType::Bash)
        );
        assert_eq!(language_from_shebang(b"no shebang\n"), None);
        assert!(language_of(Path::new("/p/Makefile")).is_some_and(|l| l.is_some()));
        assert_eq!(language_of(Path::new("/p/script")), Some(None));
        assert_eq!(language_of(Path::new("/p/data.unknownext")), None);
    }
}
