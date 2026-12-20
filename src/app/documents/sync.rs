//! The source of a document and the PDF made of it, kept at one place: where
//! the caret is in the one is shown in the other, and a press on the other
//! puts the caret where what is pressed is written.
//!
//! The two are told of each other by their words ([`clew_core::printed`]), so
//! a PDF needs nothing made with it, and LaTeX's and Typst's are alike. They
//! are read, and looked up in, off the window's thread, one look-up at a time:
//! what is asked meanwhile is asked next.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use clew_core::highlight::{self, Lang};
use clew_core::latex::VERBATIM;
use clew_core::passages::order;
use clew_core::printed::{self, Part, Print, Source, Written};
use iced::Task;
use iced::widget::operation::{self, AbsoluteOffset};

use super::around::Reader;
use super::whole::{self, is_pdf};
use crate::app::runtime::VIEW_SYNC_PDF;
use crate::app::state::LandingAt;
use crate::editor::analyze;
use crate::editor::media::{Body, Mark, Pdf};
use crate::editor::pdf;
use crate::fs_scan::FileEntry;
use crate::graph::imports::{ImportGraph, Target};
use crate::viewer::{Col, PositionEncoding, Viewer};
use crate::{App, EditorMsg, Message, tr, ui};

/// What is asked of a document's source and its PDF.
#[derive(Debug, Clone)]
pub enum SyncMsg {
    /// Have the one follow the other, or no more: by the control over them.
    Toggle,
    /// The same, as another window has it now.
    Keep(bool),
    /// A press on a page of the PDF in `pane`.
    Pressed {
        pane: usize,
        at: OnPage,
    },
    /// A right press on one: `x` and `y` are where in the window.
    Menu {
        pane: usize,
        at: OnPage,
        x: f32,
        y: f32,
    },
    MenuClosed,
    /// Show in the PDF what is printed of the caret's place.
    GoToPdf,
    /// Go to where a place of a page is written: the one the menu was opened
    /// at, or the one being read.
    GoToSource,
}

/// A place of a page of a PDF: across it and down it, from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OnPage {
    pub page: usize,
    pub x: f32,
    pub y: f32,
}

/// The menu of a page of a PDF, open at `x`, `y` of the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageMenu {
    pub pane: usize,
    pub at: OnPage,
    pub x: f32,
    pub y: f32,
}

/// How the control that keeps the two together is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Synced {
    /// They are side by side, and each follows the other.
    On,
    Off,
    /// No PDF has been made.
    NoPdf,
}

/// The bytes of a PDF and its words, `None` for one that has none: a scan.
type PrintOf = (Arc<Vec<u8>>, Option<Arc<Print>>);

/// What is known of the documents in the panes.
#[derive(Default)]
pub struct Sync {
    /// The document of what each pane shows.
    known: [Option<Known>; 2],
    /// The files a document is written in: its own, as the import graph of
    /// this revision has them.
    parts: Option<(PathBuf, u64, Arc<Vec<InDocument>>)>,
    sides: Option<Sides>,
    /// The PDF last looked up in.
    print: Option<PrintOf>,
    source: Option<(SourceOf, Arc<Source>)>,
    /// The look-up on its way, and how many there have been.
    asked: Option<u64>,
    count: u64,
    /// What is to be done once it can be.
    next: Option<Want>,
    /// Where the PDF and the source are both at.
    at: Option<At>,
    pub menu: Option<PageMenu>,
}

/// The document of a file in a pane.
struct Known {
    of: KnownOf,
    /// The file it is compiled from.
    main: Option<PathBuf>,
    /// The PDF made of it, or of one that takes it in, as of `looked`.
    pdf: Option<PathBuf>,
    looked: Instant,
}

/// What [`Known`] is worked out of.
struct KnownOf {
    file: PathBuf,
    text: Arc<String>,
    highlighted: bool,
    graph: u64,
    files: Arc<Vec<FileEntry>>,
    made: Option<PathBuf>,
}

impl std::fmt::Debug for Sync {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sync")
            .field("sides", &self.sides)
            .field("asked", &self.asked)
            .field("next", &self.next)
            .finish_non_exhaustive()
    }
}

impl KnownOf {
    fn same(&self, other: &KnownOf) -> bool {
        self.file == other.file
            && Arc::ptr_eq(&self.text, &other.text)
            && self.highlighted == other.highlighted
            && self.graph == other.graph
            && Arc::ptr_eq(&self.files, &other.files)
            && self.made == other.made
    }
}

/// How many documents a file is in are looked for a PDF of.
const MOST_OVER: usize = 24;

/// A file a document is written in, and the files it takes in, each by the
/// line it does on, from 0.
type InDocument = (PathBuf, Vec<(usize, PathBuf)>);

/// The panes a document is in.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Sides {
    main: PathBuf,
    /// The one its PDF is in.
    pdf: usize,
    /// The one a file of its source is in, where one is.
    source: Option<usize>,
}

/// What a [`Source`] was read of.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SourceOf {
    main: PathBuf,
    graph: u64,
    /// The project's files as they were last seen to change.
    revision: u64,
}

/// What one of the two is to do.
#[derive(Debug, Clone, Copy)]
enum Want {
    /// The PDF: to show what is read of the source.
    Pdf(Why),
    /// The source: to be where a place of the PDF in `pane` is written.
    Source { pane: usize, at: OnPage, how: How },
    /// Both: to be as they are until one is pressed. What is read of the PDF
    /// is written nowhere, and the source is there without it.
    Stay,
}

/// Why the PDF is to show a place of the source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Why {
    /// It follows that.
    Kept,
    /// The reader asked it to.
    Asked,
    /// The same, and it was opened for it.
    Opened,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum How {
    /// The reader goes there, from the PDF.
    Go,
    /// The reader is reading the PDF, and the source follows.
    Follow,
    /// The source is brought to where the PDF is read.
    Align,
}

