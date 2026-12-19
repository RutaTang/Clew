//! What a place of a document stands for, to one who points at it: the peek
//! that states the theorem a `\ref` names, tells the work a `\cite` cites,
//! sets the formula under the pointer — and the way there, for Go to
//! Definition. From Clew's own reading of the project: a language server
//! says of a reference only which theorem it is, where there is a server at
//! all, and of a formula nothing.

use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};

use clew_core::explain;
use clew_core::highlight::{self, Lang};
use clew_core::outline;
use clew_core::passages::pointed::{self, Pointed, What};
use clew_core::passages::{Names, Reference, kind, peek};
use iced::Task;
use iced::futures::future::BoxFuture;

use super::around::{Documents, Peeked};
use crate::app::message::{HoverMsg, NavMsg};
use crate::graph::imports::{self, Target};
use crate::graph::index::SymbolEntry;
use crate::viewer::{self, Viewer};
use crate::{App, Message, analyze};

/// What a document's peek is of, in the bytes of its file: where it stays
/// open as the pointer moves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Over {
    pub at: Range<usize>,
    /// What in it has a peek of its own: the project's commands in a
    /// formula.
    pub but: Vec<Range<usize>>,
    /// How many columns before the word under the pointer it begins, on the
    /// word's line: the peek hangs from there.
    pub back: usize,
}

impl Over {
    pub fn holds(&self, at: usize) -> bool {
        self.at.contains(&at) && !self.but.iter().any(|but| but.contains(&at))
    }
}

/// A place of a document that stands for something.
struct Place {
    over: Over,
    what: Peeked,
}

/// What was found at the pointer in a document.
#[derive(Debug, Clone)]
pub struct Found {
    pub over: Over,
    /// The passage or the command it names, as its explanation is kept.
    pub of: Option<explain::Node>,
}

/// The language of `v`, where it is a document one points into.
pub(crate) fn document_of(v: &Viewer) -> Option<Lang> {
    let lang = v.lang_key.and_then(Lang::from_key)?;
    matches!(lang, Lang::Latex | Lang::Typst).then_some(lang)
}

/// Which rows of the code's menu have an answer at a place of a document.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InDocument {
    pub definition: bool,
    pub references: bool,
    pub calls: bool,
    pub docs: bool,
}

/// What of `found` at byte `at` of `source`, the document `file`, has
/// something to say: a name of something the project has, or else the
/// formula around it.
fn place(
    found: Vec<Pointed>,
    documents: &Documents,
    file: &Path,
    source: &str,
    lang: Lang,
    at: usize,
) -> Option<Place> {
    found.into_iter().find_map(|p| {
        let place = |what, but| Place {
            over: Over {
                at: p.at.clone(),
                but,
                back: 0,
            },
            what,
        };
        match p.what {
            What::Name(reference) => {
                let of = documents.named(&reference, file, lang)?;
                // (Where it is defined, it is there to be read.)
                let line = source[..at].matches('\n').count() + 1;
                let here = of.abs == file && of.line == line;
                (!here).then(|| place(Peeked::Named(of.clone()), Vec::new()))
            }
            What::Formula { .. } => {
                let written = source.get(p.at.clone())?;
                let own = names_in(written, lang)
                    .into_iter()
                    .filter(|name| documents.define(&written[name.clone()], lang))
                    .map(|name| p.at.start + name.start..p.at.start + name.end)
                    .collect();
                Some(place(Peeked::Formula(written.to_string()), own))
            }
            What::Label(_) | What::File(_) | What::Picture(_) => None,
        }
    })
}

/// The column, on the line byte `at` of `source` is on, at which what starts
/// at byte `from` begins: that of the line's first words, where it starts on
/// a line before.
fn begins(source: &str, from: usize, at: usize) -> usize {
    let start = source[..at].rfind('\n').map_or(0, |n| n + 1);
    let line = source[start..].lines().next().unwrap_or_default();
    let blank = line.len() - line.trim_start().len();
    let from = from.checked_sub(start).unwrap_or(blank);
    viewer::Col::from_offset(line, from, viewer::PositionEncoding::Utf8).0
}

