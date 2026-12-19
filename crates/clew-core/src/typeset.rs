//! A LaTeX or a Typst document made into its PDF, as its author makes it.
//!
//! **LaTeX** by latexmk, which runs the compiler as often as the references
//! need and the bibliography's program between; where there is none, by the
//! compiler itself, run again as a writer would ([`passes`]); else by
//! Tectonic. Which compiler, the document says — in a comment
//! (`% !TEX program = xelatex`), in the project's `latexmkrc`, by the
//! packages it loads ([`Engine`]).
//!
//! **Typst** by the reader's own `typst`, else by the language server Clew
//! installed, which compiles too. What the document names from its root
//! (`/figures/a.svg`) says which folder that is ([`typst_root`]).
//!
//! The output goes where the tools put it, beside the source or where the
//! project's settings say; the run's last line names it ([`pdf_named`]).

use std::collections::{BTreeSet, HashSet, VecDeque};
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

use clew_protocol::LanguageChoices;

use crate::jsrun::JsCommand;
use crate::latex::read::Reading;
use crate::latex::{BIBLIOGRAPHY, CLASS, PACKAGE, PART_OF, PERHAPS, VERBATIM};
use crate::spawn::RunEnd;
use crate::tasks::Given;

mod heard;

use heard::{Heard, Left};

/// The files of a document read to see what it needs, and the longest.
const MOST_PARTS: usize = 200;
const LONGEST_PART: u64 = 4 << 20;

/// How often the compiler runs at most where no latexmk counts.
const MOST_PASSES: usize = 5;

/// Whether a file in `lang` is a document to compile.
pub fn compiles(lang: &str) -> bool {
    matches!(lang, "latex" | "typst")
}

/// What a run is given: where it looks for its programs, and what the
/// reader set for it.
#[derive(Clone, Copy)]
pub(crate) struct With<'a> {
    pub root: &'a Path,
    pub choices: &'a LanguageChoices,
    pub search: &'a OsStr,
    pub given: &'a Given<'a>,
    pub cancel: &'a AtomicBool,
}

impl With<'_> {
    fn tool(&self, name: &str) -> Option<PathBuf> {
        crate::lsp::store::find_in_unresolved(self.search, name)
    }

    fn run(&self, command: JsCommand, said: &mut dyn FnMut(&str, bool)) -> Result<RunEnd, String> {
        crate::jsrun::run(&self.given.env_onto(command), said, self.cancel)
    }
}

/// Make the document `file` begins, in `lang`: what there is to say of it
/// said as it comes, the PDF it made last ([`pdf_named`]).
pub(crate) fn run(
    file: &Path,
    lang: &str,
    with: With<'_>,
    said: &mut dyn FnMut(&str, bool),
) -> Result<RunEnd, String> {
    let started = SystemTime::now();
    let parts = parts(with.root, file, lang);
    let (end, left, folder) = match lang {
        "typst" => typst(file, &parts, with, said)?,
        _ => latex(file, &parts, with, said)?,
    };
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    let usual = folder.join(format!("{stem}.pdf"));
    // Made now, or as a run before left it with nothing to do since. (What
    // a disk says of the time is as coarse as two seconds.)
    let made = |pdf: &PathBuf| {
        let at = std::fs::metadata(pdf).and_then(|m| m.modified()).ok();
        let since = started - Duration::from_secs(2);
        at.is_some_and(|at| left.kept || at >= since)
    };
    let named = left.file.as_deref().map(|file| pdf_of(&folder.join(file)));
    if end != RunEnd::Stopped
        && let Some(pdf) = named.into_iter().chain([usual]).find(made)
    {
        let pdf = normal(&pdf);
        let rel = pdf.strip_prefix(with.root).unwrap_or(&pdf);
        let name = rel.to_string_lossy().replace('\\', "/");
        let line = match (left.kept, left.about.as_str()) {
            (true, _) => format!("{name}{KEPT}"),
            (false, "") => format!("{WROTE}{name}."),
            (false, about) => format!("{WROTE}{name} ({about})."),
        };
        said(&line, false);
    }
    Ok(end)
}

/// How a run's last line says what it made, or that there was nothing to
/// make.
const WROTE: &str = "Output written on ";
const KEPT: &str = " is up to date.";