/// A place of a document's source: a file of it, and a line and a column of
/// that, from 0.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Here {
    file: PathBuf,
    line: usize,
    col: usize,
}

/// The file beside a PDF, and where in the source the caret is, if one was
/// put.
#[derive(Clone)]
struct Now {
    bytes: Arc<Vec<u8>>,
    file: PathBuf,
    text: Arc<String>,
    caret: Option<Here>,
}

/// Where both were left.
struct At {
    bytes: Arc<Vec<u8>>,
    file: PathBuf,
    /// Its text: none of a file that was still to be opened.
    text: Option<Arc<String>>,
    caret: Option<Here>,
    /// What is marked in the PDF: where the caret is, or what was read with
    /// that elsewhere.
    of: Here,
}

/// What a look-up has to say — with what it was made in, to be kept for the
/// next.
#[derive(Clone)]
pub struct LookedUp {
    number: u64,
    /// The pane its PDF was in, and the PDF.
    pane: usize,
    bytes: Arc<Vec<u8>>,
    print: Option<Arc<Print>>,
    of: SourceOf,
    source: Arc<Source>,
    look: Look,
    found: Option<Found>,
}

impl std::fmt::Debug for LookedUp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LookedUp")
            .field("number", &self.number)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
impl LookedUp {
    /// The answer waited for, that nothing was found.
    pub(crate) fn nothing(app: &App) -> LookedUp {
        LookedUp {
            number: app.proj.sync.asked.unwrap_or_default(),
            pane: 0,
            bytes: Arc::default(),
            print: None,
            of: SourceOf {
                main: PathBuf::new(),
                graph: 0,
                revision: 0,
            },
            source: Arc::new(Source::new([])),
            look: Look::Written {
                at: OnPage {
                    page: 0,
                    x: 0.0,
                    y: 0.0,
                },
                how: How::Go,
                near: None,
            },
            found: None,
        }
    }
}

/// A place of the PDF, and — where that was asked for — where it is written.
type Found = (Mark, Option<Written>);

/// What is looked up.
#[derive(Clone)]
enum Look {
    /// What is printed of a place of the source.
    Printed {
        now: Now,
        of: Here,
        /// The same column, as a byte of its line.
        column: usize,
        /// The page being read, and how far down it.
        near: f32,
        /// Whether the PDF goes there, where it is out of view.
        goes: bool,
        why: Why,
    },
    /// Where a place of the PDF is written.
    Written {
        at: OnPage,
        how: How,
        /// The caret's file and line.
        near: Option<(PathBuf, usize)>,
    },
}

/// How long it is until a PDF is looked for again on the disk.
const LOOK_AGAIN: Duration = Duration::from_secs(3);

/// The folders a PDF is written to, beside its source or at the project's
/// root.
const MADE_IN: [&str; 7] = ["build", "out", "output", "_build", "dist", "pdf", "target"];

/// Across a page, where a line of its first column is read.
const IN_COLUMN: f32 = 0.3;

/// How far down it what is seen `height` of from `y` on is read: a third of
/// the view down, or less where little is above it. At its beginning it is
/// read from there.
fn read_down(y: f32, height: f32) -> f32 {
    y + y.clamp(0.0, height / 3.0)
}

/// The files the document `main` is written in, in the order they are read
/// in; those that only serve it — its class, commands, lists of works — last.
fn parts_of(graph: &ImportGraph, main: &Path) -> Vec<InDocument> {
    let mut parts: Vec<InDocument> = Vec::new();
    let mut serving: Vec<PathBuf> = Vec::new();
    let mut waiting = vec![main.to_path_buf()];
    loop {
        // (From the top of the stack: what a file takes in is read before
        // what comes after it.)
        let Some(file) = waiting.pop().or_else(|| serving.pop()) else {
            return parts;
        };
        if parts.iter().any(|(known, _)| *known == file) {
            continue;
        }
        let lang = highlight::detect(&file).and_then(Lang::from_key);
        let mut takes_in = Vec::new();
        for edge in graph.imports(&file) {
            let Target::Internal(to) = &edge.target else {
                continue;
            };
            let name = &edge.specifier;
            let text = lang.is_some_and(|lang| order::taken_in(name, lang).is_some());
            match text || name.starts_with(VERBATIM) {
                true => takes_in.push((edge.line.saturating_sub(1), to.clone())),
                false => serving.push(to.clone()),
            }
        }
        takes_in.sort_by_key(|(line, _)| *line);
        waiting.extend(takes_in.iter().rev().map(|(_, to)| to.clone()));
        parts.push((file, takes_in));
    }
}

/// The PDF `v` shows, once its pages are known.
fn pdf_shown(v: &Viewer) -> Option<&Pdf> {
    match &v.media.as_ref()?.body {
        Body::Pdf(pdf) => Some(pdf),
        _ => None,
    }
}

fn pdf_shown_mut(v: &mut Viewer) -> Option<&mut Pdf> {
    match &mut v.media.as_mut()?.body {
        Body::Pdf(pdf) => Some(pdf),
        _ => None,
    }
}

/// How far down a book `v`, a PDF, is read: its page, from 0, and how much of
/// it is above the middle of the view.
fn read_at(v: &Viewer) -> Option<f32> {
    let room = v.media.as_ref()?.room?;
    let (page, down) = pdf_shown(v)?.place_at(room.width, v.scroll_y + room.height / 2.0);
    Some(page as f32 + down.clamp(0.0, 1.0))
}

impl App {
    // ------------------------------------------------------- what is there