/// A word of a document that its project says what it is of.
struct Defined {
    over: Over,
    /// The definition that defines it, where it has one of its own.
    by: Option<SymbolEntry>,
    /// What it is, as Markdown.
    said: String,
}

impl App {
    /// The term of the glossary at byte `at` of `v`, a document, on its
    /// 0-based `line`: none where it is defined, to be read there.
    fn term_in_document(&self, v: &Viewer, line: usize, at: usize) -> Option<Defined> {
        let start = v.source[..at].rfind('\n').map_or(0, |n| n + 1);
        let glossary = self.glossary();
        let (place, term) =
            glossary.written_at(v.source[start..].lines().next()?, at - start, &v.rel)?;
        let abs = self.proj.project.as_ref()?.root.join(&term.rel);
        let within = |of: &SymbolEntry, line: usize| (of.line..=of.end_line).contains(&line);
        let entries = self.proj.symbol_index_by_file.get(&abs);
        let by = entries.and_then(|entries| {
            let mut of = entries.iter().filter(|of| of.kind == kind::DEFINITION);
            of.rfind(|of| within(of, term.line)).cloned()
        });
        let here = abs == v.abs
            && match &by {
                Some(by) => within(by, line + 1),
                None => term.line == line + 1,
            };
        (!here).then(|| Defined {
            over: Over {
                at: start + place.start..start + place.end,
                but: Vec::new(),
                back: 0,
            },
            by,
            said: format!(
                "{} ({})",
                peek::term(&term.name, &term.definition),
                term.location()
            ),
        })
    }

    /// The peek at (`line`, `col`) of `pane`, a document: `None` for any
    /// other file. What the project has no name for is the server's to say.
    pub(crate) fn peek_in_document(
        &mut self,
        hover_gen: u64,
        pane: usize,
        line: usize,
        col: usize,
    ) -> Option<Task<Message>> {
        let v = self.proj.panes.get(pane)?.as_ref()?;
        let lang = document_of(v)?;
        let (file, source) = (v.abs.clone(), v.source.clone());
        let at = v.byte_at(line, viewer::Col(col))?;
        let word = analyze::word_range_at(&v.lines, line, col).map_or(col, |(start, _)| start);
        let documents = self.documents(v)?;
        let term = self.term_in_document(v, line, at);
        let reader = self.reader()?;
        let served = self.server_says(pane, line, col);
        let stamp = self.stamp();
        let asked = async move {
            let (known, from) = (documents.clone(), file.clone());
            // (A book in one file takes a while to read.)
            let place = move || {
                let mut place = match pointed::pointed(&source, lang, at) {
                    // (A term is of the text: no name and no formula.)
                    found if found.is_empty() => term.map(Err),
                    found => place(found, &known, &from, &source, lang, at).map(Ok),
                };
                if let Some(Ok(Place { over, .. }) | Err(Defined { over, .. })) = &mut place {
                    over.back = word.saturating_sub(begins(&source, over.at.start, at));
                }
                place
            };
            let place = tokio::task::spawn_blocking(place).await.ok().flatten();
            let Place { over, what } = match place {
                None => return (None, said_by(served).await),
                Some(Ok(place)) => place,
                Some(Err(Defined { over, by, said })) => match by {
                    Some(by) => Place {
                        over,
                        what: Peeked::Named(by),
                    },
                    None => return (Some(Found { over, of: None }), Some(said)),
                },
            };
            let (of, servers) = match &what {
                Peeked::Named(of) => {
                    let node = explain::Node::Function {
                        file: of.abs.clone(),
                        name: of.name.clone(),
                        ordinal: documents.ordinal(of),
                    };
                    // What a Typst function does its server says from its
                    // comment, with what it is given; of a LaTeX command, a
                    // server says nothing.
                    let code = of.kind == "function" || of.kind == "constant";
                    (Some(node), lang == Lang::Typst && code)
                }
                Peeked::Formula(_) => (None, false),
            };
            let own = documents.peek(what, file, reader);
            let said = match servers {
                true => match said_by(served).await {
                    None => own.await,
                    said => said,
                },
                false => match own.await {
                    None => said_by(served).await,
                    said => said,
                },
            };
            (Some(Found { over, of }), said)
        };
        Some(Task::perform(asked, move |(found, text)| {
            Message::Hover(HoverMsg::InDocument {
                stamp: stamp.clone(),
                hover_gen,
                line,
                col,
                found,
                text,
            })
        }))
    }

