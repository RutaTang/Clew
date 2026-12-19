//! The weak spots of a project's documents: what a text refers to and
//! nothing is, what it names twice, its longest proofs, and the notes left
//! in it. The compiler says the first two too, of one document and once it
//! is compiled; here they are by the passage they stand in.
//!
//! A name is said to be nothing's only where all that could make it is
//! read: a file the document takes in and the project has not — a table a
//! script writes — may hold the label, and a list of works kept elsewhere
//! the work. Typst's are left to its compiler, which stops at one.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use tree_sitter::{Node, Tree};

use super::{Measured, Risk, Spot, comments, judge, markers, measure};
use crate::highlight::{self, Lang};
use crate::latex::read::{Defines, Piece, Reading};
use crate::latex::{self, BIBLIOGRAPHY, CLASS, Commands, PACKAGE, PERHAPS};
use crate::passages::{self, Document, Lines, Names, Within, kind, order};

/// A document's file, read.
struct File<'a> {
    rel: &'a str,
    source: &'a str,
    lang: Lang,
    document: Document,
    /// The pieces of a LaTeX one.
    reading: Option<Reading<'a>>,
    /// A Typst one's.
    tree: Option<Tree>,
}

/// What is found at a byte of a file.
enum Found {
    Risk(Risk),
    /// So many notes left in a comment.
    Notes(usize),
}

/// What is found in a file, by its bytes.
type Finds = Vec<(usize, Found)>;

/// The weak spots of the documents among `files` (each its path, its text
/// and its language). `whole`: they are all there are — with one unread, a
/// name nothing here makes may be that one's.
pub fn document_spots(files: &[(String, String, &'static str)], whole: bool) -> Vec<Spot> {
    let files: Vec<File> = files
        .iter()
        .filter_map(|(rel, source, lang)| File::read(rel, source, lang))
        .collect();
    let mut finds: Vec<Finds> = Vec::new();
    let notes = commands_for_notes(&files);
    for file in &files {
        finds.push(file.notes(&notes));
    }
    let project = Project::of(&files);
    if whole {
        project.undefined(&mut finds);
    }
    project.twice(&mut finds);
    // A paper's folder has its publisher's class in it, and packages
    // brought along: their notes are their authors'.
    let styles = files.iter().filter(|file| file.is_style()).count();
    let of_styles = styles * 2 > files.len();
    files
        .iter()
        .zip(finds)
        .filter(|(file, _)| !file.is_of_others() && (of_styles || !file.is_style()))
        .flat_map(|(file, finds)| file.spots(finds))
        .collect()
}

/// The commands that leave a note in a text, as the packages name them.
const NOTES: &[&str] = &[
    "todo",
    "Todo",
    "TODO",
    "todoin",
    "todoinline",
    "missingfigure",
    "fixme",
    "Fixme",
    "FIXME",
    "fxnote",
    "fxwarning",
    "fxerror",
    "fxfatal",
    "XXX",
];

/// [`NOTES`], and the project's own made of them: `\newcommand{\anna}[1]
/// {\todo[color=green]{#1}}`.
fn commands_for_notes<'a>(files: &[File<'a>]) -> HashSet<&'a str> {
    let mut out: HashSet<&str> = NOTES.iter().copied().collect();
    let readings = files.iter().filter_map(|file| file.reading.as_ref());
    for reading in readings {
        for definition in &reading.definitions {
            let mut body = definition.body.clone();
            let leaves_one = body.any(|at| NOTES.contains(&reading.command(at)));
            if definition.defines == Defines::Command && leaves_one {
                let name = &reading.source[definition.name.clone()];
                out.insert(name.trim_start_matches('\\'));
            }
        }
    }
    out
}