    fn pane(&self, pane: usize) -> Option<&Viewer> {
        (pane == 0 || self.proj.split)
            .then(|| self.proj.panes.get(pane)?.as_ref())
            .flatten()
    }

    /// Know the document of what `pane` shows: worked out again when that,
    /// or what is round it, has changed, its PDF looked for now and then.
    fn know_document(&mut self, pane: usize) {
        let project = self.proj.project.as_ref();
        let shown = self.pane(pane).zip(project).filter(|(v, _)| {
            is_pdf(&v.abs) || matches!(v.lang_key, Some("latex" | "typst" | "bibtex"))
        });
        let Some((v, project)) = shown else {
            self.proj.sync.known[pane] = None;
            return;
        };
        let of = KnownOf {
            file: v.abs.clone(),
            text: v.source.clone(),
            highlighted: v.highlighted,
            graph: self.proj.import_graph_rev,
            files: project.files.clone(),
            made: self.last_made(),
        };
        let before = self.proj.sync.known[pane].as_ref();
        let kept = before.filter(|known| known.of.same(&of));
        if kept.is_some_and(|known| known.looked.elapsed() < LOOK_AGAIN) {
            return;
        }
        let main = match kept {
            Some(known) => known.main.clone(),
            None => self.document_of(v),
        };
        let known = kept.and_then(|known| known.pdf.as_deref());
        let pdf = match is_pdf(&v.abs) {
            true => Some(v.abs.clone()),
            false => main.as_ref().and_then(|main| {
                let own = self.pdf_of(main, known);
                own.or_else(|| self.pdf_over(&v.abs, known))
            }),
        };
        self.proj.sync.known[pane] = Some(Known {
            of,
            main,
            pdf,
            looked: Instant::now(),
        });
    }

    /// The PDF of a document that takes `file` in, one on its own as well: a
    /// chapter with a class can be compiled alone, and is read in the book's.
    fn pdf_over(&self, file: &Path, known: Option<&Path>) -> Option<PathBuf> {
        let mut over = whole::over(&self.proj.import_graph, file);
        let made = self.last_made();
        over.sort_by_key(|main| Some(main) != made.as_ref());
        let mut over = over.iter().take(MOST_OVER);
        over.find_map(|main| self.pdf_of(main, known))
    }

    /// The PDF made of the document `main`: the last run's, else one of its
    /// name — beside it, in a folder such are written to, or wherever the
    /// project has one that is nobody else's. `known` is the one it was.
    fn pdf_of(&self, main: &Path, known: Option<&Path>) -> Option<PathBuf> {
        let project = self.proj.project.as_ref()?;
        let made = self.last_made();
        let ran = self.debug.plan.as_ref().and_then(|plan| plan.document());
        if ran.is_some_and(|ran| project.root.join(ran) == main)
            && let Some(pdf) = self.made_pdf()
        {
            return Some(pdf);
        }
        let beside = main.with_extension("pdf");
        let (folder, name) = (beside.parent()?, beside.file_name()?);
        let folders = [folder, project.root.as_path()];
        let written = folders.iter().flat_map(|folder| {
            let made_in = MADE_IN.iter().map(|made_in| folder.join(made_in));
            made_in.map(|made_in| made_in.join(name))
        });
        let local = self.local_project_state();
        let listed = || project.files.iter().map(|file| file.abs.as_path());
        let there = |pdf: &PathBuf| match local {
            true => pdf.is_file(),
            false => listed().any(|file| file == pdf),
        };
        let its_own = |pdf: &Path| {
            Some(pdf) == known || self.source_of(pdf, made.clone()).as_deref() == Some(main)
        };
        let mut likely = std::iter::once(beside.clone()).chain(written);
        let found = likely.find(|pdf| there(pdf) && its_own(pdf));
        found.or_else(|| {
            let of_name = listed().filter(|file| file.file_name() == Some(name));
            let mut of_name: Vec<&Path> = of_name.filter(|pdf| its_own(pdf)).collect();
            of_name.sort_by_key(|pdf| pdf.components().count());
            of_name.first().map(|pdf| pdf.to_path_buf())
        })
    }

    /// The panes of the PDF on screen and of what it is made of.
    fn sides_now(&mut self) -> Option<Sides> {
        let active = self.proj.active.min(1);
        let shows = |pane: &usize| self.pane(*pane).is_some_and(|v| pdf_shown(v).is_some());
        let main_of = |pane: usize| self.proj.sync.known[pane].as_ref()?.main.clone();
        let of = |pane: usize| Some((pane, main_of(pane)?));
        let (pdf, main) = [active, 1 - active]
            .into_iter()
            .filter(shows)
            .find_map(of)?;
        let graph = self.proj.import_graph_rev;
        let known = self.proj.sync.parts.as_ref();
        if known.is_none_or(|(of, revision, _)| *of != main || *revision != graph) {
            let parts = parts_of(&self.proj.import_graph, &main);
            self.proj.sync.parts = Some((main.clone(), graph, Arc::new(parts)));
        }
        let (_, _, parts) = self.proj.sync.parts.as_ref()?;
        let is_part = |v: &Viewer| v.media.is_none() && parts.iter().any(|(of, _)| *of == v.abs);
        let source = Some(1 - pdf).filter(|&pane| self.pane(pane).is_some_and(is_part));
        Some(Sides { main, pdf, source })
    }

    /// Whether `pane` is still to show what it was asked to.
    fn is_opening(&self, pane: usize) -> bool {
        let reading = |v: &Viewer| {
            let media = v.media.as_ref();
            media.is_some_and(|media| match media.body {
                Body::Reading => true,
                Body::Pdf(_) => media.room.is_none(),
                _ => false,
            })
        };
        self.proj.link.pane_pending[pane].is_some() || self.pane(pane).is_some_and(reading)
    }