/// The PDF a run's last line says it made: from the project's root, or the
/// whole path of one that is outside it.
pub fn pdf_named(line: &str) -> Option<&str> {
    let line = line.trim_end();
    let name = match line.strip_suffix(KEPT) {
        Some(name) => name,
        None => {
            let rest = line.strip_prefix(WROTE)?;
            let about = rest.find(".pdf (").map(|at| at + ".pdf".len());
            &rest[..about.unwrap_or(rest.strip_suffix('.')?.len())]
        }
    };
    name.ends_with(".pdf").then_some(name)
}

/// The PDF made of `file`, where a compiler names what it writes itself
/// (XeTeX's `main.xdv`).
fn pdf_of(file: &Path) -> PathBuf {
    file.with_extension("pdf")
}

/// `path` without `.` and `..`.
fn normal(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

/// A file of a document, read.
struct Part {
    path: PathBuf,
    source: String,
    /// What it loads, each by its mark (`package:amsmath`, `chapters/one`).
    loads: Vec<String>,
}

/// `file` and the project's files it is made of: what it takes in, and the
/// packages and the class that are the project's own.
fn parts(root: &Path, file: &Path, lang: &str) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    let mut met = HashSet::from([file.to_path_buf()]);
    let mut ahead = VecDeque::from([file.to_path_buf()]);
    while let Some(path) = ahead.pop_front() {
        if parts.len() == MOST_PARTS {
            break;
        }
        let Some(source) = crate::statefile::read_capped(&path, LONGEST_PART) else {
            continue;
        };
        let loads: Vec<String> = crate::imports::imports_of(&source, lang)
            .into_iter()
            .map(|import| import.module)
            .collect();
        for module in &loads {
            let found = match lang {
                "typst" => found_typst(root, &path, module),
                _ => found_latex(root, &path, module),
            };
            if let Some(found) = found
                && met.insert(found.clone())
            {
                ahead.push_back(found);
            }
        }
        parts.push(Part {
            path,
            source,
            loads,
        });
    }
    parts
}

/// The folders from `file`'s own up to the project's root.
fn folders<'a>(root: &'a Path, file: &'a Path) -> impl Iterator<Item = &'a Path> {
    file.ancestors()
        .skip(1)
        .take_while(move |dir| dir.starts_with(root))
}

/// The name of the file a LaTeX file loads as `module`, for what can load
/// others in turn.
fn latex_name(module: &str) -> Option<String> {
    let marks = [(PACKAGE, ".sty"), (CLASS, ".cls")];
    let text = [(PERHAPS, ".tex"), (PART_OF, ".tex")];
    let (name, extension) = marks
        .iter()
        .chain(&text)
        .find_map(|(mark, extension)| Some((module.strip_prefix(mark)?, *extension)))
        .unwrap_or((module, ".tex"));
    let aside = [BIBLIOGRAPHY, VERBATIM];
    if aside.iter().any(|mark| module.starts_with(mark)) || name.starts_with('/') {
        return None;
    }
    Some(match name.ends_with(extension) {
        true => name.to_string(),
        false => format!("{name}{extension}"),
    })
}

/// The project's file a LaTeX file `from` loads as `module`: from the
/// folder the document is compiled in, its own or one above it.
fn found_latex(root: &Path, from: &Path, module: &str) -> Option<PathBuf> {
    let name = latex_name(module)?;
    folders(root, from)
        .map(|dir| normal(&dir.join(&name)))
        .find(|file| file.starts_with(root) && file.is_file())
}

/// The project's file a Typst file `from` loads as `module`.
fn found_typst(root: &Path, from: &Path, module: &str) -> Option<PathBuf> {
    let name = module.strip_prefix(crate::typst::INCLUDE).unwrap_or(module);
    if name.starts_with('@') || name.starts_with(BIBLIOGRAPHY) {
        return None;
    }
    let mut found = match name.strip_prefix('/') {
        Some(rest) => folders(root, from)
            .map(|dir| normal(&dir.join(rest)))
            .collect::<Vec<_>>(),
        None => vec![normal(&from.parent()?.join(name))],
    };
    found.retain(|file| file.starts_with(root) && file.is_file());
    found.pop()
}

// --- LaTeX ---