impl<'a> File<'a> {
    fn read(rel: &'a str, source: &'a str, lang: &str) -> Option<File<'a>> {
        let lang = Lang::from_key(lang).filter(|lang| lang.is_document())?;
        let (document, reading, tree) = match lang {
            Lang::Typst => {
                let tree = highlight::parse(source, lang)?;
                (passages::read(source, &tree, lang), None, Some(tree))
            }
            Lang::Bibtex => (latex::bibliography(source), None, None),
            _ => (latex::document(source), Some(Reading::new(source)), None),
        };
        Some(File {
            rel,
            source,
            lang,
            document,
            reading,
            tree,
        })
    }

    fn is_style(&self) -> bool {
        let end = self.rel.rsplit('.').next().unwrap_or_default();
        self.lang == Lang::Latex && !matches!(end, "tex" | "ltx" | "latex" | "bbl")
    }

    /// Not the project's own writing: a list of works BibTeX made, a
    /// package brought along, what tests one. (A `spec/` of documents is
    /// what they specify.)
    fn is_of_others(&self) -> bool {
        let rel = self.rel.replace("spec/", "");
        self.rel.ends_with(".bbl")
            || super::is_test_path(&rel)
            || super::is_vendored_path(self.rel)
            || crate::stats::is_build_output(self.rel, self.source.as_bytes())
    }

    fn lists_works(&self) -> bool {
        self.document.passages.iter().any(|p| p.kind == kind::WORK)
    }

    /// The notes left in the file: in its comments, and by the commands
    /// that leave one in the text.
    fn notes(&self, commands: &HashSet<&str>) -> Finds {
        let mut out = Finds::new();
        if let Some(reading) = &self.reading {
            for (at, token) in reading.tokens.iter().enumerate() {
                let notes = match token.piece {
                    Piece::Comment => markers(&self.source[token.start..token.end]),
                    Piece::Command => {
                        let leaves = commands.contains(reading.command(at));
                        usize::from(leaves && !reading.in_definition(at))
                    }
                    _ => 0,
                };
                if notes > 0 {
                    out.push((token.start, Found::Notes(notes)));
                }
            }
        } else if let Some(tree) = &self.tree {
            comments(tree.root_node(), &mut |node| {
                let notes = markers(&self.source[node.byte_range()]);
                if notes > 0 {
                    out.push((node.start_byte(), Found::Notes(notes)));
                }
            });
            let called = self.document.references.iter();
            let left = called.filter(|r| r.names == Names::Command && NOTES.contains(&&*r.name));
            out.extend(left.map(|r| (r.at, Found::Notes(1))));
        }
        out
    }

    /// What was found in the file, by the passage it stands in, and its
    /// longest proofs and functions: a spot each, at the first of what was
    /// found — a section may be pages long — and a long proof at its start.
    fn spots(&self, mut finds: Finds) -> Vec<Spot> {
        #[derive(Default)]
        struct Of {
            measured: Measured,
            lines: Option<(usize, usize)>,
            length: usize,
        }
        finds.sort_by_key(|(at, _)| *at);
        let lines = Lines::of(self.source);
        let all = &self.document.passages;
        let mut within = Within::new(all, |p| {
            passages::textual(p.kind).is_some() || matches!(p.kind, "function" | kind::WORK)
        });
        let mut spots: BTreeMap<Option<usize>, Of> = BTreeMap::new();
        for (at, found) in finds {
            let of = spots.entry(within.at(at)).or_default();
            let line = lines.at(at);
            of.lines = Some((of.lines.map_or(line, |(first, _)| first), line));
            let measured = &mut of.measured;
            match found {
                Found::Notes(notes) => measured.markers += notes,
                Found::Risk(risk) => {
                    match measured.risks.iter_mut().find(|(known, _)| *known == risk) {
                        Some((_, count)) => *count += 1,
                        None => measured.risks.push((risk, 1)),
                    }
                }
            }
        }
        for (i, passage) in all.iter().enumerate() {
            if !matches!(passage.kind, kind::PROOF | kind::THEOREM | "function") {
                continue;
            }
            let first = lines.at(passage.start);
            let last = lines.last(passage.start, passage.end);
            let length = (last + 1).saturating_sub(first);
            let code = match passage.kind {
                "function" => self.code(passage),
                _ => Measured::default(),
            };
            if judge(length, &code).0 > 0 {
                let of = spots.entry(Some(i)).or_default();
                of.length = length;
                of.lines = Some((first, last));
                of.measured.depth = code.depth;
                of.measured.branches = code.branches;
                of.measured.risks.extend(code.risks);
            }
        }
        spots
            .into_iter()
            .map(|(passage, of)| {
                let (score, reasons) = judge(of.length, &of.measured);
                let (line, end_line) = of.lines.unwrap_or((1, 1));
                let passage = passage.map(|i| &all[i]);
                Spot {
                    rel: self.rel.to_string(),
                    name: passage.map_or_else(String::new, |p| p.name.clone()),
                    kind: passage.map_or_else(String::new, |p| p.kind.to_string()),
                    line,
                    end_line,
                    score,
                    reasons,
                }
            })
            .collect()
    }

    /// What the code of the Typst function `passage` says of it, its notes
    /// aside: they are found already.
    fn code(&self, passage: &passages::Passage) -> Measured {
        let node = self.tree.as_ref().and_then(|tree| {
            let last = passage.end.saturating_sub(1).max(passage.start);
            tree.root_node()
                .descendant_for_byte_range(passage.start, last)
        });
        let Some(node) = node else {
            return Measured::default();
        };
        let mut out = measure(node, self.source, self.lang);
        out.markers = 0;
        flow(node, 0, &mut out);
        out
    }
}