    /// How the control that keeps a document and its PDF together is drawn
    /// over the file being read: not at all where that is no document's.
    pub(crate) fn synced(&self) -> Option<Synced> {
        if !pdf::DRAWN {
            return None;
        }
        let sync = &self.proj.sync;
        if sync.sides.as_ref().is_some_and(|s| s.source.is_some()) {
            return Some(match self.sync_pdf {
                true => Synced::On,
                false => Synced::Off,
            });
        }
        let known = sync.known[self.proj.active.min(1)].as_ref()?;
        known.main.as_ref()?;
        Some(match known.pdf {
            Some(_) => Synced::Off,
            None => Synced::NoPdf,
        })
    }

    /// The word of `pane`'s code that its PDF beside it, which is being read,
    /// is at: its line, and from where on it to where. The caret is there, and
    /// is seen only where the code is read itself.
    pub(crate) fn word_beside(&self, pane: usize) -> Option<(usize, (usize, usize))> {
        let sides = self.proj.sync.sides.as_ref()?;
        let read = sides.source == Some(pane) && sides.pdf == self.proj.active;
        let marked = |v: &Viewer| pdf_shown(v).is_some_and(|pdf| pdf.mark.is_some());
        if !(read && self.pane(sides.pdf).is_some_and(marked)) {
            return None;
        }
        let v = self.pane(pane)?;
        let (line, col) = v.caret?;
        Some((line, analyze::printed_word_at(v.lines.get(line)?, col)))
    }

    /// Whether the PDF in `pane` is one of a document of the project.
    pub(crate) fn pdf_has_source(&self, pane: usize) -> bool {
        let known = self.proj.sync.known.get(pane).and_then(Option::as_ref);
        known.is_some_and(|known| is_pdf(&known.of.file) && known.main.is_some())
    }

    /// Whether a PDF has been made of the document in `pane`; nothing for
    /// what is no source of one, and where no PDF is drawn.
    pub(crate) fn source_has_pdf(&self, pane: usize) -> Option<bool> {
        let known = self.proj.sync.known.get(pane)?.as_ref()?;
        (pdf::DRAWN && known.main.is_some() && !is_pdf(&known.of.file))
            .then_some(known.pdf.is_some())
    }

    // --------------------------------------------------------- what is asked

    pub(crate) fn on_sync(&mut self, msg: SyncMsg) -> Task<Message> {
        match msg {
            SyncMsg::Toggle => self.toggle_sync(),
            SyncMsg::Keep(on) => {
                self.have_sync(on);
                Task::none()
            }
            SyncMsg::Pressed { pane, at } => {
                let together = self.synced() == Some(Synced::On);
                let how = match self.modifiers.command() {
                    true => Some(How::Go),
                    false => together.then_some(How::Follow),
                };
                if let Some(how) = how {
                    self.proj.sync.next = Some(Want::Source { pane, at, how });
                }
                Task::none()
            }
            SyncMsg::Menu { pane, at, x, y } => {
                if pane == 0 || self.proj.split {
                    self.proj.active = pane;
                }
                // Told where it is down the pages, not in the window.
                let v = self.pane(pane);
                let (over, up) = v.map_or((0.0, 0.0), |v| (v.scroll_x, v.scroll_y));
                let (x, y) = (x - over, y - up);
                self.proj.context_menu = None;
                self.proj.tree_menu = None;
                self.proj.sync.menu = Some(PageMenu { pane, at, x, y });
                Task::none()
            }
            SyncMsg::MenuClosed => {
                self.proj.sync.menu = None;
                Task::none()
            }
            SyncMsg::GoToPdf => {
                self.proj.context_menu = None;
                self.go_to_pdf()
            }
            SyncMsg::GoToSource => {
                let menu = self.proj.sync.menu.take();
                let pane = self.proj.active;
                let at = menu.map(|menu| (menu.pane, menu.at));
                if let Some((pane, at)) = at.or_else(|| Some((pane, self.page_read(pane)?))) {
                    let how = How::Go;
                    self.proj.sync.next = Some(Want::Source { pane, at, how });
                }
                Task::none()
            }
        }
    }

    /// Keep the two together from now on, or no more.
    fn have_sync(&mut self, on: bool) {
        if self.sync_pdf != on {
            self.sync_pdf = on;
            self.keep_view_pref(VIEW_SYNC_PDF, on);
        }
        self.proj.sync.at = None;
        if !on {
            self.unmark();
        }
    }

    /// On, the other of the two is brought to the one being read — opened in
    /// the other half, where it is not there.
    fn toggle_sync(&mut self) -> Task<Message> {
        let on = self.synced() != Some(Synced::On);
        self.have_sync(on);
        if !on {
            return Task::none();
        }
        let pane = self.proj.active.min(1);
        match self.page_read(pane) {
            Some(at) if self.pdf_has_source(pane) => {
                let how = How::Align;
                self.proj.sync.next = Some(Want::Source { pane, at, how });
                Task::none()
            }
            // (Beside its source it follows the caret: it is kept so now.)
            _ if self.synced() == Some(Synced::On) => Task::none(),
            _ => self.show_pdf(),
        }
    }

    /// The place of its PDF that `pane` is read at.
    fn page_read(&self, pane: usize) -> Option<OnPage> {
        let v = self.pane(pane)?;
        let room = v.media.as_ref()?.room?;
        let down = read_down(v.scroll_y, room.height);
        let (page, y) = pdf_shown(v)?.place_at(room.width, down);
        Some(OnPage {
            page,
            x: IN_COLUMN,
            y: y.clamp(0.0, 1.0),
        })
    }

