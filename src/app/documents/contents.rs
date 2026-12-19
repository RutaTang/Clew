//! What a project's documents are made of, to who reads them: which of its
//! files hold their text, what each is called, the order they are read in
//! and the part of the document each is in. What the Architecture page and
//! the Roadmap draw a book by, and what its Overview is written from.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::path::Path;

use clew_core::highlight::{self, Lang};
use clew_core::latex::CLASS;
use clew_core::passages::{self, kind, order};

use super::whole::{gives_class, named_main};
use crate::App;
use crate::architecture::Text;
use crate::graph::imports::Target;
use crate::graph::index::SymbolEntry;

/// How many documents' own titles are read.
const MOST_TITLES: usize = 400;

/// How many of its sections a text that is several is called by.
const MOST_NAMES: usize = 3;

/// How many files an overview is told of in the order they are read, and how
/// many sections of each.
const MOST_FILES: usize = 80;
const MOST_SECTIONS: usize = 16;

/// A LaTeX or a Typst file of the project.
struct File<'a> {
    abs: &'a Path,
    rel: &'a str,
    lang: Lang,
    /// The files it takes in as its own text, each with the line that does,
    /// in their order.
    takes: Vec<(usize, usize)>,
    /// Its sections, in their order, the one that holds others before them.
    headings: Vec<&'a SymbolEntry>,
    /// Whether it begins with a class, and whether that is the class of what
    /// takes it in.
    class: bool,
    gives: bool,
    /// Whether some of the text is in it.
    text: bool,
    /// Whether it defines commands.
    commands: bool,
}

impl File<'_> {
    /// The sections that stand in no other.
    fn outermost(&self) -> Vec<&SymbolEntry> {
        let mut last = 0;
        let outer = self.headings.iter().filter(|heading| {
            let own = heading.line > last;
            last = last.max(heading.end_line);
            own
        });
        outer.copied().collect()
    }

    /// The outermost section the line `at` is in.
    fn over(&self, at: usize) -> Option<&SymbolEntry> {
        self.headings
            .iter()
            .find(|h| h.line <= at && at <= h.end_line)
            .copied()
    }

    /// What the file taken in at the line `at` is called there: the section
    /// that holds it and no other text of a file.
    fn called(&self, at: usize) -> Option<String> {
        let within = |h: &SymbolEntry, line: usize| h.line <= line && line <= h.end_line;
        let over = self.headings.iter().rev().find(|h| within(h, at))?;
        let alone = self
            .takes
            .iter()
            .filter(|(line, _)| within(over, *line))
            .count()
            == 1;
        (alone && whole(&over.name)).then(|| over.name.clone())
    }

    /// What its own sections call it.
    fn own_name(&self) -> Option<String> {
        let outer = self.outermost();
        let names = outer
            .iter()
            .map(|h| h.name.as_str())
            .filter(|name| whole(name));
        let names: Vec<&str> = names.take(MOST_NAMES).collect();
        (!names.is_empty()).then(|| names.join(", "))
    }
}

/// Whether a section's name is all of it, and not how its text begins.
fn whole(name: &str) -> bool {
    !name.ends_with('…')
}