    /// What `found` says of the open peek, beside its text: where it stays
    /// open, and the explanation kept of what it names.
    pub(crate) fn found_in_document(&mut self, found: Found) {
        let cache = &self.proj.explain.cache;
        let kept = found.of.as_ref().and_then(|of| cache.get(of));
        let explained = kept
            .filter(|kept| !explain::is_error_summary(&kept.summary))
            .map(|kept| crate::app::explain::shown_summary(kept).into_owned());
        if let Some(hover) = &mut self.proj.hover {
            hover.over = Some(found.over);
            hover.summary = explained.or(hover.summary.take());
        }
    }

    /// Go to what stands at (`line`, `col`) of `pane`, a document. `None`
    /// where the project does not say where that is, and a server may.
    pub(crate) fn go_in_document(
        &mut self,
        pane: usize,
        line: usize,
        col: usize,
    ) -> Option<Task<Message>> {
        let (file, at) = self.way_in_document(pane, line, col)?;
        self.status.clear();
        Some(self.open_file(file, at, true))
    }

    /// Where what stands at (`line`, `col`) of `pane`, a document, is: what
    /// a reference names, the file a line loads or shows.
    pub(crate) fn way_in_document(
        &self,
        pane: usize,
        line: usize,
        col: usize,
    ) -> Option<(PathBuf, Option<usize>)> {
        let v = self.proj.panes.get(pane)?.as_ref()?;
        let lang = document_of(v)?;
        let at = v.byte_at(line, viewer::Col(col))?;
        let places = pointed::pointed(&v.source, lang, at);
        places.into_iter().find_map(|p| match p.what {
            What::Name(reference) => {
                // (What is in a Typst file's scope its server knows better.)
                let served = lang == Lang::Typst && reference.names == Names::Command;
                if served && self.served(pane) {
                    return None;
                }
                let documents = self.documents(v)?;
                let of = documents.named(&reference, &v.abs, lang)?;
                Some((of.abs.clone(), Some(of.line)))
            }
            What::File(module) => {
                let loads = self.proj.import_graph.imports(&v.abs);
                loads.iter().find_map(|edge| match &edge.target {
                    Target::Internal(file) if edge.specifier == module => {
                        Some((file.clone(), None))
                    }
                    _ => None,
                })
            }
            What::Picture(name) => Some((self.picture_in(v, &name)?, None)),
            What::Label(_) | What::Formula { .. } => None,
        })
    }

    /// What the name at (`line`, `col`) of `v` stands for, or what a label
    /// there is on.
    fn meant(
        &self,
        documents: &Documents,
        v: &Viewer,
        line: usize,
        col: usize,
    ) -> Option<SymbolEntry> {
        let lang = document_of(v)?;
        let at = v.byte_at(line, viewer::Col(col))?;
        let places = pointed::pointed(&v.source, lang, at).into_iter();
        let reference = places.into_iter().find_map(|p| match p.what {
            What::Name(reference) => Some(reference),
            What::Label(name) => Some(Reference {
                names: Names::Label,
                name,
                at,
                on: None,
            }),
            _ => None,
        })?;
        documents.named(&reference, &v.abs, lang).cloned()
    }

    /// What Find References is of at (`line`, `col`) of `pane`, a document:
    /// what a name there stands for, or else what begins on the line. `None`
    /// where the project has nothing, and for a command whose uses a server
    /// is there to know.
    fn referred(
        &self,
        documents: &Documents,
        pane: usize,
        line: usize,
        col: usize,
    ) -> Option<SymbolEntry> {
        let v = self.proj.panes.get(pane)?.as_ref()?;
        let meant = self.meant(documents, v, line, col);
        let of = meant.or_else(|| documents.begins(&v.abs, line + 1).cloned())?;
        let servers = clew_core::passages::known(&of.kind).is_none() && self.served(pane);
        (!servers).then_some(of)
    }