    /// Show what is printed of the caret's place: in the half the PDF is in,
    /// else in the other half, opened for it.
    fn go_to_pdf(&mut self) -> Task<Message> {
        let sides = self.proj.sync.sides.as_ref();
        let there = sides.is_some_and(|sides| sides.source.is_some());
        let why = if there { Why::Asked } else { Why::Opened };
        self.proj.sync.next = Some(Want::Pdf(why));
        match there {
            true => Task::none(),
            false => self.show_pdf(),
        }
    }

    /// Open the PDF made of the document being read beside it.
    fn show_pdf(&mut self) -> Task<Message> {
        let pane = self.proj.active.min(1);
        let known = self.proj.sync.known[pane].as_ref();
        let source = known.filter(|known| !is_pdf(&known.of.file));
        let Some(pdf) = source.and_then(|known| known.pdf.clone()) else {
            return Task::none();
        };
        self.put_away_page();
        self.load_into(1 - pane, pdf, None)
    }

    // ---------------------------------------------------------- done unasked

    /// Have the source and the PDF of the document on screen be where the
    /// other is, where they are kept so, and do what was asked of them once
    /// it can be. Run after every update: with no document there, and with
    /// nothing to be done, it is a comparison.
    pub(crate) fn sync_pdf(&mut self) -> Option<Task<Message>> {
        if !pdf::DRAWN {
            return None;
        }
        for pane in 0..2 {
            self.know_document(pane);
        }
        // (Between two files a pane shows neither.)
        if (0..2).any(|pane| self.is_opening(pane)) {
            return None;
        }
        let sides = self.sides_now();
        let sync = &mut self.proj.sync;
        if sync.sides != sides {
            // Another document, or the two have moved: where they were says
            // nothing any more.
            let parted = sides.as_ref().is_none_or(|sides| sides.source.is_none());
            let another = sync.sides.as_ref().map(|s| &s.main) != sides.as_ref().map(|s| &s.main);
            sync.sides = sides.clone();
            if parted || another {
                sync.at = None;
                self.unmark();
            }
        }
        let Some(sides) = sides else {
            // Its texts are kept no longer than it is read.
            let sync = &mut self.proj.sync;
            (sync.parts, sync.print, sync.source) = (None, None, None);
            sync.next = None;
            return None;
        };
        if self.proj.sync.asked.is_some() {
            return None;
        }
        match self.proj.sync.next.take() {
            Some(Want::Source { pane, at, how }) => self.look_for_source(&sides, pane, at, how),
            Some(Want::Pdf(why)) => {
                let now = self.beside(&sides)?;
                let of = self.read_in_source(&sides, &now)?;
                self.look_for_page(&sides, now, of, true, why)
            }
            Some(Want::Stay) => {
                let now = self.beside(&sides)?;
                let of = now.caret.clone().unwrap_or_else(|| Here {
                    file: now.file.clone(),
                    line: 0,
                    col: 0,
                });
                self.proj.sync.at = Some(At {
                    bytes: now.bytes,
                    file: now.file,
                    text: Some(now.text),
                    caret: now.caret,
                    of,
                });
                None
            }
            None => self.follow_source(&sides),
        }
    }

    /// The source beside the PDF, as it is now.
    fn beside(&self, sides: &Sides) -> Option<Now> {
        let v = self.pane(sides.source?)?;
        let caret = match v.within() {
            // (Of a file its page takes in.)
            Some(within) => Some((self.named_so(&within.rel)?, within.at)),
            None => v.caret.map(|caret| (v.abs.clone(), caret)),
        };
        Some(Now {
            bytes: pdf_shown(self.pane(sides.pdf)?)?.bytes.clone(),
            file: v.abs.clone(),
            text: v.source.clone(),
            caret: caret.map(|(file, (line, col))| Here { file, line, col }),
        })
    }

    /// The project's file `rel`.
    fn named_so(&self, rel: &str) -> Option<PathBuf> {
        Some(self.proj.project.as_ref()?.root.join(rel))
    }

    /// Where the source is read: at the caret — or, with none put, or that
    /// scrolled out of view, where the view is.
    fn read_in_source(&self, sides: &Sides, now: &Now) -> Option<Here> {
        let pane = sides.source?;
        let gone = |at: &&Here| self.in_view(pane, &at.file, at.line, false) == Some(false);
        if let Some(caret) = now.caret.as_ref().filter(|at| !gone(at)) {
            return Some(caret.clone());
        }
        let v = self.pane(pane)?;
        let (file, line) = match v.shows_page() {
            Some(doc) => {
                let seen = v.page.seen.get();
                let item = if seen.top == 0 { 0 } else { seen.third };
                let place = doc.place_of(item)?;
                let file = place.file.as_deref().map(|rel| self.named_so(rel));
                let line = place.line.saturating_sub(1);
                (file.unwrap_or_else(|| Some(v.abs.clone()))?, line)
            }
            None => {
                let down = read_down(v.scroll_y, v.viewport_h);
                let line = v.line_at_row((down / self.line_height()) as usize);
                (v.abs.clone(), line)
            }
        };
        Some(Here { file, line, col: 0 })
    }