/// Counts the decisions of Typst code under `node`, which is `depth` of them
/// deep already, and the deepest they nest.
fn flow(node: Node, depth: usize, out: &mut Measured) {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        let mut inner = depth;
        match child.kind() {
            "conditional" | "for_loop" | "while_loop" => {
                out.branches += 1;
                // (An `else if` is as deep as its `if`.)
                if child.kind() != "conditional" || node.kind() != "conditional" {
                    inner += 1;
                    out.depth = out.depth.max(inner);
                }
            }
            "and" | "or" => out.branches += 1,
            _ => {}
        }
        flow(child, inner, out);
    }
}

/// The LaTeX files of a project and the documents they make.
struct Project<'f, 'a> {
    files: &'f [File<'a>],
    /// Each file nothing else takes in, or with a class of its own, and all
    /// it takes in.
    whole: Vec<Whole>,
}

/// A document, by the files it is made of.
struct Whole {
    files: Vec<usize>,
    /// Those of them that are in it however it is compiled.
    always: Vec<usize>,
    /// It takes in a file the project has not, or one named as it runs.
    open: bool,
    /// The lists of works it names are all here, and there is one.
    listed: bool,
}

/// What a LaTeX file loads of the project's.
#[derive(Default)]
struct Loads {
    /// What it takes in as its own text, and whether it always does: not in
    /// one branch of a condition.
    text: Vec<(usize, bool)>,
    /// Its class and its packages.
    styles: Vec<usize>,
    /// See [`Whole::open`].
    open: bool,
    /// It names a list of works, or has one itself.
    lists: bool,
    /// It names a list the project has not, or has empty: kept elsewhere.
    unlisted: bool,
    /// It has a class: a document begins with it.
    begins: bool,
}

