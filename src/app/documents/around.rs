//! The documents of a project, as a page of one of them asks of them
//! ([`clew_core::passages::page::Around`]): what a label is on, which work a
//! key cites, which files define the commands it is written with. Taken from
//! the window's index, and read off its thread.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use clew_core::fs_scan::{MAX_INDEX_FILE_BYTES, read_confined_capped};
use clew_core::highlight::{self, Lang};
use clew_core::latex::{self, Entry};
use clew_core::lsp;
use clew_core::outline;
use clew_core::passages::page::{self, Leads, Place, Taken, own_words};
use clew_core::passages::peek::{self, Made};
use clew_core::passages::{self, Names, Reference, kind, order};
use clew_core::projectcalls::FileCalls;

use super::pointed::picture;
use crate::App;
use crate::app::rpc::AiClient;
use crate::editor::mddoc::{self, Doc};
use crate::formula::Formula;
use crate::graph::imports::Target;
use crate::graph::index::SymbolEntry;
use crate::viewer::Viewer;

/// The project's documents, as the window has read them.
pub(crate) struct Documents {
    root: PathBuf,
    files: BTreeMap<PathBuf, Listed>,
    /// Which of the project's files each of them loads, and which load it.
    loads: HashMap<PathBuf, HashSet<PathBuf>>,
    loaded_by: HashMap<PathBuf, Vec<PathBuf>>,
    /// The files each of them names, by the names it gives them.
    names: HashMap<PathBuf, Vec<(String, PathBuf)>>,
    /// What has been read of them since, kept for the next that asks.
    read: Mutex<Read>,
}

struct Listed {
    symbols: Arc<Vec<SymbolEntry>>,
    calls: Option<Arc<FileCalls>>,
}

#[derive(Default)]
struct Read {
    /// The commands each file is written with.
    made: HashMap<PathBuf, Arc<Made>>,
    /// The works of each bibliography.
    works: HashMap<PathBuf, Arc<Vec<Entry>>>,
}

/// The project's documents, kept for as long as its index says the same of
/// them ([`App::documents`]).
pub struct Kept {
    /// The revisions of the index and of the import graph.
    of: (u64, u64),
    /// The open file the window read itself, and its text.
    open: Option<(PathBuf, Arc<String>)>,
    documents: Arc<Documents>,
}

impl std::fmt::Debug for Kept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Kept")
            .field("of", &self.of)
            .finish_non_exhaustive()
    }
}

/// The text of files, by their paths.
pub(crate) type Sources = HashMap<PathBuf, String>;

/// Where the project's files are read from.
pub(crate) enum Reader {
    /// This computer's disk, under the project's folder.
    Disk(PathBuf),
    /// A remote project's host.
    Host(PathBuf, AiClient),
}

/// How many files are read for one page at most.
const MOST_FILES: usize = 600;

impl Reader {
    /// The text of `files`, of those that have one. (A file read from the
    /// disk is waited for: for the blocking pool, or a task that has one.)
    pub(crate) async fn read(self, files: Vec<PathBuf>) -> Sources {
        let files: Vec<PathBuf> = files.into_iter().take(MOST_FILES).collect();
        match self {
            Reader::Disk(root) => {
                let read = move || {
                    let text = |file: PathBuf| {
                        let text = read_confined_capped(&root, &file, MAX_INDEX_FILE_BYTES)?;
                        Some((file, text))
                    };
                    files.into_iter().filter_map(text).collect()
                };
                tokio::task::spawn_blocking(read).await.unwrap_or_default()
            }
            Reader::Host(root, ai) => {
                let rels = files
                    .iter()
                    .filter_map(|file| file.strip_prefix(&root).ok())
                    .map(clew_core::rel_string)
                    .collect();
                let ai = &ai;
                let ask = move |rels| ai.request(clew_protocol::Request::ReadSources { rels });
                let host = crate::sources::read(rels, ask).await;
                let files = host.files.into_iter();
                files.map(|(rel, text)| (root.join(rel), text)).collect()
            }
        }
    }
}

impl App {
    /// What reads the project's files ([`Reader`]).
    pub(crate) fn reader(&self) -> Option<Reader> {
        let root = self.proj.project.as_ref()?.root.clone();
        Some(match self.local_project_state() {
            true => Reader::Disk(root),
            false => Reader::Host(root, self.ai_client()),
        })
    }