    /// The caret has moved, or another file is read: the PDF follows. The PDF
    /// has been made again, or the text written on: what is marked of it is
    /// looked for anew, and the view stays.
    fn follow_source(&mut self, sides: &Sides) -> Option<Task<Message>> {
        let now = self.beside(sides)?;
        let before = self.proj.sync.at.as_mut();
        let together = before.is_some();
        let stayed = before.filter(|at| at.file == now.file && at.caret == now.caret);
        if !self.sync_pdf {
            // What was gone to is marked until the caret is elsewhere.
            if stayed.is_none() && self.proj.sync.at.take().is_some() {
                self.unmark();
            }
            return None;
        }
        let goes = stayed.is_none();
        let of = match stayed {
            Some(at) => {
                let known = at.text.get_or_insert_with(|| now.text.clone());
                if Arc::ptr_eq(known, &now.text) && Arc::ptr_eq(&at.bytes, &now.bytes) {
                    return None;
                }
                at.of.clone()
            }
            // (The two are just brought together, or a file was opened and
            // not pressed: wherever it is read.)
            None => match now.caret.clone().filter(|_| together) {
                Some(caret) => caret,
                None => self.read_in_source(sides, &now)?,
            },
        };
        self.look_for_page(sides, now, of, goes, Why::Kept)
    }

    /// The source was pressed: the PDF goes there, though the caret was there
    /// before. The reader may have scrolled it since.
    pub(crate) fn source_pressed(&mut self) {
        if let Some(at) = self.proj.sync.at.as_mut().filter(|_| self.sync_pdf) {
            at.caret = None;
        }
    }

    fn unmark(&mut self) {
        let panes = self.proj.panes.iter_mut().flatten();
        for pdf in panes.filter_map(pdf_shown_mut) {
            pdf.mark = None;
        }
    }

    // ---------------------------------------------------------- looking it up

    fn look_for_page(
        &mut self,
        sides: &Sides,
        now: Now,
        of: Here,
        goes: bool,
        why: Why,
    ) -> Option<Task<Message>> {
        let v = self.pane(sides.source?)?;
        let text = match v.abs == of.file {
            true => v.source_line(of.line),
            false => {
                let known = self.proj.sync.source.as_ref();
                let text = known.and_then(|(_, source)| source.text(&of.file));
                text.and_then(|text| text.lines().nth(of.line))
            }
        };
        let column = text.map_or(0, |text| {
            Col(of.col).to_offset(text, PositionEncoding::Utf8)
        });
        let near = read_at(self.pane(sides.pdf)?)?;
        self.look_up(
            sides,
            Look::Printed {
                now,
                of,
                column,
                near,
                goes,
                why,
            },
        )
    }

    fn look_for_source(
        &mut self,
        sides: &Sides,
        pane: usize,
        at: OnPage,
        how: How,
    ) -> Option<Task<Message>> {
        // (The other half may have been given to another PDF since.)
        if sides.pdf != pane {
            return None;
        }
        let caret = self.beside(sides).and_then(|now| now.caret);
        let near = caret.map(|at| (at.file, at.line));
        self.look_up(sides, Look::Written { at, how, near })
    }

    /// Look `look` up in the PDF and the source of `sides`, each read first
    /// where it has not been, or has changed since.
    fn look_up(&mut self, sides: &Sides, look: Look) -> Option<Task<Message>> {
        let bytes = pdf_shown(self.pane(sides.pdf)?)?.bytes.clone();
        let sync = &self.proj.sync;
        let print = sync
            .print
            .as_ref()
            .filter(|(of, _)| Arc::ptr_eq(of, &bytes));
        let print = print.map(|(_, print)| print.clone());
        let of = SourceOf {
            main: sides.main.clone(),
            graph: self.proj.import_graph_rev,
            revision: self.proj.registry.revision(),
        };
        // The file on screen, as it is there.
        let open = sides.source.and_then(|pane| self.pane(pane));
        let open = open.map(|v| (v.abs.clone(), v.source.clone()));
        let still = |source: &Source| {
            open.as_ref().is_none_or(|(file, now)| {
                let text = source.text(file);
                text.is_some_and(|text| Arc::ptr_eq(text, now) || text == now)
            })
        };
        let source = sync.source.as_ref();
        let source = source.filter(|(kept, source)| *kept == of && still(source));
        let source = source.map(|(_, source)| source.clone());
        let (_, _, parts) = sync.parts.as_ref()?;
        let parts = parts.clone();
        let reader = self.reader()?;
        let number = sync.count + 1;
        self.proj.sync.count = number;
        self.proj.sync.asked = Some(number);
        let stamp = self.stamp();
        let pane = sides.pdf;
        let looked_up = async move {
            let read = bytes.clone();
            let words = move || pdf::words(&read).map(Arc::new);
            let print = match print {
                Some(print) => print,
                None => tokio::task::spawn_blocking(words).await.ok().flatten(),
            };
            let source = match source {
                Some(source) => source,
                None => read_source(&parts, open, reader).await,
            };
            let found = {
                let (look, print, source) = (look.clone(), print.clone(), source.clone());
                tokio::task::spawn_blocking(move || look.up(print.as_deref()?, &source))
            };
            Box::new(LookedUp {
                number,
                pane,
                bytes,
                print,
                of,
                source,
                look,
                // (One that fell over has found nothing.)
                found: found.await.ok().flatten(),
            })
        };
        Some(Task::perform(looked_up, move |answer| {
            Message::Editor(EditorMsg::LookedUp {
                stamp: stamp.clone(),
                answer,
            })
        }))
    }