impl Loads {
    /// What `file`, one of `files`, loads; `found` is the place among them
    /// of the one a name and its extension mean.
    fn of(files: &[File], file: &File, found: impl Fn(&str, &str) -> Option<usize>) -> Loads {
        let mut out = Loads::default();
        let Some(reading) = &file.reading else {
            return out;
        };
        for at in 0..reading.tokens.len() {
            let name = reading.command(at);
            // (Labels of another document, by its own names.)
            out.open |= name == "externaldocument";
            let file = matches!(
                name,
                "input" | "include" | "subfile" | "import" | "subimport"
            );
            let works = matches!(name, "bibliography" | "addbibresource" | "addglobalbib");
            if !(file || works) || reading.in_definition(at) {
                continue;
            }
            let mut arguments = reading.arguments(at);
            arguments.option();
            // `\input{\jobname-table}`: which file, its run says.
            if arguments
                .short()
                .is_some_and(|group| reading.inside(group).contains('\\'))
            {
                out.open |= file;
                out.unlisted |= works;
            }
        }
        out.lists = file.lists_works();
        let always: HashSet<String> = latex::loaded(reading)
            .into_iter()
            .filter(|loaded| stands_plainly(reading, loaded.at))
            .map(|loaded| loaded.module)
            .collect();
        for import in &file.document.imports {
            let module = import.module.as_str();
            if let Some(name) = module.strip_prefix(BIBLIOGRAPHY) {
                match found(name, ".bib") {
                    Some(list) if files[list].lists_works() => out.lists = true,
                    Some(_) => out.unlisted = true,
                    None => out.unlisted |= !latex::is_distributed(name),
                }
            } else if let Some(name) = module.strip_prefix(CLASS) {
                out.begins = true;
                out.styles.extend(found(name, ".cls"));
            } else if let Some(name) = module.strip_prefix(PACKAGE) {
                out.styles.extend(found(name, ".sty"));
            } else if let Some(name) = order::taken_in(module, Lang::Latex) {
                match found(name, ".tex") {
                    Some(other) => out.text.push((other, always.contains(module))),
                    // (One a project's own command names is perhaps none.)
                    None => {
                        out.open |= !module.starts_with(PERHAPS) && !latex::is_distributed(name);
                    }
                }
            }
        }
        out
    }
}