    /// The project's documents, with `open`, one of them on screen.
    pub(crate) fn documents(&self, open: &Viewer) -> Option<Arc<Documents>> {
        let of = (self.proj.symbol_index_rev, self.proj.import_graph_rev);
        // (A remote project's labels are its host's to know, but for those of
        // the file that is here.)
        let own = !self.local_project_state() && !self.proj.calls_by_file.contains_key(&open.abs);
        let open_one = own.then(|| (open.abs.clone(), open.source.clone()));
        let mut kept = self.proj.documents.borrow_mut();
        if let Some(kept) = kept.as_ref().filter(|kept| {
            kept.of == of
                && match (&kept.open, &open_one) {
                    (Some((path, text)), Some((open, now))) => {
                        path == open && Arc::ptr_eq(text, now)
                    }
                    (None, None) => true,
                    _ => false,
                }
        }) {
            return Some(kept.documents.clone());
        }
        let documents = Arc::new(self.documents_now(own.then_some(open))?);
        *kept = Some(Kept {
            of,
            open: open_one,
            documents: documents.clone(),
        });
        Some(documents)
    }

    /// The project's documents as its index has them now; `open`, where the
    /// index does not have what it refers to, as it is on screen.
    fn documents_now(&self, open: Option<&Viewer>) -> Option<Documents> {
        let root = self.proj.project.as_ref()?.root.clone();
        let symbols = self.proj.symbol_index_by_file.iter();
        let mut files: BTreeMap<PathBuf, Listed> = symbols
            .filter(|(path, _)| highlight::is_document(path))
            .map(|(path, symbols)| {
                let listed = Listed {
                    symbols: symbols.clone(),
                    calls: self.proj.calls_by_file.get(path).cloned(),
                };
                (path.clone(), listed)
            })
            .collect();
        if let Some(open) = open
            && let Some(calls) = FileCalls::read(&open.abs, &open.source)
        {
            let listed = files.entry(open.abs.clone()).or_insert_with(|| Listed {
                symbols: Arc::default(),
                calls: None,
            });
            listed.calls = Some(Arc::new(calls));
        }
        let graph = &self.proj.import_graph;
        // (The index has no file with nothing of its own in it: a book's
        // main one, which takes in its chapters.)
        for path in graph
            .files()
            .into_iter()
            .filter(|path| highlight::is_document(path))
        {
            files.entry(path).or_insert_with_key(|path| Listed {
                symbols: Arc::default(),
                calls: self.proj.calls_by_file.get(path).cloned(),
            });
        }
        let packages = graph.packages();
        let loads: HashMap<PathBuf, HashSet<PathBuf>> = files
            .keys()
            .map(|path| {
                let loaded = graph.imported_files(path, &packages);
                (path.clone(), loaded.into_iter().collect())
            })
            .collect();
        let mut loaded_by: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
        for path in files.keys() {
            for loaded in &loads[path] {
                loaded_by
                    .entry(loaded.clone())
                    .or_default()
                    .push(path.clone());
            }
        }
        let names = files
            .keys()
            .map(|path| {
                let edges = graph.imports(path).iter();
                let named = edges.filter_map(|edge| match &edge.target {
                    Target::Internal(to) => Some((edge.specifier.clone(), to.clone())),
                    _ => None,
                });
                (path.clone(), named.collect())
            })
            .collect();
        Some(Documents {
            root,
            files,
            loads,
            loaded_by,
            names,
            read: Mutex::default(),
        })
    }
}

impl Documents {
    /// What `reference`, written in `file`, stands for in the project.
    pub(crate) fn named(
        &self,
        reference: &Reference,
        file: &Path,
        lang: Lang,
    ) -> Option<&SymbolEntry> {
        let symbols = self.files.values().flat_map(|f| f.symbols.iter());
        let nodes = symbols.map(|s| passages::Target {
            name: &s.name,
            kind: &s.kind,
            file: &s.abs,
            line: s.line,
        });
        let calls = self.files.values().filter_map(|f| f.calls.as_deref());
        let found = passages::named(reference, file, lang, nodes, calls, || &self.loads)?;
        self.files
            .get(found.file)?
            .symbols
            .iter()
            .find(|s| s.line == found.line && s.name == found.name && s.kind == found.kind)
    }