    /// The answer to a look-up: the last one asked for, or it says nothing.
    pub(crate) fn on_looked_up(&mut self, answer: LookedUp) -> Task<Message> {
        let LookedUp {
            number,
            pane,
            bytes,
            print,
            of,
            source,
            look,
            found,
        } = answer;
        if self.proj.sync.asked != Some(number) {
            return Task::none();
        }
        let main = of.main.clone();
        let sync = &mut self.proj.sync;
        sync.asked = None;
        sync.print = Some((bytes.clone(), print));
        sync.source = Some((of, source.clone()));
        // Of a PDF that has been made again since, or put away, it says
        // nothing any more: it is asked of the new one.
        let shown = [pane, 1 - pane].into_iter().find(|&pane| {
            let pdf = self.pane(pane).and_then(pdf_shown);
            pdf.is_some_and(|pdf| Arc::ptr_eq(&pdf.bytes, &bytes))
        });
        let Some(pane) = shown else {
            return Task::none();
        };
        match look {
            Look::Printed {
                now, of, goes, why, ..
            } => {
                // (Kept together no more since.)
                if why == Why::Kept && !self.sync_pdf {
                    return Task::none();
                }
                self.proj.sync.at = Some(At {
                    bytes,
                    file: now.file,
                    text: Some(now.text),
                    caret: now.caret,
                    of,
                });
                if why == Why::Asked && found.is_none() {
                    self.status = tr!("Not in the PDF").into();
                }
                self.mark(pane, found.map(|(mark, _)| mark), goes)
            }
            Look::Written { how, .. } => {
                if how == How::Follow && !self.sync_pdf {
                    return Task::none();
                }
                let Some((mark, Some(to))) = found else {
                    return self.no_source(pane, how, &main);
                };
                let line = source.text(&to.file);
                let line = line.and_then(|text| text.lines().nth(to.line));
                let col = Col::from_offset(line.unwrap_or(""), to.column, PositionEncoding::Utf8);
                let here = Here {
                    file: to.file.clone(),
                    line: to.line,
                    col: col.0,
                };
                // A page that takes the file in has the place already.
                let beside = 1 - pane.min(1);
                let item = self.item_taken_in(beside, &here);
                let item = item.filter(|_| how != How::Go);
                let page = self.pane(beside).filter(|_| item.is_some());
                self.proj.sync.at = Some(At {
                    bytes,
                    file: page.map_or_else(|| to.file.clone(), |v| v.abs.clone()),
                    text: None,
                    caret: Some(here.clone()),
                    of: here.clone(),
                });
                let marked = self.mark(pane, Some(mark), false);
                let item = item.map(|item| (item, (here.line, here.col)));
                Task::batch([marked, self.land_in_source(pane, to, item, how)])
            }
        }
    }

    // ------------------------------------------------------------- going there

    /// Have `mark` on the PDF in `pane`, and the PDF go to it, where it
    /// `goes` and it is not in view.
    fn mark(&mut self, pane: usize, mark: Option<Mark>, goes: bool) -> Task<Message> {
        let Some(v) = self.proj.panes[pane].as_mut() else {
            return Task::none();
        };
        let from = v.scroll_y;
        let Some(media) = v.media.as_mut() else {
            return Task::none();
        };
        let (Some(room), Body::Pdf(pdf)) = (media.room, &mut media.body) else {
            return Task::none();
        };
        pdf.mark = mark;
        let to = mark.filter(|_| goes);
        let y = to.map_or(from, |mark| pdf.scroll_to(&mark, room, from));
        if (y - from).abs() < 0.5 {
            return Task::none();
        }
        self.scroll_pdf(pane, y)
    }

    /// Scroll the PDF in `pane` to `y` down its pages.
    pub(crate) fn scroll_pdf(&mut self, pane: usize, y: f32) -> Task<Message> {
        let Some(v) = self.proj.panes.get_mut(pane).and_then(Option::as_mut) else {
            return Task::none();
        };
        if let Some(media) = v.media.as_mut() {
            media.sent_from(v.scroll_y);
        }
        v.scroll_y = y;
        let scroll = operation::scroll_to(ui::code_scroll_id(pane), AbsoluteOffset { x: 0.0, y });
        Task::batch([scroll, self.draw_pdf_pages()])
    }

    /// The caret goes to `to`, from the PDF in `pane`: in the half the source
    /// is in, or the other one, opened for it. The reader goes with it, or
    /// stays at the PDF. `item`: the block of the page there that has it, of a
    /// file taken in, and the line and column of it.
    fn land_in_source(
        &mut self,
        pane: usize,
        to: Written,
        item: Option<(usize, (usize, usize))>,
        how: How,
    ) -> Task<Message> {
        let split = match self.proj.split {
            true => Task::none(),
            false => self.on_toggle_split(),
        };
        let other = 1 - pane.min(1);
        self.proj.active = other;
        let here = self.proj.panes[other]
            .as_ref()
            .is_some_and(|v| v.abs == to.file && v.media.is_none());
        let in_view = || self.in_view(other, &to.file, to.line, true) == Some(true);
        let landed = match item {
            Some((item, at)) => self.move_caret(other, |v| {
                v.caret_to_item(item, Some(at));
                v.mark_item(item);
            }),
            None if here && in_view() => self.move_caret_to(other, &to),
            None => {
                // A file of the document gone to is a stop on the way; in the
                // same file, what follows the PDF is none.
                let stop = how == How::Go || !here;
                let line = to.line;
                let at = LandingAt::Char(to.column, PositionEncoding::Utf8);
                self.proj.landing_next = Some((to.file.clone(), line, at));
                self.proj.centred_next = Some(0);
                // (What is gone to is in the code, not in what stands in its
                // place.)
                if self.proj.diff.as_ref().is_some_and(|d| d.abs == to.file) {
                    self.proj.diff = None;
                    self.proj.diff_refresh = None;
                }
                self.open_file(to.file, Some(line + 1), stop)
            }
        };
        if how != How::Go {
            self.proj.active = pane;
        }
        Task::batch([split, landed])
    }