/// The compiler a LaTeX document is written for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Engine {
    Pdf,
    /// The system's fonts, and every script.
    Xe,
    Lua,
    /// Japanese's, through a DVI file: upTeX, or pTeX before it.
    Ptex {
        up: bool,
    },
}

/// What loads the system's fonts, and is not LuaTeX's alone — and the
/// classes known to ask for XeTeX.
const FOR_XE: &[&str] = &[
    "arabxetex",
    "awesome-cv",
    "bidi",
    "bithesis",
    "ctex",
    "ctexart",
    "ctexbeamer",
    "ctexbook",
    "ctexrep",
    "fduthesis",
    "fontspec",
    "mathspec",
    "njuthesis",
    "polyglossia",
    "pst-node",
    "pst-plot",
    "pstricks",
    "pstricks-add",
    "sjtuthesis",
    "thuthesis",
    "unicode-math",
    "ustcthesis",
    "xecjk",
    "xepersian",
    "xetexko",
    "xgreek",
    "xltxtra",
    "xunicode",
    "zhspacing",
];

/// What runs in LuaTeX alone.
const FOR_LUA: &[&str] = &[
    "emoji",
    "jlreq",
    "ltjarticle",
    "ltjbook",
    "ltjreport",
    "ltjsarticle",
    "ltjsbook",
    "ltjskiyou",
    "ltjspf",
    "ltjsreport",
    "lua-ul",
    "lua-visual-debug",
    "luacode",
    "luacolor",
    "luamplib",
    "luaotfload",
    "luatexbase",
    "luatexja",
    "luatexja-fontspec",
    "luatexja-preset",
    "luatexko",
    "selnolig",
    "tkz-elements",
];

/// Japanese's classes for pTeX.
const FOR_PTEX: &[&str] = &[
    "jarticle",
    "jbook",
    "jreport",
    "jsarticle",
    "jsbook",
    "jspf",
    "jsreport",
    "kiyou",
    "tarticle",
    "tbook",
    "treport",
    "ujarticle",
    "ujbook",
    "ujreport",
    "utarticle",
    "utbook",
    "utreport",
];

impl Engine {
    /// The one `words` name, in small letters: `xelatex`, `txs:///lualatex`,
    /// `xelatex+makeindex+bibtex`.
    fn named(words: &str) -> Option<Engine> {
        const NAMES: &[(&str, Engine)] = &[
            ("xelatex", Engine::Xe),
            ("xetex", Engine::Xe),
            ("tectonic", Engine::Xe),
            ("lualatex", Engine::Lua),
            ("luahblatex", Engine::Lua),
            ("luatex", Engine::Lua),
            ("uplatex", Engine::Ptex { up: true }),
            ("platex", Engine::Ptex { up: false }),
            ("pdflatex", Engine::Pdf),
            ("pdftex", Engine::Pdf),
        ];
        let named = NAMES.iter().find(|(name, _)| words.contains(name));
        named.map(|(_, engine)| *engine)
    }

    /// The program that is it.
    fn program(self) -> &'static str {
        match self {
            Engine::Pdf => "pdflatex",
            Engine::Xe => "xelatex",
            Engine::Lua => "lualatex",
            Engine::Ptex { up: true } => "uplatex",
            Engine::Ptex { up: false } => "platex",
        }
    }

    /// What latexmk is told of it.
    fn to_latexmk(self) -> Vec<String> {
        let words = |words: &[&str]| words.iter().map(|word| word.to_string()).collect();
        match self {
            Engine::Pdf => words(&["-pdf"]),
            Engine::Xe => words(&["-xelatex"]),
            Engine::Lua => words(&["-lualatex"]),
            Engine::Ptex { up } => words(&[
                "-pdfdvi",
                &format!("-latex={} %O %S", self.program()),
                "-e",
                "$dvipdf = 'dvipdfmx %O -o %D %S';",
                "-e",
                match up {
                    true => "$bibtex = 'upbibtex %O %S';",
                    false => "$bibtex = 'pbibtex %O %S';",
                },
            ]),
        }
    }
}

/// How a document's compiler is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Known {
    /// It names the compiler itself.
    Said(Engine),
    /// What it loads runs in no other, as a rule.
    Needed(Engine),
    /// Nothing says: the one LaTeX is run with.
    Usual,
}