impl<'f, 'a> Project<'f, 'a> {
    fn of(files: &'f [File<'a>]) -> Project<'f, 'a> {
        let mut places: HashMap<&Path, usize> = HashMap::new();
        let mut called: HashMap<&str, Vec<PathBuf>> = HashMap::new();
        for (i, file) in files.iter().enumerate() {
            places.insert(Path::new(file.rel), i);
            let name = file.rel.rsplit('/').next().unwrap_or(file.rel);
            called
                .entry(name)
                .or_default()
                .push(PathBuf::from(file.rel));
        }
        let loads: Vec<Loads> = files
            .iter()
            .map(|file| {
                Loads::of(files, file, |name, extension| {
                    let found = latex::file_named(
                        name,
                        extension,
                        Path::new(file.rel),
                        Path::new(""),
                        |file| places.contains_key(file),
                        |name| called.get(name).map_or(&[], Vec::as_slice),
                    )?;
                    places.get(found.as_path()).copied()
                })
            })
            .collect();
        let taken: HashSet<usize> = loads
            .iter()
            .flat_map(|loads| loads.text.iter().map(|(file, _)| *file))
            .collect();
        let whole = (0..files.len())
            .filter(|i| files[*i].reading.is_some() && (loads[*i].begins || !taken.contains(i)))
            .map(|main| Whole::of(main, &loads))
            .collect();
        Project { files, whole }
    }

    fn readings(&self) -> impl Iterator<Item = (usize, &'f Reading<'a>)> + use<'f, 'a> {
        let files = self.files.iter().enumerate();
        files.filter_map(|(i, file)| Some((i, file.reading.as_ref()?)))
    }

    /// The references to what nothing is, and the citations of works on no
    /// list. Of the commands that LaTeX and its packages refer by: what a
    /// project's own (`\figref{overview}`) is given is not always the name.
    fn undefined(&self, finds: &mut [Finds]) {
        let own: HashSet<&str> = self
            .readings()
            .flat_map(|(_, reading)| {
                let definitions = reading.definitions.iter();
                definitions.map(|d| reading.source[d.name.clone()].trim_start_matches('\\'))
            })
            .collect();
        let labels = self.labels(&own);
        let works = self.works();
        // Whether each file's documents are all read, for their labels and
        // for their works.
        let mut sure = vec![(true, true); self.files.len()];
        for whole in &self.whole {
            for &file in &whole.files {
                let (labels, works) = &mut sure[file];
                *labels &= !whole.open;
                *works &= whole.listed;
            }
        }
        for (i, file) in self.files.iter().enumerate() {
            let (all_labels, all_works) = sure[i];
            for reference in &file.document.references {
                let name = reference.name.as_str();
                if name.contains(char::is_whitespace) {
                    continue;
                }
                let risk = match reference.names {
                    Names::Label => Risk::UndefinedReference,
                    Names::Work => Risk::UndefinedCitation,
                    Names::Command => continue,
                };
                let sure = match &file.reading {
                    Some(reading) => {
                        let by = command_around(reading, reference.at);
                        !own.contains(by)
                            && match risk {
                                Risk::UndefinedReference => all_labels && REFERS.contains(&by),
                                _ => all_works,
                            }
                    }
                    // A work that says it is a part of another.
                    None => file.lang == Lang::Bibtex,
                };
                let there = match risk {
                    Risk::UndefinedReference => labels.have(name),
                    _ => works.contains(&name.to_lowercase()),
                };
                if sure && !there {
                    finds[i].push((reference.at, Found::Risk(risk)));
                }
            }
        }
    }

    /// The labels there are, and what may make more.
    fn labels(&self, own: &HashSet<&str>) -> Labels {
        let mut labels = Labels::default();
        let sources = || self.readings().map(|(_, reading)| reading.source);
        // By a command of the project's own: `\newcommand{\sect}[2]
        // {\section{#1}\label{#2}}`, a box of `\newtcbtheorem`.
        let makes_labels = self.readings().any(|(_, reading)| {
            let made = reading.definitions.iter().any(|d| {
                let body = &reading.source[reading.span(&d.body)];
                body.contains("label") && body.contains('#')
            });
            let boxed = |at: usize| reading.command(at).contains("newtcbtheorem");
            made || (0..reading.tokens.len()).any(boxed)
        });
        let commands = makes_labels.then(|| Commands::of(sources()));
        for (i, reading) in self.readings() {
            let of = &self.files[i].document.labels;
            labels
                .made
                .extend(of.iter().map(|label| label.name.clone()));
            // `[label=lst:main]`, wherever options are read.
            labels.made.extend(labels_in_options(reading.source));
            let Some(commands) = &commands else { continue };
            let expanded = commands.expand(reading.source);
            let of = crate::latex::document(&expanded).labels;
            labels.made.extend(of.into_iter().map(|label| label.name));
            for (open, token) in reading.tokens.iter().enumerate() {
                let Some(close) = reading.pair(open).filter(|_| token.piece == Piece::Open) else {
                    continue;
                };
                let inside = &reading.source[token.end..reading.tokens[close].start.max(token.end)];
                if inside.len() > LONGEST_NAME || inside.contains([' ', '\\', '\n', '{']) {
                    continue;
                }
                let by = command_before(reading, open);
                if own.contains(by) || !REFERS.contains(&by) {
                    labels.given.insert(inside.trim().to_string());
                }
            }
        }
        labels
    }

    /// The keys of the works there are, as BibTeX compares them.
    fn works(&self) -> HashSet<String> {
        let mut out = HashSet::new();
        for file in self.files {
            let works = file
                .document
                .passages
                .iter()
                .filter(|p| p.kind == kind::WORK);
            out.extend(works.map(|work| work.name.to_lowercase()));
            if file.lang == Lang::Bibtex {
                // Biblatex's other names of a work.
                for (at, _) in file.source.match_indices("ids") {
                    let rest = file.source[at + 3..].trim_start();
                    let list = rest.strip_prefix('=').map(str::trim_start);
                    if let Some((ids, _)) = list
                        .and_then(|rest| rest.strip_prefix('{'))
                        .and_then(|rest| rest.split_once('}'))
                    {
                        out.extend(ids.split(',').map(|id| id.trim().to_lowercase()));
                    }
                }
            }
        }
        out
    }

    /// The labels a document has twice, and the works a list has twice:
    /// each after the first.
    fn twice(&self, finds: &mut [Finds]) {
        let mut found: HashSet<(usize, usize)> = HashSet::new();
        let plain: Vec<Vec<&passages::Label>> = self
            .files
            .iter()
            .map(|file| match &file.reading {
                Some(reading) => {
                    let labels = file.document.labels.iter();
                    let plain = |label: &&passages::Label| {
                        stands_plainly(reading, token_at(reading, label.at))
                    };
                    labels.filter(plain).collect()
                }
                None => Vec::new(),
            })
            .collect();
        for whole in &self.whole {
            let mut first: HashMap<&str, (usize, usize)> = HashMap::new();
            for &file in &whole.always {
                for label in &plain[file] {
                    let at = *first.entry(&label.name).or_insert((file, label.at));
                    if at != (file, label.at) {
                        found.insert((file, label.at));
                    }
                }
            }
        }
        for (file, at) in found {
            finds[file].push((at, Found::Risk(Risk::DuplicateLabel)));
        }
        for (i, file) in self.files.iter().enumerate() {
            if file.lang != Lang::Bibtex {
                continue;
            }
            let mut seen = HashSet::new();
            for work in &file.document.passages {
                if !seen.insert(work.name.to_lowercase()) {
                    finds[i].push((work.start, Found::Risk(Risk::DuplicateWork)));
                }
            }
        }
    }
}