    /// What is pressed is nowhere in the source: a page the class writes, a
    /// picture's. The source is there to be gone to all the same, where it
    /// was asked for and is not on screen; and the PDF stays at what is read
    /// of it, and does not go where the source begins.
    fn no_source(&mut self, pane: usize, how: How, main: &Path) -> Task<Message> {
        if how == How::Follow {
            return Task::none();
        }
        if how == How::Go {
            self.status = tr!("Not in the source").into();
        }
        self.proj.sync.next = Some(Want::Stay);
        let shown = self.proj.sync.sides.as_ref();
        if shown.is_some_and(|sides| sides.source.is_some()) {
            return Task::none();
        }
        let split = match self.proj.split {
            true => Task::none(),
            false => self.on_toggle_split(),
        };
        self.proj.active = 1 - pane.min(1);
        let opened = self.open_file(main.to_path_buf(), None, true);
        if how != How::Go {
            self.proj.active = pane;
        }
        Task::batch([split, opened])
    }

    /// The block line `here` of a file is in, in the page `pane` shows of
    /// another that takes it in.
    fn item_taken_in(&self, pane: usize, here: &Here) -> Option<usize> {
        let v = self.pane(pane).filter(|v| v.abs != here.file)?;
        let rel = self.rel_of(&here.file);
        v.shows_page()?.item_at(Some(&rel), here.line + 1)
    }

    /// Whether line `line0` of `file` is on screen in `pane`, as the code, or
    /// the page, it is read as — `whole`: and not cut off by the view's edge.
    /// Nothing where that is not known.
    pub(crate) fn in_view(
        &self,
        pane: usize,
        file: &Path,
        line0: usize,
        whole: bool,
    ) -> Option<bool> {
        let over = self.proj.time_travel.is_some()
            || self.proj.diff.is_some()
            || ui::pane_cover(self).is_some();
        let v = self.pane(pane).filter(|_| !over)?;
        if let Some(doc) = v.shows_page() {
            let rel = (v.abs != file).then(|| self.rel_of(file));
            let item = doc.item_at(rel.as_deref(), line0 + 1)?;
            let seen = v.page.seen.get();
            return Some((seen.top..=seen.foot).contains(&item));
        }
        if !(v.abs == file && v.shows_lines() && v.viewport_measured) {
            return None;
        }
        let height = self.line_height();
        let top = v.row_of(line0) as f32 * height;
        let past = if whole { 0.0 } else { height };
        let seen = v.scroll_y - past..=v.scroll_y + v.viewport_h - height + past;
        // (A line folded away is in no row.)
        let has_row = v.line_at_row(v.row_of(line0)) == line0;
        Some(has_row && seen.contains(&top))
    }

    /// Put the caret of `pane` at `to`, which is in view.
    fn move_caret_to(&mut self, pane: usize, to: &Written) -> Task<Message> {
        self.move_caret(pane, |v| {
            let text = v.source_line(to.line).unwrap_or("");
            let col = Col::from_offset(text, to.column, PositionEncoding::Utf8);
            v.visual = None;
            v.selection = None;
            v.caret = Some((to.line, col.0));
            v.target_line = Some(to.line + 1);
            if let Some(doc) = v.shows_page().cloned() {
                v.page.gone_to = doc.item_at(None, to.line + 1);
                v.page.at_caret = true;
            }
        })
    }

    /// Have `put` put the caret of `pane` elsewhere, and what follows it
    /// follow.
    fn move_caret(&mut self, pane: usize, put: impl FnOnce(&mut Viewer)) -> Task<Message> {
        self.code_focused = true;
        self.code_jump = None;
        let Some(v) = self.proj.panes[pane].as_mut() else {
            return Task::none();
        };
        put(v);
        let y = v.scroll_y;
        self.reader_moved_caret(pane);
        let x = self.across_to_caret(pane);
        let along = operation::scroll_to(ui::code_scroll_id(pane), AbsoluteOffset { x, y });
        let follow = self.follow_caret(along);
        Task::batch([follow, self.sync_reading_context()])
    }
}

impl Look {
    /// Look it up in `print`, the PDF's words, and `source`.
    fn up(self, print: &Print, source: &Source) -> Option<Found> {
        let mark = |word: usize| {
            let at = print.words()[word];
            Mark {
                page: at.page as usize,
                word: at.place,
                line: print.line_of(word),
            }
        };
        match self {
            Look::Printed {
                of, column, near, ..
            } => {
                let place = (of.file.as_path(), of.line, column);
                let word = printed::printed(source, place, print, near)?;
                Some((mark(word), None))
            }
            Look::Written { at, how, near } => {
                let near = near.as_ref().map(|(file, line)| (file.as_path(), *line));
                let page = at.page as u32;
                // (A press beside the text, where the source only follows,
                // is none on a word.)
                let word = match how {
                    How::Follow => print.word_at(page, at.x, at.y),
                    How::Go | How::Align => print.word_near(page, at.x, at.y),
                }?;
                let written = printed::written(print, word, source, near)?;
                Some((mark(word), Some(written)))
            }
        }
    }
}

/// The document of `parts`, as it is written now: `open`, the file on screen,
/// as it is there.
async fn read_source(
    parts: &[InDocument],
    open: Option<(PathBuf, Arc<String>)>,
    reader: Reader,
) -> Arc<Source> {
    let is_open = |file: &PathBuf| open.as_ref().is_some_and(|(open, _)| open == file);
    let files = parts.iter().map(|(file, _)| file);
    let files = files.filter(|file| !is_open(file)).cloned().collect();
    let mut texts = reader.read(files).await;
    let parts: Vec<Part> = parts
        .iter()
        .filter_map(|(path, takes_in)| {
            let text = match &open {
                Some((file, text)) if file == path => text.clone(),
                _ => Arc::new(texts.remove(path)?),
            };
            Some(Part {
                path: path.clone(),
                text,
                takes_in: takes_in.clone(),
            })
        })
        .collect();
    let read = tokio::task::spawn_blocking(move || Source::new(parts));
    Arc::new(read.await.unwrap_or_else(|_| Source::new([])))
}