/// The compiler the comments at the top of a LaTeX file name: `% !TEX
/// program = xelatex`, as its editors write it; arara's (`% arara:
/// lualatex`); Emacs's (`%%% TeX-engine: xetex`).
fn named_by_comment(source: &str) -> Option<Engine> {
    let comments = source.lines().take(60).filter_map(|line| {
        let line = line.trim_start().strip_prefix('%')?;
        Some(line.trim_start_matches('%').trim().to_ascii_lowercase())
    });
    let mut named = comments.filter_map(|comment| {
        let words = match comment.strip_prefix("!tex") {
            Some(rest) => {
                let (name, value) = rest.split_once('=')?;
                name.contains("program").then_some(value)?
            }
            None => ["arara:", "tex-engine:"]
                .iter()
                .find_map(|start| comment.strip_prefix(start))?,
        };
        Engine::named(words)
    });
    named.next()
}

/// The options a LaTeX file gives its class: `uplatex, dvipdfmx`. `None`
/// for one that begins with no class.
fn class_options(source: &str) -> Option<String> {
    let reading = Reading::new(source);
    let options = reading.arguments(reading.class()?).option();
    Some(options.map_or(String::new(), |group| {
        reading.inside(group).to_ascii_lowercase()
    }))
}

/// The compiler the document of `parts` is written for, its main file
/// first among them.
fn engine(parts: &[Part]) -> Known {
    let Some(main) = parts.first() else {
        return Known::Usual;
    };
    if let Some(engine) = named_by_comment(&main.source) {
        return Known::Said(engine);
    }
    // (The class may be in a file of settings.)
    let options = parts
        .iter()
        .find_map(|part| class_options(&part.source))
        .unwrap_or_default();
    let words = options.split(',').map(str::trim);
    if let Some(engine) = words.filter_map(Engine::named).next() {
        return Known::Said(engine);
    }
    let loaded: HashSet<String> = parts
        .iter()
        .flat_map(|part| &part.loads)
        .filter_map(|module| {
            let name = [PACKAGE, CLASS].iter().find_map(|m| module.strip_prefix(m));
            // (`cls/sjtuthesis` is the project's own copy of it.)
            Some(name?.rsplit('/').next()?.to_ascii_lowercase())
        })
        .collect();
    let loads = |names: &[&str]| names.iter().any(|name| loaded.contains(*name));
    let says = |words: &[&str]| {
        let mut sources = parts.iter().map(|part| part.source.as_str());
        sources.any(|source| words.iter().any(|word| source.contains(word)))
    };
    if loads(FOR_LUA) || says(&["\\directlua", "\\RequireLuaTeX"]) {
        Known::Needed(Engine::Lua)
    } else if loads(FOR_XE) || says(&["\\RequireXeTeX", "\\XeTeXlinebreaklocale"]) {
        Known::Needed(Engine::Xe)
    } else if let Some(class) = FOR_PTEX.iter().find(|name| loaded.contains(**name)) {
        let up = class.starts_with('u');
        Known::Needed(Engine::Ptex { up })
    } else {
        Known::Usual
    }
}

/// Whether latexmk's settings `text` say what makes the PDF: `$pdf_mode =
/// 5;`.
fn sets_mode(text: &str) -> bool {
    let set = |line: &str| {
        let (before, rest) = line.split_once("$pdf_mode")?;
        let value = rest.trim_start().strip_prefix('=')?.trim_start();
        (!before.contains('#') && value.starts_with(|c: char| ('1'..='5').contains(&c)))
            .then_some(())
    };
    text.lines().any(|line| set(line).is_some())
}

/// Whether one of latexmk's settings files says what makes the PDF.
fn any_sets_mode(files: &[PathBuf]) -> bool {
    files
        .iter()
        .filter_map(|file| crate::statefile::read_capped(file, 1 << 20))
        .any(|text| sets_mode(&text))
}