impl Whole {
    /// The document of the file `main`.
    fn of(main: usize, loads: &[Loads]) -> Whole {
        // The files it reaches by `next`, in the order they are read.
        let reached = |next: &dyn Fn(&Loads) -> Vec<usize>| {
            let mut out = Vec::new();
            let mut seen = HashSet::new();
            let mut left = vec![main];
            while let Some(file) = left.pop() {
                if seen.insert(file) {
                    out.push(file);
                    left.extend(next(&loads[file]).into_iter().rev());
                }
            }
            out
        };
        let always = reached(&|of| {
            let text = of.text.iter().filter(|(_, always)| *always);
            text.map(|(file, _)| *file).collect()
        });
        // (A class or a package may name the list of works.)
        let files = reached(&|of| {
            let text = of.text.iter().map(|(file, _)| *file);
            text.chain(of.styles.iter().copied()).collect()
        });
        let any = |is: fn(&Loads) -> bool| files.iter().any(|&file| is(&loads[file]));
        Whole {
            open: any(|of| of.open),
            listed: any(|of| of.lists) && !any(|of| of.unlisted),
            always,
            files,
        }
    }
}

/// A label's or a work's name is no longer than this.
const LONGEST_NAME: usize = 120;

/// The labels of a project.
#[derive(Default)]
struct Labels {
    made: HashSet<String>,
    /// What commands are given that may make a label of it, where the
    /// project has one that does: `\sect{Introduction}{sec:intro}`.
    given: HashSet<String>,
}

impl Labels {
    fn have(&self, name: &str) -> bool {
        // (Packages that count pages: `\pageref{LastPage}`.)
        let counted = ["LastPage", "TotPages"].iter().any(|of| name.contains(of));
        counted
            || self.made.contains(name)
            || self.given.contains(name)
            // `thm:main` of `\thm{main}`, whose label begins with the kind.
            || name
                .match_indices([':', '-', '_', '/', '.'])
                .any(|(at, _)| self.given.contains(&name[at + 1..]))
    }
}

/// The commands that refer to a label by its name alone.
const REFERS: &[&str] = &[
    "ref",
    "eqref",
    "pageref",
    "autoref",
    "autopageref",
    "nameref",
    "Nameref",
    "titleref",
    "cref",
    "Cref",
    "cpageref",
    "Cpageref",
    "labelcref",
    "labelcpageref",
    "namecref",
    "nameCref",
    "lcnamecref",
    "crefrange",
    "Crefrange",
    "vref",
    "Vref",
    "vpageref",
    "fref",
    "Fref",
    "thref",
    "subref",
    "zcref",
    "hyperref",
];

/// The names given as `label=…` among options: a listing's, a slide's, a
/// theorem's of thmtools.
fn labels_in_options(source: &str) -> impl Iterator<Item = String> + '_ {
    source.match_indices("label").filter_map(|(at, word)| {
        let rest = source[at + word.len()..].trim_start();
        let value = rest.strip_prefix('=')?.trim_start();
        let value = value.trim_start_matches('{');
        let end = value.find([',', ']', '}', '\n', '{', '\\'])?;
        let name = value[..end].trim();
        (!name.is_empty()).then(|| name.to_string())
    })
}