    /// Whether a file of `lang` defines a command called `name`.
    pub(crate) fn define(&self, name: &str, lang: Lang) -> bool {
        self.files
            .iter()
            .filter(|(path, _)| lang_of(path) == Some(lang))
            .flat_map(|(_, listed)| listed.symbols.iter())
            .any(|s| s.name == name && is_definition(&s.kind))
    }

    /// Which of those called the same in its file `of` is, from 0: its
    /// explanation is kept by it.
    pub(crate) fn ordinal(&self, of: &SymbolEntry) -> u32 {
        let symbols = self.files.get(&of.abs).map(|listed| listed.symbols.iter());
        let before = symbols
            .into_iter()
            .flatten()
            .filter(|s| s.name == of.name && s.line < of.line && outline::is_callable(&s.kind));
        before.count() as u32
    }

    /// What of `file` begins on `line` (from 1).
    pub(crate) fn begins(&self, file: &Path, line: usize) -> Option<&SymbolEntry> {
        let symbols = self.files.get(file)?.symbols.iter();
        symbols
            .filter(|s| s.line == line)
            .find(|s| passages::known(&s.kind).is_some() || is_definition(&s.kind))
    }

    /// The names a text refers to `of` by: its labels, a work's key, a
    /// command itself.
    fn names<'a>(&'a self, of: &'a SymbolEntry) -> Vec<&'a str> {
        if of.kind == kind::WORK || is_definition(&of.kind) {
            return vec![of.name.as_str()];
        }
        let calls = self
            .files
            .get(&of.abs)
            .and_then(|listed| listed.calls.as_deref());
        calls
            .into_iter()
            .flat_map(|calls| &calls.context.labels)
            .filter(|(_, line, passage)| *line == of.line && *passage == of.name)
            .map(|(label, ..)| label.as_str())
            .collect()
    }

    /// The files that may refer to `of`.
    pub(crate) fn naming(&self, of: &SymbolEntry) -> Vec<PathBuf> {
        let names = self.names(of);
        // (A text that uses a command does not call it.)
        let command = is_definition(&of.kind);
        let refers = |calls: &FileCalls| {
            command
                || calls
                    .calls
                    .iter()
                    .any(|call| names.contains(&call.callee.as_str()))
        };
        let lang = lang_of(&of.abs).filter(|_| of.kind != kind::WORK);
        self.files
            .iter()
            .filter(|(path, _)| match (lang, lang_of(path)) {
                (_, Some(Lang::Bibtex)) => false,
                (Some(lang), written) => written == Some(lang),
                (None, _) => true,
            })
            .filter(|(_, listed)| listed.calls.as_deref().is_none_or(refers))
            .map(|(path, _)| path.clone())
            .collect()
    }

    /// Where the files `sources` refer to `of`, as a server says it.
    pub(crate) fn uses(&self, of: &SymbolEntry, sources: &Sources) -> Vec<lsp::client::Target> {
        let names = self.names(of);
        let command = is_definition(&of.kind);
        let mut out = Vec::new();
        let mut files: Vec<(&PathBuf, &String)> = sources.iter().collect();
        files.sort();
        for (file, source) in files {
            if !names.iter().any(|name| source.contains(name)) {
                continue;
            }
            let Some(lang) = lang_of(file) else { continue };
            let Some(tree) = highlight::parse(source, lang) else {
                continue;
            };
            for reference in passages::read(source, &tree, lang).references {
                if (reference.names == Names::Command) != command
                    || !names.contains(&reference.name.as_str())
                {
                    continue;
                }
                let meant = self.named(&reference, file, lang);
                if !meant.is_some_and(|it| it.abs == of.abs && it.line == of.line) {
                    continue;
                }
                let before = &source[..reference.at];
                out.push(lsp::client::Target {
                    path: file.clone(),
                    line: before.matches('\n').count(),
                    character: reference.at - before.rfind('\n').map_or(0, |n| n + 1),
                });
            }
        }
        out
    }