/// What latexmk is told of the compiler: nothing where its settings, the
/// project's or the reader's own, say better.
fn latexmk_mode(known: Known, folder: &Path, home: Option<&Path>) -> Vec<String> {
    let of_project = || any_sets_mode(&[folder.join("latexmkrc"), folder.join(".latexmkrc")]);
    let of_reader = || {
        let files = home.map(|home| {
            let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
            let config = config.filter(|dir| dir.is_absolute());
            let config = config.unwrap_or_else(|| home.join(".config"));
            [
                home.join(".latexmkrc"),
                config.join("latexmk").join("latexmkrc"),
            ]
        });
        files.is_some_and(|files| any_sets_mode(&files))
    };
    match known {
        Known::Said(engine) => engine.to_latexmk(),
        Known::Needed(engine) if !of_project() => engine.to_latexmk(),
        Known::Usual if !of_project() && !of_reader() => Engine::Pdf.to_latexmk(),
        _ => Vec::new(),
    }
}

/// The pictures a LaTeX file shows, as it names them: with no extension, as
/// a rule.
fn pictures(source: &str) -> impl Iterator<Item = &str> {
    const SHOWS: &str = "\\includegraphics";
    source.match_indices(SHOWS).filter_map(|(at, _)| {
        let rest = source[at + SHOWS.len()..].trim_start_matches('*');
        let rest = match rest.trim_start().strip_prefix('[') {
            Some(options) => &options[options.find(']')? + 1..],
            None => rest,
        };
        let (name, _) = rest.trim_start().strip_prefix('{')?.split_once('}')?;
        Some(name.trim())
    })
}

/// The folder a LaTeX document is compiled in, from where what it takes in,
/// shows and cites is found: the main file's, as a rule — or one above it,
/// where more is found from there, or as much and latexmk's settings are
/// kept there.
fn compiled_in(root: &Path, main: &Part) -> PathBuf {
    let mut names: Vec<String> = Vec::new();
    for module in &main.loads {
        match module.strip_prefix(BIBLIOGRAPHY) {
            Some(works) => names.push(format!("{}.bib", works.trim_end_matches(".bib"))),
            None if module.starts_with(PACKAGE) || module.starts_with(CLASS) => {}
            None => names.extend(latex_name(module)),
        }
    }
    let shown: Vec<&str> = pictures(&main.source).collect();
    let found = |dir: &Path| {
        let shows = |name: &&&str| {
            ["", ".pdf", ".png", ".jpg", ".jpeg", ".eps"]
                .iter()
                .any(|end| dir.join(format!("{name}{end}")).is_file())
        };
        let files = names.iter().filter(|name| dir.join(name).is_file());
        let settings = [".latexmkrc", "latexmkrc"];
        let settings = settings.iter().any(|name| dir.join(name).is_file());
        (files.count() + shown.iter().filter(shows).count(), settings)
    };
    let mut best: Option<((usize, bool), &Path)> = None;
    for dir in folders(root, &main.path) {
        let found = found(dir);
        if best.is_none_or(|(most, _)| found > most) {
            best = Some((found, dir));
        }
    }
    best.map_or(root, |(_, dir)| dir).to_path_buf()
}

/// Where LaTeX and BibTeX look for files, beside the folder the document is
/// compiled in: those above it that hold a class, a package or a chapter
/// the document names, and that folder does not — a class at the project's
/// root, of the examples in a folder of their own.
fn inputs(root: &Path, folder: &Path, parts: &[Part]) -> Vec<(String, String)> {
    let above: Vec<&Path> = folder
        .ancestors()
        .skip(1)
        .take_while(|dir| dir.starts_with(root))
        .collect();
    let names: BTreeSet<String> = parts
        .iter()
        .flat_map(|part| &part.loads)
        .filter_map(|module| match module.strip_prefix(BIBLIOGRAPHY) {
            Some(name) => Some(format!("{}.bib", name.strip_suffix(".bib").unwrap_or(name))),
            None => latex_name(module),
        })
        .filter(|name| !folder.join(name).is_file())
        .collect();
    let holds = |dir: &&Path| names.iter().any(|name| dir.join(name).is_file());
    let dirs: Vec<PathBuf> = above
        .into_iter()
        .filter(holds)
        .map(Path::to_path_buf)
        .collect();
    if dirs.is_empty() {
        return Vec::new();
    }
    ["TEXINPUTS", "BIBINPUTS", "BSTINPUTS"]
        .iter()
        .filter_map(|name| {
            // The reader's own after them, and, where the last is nothing,
            // the folders of the distribution.
            let own = std::env::var_os(name).unwrap_or_default();
            let paths = [PathBuf::from(".")]
                .into_iter()
                .chain(dirs.iter().cloned())
                .chain(std::env::split_paths(&own).filter(|path| !path.as_os_str().is_empty()))
                .chain([PathBuf::new()]);
            let paths = std::env::join_paths(paths).ok()?;
            Some((name.to_string(), paths.into_string().ok()?))
        })
        .collect()
}