/// The token the byte `at` is in.
fn token_at(reading: &Reading, at: usize) -> usize {
    let after = reading.tokens.partition_point(|t| t.start <= at);
    after.saturating_sub(1)
}

/// The brace or the bracket that opens what token `inner` stands in.
fn opened_before(reading: &Reading, inner: usize) -> Option<usize> {
    let mut at = inner;
    let mut brackets = 0usize;
    while at > 0 {
        at -= 1;
        match reading.tokens[at].piece {
            Piece::Close => at = reading.pair(at)?,
            Piece::BracketClose => brackets += 1,
            Piece::BracketOpen if brackets == 0 => return Some(at),
            Piece::BracketOpen => brackets -= 1,
            Piece::Open => return Some(at),
            _ => {}
        }
    }
    None
}

/// The command whose argument opens at token `open`: past the arguments
/// before it, and a star. Nothing for braces that are none's.
fn command_before<'a>(reading: &Reading<'a>, open: usize) -> &'a str {
    let mut at = open;
    while at > 0 {
        at -= 1;
        match reading.tokens[at].piece {
            Piece::Command => return reading.command(at),
            Piece::Close => match reading.pair(at) {
                Some(other) => at = other,
                None => return "",
            },
            Piece::BracketClose => match opened_before(reading, at) {
                Some(other) if reading.tokens[other].piece == Piece::BracketOpen => at = other,
                _ => return "",
            },
            Piece::Comment => {}
            Piece::Text if matches!(reading.text(at).trim(), "" | "*") => {}
            _ => return "",
        }
    }
    ""
}

/// The command the name at byte `at` is given to.
fn command_around<'a>(reading: &Reading<'a>, at: usize) -> &'a str {
    opened_before(reading, token_at(reading, at)).map_or("", |open| command_before(reading, open))
}

/// Whether token `token`, a label's name or a command that loads, is there
/// however the document is compiled: in no branch of a condition, and given
/// to no command but those that set it where it stands. `\full{… \label{x}
/// …}` beside `\short{… \label{x} …}` is one label.
fn stands_plainly(reading: &Reading, token: usize) -> bool {
    let mut open = opened_before(reading, token);
    while let Some(at) = open {
        let by = command_before(reading, at);
        let sets = matches!(
            by,
            "" | "label"
                | "caption"
                | "captionof"
                | "subcaption"
                | "footnote"
                | "subfloat"
                | "parbox"
                | "ensuremath"
                | "centerline"
        ) || latex::read::is_section(by);
        if !sets {
            return false;
        }
        open = opened_before(reading, at);
    }
    let mut conditions = 0usize;
    for i in 0..token {
        let name = reading.command(i);
        if name == "fi" {
            conditions = conditions.saturating_sub(1);
        } else if is_condition(name) && (i == 0 || reading.command(i - 1) != "newif") {
            conditions += 1;
        }
    }
    conditions == 0
}

/// Whether the command `name` is one of TeX's conditions, up to its `\fi`:
/// not one that is given its branches, `\ifthenelse{…}{…}{…}`.
fn is_condition(name: &str) -> bool {
    const GIVEN: &[&str] = &[
        "ifthenelse",
        "iftoggle",
        "ifbool",
        "ifboolexpr",
        "ifblank",
        "ifstrempty",
        "ifstrequal",
        "ifdef",
        "ifundef",
        "ifcsdef",
        "ifcsundef",
        "ifdefempty",
        "ifdefvoid",
        "ifdefstring",
        "ifnumcomp",
        "ifnumequal",
        "ifnumgreater",
        "ifnumless",
        "ifinlist",
        "iflanguage",
        "ifpackageloaded",
    ];
    name.starts_with("if") && !GIVEN.contains(&name)
}

#[cfg(test)]
mod tests;