impl App {
    /// What each file of the project's documents is to who reads them, by
    /// its path from the project's folder: those that hold a text, or are a
    /// document, or define commands. Nothing for a project of code.
    pub(crate) fn texts_of_project(&self) -> HashMap<String, Text> {
        let Some(project) = &self.proj.project else {
            return HashMap::new();
        };
        let graph = &self.proj.import_graph;
        let of = |file: &'_ clew_core::fs_scan::FileEntry| {
            highlight::detect(&file.abs)
                .and_then(Lang::from_key)
                .filter(|lang| matches!(lang, Lang::Latex | Lang::Typst))
        };
        let found = project
            .files
            .iter()
            .filter_map(|file| Some((file, of(file)?)));
        let found: Vec<_> = found.collect();
        if found.is_empty() {
            return HashMap::new();
        }
        let places: HashMap<&Path, usize> = found
            .iter()
            .enumerate()
            .map(|(i, (file, _))| (file.abs.as_path(), i))
            .collect();
        let files: Vec<File> = found
            .iter()
            .map(|(file, lang)| {
                let edges = graph.imports(&file.abs);
                let mut takes: Vec<(usize, usize)> = edges
                    .iter()
                    .filter(|edge| order::taken_in(&edge.specifier, *lang).is_some())
                    .filter_map(|edge| match &edge.target {
                        Target::Internal(to) => Some((edge.line, *places.get(to.as_path())?)),
                        _ => None,
                    })
                    .filter(|(_, to)| found[*to].0.abs != file.abs)
                    .collect();
                takes.sort_by_key(|(line, _)| *line);
                let symbols = self.proj.symbol_index_by_file.get(&file.abs);
                let symbols = symbols.into_iter().flat_map(|symbols| symbols.iter());
                let mut headings: Vec<&SymbolEntry> = symbols
                    .clone()
                    .filter(|s| s.kind == kind::HEADING)
                    .collect();
                headings.sort_by_key(|h| (h.line, Reverse(h.end_line)));
                let class = edges.iter().any(|edge| edge.specifier.starts_with(CLASS));
                File {
                    abs: &file.abs,
                    rel: &file.rel,
                    lang: *lang,
                    takes,
                    headings,
                    class: class && is_text(&file.rel),
                    gives: gives_class(graph, &file.abs),
                    text: symbols.clone().any(|s| passages::known(&s.kind).is_some()),
                    commands: symbols
                        .clone()
                        .any(|s| s.kind == "function" || s.kind == "macro"),
                }
            })
            .collect();
        self.read_through(&files)
    }

    /// What `files` are, as they are read one after another.
    fn read_through(&self, files: &[File]) -> HashMap<String, Text> {
        let taken: HashSet<usize> = files
            .iter()
            .flat_map(|file| file.takes.iter().map(|(_, to)| *to))
            .collect();
        // What each way down from one no other takes in leads to.
        let led_to = |from: usize| {
            let mut met = HashSet::from([from]);
            let mut ways = vec![from];
            while let Some(at) = ways.pop() {
                ways.extend(
                    files[at]
                        .takes
                        .iter()
                        .map(|(_, to)| *to)
                        .filter(|to| met.insert(*to)),
                );
            }
            met
        };
        // Which are documents by their class: their own, or that of the
        // settings they begin with — a class and no text — which are none.
        let holds_text = |at: usize| led_to(at).iter().any(|at| files[*at].text);
        let mut classes: Vec<bool> = files.iter().map(|file| file.class).collect();
        let settings: HashSet<usize> = (0..files.len())
            .filter(|at| files[*at].gives && taken.contains(at) && !holds_text(*at))
            .collect();
        if !settings.is_empty() {
            for at in (0..files.len()).filter(|at| !taken.contains(at)) {
                classes[at] |= !led_to(at).is_disjoint(&settings);
            }
            settings.iter().for_each(|at| classes[*at] = false);
        }
        let mut tops: Vec<_> = (0..files.len())
            .filter(|at| !taken.contains(at) && (files[*at].text || !files[*at].takes.is_empty()))
            .map(|at| {
                let met = led_to(at);
                let texts = met.iter().filter(|at| files[**at].text).count();
                let document = files[at].lang == Lang::Typst || met.iter().any(|at| classes[*at]);
                let deep = files[at].rel.matches('/').count();
                let first = (!document, Reverse(texts), !named_main(files[at].abs), deep);
                // (`book.tex` before `book-a5.tex`.)
                (first, files[at].rel.len(), files[at].rel, at)
            })
            .collect();
        tops.sort();
        let read = self.architecture_reader();
        let mut titles = 0;
        let mut texts: HashMap<String, Text> = HashMap::new();
        let mut seen = vec![false; files.len()];
        let mut place = 0;
        // (Then those that take each other in, in a circle.)
        for top in tops.iter().map(|(.., at)| *at).chain(0..files.len()) {
            let mut next = vec![(top, String::new(), None::<String>)];
            while let Some((at, part, called)) = next.pop() {
                if std::mem::replace(&mut seen[at], true) {
                    continue;
                }
                let file = &files[at];
                // (A text with no heading is no part, for all it begins with.)
                let part_at = |line| file.over(line).map(|h| &h.name).filter(|name| whole(name));
                let over = |line| part_at(line).cloned().unwrap_or_default();
                for (line, to) in file.takes.iter().rev() {
                    let part = if part.is_empty() {
                        over(*line)
                    } else {
                        part.clone()
                    };
                    next.push((*to, part, file.called(*line)));
                }
                let document =
                    classes[at] || (file.lang == Lang::Typst && !taken.contains(&at) && at == top);
                // (A cover, a drawing: compiled, and there is nothing to
                // read in it.)
                let is_read = file.text || (document && holds_text(at));
                let document = document && (is_read || classes[at]);
                if !is_read && !document && !file.commands {
                    continue;
                }
                let title = (document && titles < MOST_TITLES)
                    .then(|| {
                        titles += 1;
                        passages::title(&read(file.rel)?, file.lang)
                    })
                    .flatten();
                // One that only gathers the chapters of a part is of it.
                let gathers = match document {
                    true => String::new(),
                    false => gathered(file).unwrap_or_default(),
                };
                let several = file.outermost().len() > 1;
                let title = title.or_else(|| match several {
                    true => called.or_else(|| file.own_name()),
                    false => file.own_name().or(called),
                });
                texts.insert(
                    file.rel.to_string(),
                    Text {
                        title,
                        place: is_read.then_some(place),
                        part: if part.is_empty() { gathers } else { part },
                        document,
                        commands: file.commands,
                    },
                );
                place += usize::from(is_read);
            }
        }
        texts
    }
}