/// `file` as a command run in `folder` names it.
fn named_in(folder: &Path, file: &Path) -> String {
    let Ok(rel) = file.strip_prefix(folder) else {
        return file.to_string_lossy().into_owned();
    };
    let name = rel.to_string_lossy().replace('\\', "/");
    match name.starts_with('-') {
        true => format!("./{name}"),
        false => name,
    }
}

/// latexmk, where it can run: MiKTeX's needs a Perl Windows does not have.
fn latexmk(with: With<'_>) -> Option<PathBuf> {
    let found = with.tool("latexmk")?;
    let of_miktex = found
        .to_string_lossy()
        .to_ascii_lowercase()
        .contains("miktex");
    (!of_miktex || with.tool("perl").is_some()).then_some(found)
}

fn latex(
    file: &Path,
    parts: &[Part],
    with: With<'_>,
    said: &mut dyn FnMut(&str, bool),
) -> Result<(RunEnd, Left, PathBuf), String> {
    let main = parts
        .first()
        .filter(|part| part.path == file)
        .ok_or_else(|| format!("{rel} could not be read", rel = named_in(with.root, file)))?;
    let folder = match with.given.cwd {
        Some(given) => given.to_path_buf(),
        None => compiled_in(with.root, main),
    };
    let known = engine(parts);
    let name = named_in(&folder, file);
    // TeX breaks its lines at the 79th letter, a path in two.
    let mut env = vec![("max_print_line".into(), "1000".into())];
    env.extend(inputs(with.root, &folder, parts));
    let command = |program: PathBuf, args: Vec<String>| JsCommand {
        program,
        args,
        cwd: folder.clone(),
        env: env.clone(),
    };
    if let Some(latexmk) = latexmk(with) {
        type Ran = (RunEnd, Option<Left>);
        let run = |again: bool, said: &mut dyn FnMut(&str, bool)| -> Result<Ran, String> {
            let mut args = latexmk_mode(known, &folder, crate::home_dir().as_deref());
            // On past an error: what is left to do of a document with one
            // missing reference is most of it.
            for arg in ["-f", "-interaction=nonstopmode", "-file-line-error"] {
                args.push(arg.into());
            }
            if again {
                args.push("-g".into());
            }
            args.extend(with.given.args.iter().cloned());
            args.push(name.clone());
            let mut heard = Heard::new(said);
            let end = with.run(command(latexmk.clone(), args), &mut |line, stderr| {
                heard.line(line, stderr)
            })?;
            // (Nothing was said, so nothing is said twice.)
            if heard.hushed() && !again {
                return Ok((end, None));
            }
            Ok((end.clone(), Some(heard.end(end == RunEnd::Exited(0)))))
        };
        // With nothing changed since a run that failed, latexmk only says
        // so: the errors are asked for again.
        return match run(false, said)? {
            (end, Some(left)) => Ok((end, left, folder.clone())),
            (RunEnd::Stopped, None) => Ok((RunEnd::Stopped, Left::default(), folder.clone())),
            (RunEnd::Exited(_), None) => {
                let (end, left) = run(true, said)?;
                Ok((end, left.unwrap_or_default(), folder.clone()))
            }
        };
    }
    let engine = match known {
        Known::Said(engine) | Known::Needed(engine) => engine,
        Known::Usual => Engine::Pdf,
    };
    if let Some(program) = with.tool(engine.program()) {
        let (end, left) = passes(engine, program, &name, &command, with, said)?;
        return Ok((end, left, folder));
    }
    if let Some(tectonic) = with.tool("tectonic") {
        let mut args = with.given.args.to_vec();
        args.push(name.clone());
        said(&format!("tectonic {name}"), false);
        let mut left = Left::default();
        let end = with.run(command(tectonic, args), &mut |line, _| {
            // ("note: Writing `main.pdf` (8.87 KiB)")
            let wrote = line
                .split_once("Writing `")
                .and_then(|(_, rest)| rest.split_once('`'));
            if let Some((file, _)) = wrote.filter(|(file, _)| file.ends_with(".pdf")) {
                left.file = Some(file.to_string());
            }
            said(line, line.contains("error:"));
        })?;
        return Ok((end, left, folder));
    }
    // One of TeX's programs is here, and not the one this document needs.
    let others = ["pdflatex", "xelatex", "lualatex"];
    match others.iter().any(|name| with.tool(name).is_some()) {
        true => Err(format!(
            "{other} wasn't found here.",
            other = engine.program()
        )),
        false => Err("LaTeX wasn't found here. Install TeX Live, MiKTeX or Tectonic.".into()),
    }
}