    /// The files `from` load, and those they load, themselves with them.
    fn loaded(&self, from: Vec<PathBuf>) -> Vec<PathBuf> {
        let mut seen: HashSet<PathBuf> = from.iter().cloned().collect();
        let mut out = from;
        let mut at = 0;
        while let Some(file) = out.get(at).cloned() {
            at += 1;
            let mut loads: Vec<&PathBuf> = self.loads.get(&file).into_iter().flatten().collect();
            loads.sort();
            for file in loads {
                if self.files.contains_key(file) && seen.insert(file.clone()) {
                    out.push(file.clone());
                }
            }
        }
        out
    }

    /// The files of the document `file` is a part of: those that take it in,
    /// and all they load. Those that are no part of another first.
    pub(crate) fn whole(&self, file: &Path) -> Vec<PathBuf> {
        let mut above: Vec<PathBuf> = vec![file.to_path_buf()];
        let mut seen: HashSet<&Path> = HashSet::from([file]);
        let mut at = 0;
        while let Some(by) = above.get(at).map(|part| self.loaded_by.get(part)) {
            at += 1;
            let new = by.into_iter().flatten().filter(|path| seen.insert(path));
            above.extend(new.cloned());
        }
        above.reverse();
        self.loaded(above)
    }

    /// The files that define what `file` is written with, the nearest last:
    /// of two definitions, it is the one that counts. TeX reads a document
    /// into one, so they are any of it; a Typst file knows what it loads.
    pub(crate) fn defining(&self, file: &Path) -> Vec<PathBuf> {
        let typst = lang_of(file) == Some(Lang::Typst);
        let mut files = match typst {
            true => self.loaded(vec![file.to_path_buf()]),
            false => self.whole(file),
        };
        files.retain(|path| {
            lang_of(path).is_some_and(|lang| lang != Lang::Bibtex)
                && path != file
                && (is_style(path)
                    // (A document's first file loads its packages.)
                    || !self.loaded_by.contains_key(path)
                    || self.files[path].symbols.iter().any(|s| is_definition(&s.kind)))
        });
        files.sort_by_key(|path| !is_style(path));
        files.push(file.to_path_buf());
        files
    }

    /// The bibliographies of the document `file` is a part of; where it
    /// names none, the project's.
    pub(crate) fn bibliographies(&self, file: &Path) -> Vec<PathBuf> {
        let is_one = |path: &PathBuf| lang_of(path) == Some(Lang::Bibtex);
        let own: Vec<PathBuf> = self.whole(file).into_iter().filter(is_one).collect();
        match own.is_empty() {
            true => self
                .files
                .keys()
                .filter(|path| is_one(path))
                .cloned()
                .collect(),
            false => own,
        }
    }

    /// The files in which the text of `file` goes on, each where it is taken
    /// in, with those taken in by them; and the programs it has listings of.
    fn taken_in(&self, file: &Path) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = Vec::new();
        let mut seen: HashSet<&Path> = HashSet::from([file]);
        let mut next = vec![file];
        while let Some(from) = next.pop() {
            let named = self.names.get(from).into_iter().flatten();
            let lang = lang_of(from).unwrap_or(Lang::Latex);
            let is_in = |name: &str| {
                order::taken_in(name, lang).is_some() || name.starts_with(latex::VERBATIM)
            };
            let takes = named.filter(|(name, _)| is_in(name)).map(|(_, to)| to);
            let new: Vec<&PathBuf> = takes.filter(|to| seen.insert(to.as_path())).collect();
            out.extend(new.iter().map(|to| to.to_path_buf()));
            next.extend(new.iter().rev().map(|to| to.as_path()));
        }
        out
    }

    /// What `file` is called from the project's top.
    fn rel(&self, file: &Path) -> String {
        clew_core::rel_string(file.strip_prefix(&self.root).unwrap_or(file))
    }

    /// The address in a page of `line` of `file`.
    fn address(&self, file: &Path, line: usize) -> String {
        format!("clew:{}:{line}", self.rel(file))
    }
}

fn lang_of(path: &Path) -> Option<Lang> {
    highlight::detect(path).and_then(Lang::from_key)
}

/// A file of definitions, loaded and not read: a package, a class.
fn is_style(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e, "sty" | "cls" | "clo" | "def"))
}