    /// What of the menu's rows there is an answer to at (`line`, `col`) of
    /// `pane`; `None` for what is no document.
    pub(crate) fn answered_in_document(
        &self,
        pane: usize,
        line: usize,
        col: usize,
    ) -> Option<InDocument> {
        let v = self.proj.panes.get(pane)?.as_ref()?;
        if !highlight::is_document(&v.abs) {
            return None;
        }
        let documents = self.documents(v)?;
        let served = self.served(pane);
        let meant = self.meant(&documents, v, line, col);
        Some(InDocument {
            definition: served || self.way_in_document(pane, line, col).is_some(),
            references: served || self.referred(&documents, pane, line, col).is_some(),
            calls: v
                .symbols
                .iter()
                .any(|s| outline::is_callable(&s.kind) && s.line <= line + 1 && line < s.end_line),
            docs: meant.is_some_and(|of| clew_core::passages::known(&of.kind).is_none()),
        })
    }

    /// What a name at (`line`, `col`) of `pane` stands for, and which of
    /// those of its name in its file it is.
    pub(crate) fn meant_in_document(
        &self,
        pane: usize,
        line: usize,
        col: usize,
    ) -> Option<(SymbolEntry, u32)> {
        let v = self.proj.panes.get(pane)?.as_ref()?;
        let documents = self.documents(v)?;
        let of = self.meant(&documents, v, line, col)?;
        let ordinal = documents.ordinal(&of);
        Some((of, ordinal))
    }

    /// List what refers to what stands at (`line`, `col`) of `pane`, a
    /// document ([`App::referred`]).
    pub(crate) fn uses_in_document(
        &mut self,
        pane: usize,
        line: usize,
        col: usize,
    ) -> Option<Task<Message>> {
        let v = self.proj.panes.get(pane)?.as_ref()?;
        if !highlight::is_document(&v.abs) {
            return None;
        }
        let documents = self.documents(v)?;
        let of = self.referred(&documents, pane, line, col)?;
        let reader = self.reader()?;
        self.proj.refs_term = Some(of.name.clone());
        self.proj.refs_encoding = viewer::PositionEncoding::Utf8;
        self.proj.search_seq += 1;
        let seq = self.proj.search_seq;
        self.proj.link.pending_search = None;
        self.proj.search.running = false;
        self.status = format!("{}…", crate::GotoKind::References.verb());
        let stamp = self.stamp();
        Some(Task::perform(
            async move {
                let sources = reader.read(documents.naming(&of)).await;
                let uses = move || documents.uses(&of, &sources);
                tokio::task::spawn_blocking(uses)
                    .await
                    .map_err(|_| crate::tr!("an internal task failed").to_string())
            },
            move |result| {
                Message::Nav(NavMsg::ReferencesResult {
                    stamp: stamp.clone(),
                    seq,
                    result,
                })
            },
        ))
    }

    /// The project's file of the picture `v`, a document, calls `name`.
    fn picture_in(&self, v: &Viewer, name: &str) -> Option<PathBuf> {
        let documents = self.documents(v)?;
        let files = &self.proj.project.as_ref()?.files;
        let files = files.iter().map(|f| f.abs.as_path()).collect();
        picture(&documents, &files, &v.abs, name)
    }
}

/// What a server, where there is one, says.
async fn said_by(server: Option<BoxFuture<'static, Option<String>>>) -> Option<String> {
    server?.await
}