/// A document compiled with no latexmk: the compiler twice, the second time
/// with the references the first wrote down; the bibliography's program
/// after the first, where the document has one, and two more for it; again
/// while it asks to be.
fn passes(
    engine: Engine,
    program: PathBuf,
    name: &str,
    command: &dyn Fn(PathBuf, Vec<String>) -> JsCommand,
    with: With<'_>,
    said: &mut dyn FnMut(&str, bool),
) -> Result<(RunEnd, Left), String> {
    let stem = Path::new(name).file_stem().unwrap_or_default();
    let stem = stem.to_string_lossy().into_owned();
    let mut heard = Heard::new(said);
    let run = |heard: &mut Heard<'_>, program: PathBuf, args: Vec<String>| {
        let called = program.file_stem().unwrap_or_default().to_string_lossy();
        heard.step(&format!("{called} {}", args.join(" ")));
        with.run(command(program, args), &mut |line, stderr| {
            heard.line(line, stderr)
        })
    };
    let mut end = RunEnd::Exited(0);
    let mut least = 2;
    let mut pass = 0;
    while pass < least || (pass < MOST_PASSES && heard.asks_again()) {
        let mut args: Vec<String> = ["-interaction=nonstopmode", "-file-line-error"]
            .map(String::from)
            .to_vec();
        args.extend(with.given.args.iter().cloned());
        args.push(name.to_string());
        end = run(&mut heard, program.clone(), args)?;
        if end == RunEnd::Stopped {
            return Ok((end, Left::default()));
        }
        if pass == 0 {
            let folder = command(PathBuf::new(), Vec::new()).cwd;
            let beside = |extension: &str| folder.join(format!("{stem}.{extension}"));
            let cites = crate::statefile::read_capped(&beside("aux"), LONGEST_PART)
                .is_some_and(|aux| aux.contains("\\bibdata{"));
            let of_works = match beside("bcf").is_file() {
                true => Some("biber"),
                false => cites.then_some(match engine {
                    Engine::Ptex { up: true } => "upbibtex",
                    Engine::Ptex { up: false } => "pbibtex",
                    _ => "bibtex",
                }),
            };
            if let Some(tool) = of_works.and_then(|name| with.tool(name)) {
                if run(&mut heard, tool, vec![stem.clone()])? == RunEnd::Stopped {
                    return Ok((RunEnd::Stopped, Left::default()));
                }
                least = 3;
            }
        }
        pass += 1;
    }
    if matches!(engine, Engine::Ptex { .. })
        && let Some(tool) = with.tool("dvipdfmx")
    {
        let made = run(&mut heard, tool, vec![stem.clone()])?;
        if made != RunEnd::Exited(0) {
            end = made;
        }
    }
    let well = end == RunEnd::Exited(0);
    Ok((end, heard.end(well)))
}

// --- Typst ---

/// What the files of a Typst document name from its root: `/img/a.svg`.
fn named_from_root(parts: &[Part]) -> BTreeSet<&str> {
    let mut names = BTreeSet::new();
    for part in parts {
        for (at, _) in part.source.match_indices("\"/") {
            let rest = &part.source[at + 2..];
            let name = &rest[..rest.find(['"', '\n']).unwrap_or(0)];
            if !name.is_empty() && !name.starts_with('/') {
                names.insert(name);
            }
        }
    }
    names
}