fn is_definition(of: &str) -> bool {
    matches!(of, "function" | "macro" | "constant" | kind::ENVIRONMENT)
}

impl Documents {
    /// The commands `file` is written with: kept, or of the `sources` read
    /// for it ([`Documents::defining`]).
    fn made(&self, file: &Path, sources: &Sources) -> Option<Arc<Made>> {
        if let Some(made) = self.kept().made.get(file) {
            return Some(made.clone());
        }
        let files = self.defining(file);
        let texts = files.iter().filter_map(|f| Some(sources.get(f)?.as_str()));
        let made = Arc::new(Made::of(lang_of(file)?, texts)?);
        self.kept().made.insert(file.to_path_buf(), made.clone());
        Some(made)
    }

    /// The works of the bibliography `file`: kept, or of the `sources` read.
    fn works(&self, file: &Path, sources: &Sources) -> Option<Arc<Vec<Entry>>> {
        if let Some(works) = self.kept().works.get(file) {
            return Some(works.clone());
        }
        let works = Arc::new(latex::entries(sources.get(file)?));
        self.kept().works.insert(file.to_path_buf(), works.clone());
        Some(works)
    }

    fn kept(&self) -> std::sync::MutexGuard<'_, Read> {
        self.read
            .lock()
            .unwrap_or_else(|broken| broken.into_inner())
    }

    /// The files to read for what `file` is written with, but for what is
    /// kept of them.
    fn unread(&self, file: &Path) -> Vec<PathBuf> {
        let made = self.kept().made.contains_key(file);
        let mut files = match made {
            true => Vec::new(),
            false => self.defining(file),
        };
        let works = self.bibliographies(file);
        files.extend(
            works
                .into_iter()
                .filter(|f| !self.kept().works.contains_key(f)),
        );
        files
    }
}

/// What the names in `file` stand for, as its page has them.
pub(crate) struct Around<'d> {
    documents: &'d Documents,
    sources: &'d Sources,
    file: &'d Path,
    lang: Lang,
    /// Where it is a page of the whole file: a peek has no more of it than
    /// its words.
    whole: Option<Whole<'d>>,
}

/// What a page of a whole file has that a peek has not.
#[derive(Clone, Copy)]
struct Whole<'d> {
    /// The project's files, for its pictures.
    files: &'d HashSet<&'d Path>,
    /// Whether the files it takes in are part of it, or named in it.
    taken: bool,
}

impl<'d> Around<'d> {
    pub(crate) fn of(documents: &'d Documents, sources: &'d Sources, file: &'d Path) -> Around<'d> {
        Around {
            documents,
            sources,
            file,
            lang: lang_of(file).unwrap_or(Lang::Latex),
            whole: None,
        }
    }

    /// The file a page calls `from`: its own, if by no name.
    fn from(&self, from: Option<&str>) -> PathBuf {
        match from {
            Some(rel) => self.documents.root.join(rel),
            None => self.file.to_path_buf(),
        }
    }

    fn named(&self, names: Names, name: &str) -> Option<&'d SymbolEntry> {
        let reference = Reference {
            names,
            name: name.to_string(),
            at: 0,
            on: None,
        };
        self.documents.named(&reference, self.file, self.lang)
    }

    /// The work `of` is, as its bibliography has it.
    fn entry_of(&self, of: &SymbolEntry) -> Option<Entry> {
        let works = self.documents.works(&of.abs, self.sources)?;
        works.iter().find(|entry| entry.key == of.name).cloned()
    }
}

/// A passage whose name is longer is called by its label.
const SHORT_NAME: usize = 32;