/// What is said of a text to who writes of the whole of it.
pub(crate) struct Order {
    /// Its documents, a line each: what it is called, and its file.
    pub(crate) documents: Vec<String>,
    /// Its files as they are read one after another, each with its sections.
    pub(crate) read: Vec<String>,
}

impl App {
    /// The project's documents, and what is in them in the order it is read:
    /// what a text has where a program has its entry points and its calls.
    pub(crate) fn texts_in_order(&self) -> Order {
        let texts = self.texts_of_project();
        let mut texts: Vec<(&str, &Text)> = texts
            .iter()
            .map(|(rel, text)| (rel.as_str(), text))
            .collect();
        texts.sort_by_key(|(rel, text)| (text.place.is_none(), text.place, *rel));
        let called = |(rel, text): &(&str, &Text)| match &text.title {
            Some(title) => format!("{title} ({rel})"),
            None => rel.to_string(),
        };
        let documents = texts
            .iter()
            .filter(|(_, text)| text.document && text.place.is_some());
        let documents = cut(documents.map(called).collect(), MOST_FILES);

        let mut sections: HashMap<&str, Vec<&SymbolEntry>> = HashMap::new();
        for symbols in self.proj.symbol_index_by_file.values() {
            let headings = symbols.iter().filter(|s| s.kind == kind::HEADING);
            headings.for_each(|h| sections.entry(h.rel.as_str()).or_default().push(h));
        }
        // (A part that holds all of it says nothing.)
        let mut parts = texts
            .iter()
            .map(|(_, text)| text.part.as_str())
            .filter(|p| !p.is_empty());
        let first = parts.next();
        let in_parts = parts.any(|part| Some(part) != first);
        let read = texts.iter().filter(|(_, text)| text.place.is_some());
        let read = read.map(|(rel, text)| {
            let found = sections
                .get_mut(rel)
                .map(std::mem::take)
                .unwrap_or_default();
            let names: Vec<&str> = two_levels(found);
            let names = cut(
                names.into_iter().map(str::to_string).collect(),
                MOST_SECTIONS,
            );
            let part = match in_parts && !text.part.is_empty() {
                true => format!(", in {}", text.part),
                false => String::new(),
            };
            match names.is_empty() {
                true => format!("{rel}{part}"),
                false => format!("{rel}{part}: {}", names.join(" → ")),
            }
        });
        let read = cut(read.collect(), MOST_FILES);
        Order { documents, read }
    }
}

/// The names of the outermost of `headings` and of those right in them, as
/// they stand in the file.
fn two_levels(mut headings: Vec<&SymbolEntry>) -> Vec<&str> {
    headings.sort_by_key(|h| (h.line, Reverse(h.end_line)));
    let mut open: Vec<usize> = Vec::new();
    let names = headings.into_iter().filter_map(|heading| {
        open.retain(|end| *end >= heading.end_line && *end > heading.line);
        let depth = open.len();
        open.push(heading.end_line);
        (depth < 2).then_some(heading.name.as_str())
    });
    names.collect()
}

/// The first `most` of `lines`, the last saying how many more there are.
fn cut(mut lines: Vec<String>, most: usize) -> Vec<String> {
    let more = lines.len().saturating_sub(most);
    if more > 0 {
        lines.truncate(most);
        lines.push(format!("… and {more} more"));
    }
    lines
}

/// The section of `file` that holds several of the files it takes in.
fn gathered(file: &File) -> Option<String> {
    let outer = file.outermost();
    let holds = |h: &&&SymbolEntry| {
        let inside = file
            .takes
            .iter()
            .filter(|(line, _)| h.line <= *line && *line <= h.end_line);
        inside.count() > 1
    };
    outer
        .iter()
        .find(holds)
        .map(|h| h.name.clone())
        .filter(|name| whole(name))
}

/// Whether the file at `rel` is a LaTeX text, and no class or package: those
/// begin with the class they extend.
fn is_text(rel: &str) -> bool {
    let ending = rel.rsplit('.').next().unwrap_or("");
    ["tex", "ltx"]
        .iter()
        .any(|text| ending.eq_ignore_ascii_case(text))
}