/// The one of `files` a document calls by the picture's name `name`: from
/// its own folder, or from that of a file it is taken into — LaTeX's names
/// are read from where it is run — or else the only one called so.
pub(super) fn picture(
    documents: &Documents,
    files: &HashSet<&Path>,
    from: &Path,
    name: &str,
) -> Option<PathBuf> {
    /// The endings LaTeX looks for, where a name has none.
    const KINDS: [&str; 7] = ["", "pdf", "png", "jpg", "jpeg", "svg", "eps"];
    let name = name.trim().trim_matches('"');
    let called = |path: &Path| {
        KINDS
            .iter()
            .map(move |kind| match *kind {
                "" => path.to_path_buf(),
                kind => {
                    let mut name = path.as_os_str().to_os_string();
                    name.push(".");
                    name.push(kind);
                    PathBuf::from(name)
                }
            })
            .collect::<Vec<_>>()
    };
    let within = documents.whole(from);
    let folders = std::iter::once(from)
        .chain(within.iter().map(PathBuf::as_path))
        .filter_map(Path::parent);
    for folder in folders {
        let path = imports::normalize(&folder.join(name.trim_start_matches('/')));
        let here = called(&path)
            .into_iter()
            .find(|path| files.contains(path.as_path()));
        if here.is_some() {
            return here;
        }
    }
    let alike = called(Path::new(Path::new(name).file_name()?));
    let mut alike = files.iter().filter(|file| {
        alike
            .iter()
            .any(|name| file.file_name() == name.file_name())
            && highlight::detect(file).is_none()
    });
    let one = alike.next()?;
    alike.next().is_none().then(|| one.to_path_buf())
}

/// The names in `formula` a project may define, by where they are: a TeX
/// command with its backslash, a word of Typst's.
fn names_in(formula: &str, lang: Lang) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut rest = 0;
    while let Some(at) = formula[rest..].find(|c: char| match lang {
        Lang::Typst => c.is_alphabetic(),
        _ => c == '\\',
    }) {
        let start = rest + at;
        let after = match lang {
            Lang::Typst => start,
            _ => start + 1,
        };
        let long = formula[after..]
            .find(|c: char| match lang {
                Lang::Typst => !(c.is_alphanumeric() || c == '-' || c == '_'),
                _ => !(c.is_ascii_alphabetic() || c == '@'),
            })
            .unwrap_or(formula.len() - after);
        let end = after + long;
        if end > after {
            out.push(start..end);
        }
        // (Past a command of one sign, which may be a backslash.)
        let next = formula[after..].chars().next().map_or(1, char::len_utf8);
        rest = end.max(after + next).min(formula.len());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_in_a_formula_are_told_apart() {
        let names = |formula: &'static str, lang| -> Vec<&'static str> {
            let names = names_in(formula, lang).into_iter();
            names.map(|at| &formula[at]).collect()
        };
        assert_eq!(
            names(r"$\norm{x_1} \\ \le\R$", Lang::Latex),
            [r"\norm", r"\le", r"\R"]
        );
        assert_eq!(names(r"\[ a \", Lang::Latex), Vec::<&str>::new());
        assert_eq!(names("$norm(x) <= é-b$", Lang::Typst), ["norm", "x", "é-b"]);
    }

    #[test]
    fn a_peek_stays_open_over_what_it_is_of() {
        let inside = 14..19;
        let over = Over {
            at: 10..30,
            but: vec![inside],
            back: 0,
        };
        assert!(over.holds(10) && over.holds(13) && over.holds(19));
        assert!(!over.holds(30) && !over.holds(9) && !over.holds(14));
    }

    /// Where what is pointed at begins, on the line it is pointed at on: one
    /// that starts on an earlier line begins there with the line's words.
    #[test]
    fn what_is_pointed_at_begins_on_the_pointers_line() {
        let source = "By é $x + y$:\n\\[\n\ta \\\\\n  b\n\\]\n";
        let byte = |of: &str| source.find(of).unwrap();
        assert_eq!(begins(source, byte("$x"), byte("y$")), 5);
        // (A tab is as wide as it is drawn.)
        let tab = viewer::Col::from_offset("\ta", 1, viewer::PositionEncoding::Utf8).0;
        assert_eq!(begins(source, byte("\\["), byte("a \\")), tab);
        assert_eq!(begins(source, byte("\\["), byte("b\n")), 2);
        assert_eq!(begins(source, byte("\\["), byte("\\[")), 0);
    }
}