impl page::Around for Around<'_> {
    fn label(&self, label: &str) -> Option<Leads> {
        let on = self.named(Names::Label, label)?;
        let url = self.documents.address(&on.abs, on.line);
        let part = on.kind == kind::HEADING && page::is_on_a_part(label);
        if part || page::is_on_an_item(label) {
            return Some(Leads {
                words: own_words(label),
                url,
                what: None,
            });
        }
        let short = on.name.chars().count() <= SHORT_NAME && on.name != label;
        Some(Leads {
            words: match short || (on.kind == kind::HEADING && on.name != label) {
                true => on.name.clone(),
                false => own_words(label),
            },
            url,
            what: passages::known(&on.kind),
        })
    }

    fn work(&self, key: &str) -> Option<Leads> {
        let work = self.named(Names::Work, key)?;
        let words = self.entry_of(work).map(|entry| in_short(&entry));
        Some(Leads {
            words: words.unwrap_or_else(|| key.to_string()),
            url: self.documents.address(&work.abs, work.line),
            what: Some(kind::WORK),
        })
    }

    fn entry(&self, key: &str) -> Option<page::Entry> {
        let work = self.named(Names::Work, key)?;
        Some(page::Entry {
            words: peek::listed_work(&self.entry_of(work)?),
            place: Place {
                file: Some(self.documents.rel(&work.abs).into()),
                line: work.line,
            },
        })
    }

    fn works(&self) -> Vec<String> {
        let lists = self.documents.bibliographies(self.file);
        let works = lists
            .iter()
            .filter_map(|file| self.documents.works(file, self.sources));
        works
            .flat_map(|works| {
                works
                    .iter()
                    .map(|work| work.key.clone())
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    fn file(&self, module: &str, from: Option<&str>) -> Option<Taken> {
        let whole = self.whole?;
        let names = self.documents.names.get(&self.from(from))?;
        let (_, file) = names.iter().find(|(name, _)| name == module)?;
        if whole.taken
            && let Some(text) = self.sources.get(file)
        {
            return Some(Taken::Text {
                text: text.clone(),
                file: self.documents.rel(file).into(),
            });
        }
        // Named as what is in it is: by its first heading.
        let symbols = self
            .documents
            .files
            .get(file)
            .map(|listed| listed.symbols.iter());
        let title = symbols
            .into_iter()
            .flatten()
            .find(|s| s.kind == kind::HEADING);
        let name = || {
            file.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        };
        Some(Taken::Link(Leads {
            words: title.map_or_else(name, |title| title.name.clone()),
            url: self.documents.address(file, 1),
            what: None,
        }))
    }

    fn picture(&self, name: &str, from: Option<&str>) -> Option<String> {
        let files = self.whole?.files;
        let file = picture(self.documents, files, &self.from(from), name)?;
        Some(format!("/{}", self.documents.rel(&file)))
    }
}

/// How a work is cited in a text: by its authors' last names and its year.
pub(crate) fn in_short(entry: &Entry) -> String {
    // "Donald E. Knuth" is Knuth, and "The Lean Team" itself.
    let last = |name: &String| -> String {
        let people = name.split_whitespace().count() <= 4 && !name.starts_with("The ");
        match name.split_whitespace().next_back() {
            Some(last) if people => last.to_string(),
            _ => name.clone(),
        }
    };
    let by = match &entry.authors[..] {
        [] => match entry.title.char_indices().nth(40) {
            Some((cut, _)) => format!("{}…", entry.title[..cut].trim_end()),
            None => entry.title.clone(),
        },
        [one] => last(one),
        [one, other] => format!("{} and {}", last(one), last(other)),
        [one, ..] => format!("{} et al.", last(one)),
    };
    [by.as_str(), entry.year.trim()]
        .join(" ")
        .trim()
        .to_string()
}

/// How much the files a page takes in may hold, all together, to be part of
/// it: a paper's sections are, and a book's chapters are named in it.
const MOST_TAKEN: usize = 200_000;

/// A page to be made of a file.
pub(crate) struct Asked {
    pub(crate) file: PathBuf,
    /// The file's text, as it is on screen.
    pub(crate) source: Arc<String>,
    /// The project's files, for its pictures.
    pub(crate) files: Arc<Vec<crate::fs_scan::FileEntry>>,
}

impl Documents {
    /// `asked`'s file as a page; `None` where nothing of it is to be read: a
    /// file of commands alone.
    pub(crate) async fn page(self: Arc<Self>, asked: Asked, reader: Reader) -> Option<Doc> {
        // (Pictures are read from this computer's disk alone.)
        let disk = match &reader {
            Reader::Disk(root) => Some(root.clone()),
            Reader::Host(..) => None,
        };
        let mut needed = self.unread(&asked.file);
        needed.extend(self.taken_in(&asked.file));
        let mut met = HashSet::new();
        needed.retain(|file| met.insert(file.clone()));
        let sources = reader.read(needed).await;
        let laid = move || {
            let doc = self.laid(&asked, &sources)?;
            if let Some(root) = disk {
                doc.read_pictures(&root);
            }
            Some(doc)
        };
        tokio::task::spawn_blocking(laid).await.ok().flatten()
    }

    fn laid(&self, asked: &Asked, sources: &Sources) -> Option<Doc> {
        let taken = self.taken_in(&asked.file);
        let long: usize = taken
            .iter()
            .filter_map(|file| sources.get(file))
            .map(String::len)
            .sum();
        let files: HashSet<&Path> = asked.files.iter().map(|file| file.abs.as_path()).collect();
        let around = Around {
            whole: Some(Whole {
                files: &files,
                taken: long <= MOST_TAKEN,
            }),
            ..Around::of(self, sources, &asked.file)
        };
        let made = self.made(&asked.file, sources)?;
        let page = made.page(&asked.source, &around, page::Much::All);
        if page.is_empty() {
            return None;
        }
        let (text, places) = page.laid(|f| Formula::new(&f.tex, f.inline).word());
        Some(mddoc::laid(&text, &self.rel(&asked.file), &places))
    }
}

/// What a peek in a document is at.
pub(crate) enum Peeked {
    /// A name of something the project has.
    Named(SymbolEntry),
    /// A formula, as it is written, its signs with it.
    Formula(String),
}

impl Documents {
    /// What a peek at `what`, pointed at in `file`, says: Markdown with the
    /// formulas' words in it ([`Formula::word`]). Nothing for a formula that
    /// cannot be set, or for what is no longer there.
    pub(crate) async fn peek(
        self: Arc<Self>,
        what: Peeked,
        file: PathBuf,
        reader: Reader,
    ) -> Option<String> {
        let at = match &what {
            Peeked::Named(of) => of.abs.clone(),
            Peeked::Formula(_) => file,
        };
        let sources = reader.read(self.needed(&what, &at)).await;
        let said = move || self.said(&what, &at, &sources);
        tokio::task::spawn_blocking(said).await.ok().flatten()
    }

    /// The files a peek at `what`, of the file `at`, is read from.
    fn needed(&self, what: &Peeked, at: &Path) -> Vec<PathBuf> {
        let Peeked::Named(of) = what else {
            return self.unread(at);
        };
        let mut files = vec![at.to_path_buf()];
        match lang_of(at) == Some(Lang::Bibtex) {
            true => files.retain(|file| !self.kept().works.contains_key(file)),
            // (A definition is shown as it is written.)
            false if is_definition(&of.kind) => {}
            false => files.extend(self.unread(at)),
        }
        files
    }

    fn said(&self, what: &Peeked, at: &Path, sources: &Sources) -> Option<String> {
        let around = Around::of(self, sources, at);
        let page = match what {
            Peeked::Formula(written) => {
                let made = self.made(at, sources)?;
                let page = made.page(written, &around, page::Much::All);
                let set = |f: &page::Tex| crate::render::nodes(&f.tex).is_some();
                if page.formulas().is_empty() || !page.formulas().iter().all(set) {
                    return None;
                }
                page
            }
            Peeked::Named(of) if lang_of(at) == Some(Lang::Bibtex) => {
                return around.entry_of(of).map(|entry| peek::work(&entry));
            }
            Peeked::Named(of) => {
                let source = sources.get(at)?;
                let symbols = outline::extract_located(source, highlight::detect(at)?);
                let symbol = symbols
                    .iter()
                    .filter(|s| s.symbol.name == of.name && s.symbol.kind == of.kind)
                    .min_by_key(|s| s.symbol.line.abs_diff(of.line))?;
                let made = match is_definition(&of.kind) {
                    true => Arc::new(Made::of(lang_of(at)?, [])?),
                    false => self.made(at, sources)?,
                };
                peek::peek(source, symbol, &made, &around)
            }
        };
        let text = page.with(|f| Formula::new(&f.tex, f.inline).word());
        (!text.trim().is_empty()).then_some(text)
    }
}