/// The root Typst is given: the project's, from where every file of it can
/// be read — or the folder under it that holds what the document names from
/// its root (a document in a folder of its own, compiled there).
fn typst_root(root: &Path, file: &Path, parts: &[Part]) -> PathBuf {
    let names = named_from_root(parts);
    let held = |dir: &Path| names.iter().filter(|name| dir.join(name).exists()).count();
    let mut dirs: Vec<&Path> = folders(root, file).collect();
    dirs.reverse();
    let mut best: Option<(usize, &Path)> = None;
    for dir in dirs {
        let held = held(dir);
        if best.is_none_or(|(most, _)| held > most) {
            best = Some((held, dir));
        }
    }
    best.map_or(root, |(_, dir)| dir).to_path_buf()
}

/// The folders of fonts a Typst document is written with, kept in its
/// project: Typst looks in the system's alone.
fn typst_fonts(root: &Path, file: &Path) -> Vec<PathBuf> {
    let has_fonts = |dir: &PathBuf| {
        std::fs::read_dir(dir).is_ok_and(|files| {
            files.flatten().take(200).any(|file| {
                let name = file.file_name().to_string_lossy().to_ascii_lowercase();
                [".otf", ".ttf", ".ttc", ".otc"]
                    .iter()
                    .any(|end| name.ends_with(end))
            })
        })
    };
    folders(root, file)
        .flat_map(|dir| ["fonts", "font", "assets/fonts"].map(|name| dir.join(name)))
        .filter(has_fonts)
        .collect()
}

/// What compiles a Typst document here: the reader's `typst`, else the
/// language server they chose or Clew installed, and whether it is `typst`.
fn typst_program(with: With<'_>) -> Option<(PathBuf, bool)> {
    use crate::lsp::{config::ProjectLspConfig, store};
    if let Some(typst) = with.tool("typst") {
        return Some((typst, true));
    }
    let server = ProjectLspConfig::default().resolve_with("typst", with.choices)?;
    match store::locate_on(&server, Some(with.search)) {
        store::Located::Ready(program) => Some((program, false)),
        _ => None,
    }
}

fn typst(
    file: &Path,
    parts: &[Part],
    with: With<'_>,
    said: &mut dyn FnMut(&str, bool),
) -> Result<(RunEnd, Left, PathBuf), String> {
    let beside = file.parent().unwrap_or(with.root).to_path_buf();
    let folder = with.given.cwd.map_or(beside.clone(), Path::to_path_buf);
    let Some((program, own)) = typst_program(with) else {
        return Err("Typst wasn't found here. Install it from typst.app.".into());
    };
    let name = named_in(&folder, file);
    let mut args: Vec<String> = Vec::new();
    if own && crate::spawn::colours_wanted() {
        args.extend(["--color".into(), "always".into()]);
    }
    args.push("compile".into());
    // The reader's own say on each comes first.
    let set = |option: &str, variable: &str| {
        let given = with.given;
        given.args.iter().any(|arg| arg.starts_with(option))
            || given.env.iter().any(|(name, _)| name == variable)
    };
    if !set("--root", "TYPST_ROOT") {
        let root = typst_root(with.root, file, parts);
        args.extend(["--root".into(), root.to_string_lossy().into_owned()]);
    }
    if !set("--font-path", "TYPST_FONT_PATHS") {
        for fonts in typst_fonts(with.root, file) {
            args.extend(["--font-path".into(), fonts.to_string_lossy().into_owned()]);
        }
    }
    args.push(name.clone());
    // (After the file: the first of them may be the output's name.)
    args.extend(with.given.args.iter().cloned());
    said(&format!("typst compile {name}"), false);
    let command = JsCommand {
        program,
        args,
        cwd: folder.clone(),
        env: Vec::new(),
    };
    let end = with.run(command, &mut |line, _| {
        // (Its colours say what is an error.)
        said(line, line.starts_with("error:"));
    })?;
    let named = with.given.args.iter().rfind(|arg| arg.ends_with(".pdf"));
    let left = Left {
        // Beside the source, wherever it is run.
        file: match named {
            Some(name) => Some(name.clone()),
            None => Some(beside.join(file.file_stem().unwrap_or_default()))
                .map(|made| format!("{}.pdf", made.to_string_lossy())),
        },
        ..Default::default()
    };
    Ok((end, left, folder))
}

#[cfg(test)]
mod tests;
