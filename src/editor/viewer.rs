//! State for the read-only code viewer: the document (raw source plus its
//! highlighted display lines), the caret, the selection, folds, and the
//! per-document memos. Drawing — including virtualization, which paints only
//! the rows intersecting the viewport — is the [`crate::codeview`] widget's job.
//!
//! Columns: everything here speaks DISPLAY columns ([`Col`]): chars of a line
//! with tabs expanded to four spaces and CR stripped, exactly what the display
//! lines hold. Language servers speak UTF-8 or UTF-16 offsets into the RAW
//! line, in the encoding the server negotiated ([`PositionEncoding`], the one
//! encoding type); [`Col::to_offset`] and [`Col::from_offset`] are the one
//! crossing, applied to the raw line a caller has in hand.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

pub use crate::lsp::client::PositionEncoding;

use crate::analyze;

/// The source of [`Viewer::generation`]: one counter for the whole process.
static GENERATIONS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub(crate) fn next_generation() -> u64 {
    GENERATIONS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}
use super::mddoc::Seen;
use crate::codeview::Annotations;
use crate::highlight::{HlLine, Lang};
use crate::outline::Symbol;
use clew_core::passages::folds::{self, Folds};

/// Maximum file size we attempt to display.
pub const MAX_FILE_BYTES: usize = 4 * 1024 * 1024;

/// Inlay hints of a document: 0-based display line → chips `(display column,
/// label)`, sorted by column.
pub type InlayHints = HashMap<usize, Vec<(usize, String)>>;

/// A display column: an index into a line's display chars (tabs expanded to
/// four columns, CR stripped). Distinct from a byte offset and from an LSP
/// character offset, which count the RAW line in the server's encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Col(pub usize);

impl From<Col> for usize {
    fn from(col: Col) -> usize {
        col.0
    }
}

impl Col {
    /// Display width of one raw character.
    fn width(ch: char) -> usize {
        match ch {
            '\r' => 0,
            '\t' => 4,
            _ => 1,
        }
    }

    /// The offset of this display column on `raw_line`, in `enc` units. A
    /// column inside a tab's expansion resolves past the tab; a column past
    /// the end clamps to the line's length.
    pub fn to_offset(self, raw_line: &str, enc: PositionEncoding) -> usize {
        let mut col = 0usize;
        let mut off = 0usize;
        for ch in raw_line.chars() {
            if col >= self.0 {
                break;
            }
            col += Col::width(ch);
            off += enc.units(ch);
        }
        off
    }

    /// The display column at `offset` (in `enc` units) on `raw_line`. An
    /// offset that splits a character (inside a UTF-8 sequence or a UTF-16
    /// surrogate pair — a server should never send one) resolves to the
    /// column after that character; past the end clamps to the line's width.
    pub fn from_offset(raw_line: &str, offset: usize, enc: PositionEncoding) -> Col {
        let mut col = 0usize;
        let mut off = 0usize;
        for ch in raw_line.chars() {
            if off >= offset {
                break;
            }
            col += Col::width(ch);
            off += enc.units(ch);
        }
        Col(col)
    }
}

/// A caret position: (0-based line, 0-based display column).
pub type Pos = (usize, usize);

/// A character-level selection: (anchor, head), each a caret position.
/// Positions are caret-between-characters; the selection covers everything
/// between them in document order. Columns are display columns (tabs expanded).
pub type Selection = (Pos, Pos);

/// A highlighted span on one line: (line, col0, col1) in display columns — the
/// shape [`analyze::occurrences`] returns.
pub type Span = (usize, usize, usize);

/// One memoized answer for the CURRENT buffer: the key it was computed for and
/// the answer itself. `None` means "nothing computed since the buffer changed";
/// a key that does not match means "computed, but for something else".
type Memo<K, V> = std::cell::RefCell<Option<(K, V)>>;

/// A read-only cursor motion, Vim normal-mode style.
#[derive(Debug, Clone, Copy)]
pub enum Motion {
    Left,
    Right,
    Up,
    Down,
    LineStart,
    LineEnd,
    WordForward,
    WordBack,
    FileStart,
    FileEnd,
    /// The last line's first non-blank column, as vim's `G` goes (Ctrl+End
    /// goes to its end, [`Motion::FileEnd`]).
    LastLine,
    /// The last character of the word at the caret, or of the next one
    /// (vim's `e`).
    WordEnd,
    /// The line's first column that is not blank (vim's `^`).
    FirstNonBlank,
    /// The next blank line down, or the file's last line (vim's `}`).
    ParagraphForward,
    /// The blank line before, or the file's first line (vim's `{`).
    ParagraphBack,
    /// The bracket that pairs with the one at the caret, or with the first
    /// one after it on its line (vim's `%`).
    MatchBracket,
    /// A line by its number, from 0, at its first column that is not
    /// blank — unfolded, if it was folded away (vim's `30G` under a
    /// selection; a jump to a line goes through `App::open_file`).
    ToLine(usize),
}

/// A selection made from the keys (vim's `v` and `V`): where it began, and
/// whether it takes whole lines. The caret is its other end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Visual {
    pub anchor: Pos,
    pub lines: bool,
}

/// The most sticky headers pinned over the top of a code view: the innermost
/// enclosing blocks of the line there.
pub const STICKY_MAX: usize = 5;

/// How many lines after a function's first a signature may run over, its
/// body's region headed within them (`Viewer::skim_headers`).
const SKIM_SIGNATURE_LINES: usize = 12;

/// How far down a view `height` tall it is read, scrolled `y` of the `most`
/// it goes: a third down, but what it begins with at its beginning and what
/// it ends with at its end, so that all of it is read in its turn.
pub fn read_at(y: f32, most: f32, height: f32) -> f32 {
    let y = y.clamp(0.0, most.max(0.0));
    if most < height {
        // (All in view at once, it is at its beginning.)
        return height * y / most.max(1.0);
    }
    y.min(height / 3.0).max(height - (most - y))
}

/// A file as a page to read (`app::pages`): where in it the reader is, and —
/// of one whose page is made apart — what it was made of.
#[derive(Debug, Clone, Default)]
pub struct Page {
    /// What it was last made of: `None` before it was.
    pub of: Option<PageOf>,
    /// What one on its way is made of.
    pub asked: Option<PageOf>,
    /// Asked to be shown: its source stands until it is there.
    pub wanted: bool,
    /// Where it is to be scrolled to, once it stands: a block of it, and how
    /// far down that the view begins.
    pub goal: Option<(usize, f32)>,
    /// The block of it a jump went to: marked, as the line is it went to
    /// ([`Viewer::target_line`]).
    pub gone_to: Option<usize>,
    /// The folds of it the reader turned from how the file has them, each
    /// by its key (`mddoc::Fold`): a `<details>` opened, a section folded.
    pub flipped: std::collections::HashSet<u64>,
    /// Where the reader is in a file it takes in.
    pub within: Option<Within>,
    /// What of it was in view as it was last drawn.
    pub seen: Cell<Seen>,
    /// Which of it and its source the reader turned from to the other, with
    /// nothing scrolled since.
    pub turned: Option<Turned>,
    /// Whether it is read where the caret is, which nothing in it shows: a
    /// jump or a press put the reader there, with nothing scrolled since. So
    /// for a notebook's cells.
    pub at_caret: bool,
}

/// A place of a file that a page takes in, where a block of that one was
/// pressed, or gone to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Within {
    /// The file, as the page names it, and the line and the column, from 0.
    pub rel: String,
    pub at: (usize, usize),
    /// Where the caret is meanwhile, in the page's own file. Moved from
    /// there, the reader is there no more.
    pub caret: (usize, usize),
}

/// Where a file was read as it was turned from its page to its source, or
/// back: turned again, it is there again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Turned {
    /// From its source, scrolled so far down.
    FromSource(f32),
    /// From its page; and how far down its source was gone to.
    FromPage(Seen, f32),
}

/// What the page of a file is made of: made again once any of it is another.
#[derive(Debug, Clone)]
pub struct PageOf {
    pub source: Arc<String>,
    /// The project's index and its import graph, by their revisions, and how
    /// many files it has.
    pub project: (u64, u64, usize),
}

impl PartialEq for PageOf {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.source, &other.source) && self.project == other.project
    }
}

/// How far the reading of a text as data is, where it is done apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    Done,
    /// Asked for. `again`: of a file read before, which is shown as it was
    /// meanwhile.
    Wanted {
        again: bool,
    },
    Begun {
        again: bool,
    },
}

#[derive(Debug, Clone)]
pub struct Viewer {
    pub abs: PathBuf,
    pub rel: String,
    pub lang_key: Option<&'static str>,
    /// Raw file content, kept for copy-to-clipboard fidelity.
    pub source: Arc<String>,
    /// Byte offset where each line of `source` starts (`str::lines`
    /// semantics), so a raw line is an O(1) lookup — diagnostics and every
    /// LSP request used to walk the file from the top with `lines().nth`.
    /// Rebuilt with `source`; shared so a split clones cheaply.
    line_starts: Arc<Vec<usize>>,
    /// Shared so a split showing the same file clones cheaply.
    pub lines: Arc<Vec<HlLine>>,
    /// Widest line in display columns; drives horizontal scroll extent.
    pub max_cols: usize,
    pub symbols: Vec<Symbol>,
    /// Signature line (1-based) -> the author's doc comment, for the hover peek.
    /// Populated off-thread alongside `symbols`; empty until highlighting lands.
    pub docs: HashMap<usize, String>,
    /// LSP inlay hints: 0-based display line -> [(display column, label)],
    /// sorted by column. Empty until the language server answers. Private:
    /// read through [`Viewer::inlay_hints`], replaced ONLY through
    /// [`Viewer::set_inlay_hints`], which keeps [`Viewer::annotations`]
    /// current — a direct write left the view's summary describing the old
    /// chips.
    inlay_hints: InlayHints,
    /// 0-based lines gated off by an inactive `#[cfg(...)]` for the host target,
    /// dimmed as a reading aid. Computed off-thread with the highlighting.
    /// Private like `inlay_hints`: read through [`Viewer::inactive_lines`],
    /// replaced through [`Viewer::set_inactive_lines`].
    inactive_lines: HashSet<usize>,
    /// Of the inactive lines, those that say why: a Rust `#[cfg(...)]`
    /// alone on the line that heads a dimmed run, with its predicate. Drawn
    /// undimmed, the reason beside them. Kept with `inactive_lines`.
    inactive_heads: std::collections::BTreeMap<usize, String>,
    pub highlighted: bool,
    pub scroll_y: f32,
    /// Horizontal scroll offset, so pointer positions the code view reports
    /// in content space can be mapped back to the window.
    pub scroll_x: f32,
    pub viewport_h: f32,
    /// Whether `viewport_h` is the code view's height as last reported, not
    /// the generous guess a pane starts with: only a measured height can say
    /// a jump target is already in view.
    pub viewport_measured: bool,
    /// The code view's height exactly as the scrollable last reported it
    /// (0 before it has): `viewport_h` is raised to the window's height on a
    /// resize, a guess too big to fit a file's end to.
    pub bounds_h: f32,
    pub target_line: Option<usize>, // 1-based jump target, drawn highlighted
    pub selection: Option<Selection>,
    /// Last clicked position as (0-based line, 0-based display column).
    pub caret: Option<(usize, usize)>,
    /// A selection being made from the keys ([`Visual`]): every motion
    /// takes it along ([`Viewer::extend_visual`]). `None` for a selection
    /// the pointer made, and for none.
    pub visual: Option<Visual>,
    /// Foldable regions `(header, end)`; the fold hides `header+1 ..= end`.
    pub folds: Vec<(usize, usize)>,
    /// Those of a document that Skim folds ([`Folds::bodies`]); none in a
    /// file of code, whose functions its outline has.
    pub bodies: Vec<(usize, usize)>,
    /// Header lines of `folds`, as a set for cheap membership tests / borrows.
    pub fold_header_set: HashSet<usize>,
    /// Header lines that are currently collapsed.
    pub collapsed: HashSet<usize>,
    /// Per-line git blame + change status, once loaded for this file.
    pub git: Option<Arc<crate::git::GitInfo>>,
    /// A `.md`/`.markdown` file read as a document (`None` otherwise),
    /// parsed once so the view doesn't re-parse per frame. Shown instead of the
    /// code view unless `show_source` is set. A LaTeX or a Typst file's is
    /// its page, made apart ([`Viewer::page`]).
    pub md: Option<Arc<super::mddoc::Doc>>,
    /// For a markdown file, show the raw source instead of the rendered view;
    /// for a notebook, its cells as one script in the code view.
    pub show_source: bool,
    /// Where the reader is in `md`, and how far the making of it is.
    pub page: Page,
    /// A Jupyter notebook's prepared cells (`None` for ordinary files). Shown
    /// as the native cell view; `lines`/`source` hold the script projection so
    /// search, goto, and the outline speak in projection lines. Arc'd because
    /// the viewer is `Clone` while prepared segments are not.
    pub notebook: Option<Arc<crate::app::model::NotebookDoc>>,
    /// Notebook cells whose outputs are expanded (collapsed by default).
    pub nb_expanded: HashSet<usize>,
    /// A file that is no text — a picture, a PDF, a binary — as it is shown
    /// in the code's place (`None` for a file read as text). `source` and
    /// `lines` are empty beside it.
    pub media: Option<super::media::Media>,
    /// What the file holds, read as data — a table, a tree of JSON — and
    /// shown in the code's place unless `show_source` is set. Its text is
    /// in `source` as any file's, but for one that has none, or too much of
    /// it, which `media` is of.
    pub data: Option<super::data::Data>,
    /// What it held when it last read as data, while its text does not: a
    /// JSON file half written.
    data_before: Option<super::data::Data>,
    /// How far the reading of its text as data is, where that takes longer
    /// than a window can wait.
    pub reading: Reading,
    /// What is picked of its data is yet to be put in view: it was opened
    /// at a line before the pane had a size.
    pub data_unseen: bool,
    /// A notebook's code language, when Clew knows it (`python`): the
    /// language its script is read in, by its language server among others.
    /// `lang_key` stays `None` for a notebook, which is no program to run
    /// or test.
    pub script_lang: Option<&'static str>,
    /// Row → source-line projection when any fold is collapsed; empty means the
    /// identity mapping (every line visible), so the common path allocates none.
    visible: Vec<usize>,
    /// Last bracket match, keyed by the caret it was computed for. The scan
    /// itself is cheap now, but it runs on EVERY view rebuild — a keystroke, a
    /// scroll, a repaint — for a caret that has usually not moved, and each of
    /// those walks the whole enclosing region again for the same answer.
    ///
    /// Keyed on the caret rather than on the buffer, because `set_lines` (the
    /// only place `lines` is replaced after construction, `reload` included)
    /// clears it. A cache keyed on the buffer's address instead would be
    /// unsound: the allocator reuses addresses, so a new buffer of the same
    /// length could inherit the old answer.
    bracket_cache: Memo<Pos, Option<Pos>>,
    /// Last occurrence scan, keyed by the word it was computed for. Same
    /// motivation and same invalidation as `bracket_cache`; the key is the word
    /// alone because the result does not depend on where in the file the caret
    /// sits, only on which identifier is under it.
    occurrence_cache: Memo<String, Vec<Span>>,
    /// What the code view's caches know this document by
    /// ([`Viewer::generation`]).
    generation: u64,
    /// What its lines are, folds aside ([`Viewer::lines_generation`]).
    lines_generation: u64,
    /// The code view's summary of `inlay_hints`, `inactive_lines` and the
    /// collapsed folds, recomputed when one of them changes here — not on
    /// every view build, where hashing every chip label and walking every
    /// annotated line cost O(annotations) per frame (see
    /// [`Viewer::annotations`]).
    annotations: Annotations,
    /// The file's runnables ([`Viewer::runnables`]) as of its lines
    /// ([`Viewer::lines_generation`]): parsed once per text, not per frame.
    runnables_cache: Memo<u64, Arc<[clew_core::runnables::Runnable]>>,
    /// Whether the file is in a Cargo package (read once): a Rust file's
    /// tests and `main` run through Cargo, and none run outside one.
    in_cargo: std::cell::OnceCell<bool>,
    /// The parametrized fixtures of the `conftest.py` files above a Python
    /// file (read once, when its runnables are first asked for): a test
    /// that takes one is offered whole ([`Viewer::runnables`]).
    conftest_fixtures: std::cell::OnceCell<clew_core::runnables::Fixtures>,
}

/// Read `.md`-family files as documents, so a readme renders as GitHub
/// shows it instead of raw source. `None` for every other extension.
fn parse_markdown(
    abs: &std::path::Path,
    rel: &str,
    source: &str,
) -> Option<Arc<super::mddoc::Doc>> {
    let ext = abs
        .extension()
        .and_then(|e| e.to_str())?
        .to_ascii_lowercase();
    matches!(ext.as_str(), "md" | "markdown" | "mdx").then(|| {
        // Single-threaded UI state; Arc only for cheap clones into
        // iced widgets (markdown items are not Sync).
        #[allow(clippy::arc_with_non_send_sync)]
        Arc::new(super::mddoc::parse(source, rel))
    })
}

/// The folds of a file: its indented blocks, and — Lean's bodies are not
/// indented — its `namespace`, `section` and `mutual` blocks too; a
/// document's sections and environments, and those of them Skim folds; a
/// Markdown file's sections, fenced blocks and `<details>`.
fn folds_of(
    abs: &std::path::Path,
    lang_key: Option<&str>,
    source: &str,
    lines: &[HlLine],
) -> Folds {
    let mut all = analyze::fold_ranges(lines);
    if source.lines().count() != lines.len() {
        return Folds {
            all,
            ..Folds::default()
        };
    }
    if clew_core::markdown::is_markdown(abs) {
        // One for a line that heads two: the longest.
        all.extend(clew_core::markdown::folds(source));
        all.sort_unstable_by_key(|&(first, last)| (first, std::cmp::Reverse(last)));
        all.dedup_by_key(|&mut (first, _)| first);
    }
    if lang_key == Some("lean") {
        for block in clew_core::lean_blocks(source) {
            if !all.iter().any(|&(h, _)| h == block.0) {
                all.push(block);
            }
        }
        all.sort_unstable();
    }
    let lang = lang_key.and_then(Lang::from_key);
    let mut of_text = lang.map_or_else(Folds::default, |lang| folds::folds(source, lang));
    if !of_text.all.is_empty() {
        // One for a line that heads two: the longest.
        all.append(&mut of_text.all);
        all.sort_unstable_by_key(|&(first, last)| (first, std::cmp::Reverse(last)));
        all.dedup_by_key(|&mut (first, _)| first);
    }
    Folds {
        all,
        bodies: of_text.bodies,
    }
}

impl Viewer {
    /// The language its language server reads it in: its own, or for a
    /// notebook, its script's.
    pub fn lsp_lang(&self) -> Option<&'static str> {
        self.lang_key
            .or(self.script_lang)
            .map(clew_core::lsp::registry::slot_language)
    }

    /// The identifier its language server knows it by (LSP's
    /// `languageId`): `typescriptreact` for a `.tsx`, `jsonc` for a
    /// `tsconfig.json` (see [`clew_core::lsp::registry::language_id`]).
    pub fn lsp_language_id(&self) -> Option<&'static str> {
        let key = self.lang_key.or(self.script_lang)?;
        Some(clew_core::lsp::registry::language_id(key, &self.lsp_path()))
    }

    /// A notebook's cells, while they are what is on screen — not when it
    /// is read as its script, in the code view, scrolled by its lines.
    pub fn shows_cells(&self) -> Option<&Arc<crate::app::model::NotebookDoc>> {
        self.notebook.as_ref().filter(|_| !self.show_source)
    }

    /// What it holds as data, while that is what is on screen, and not the
    /// text it is.
    pub fn shows_data(&self) -> Option<&super::data::Data> {
        self.data
            .as_ref()
            .filter(|data| !self.show_source && !data.is_undrawn())
    }

    /// A line of it is gone to: a diagram that has no such place gives way
    /// to its tree, or to its text.
    pub fn make_way_for_line(&mut self, line: usize) {
        use super::data::Form;
        if self.shows_data().is_none() {
            return;
        }
        let Some(data) = self.data.as_mut() else {
            return;
        };
        if data.chart().is_none_or(|chart| chart.has_line(line)) {
            return;
        }
        let scroll = (self.scroll_x, self.scroll_y);
        if data.has(Form::Tree) {
            data.show(Form::Tree, data.sheet, scroll);
        } else if self.media.is_none() {
            data.show(Form::Source, data.sheet, scroll);
            self.show_source = true;
        }
    }

    /// Read its text as data, where that is what it is — or, where that
    /// takes a while, ask for it to be read apart ([`Reading`]). `again`:
    /// written again while it was read here.
    pub fn read_data(&mut self, again: bool) {
        match super::data::is_slow(&self.abs, self.source.len()) {
            true => self.reading = Reading::Wanted { again },
            false => {
                let data = super::data::Data::of_text(&self.abs, &self.source);
                self.take_data(data, again);
            }
        }
    }

    /// Its text is `data`: what the reader had open and picked in it before
    /// is so still.
    pub fn take_data(&mut self, mut data: Option<super::data::Data>, again: bool) {
        self.reading = Reading::Done;
        let was_text = self.data.is_none() && self.data_before.is_none();
        let was = self.data.take().or(self.data_before.take());
        match (&mut data, was) {
            (Some(now), Some(was)) => now.carry(&was),
            (None, was) => self.data_before = was,
            _ => {}
        }
        self.data = data;
        // A script written on until it makes a table is read on as it was.
        if again
            && was_text
            && let Some(data) = &self.data
            && data.origin == super::data::Origin::Sql
        {
            self.show_source = true;
        }
    }

    /// Whether it is just opened, and what its text holds is still being
    /// read: nothing is drawn of it until then.
    pub fn awaits_data(&self) -> bool {
        matches!(
            self.reading,
            Reading::Wanted { again: false } | Reading::Begun { again: false }
        )
    }

    /// Whether it is a LaTeX or a Typst file that is read: one with a page,
    /// made of the project round it (`app::pages`). Not a package or a
    /// class, nor a bibliography.
    pub fn has_page_made(&self) -> bool {
        let ending = self.abs.extension().and_then(|e| e.to_str()).unwrap_or("");
        let is_one = ["tex", "ltx", "typ"]
            .iter()
            .any(|e| e.eq_ignore_ascii_case(ending));
        is_one && matches!(self.lang_key, Some("latex" | "typst"))
    }

    /// Its page, while that is what is on screen, and not its source.
    pub fn shows_page(&self) -> Option<&Arc<super::mddoc::Doc>> {
        self.md.as_ref().filter(|_| !self.show_source)
    }

    /// Whether it is read as its page, and that is still to be made: nothing
    /// is drawn of it until then.
    pub fn awaits_page(&self) -> bool {
        self.has_page_made() && !self.show_source && self.md.is_none()
    }

    /// The line (1-based) being read of the page on screen: the caret's,
    /// where its block is in view, else that of the block at the top.
    /// `None` where no page is.
    pub fn page_line(&self) -> Option<usize> {
        let doc = self.shows_page()?;
        let seen = self.page.seen.get();
        let caret = self.caret.map(|(line, _)| line + 1);
        let in_view = |line: &usize| {
            let item = doc.item_at(None, *line);
            item.is_some_and(|item| (seen.top..=seen.foot).contains(&item))
        };
        Some(
            caret
                .filter(in_view)
                .unwrap_or_else(|| doc.line_of(seen.top)),
        )
    }

    /// Where the reader of its page is in a file that takes in, if there.
    pub fn within(&self) -> Option<&Within> {
        self.shows_page()?;
        let within = self.page.within.as_ref();
        within.filter(|within| self.caret == Some(within.caret))
    }

    /// Take `page` in the place of the page it has.
    pub fn take_page(&mut self, page: Option<Arc<super::mddoc::Doc>>) {
        let text = |doc: &Option<Arc<super::mddoc::Doc>>| doc.as_ref().map(|doc| doc.text);
        if page.is_some() && text(&page) == text(&self.md) {
            return;
        }
        // The block a jump went to is where its line is now.
        let place = self.page.gone_to.zip(self.md.as_ref());
        let place = place.and_then(|(item, was)| was.place_of(item).cloned());
        self.page.gone_to = place
            .zip(page.as_ref())
            .and_then(|(place, page)| page.item_at(place.file.as_deref(), place.line));
        self.md = page;
    }

    /// Whether what is on screen is its lines, scrolled by them: not a
    /// notebook's cells, a rendered document, or data.
    pub fn shows_lines(&self) -> bool {
        self.shows_cells().is_none()
            && self.shows_data().is_none()
            && self.shows_page().is_none()
            && !self.awaits_page()
    }

    /// Whether what is on screen is scrolled by no line of its text: a
    /// notebook's cells, or data.
    fn rows_are_its_own(&self) -> bool {
        self.shows_cells().is_some() || self.shows_data().is_some()
    }

    /// The path its language server knows it by: its own, or for a
    /// notebook, its script's (see [`notebook_script_path`]).
    pub fn lsp_path(&self) -> PathBuf {
        match self.notebook {
            Some(_) => notebook_script_path(&self.abs),
            None => self.abs.clone(),
        }
    }

    pub fn new(
        abs: PathBuf,
        rel: String,
        lang_key: Option<&'static str>,
        source: Arc<String>,
        lines: Vec<HlLine>,
    ) -> Self {
        let max_cols = max_cols_of(&lines);
        let Folds { all: folds, bodies } = folds_of(&abs, lang_key, &source, &lines);
        let fold_header_set = folds.iter().map(|&(h, _)| h).collect();
        let md = parse_markdown(&abs, &rel, &source);
        let mut viewer = Self {
            md,
            show_source: false,
            page: Page::default(),
            notebook: None,
            media: None,
            data: None,
            data_before: None,
            reading: Reading::Done,
            data_unseen: false,
            nb_expanded: HashSet::new(),
            script_lang: None,
            abs,
            rel,
            lang_key,
            line_starts: Arc::new(line_starts_of(&source)),
            source,
            lines: Arc::new(lines),
            max_cols,
            symbols: Vec::new(),
            docs: HashMap::new(),
            inlay_hints: HashMap::new(),
            inactive_lines: HashSet::new(),
            inactive_heads: Default::default(),
            highlighted: false,
            scroll_y: 0.0,
            scroll_x: 0.0,
            // Generous default until the first scroll event reports the real
            // viewport; only affects how many rows are materialized.
            viewport_h: 2400.0,
            viewport_measured: false,
            bounds_h: 0.0,
            target_line: None,
            selection: None,
            caret: None,
            visual: None,
            folds,
            bodies,
            fold_header_set,
            collapsed: HashSet::new(),
            visible: Vec::new(),
            bracket_cache: std::cell::RefCell::new(None),
            occurrence_cache: std::cell::RefCell::new(None),
            generation: next_generation(),
            lines_generation: next_generation(),
            annotations: Annotations::default(),
            git: None,
            runnables_cache: std::cell::RefCell::new(None),
            in_cargo: std::cell::OnceCell::new(),
            conftest_fixtures: std::cell::OnceCell::new(),
        };
        viewer.show_source = viewer.has_page_made();
        viewer
    }

    /// The identity of what the code view draws: its lines and its fold
    /// projection, as of now. It moves on whenever either changes, and no two
    /// documents — no two viewers — ever share one: it comes from one counter.
    ///
    /// The code view's paragraph caches were keyed by the buffers' addresses
    /// alone, and the allocator reuses addresses: a reloaded file whose new
    /// buffer landed where the old one was, with as many lines, was drawn and
    /// hit-tested as the old text (see `bracket_cache` for the same lesson).
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The identity of the lines alone: like [`Viewer::generation`], but a
    /// fold leaves it be. What was measured of the lines (the code view's
    /// extent) still holds when a fold hides some of them; forgotten on each
    /// fold, the width fell back to an estimate and the horizontal scroll was
    /// clamped under a reader scrolled right.
    pub fn lines_generation(&self) -> u64 {
        self.lines_generation
    }

    /// What runs on its own in the file — its tests, its test groups, its
    /// program's start ([`clew_core::runnables::runnables`]) — read once per
    /// text. None in a notebook, whose text is its JSON.
    pub fn runnables(&self) -> Arc<[clew_core::runnables::Runnable]> {
        let key = self.lines_generation;
        if let Some((at, found)) = self.runnables_cache.borrow().as_ref()
            && *at == key
        {
            return found.clone();
        }
        let found: Arc<[clew_core::runnables::Runnable]> = match self.lang_key {
            // A Python file's tests, with the parametrized fixtures of the
            // conftests above it: read only for a file with tests, once per
            // viewer, not per edit.
            Some("python") if self.notebook.is_none() => {
                use clew_core::runnables::{RunnableKind, runnables, runnables_given};
                let alone = runnables("python", &self.source);
                match alone.iter().any(|r| r.kind == RunnableKind::Test) {
                    true => {
                        let outer = self
                            .conftest_fixtures
                            .get_or_init(|| crate::app::runplan::conftest_fixtures(&self.abs));
                        match outer.names.is_empty() && !outer.autouse {
                            true => alone.into(),
                            false => runnables_given("python", &self.source, outer).into(),
                        }
                    }
                    false => alone.into(),
                }
            }
            Some(lang @ ("rust" | "lean" | "latex" | "javascript" | "typescript" | "tsx"))
                if self.notebook.is_none() =>
            {
                clew_core::runnables::runnables(lang, &self.source).into()
            }
            // Go's, the JVM's, C#'s, Dart's, Ruby's, Zig's, the BEAM's,
            // Haskell's, C's and C++'s tests, some told by the file's name.
            Some(lang) if clew_core::langtests::handles(lang) => {
                clew_core::runnables::runnables_in(lang, &self.abs.to_string_lossy(), &self.source)
                    .into()
            }
            _ => Arc::from(Vec::new()),
        };
        *self.runnables_cache.borrow_mut() = Some((key, found.clone()));
        found
    }

    /// Whether the file is in a Cargo package Clew can read: read once.
    pub fn in_cargo_package(&self) -> bool {
        *self
            .in_cargo
            .get_or_init(|| clew_core::cargorun::target_of(&self.abs).is_some())
    }

    /// The code view's summary of this document's annotations — the inlay
    /// hints, the inactive lines and the collapsed folds — for
    /// `CodeView::annotations`. Current as long as `inlay_hints` and
    /// `inactive_lines` are replaced through [`Viewer::set_inlay_hints`] and
    /// [`Viewer::set_inactive_lines`]; folds and content changes go through
    /// this type's own methods and keep it current by themselves.
    pub fn annotations(&self) -> Annotations {
        self.annotations
    }

    /// The inlay hints (0-based display line → chips sorted by column).
    pub fn inlay_hints(&self) -> &InlayHints {
        &self.inlay_hints
    }

    /// The inactive (`cfg`-dimmed) 0-based lines.
    pub fn inactive_lines(&self) -> &HashSet<usize> {
        &self.inactive_lines
    }

    /// Replace the inlay hints (0-based display line → chips sorted by
    /// column) and refresh [`Viewer::annotations`].
    pub fn set_inlay_hints(&mut self, hints: InlayHints) {
        self.inlay_hints = hints;
        self.refresh_annotations();
    }

    /// Replace the inactive (`cfg`-dimmed) lines and refresh
    /// [`Viewer::annotations`].
    pub fn set_inactive_lines(&mut self, lines: HashSet<usize>) {
        self.inactive_heads = if self.lang_key == Some("rust") && !lines.is_empty() {
            self.source
                .lines()
                .enumerate()
                .filter(|(i, _)| lines.contains(i) && (*i == 0 || !lines.contains(&(i - 1))))
                .filter_map(|(i, text)| {
                    crate::inactive::cfg_predicate(text).map(|pred| (i, pred.to_string()))
                })
                .collect()
        } else {
            Default::default()
        };
        self.inactive_lines = lines;
        self.refresh_annotations();
    }

    /// The inactive lines that say why ([`Viewer::inactive_heads`]): line →
    /// the `cfg` predicate on it.
    pub fn inactive_heads(&self) -> &std::collections::BTreeMap<usize, String> {
        &self.inactive_heads
    }

    fn refresh_annotations(&mut self) {
        self.annotations = crate::codeview::annotations_of(
            &self.lines,
            Some(&self.inlay_hints),
            Some(&self.inactive_lines),
            Some(&self.collapsed),
        );
    }

    /// Replace the file's content in place after an on-disk change, keeping the
    /// reader's position (scroll, caret, folds) so the view doesn't jump. The
    /// caret is clamped to the new bounds and stale collapsed headers dropped;
    /// symbols/highlighting are refreshed asynchronously afterwards.
    pub fn reload(&mut self, source: Arc<String>, lines: Vec<HlLine>) {
        // What is folded, by what its first line says (below).
        let said = |lines: &[HlLine], line: usize| -> String {
            lines
                .get(line)
                .map(|l| l.spans.iter().map(|(t, _)| t.as_str()).collect())
                .unwrap_or_default()
        };
        let folded: Vec<(usize, String)> = self
            .collapsed
            .iter()
            .map(|&h| (h, said(&self.lines, h)))
            .collect();
        // (A page made apart stands until it is made again.)
        if !self.has_page_made() {
            self.take_page(parse_markdown(&self.abs, &self.rel, &source));
        }
        self.line_starts = Arc::new(line_starts_of(&source));
        self.source = source;
        self.read_data(!self.awaits_data());
        self.set_lines(Arc::new(lines)); // recomputes folds / header set / visible / max_cols
        self.highlighted = false;
        self.symbols.clear();
        self.docs.clear();
        self.inlay_hints.clear();
        self.inactive_lines.clear();
        if let Some((line, col)) = self.caret {
            let line = line.min(self.lines.len().saturating_sub(1));
            self.caret = Some((line, col.min(self.line_len(line))));
        }
        // A selection made from the keys was of the text that was.
        if self.visual.take().is_some() {
            self.selection = None;
        }
        // Each folded block where its first line is now: the line that
        // says the same, nearest where it was, if it heads a fold. Kept by
        // its number, a line added above (an import) left every fold one
        // line over its signature: most were dropped — a skimmed file
        // opened — and one that fell on another header folded that block.
        let mut heads: HashMap<String, Vec<usize>> = HashMap::new();
        if !folded.is_empty() {
            for &(h, _) in &self.folds {
                heads.entry(said(&self.lines, h)).or_default().push(h);
            }
        }
        self.collapsed = folded
            .into_iter()
            .filter_map(|(was, line)| {
                heads
                    .get(&line)?
                    .iter()
                    .copied()
                    .min_by_key(|h| h.abs_diff(was))
            })
            .collect();
        // Reprojected, and the caret out of what is folded now.
        self.after_fold_change();
    }

    /// Replace the highlighted lines (same line count) and refresh `max_cols`.
    /// Folds are indentation-derived, so the collapsed set stays valid.
    pub fn set_lines(&mut self, lines: Arc<Vec<HlLine>>) {
        self.max_cols = max_cols_of(&lines);
        Folds {
            all: self.folds,
            bodies: self.bodies,
        } = folds_of(&self.abs, self.lang_key, &self.source, &lines);
        self.fold_header_set = self.folds.iter().map(|&(h, _)| h).collect();
        self.lines = lines;
        self.lines_generation = next_generation();
        // Both caches describe the buffer being replaced. This is the ONLY
        // place `lines` is assigned after construction (`reload` goes through
        // here), so clearing here is what makes them correct.
        self.bracket_cache.get_mut().take();
        self.occurrence_cache.get_mut().take();
        self.recompute_visible();
        self.refresh_annotations();
    }

    /// The bracket matching the one at the caret, memoized for this buffer and
    /// caret (see `bracket_cache`). Prefer this to calling
    /// [`analyze::matching_bracket`] directly: the highlight set is rebuilt on
    /// every repaint, and the answer only changes when the caret or the buffer
    /// does.
    pub fn matching_bracket(&self, line: usize, col: usize) -> Option<Pos> {
        if let Some((key, hit)) = *self.bracket_cache.borrow()
            && key == (line, col)
        {
            return hit;
        }
        let hit = analyze::matching_bracket(&self.lines, line, col);
        *self.bracket_cache.borrow_mut() = Some(((line, col), hit));
        hit
    }

    /// Occurrences of `word` in this buffer, memoized (see `occurrence_cache`).
    /// `cap` bounds how many are returned, not how far the scan reads, so it is
    /// not part of the key — every caller passes the same one.
    pub fn occurrences(&self, word: &str, cap: usize) -> Vec<Span> {
        if let Some((key, hits)) = self.occurrence_cache.borrow().as_ref()
            && key == word
        {
            return hits.clone();
        }
        let hits = analyze::occurrences(word, &self.lines, cap);
        *self.occurrence_cache.borrow_mut() = Some((word.to_string(), hits.clone()));
        hits
    }

    // ------------------------------------------------------------ folding

    /// The fold headed exactly by `line`, if any.
    pub fn fold_at(&self, line: usize) -> Option<(usize, usize)> {
        // In the order of their headers, each heading one fold
        // (`folds_of`): Skim asks this of a dozen lines a function, at
        // every repaint, and a scan of every fold for each was a million
        // steps a frame in a long file.
        self.folds
            .binary_search_by_key(&line, |&(h, _)| h)
            .ok()
            .map(|at| self.folds[at])
    }

    /// Whether `line` heads a foldable region.
    pub fn is_fold_header(&self, line: usize) -> bool {
        self.fold_header_set.contains(&line)
    }

    /// The fold to act on for a caret on `line`: one headed exactly there, else
    /// the innermost region enclosing it (largest header ≤ line ≤ end).
    pub fn fold_header_for(&self, line: usize) -> Option<usize> {
        if self.is_fold_header(line) {
            return Some(line);
        }
        self.folds
            .iter()
            .filter(|&&(h, e)| h <= line && line <= e)
            .map(|&(h, _)| h)
            .max()
    }

    /// Row → source-line projection while folds are collapsed, or `None` for the
    /// identity mapping (every line visible).
    pub fn visible_rows(&self) -> Option<&[usize]> {
        (!self.visible.is_empty()).then_some(self.visible.as_slice())
    }

    /// Number of displayed rows (folded lines excluded).
    pub fn content_rows(&self) -> usize {
        if self.visible.is_empty() {
            self.lines.len()
        } else {
            self.visible.len()
        }
    }

    /// Source line shown at display `row` (clamped to the last line).
    pub fn line_at_row(&self, row: usize) -> usize {
        if self.visible.is_empty() {
            return row.min(self.lines.len().saturating_sub(1));
        }
        self.visible
            .get(row)
            .copied()
            .unwrap_or_else(|| self.lines.len().saturating_sub(1))
    }

    /// The headers pinned over the view when display row `row` is at its
    /// top: the blocks around that line — less any that ends above the first
    /// line seen under them. The line at the top is under the pinned
    /// headers, so a function that ends there was pinned over the next one:
    /// `def subtotal` over `def total`, as if one were inside the other.
    /// With no line left under them (the view scrolled on past the file's
    /// end), a header would only cover the file's last lines: the end of a
    /// file read as its last function's `def` and nothing after it.
    pub fn sticky_at_row(&self, row: usize) -> Vec<usize> {
        let rows = if self.visible.is_empty() {
            self.lines.len()
        } else {
            self.visible.len()
        };
        let mut headers =
            crate::analyze::sticky_headers(&self.folds, self.line_at_row(row), STICKY_MAX);
        while let Some(&last) = headers.last() {
            let under = row + headers.len();
            let below = self.line_at_row(under);
            let ends_above = under >= rows
                || self
                    .folds
                    .iter()
                    .find(|&&(header, _)| header == last)
                    .is_some_and(|&(_, end)| end < below);
            if !ends_above {
                break;
            }
            headers.pop();
        }
        // Each named by the line its signature starts on: a function's body
        // opens on rustfmt's lone `{` (or under a `where`), and the scope
        // pinned over it read `{` — or `where` — not its `fn`.
        for h in &mut headers {
            *h = crate::analyze::signature_start(&self.lines, *h);
        }
        headers.dedup();
        headers
    }

    /// Display row of a source line, accounting for collapsed folds above it.
    pub fn row_of(&self, line: usize) -> usize {
        if self.visible.is_empty() {
            return line;
        }
        match self.visible.binary_search(&line) {
            Ok(idx) | Err(idx) => idx,
        }
    }

    /// Toggle the fold at `line` if it heads one; used by gutter clicks / `za`.
    pub fn toggle_fold(&mut self, line: usize) {
        if !self.is_fold_header(line) {
            return;
        }
        if !self.collapsed.remove(&line) {
            self.collapsed.insert(line);
        }
        self.after_fold_change();
    }

    /// Collapse every foldable region.
    pub fn collapse_all(&mut self) {
        self.collapsed = self.folds.iter().map(|&(h, _)| h).collect();
        self.after_fold_change();
    }

    /// Skim: fold every function/method body down to its signature, so the file
    /// reads as a list of signatures (each still showing its inline summary).
    /// `functions` are the outline's, each its first and last line (0-based);
    /// each maps to the fold of its body (headed on the signature line, or a
    /// few lines down for a multi-line signature). A toggle: with every body
    /// folded and every signature in sight it opens them again, and short of
    /// that it folds the rest. (It went by most of them: one body of two
    /// folded by hand lit Skim, and pressing it then opened that one.)
    ///
    /// A block folded around a signature — an `impl`, a class, a `mod` — is
    /// opened, so every signature shows: after Fold All the bodies folded
    /// inside blocks that stayed shut, and nothing on screen changed.
    pub fn skim_bodies(&mut self, functions: &[(usize, usize)]) {
        let headers = self.skim_headers(functions);
        if headers.is_empty() {
            return;
        }
        if self.skimmed_among(&headers) {
            for h in &headers {
                self.collapsed.remove(h);
            }
        } else {
            for h in self.folded_around(&headers) {
                self.collapsed.remove(&h);
            }
            self.collapsed.extend(headers);
        }
        self.after_fold_change();
    }

    /// What Skim finds here: `None` with no body to fold, else whether the
    /// file is skimmed — what pressing Skim again would undo, so its button
    /// shows it pressed.
    pub fn skim_state(&self, functions: &[(usize, usize)]) -> Option<bool> {
        let headers = self.skim_headers(functions);
        (!headers.is_empty()).then(|| self.skimmed_among(&headers))
    }

    /// Whether every body [`Self::skim_bodies`] folds is folded.
    pub fn skimmed(&self, functions: &[(usize, usize)]) -> bool {
        self.skim_state(functions) == Some(true)
    }

    /// The fold headers of the `functions` (each its first and last line,
    /// 0-based; `usize::MAX` for a last not known): each the body's — of the
    /// regions headed in the few lines from its signature (and before the
    /// next one's), the one that runs on longest, within the function. The
    /// first header found was a signature's parameters when they ran over
    /// several lines: Skim folded them and left the body open. And one that
    /// ran past the function was another's: a function of one line before
    /// `mod tests {` or an `impl` took that block for its body, and Skim
    /// folded away every function in it.
    fn skim_headers(&self, functions: &[(usize, usize)]) -> Vec<usize> {
        let mut functions: Vec<(usize, usize)> = functions.to_vec();
        functions.sort_unstable();
        functions
            .iter()
            .enumerate()
            .filter_map(|(i, &(l0, last_of_fn))| {
                let next = functions.get(i + 1).map_or(usize::MAX, |&(n, _)| n);
                let last = l0
                    .saturating_add(SKIM_SIGNATURE_LINES)
                    .min(next.saturating_sub(1));
                // Its own: within it — and, its end not known, over before
                // the next function begins.
                let within = if last_of_fn == usize::MAX {
                    next.saturating_sub(1)
                } else {
                    last_of_fn
                };
                (l0..=last)
                    .filter_map(|l| self.fold_at(l))
                    .filter(|&(_, end)| end <= within)
                    .max_by_key(|&(_, end)| end)
                    .map(|(h, _)| h)
            })
            .collect()
    }

    /// Every body folded, and every signature in sight.
    fn skimmed_among(&self, headers: &[usize]) -> bool {
        headers.iter().all(|h| self.collapsed.contains(h)) && self.folded_around(headers).is_empty()
    }

    /// The folded blocks that hide a line of `headers` — each a body's
    /// first — and are no body themselves.
    fn folded_around(&self, headers: &[usize]) -> Vec<usize> {
        let mut bodies = headers.to_vec();
        bodies.sort_unstable();
        self.collapsed
            .iter()
            .filter(|h| bodies.binary_search(h).is_err())
            .filter_map(|&h| self.fold_at(h))
            .filter(|&(h, end)| {
                // The first body headed after `h`: in this block, if any is.
                let next = bodies.partition_point(|&b| b <= h);
                bodies.get(next).is_some_and(|&b| b <= end)
            })
            .map(|(h, _)| h)
            .collect()
    }

    /// Expand every fold.
    pub fn expand_all(&mut self) {
        if self.collapsed.is_empty() {
            return;
        }
        self.collapsed.clear();
        self.after_fold_change();
    }

    /// Ensure `line` (0-based) is not hidden by expanding any collapsed fold
    /// that covers it.
    pub fn reveal(&mut self, line: usize) {
        if self.visible.is_empty() {
            return;
        }
        let covering: Vec<usize> = self
            .folds
            .iter()
            .filter(|&&(h, e)| self.collapsed.contains(&h) && h < line && line <= e)
            .map(|&(h, _)| h)
            .collect();
        if covering.is_empty() {
            return;
        }
        for h in covering {
            self.collapsed.remove(&h);
        }
        self.after_fold_change();
    }

    fn after_fold_change(&mut self) {
        self.recompute_visible();
        self.refresh_annotations();
        // If the caret fell into a now-hidden region, pull it to the header.
        if let Some((line, col)) = self.caret
            && !self.visible.is_empty()
            && self.visible.binary_search(&line).is_err()
        {
            let header = self
                .folds
                .iter()
                .filter(|&&(h, e)| self.collapsed.contains(&h) && h < line && line <= e)
                .map(|&(h, _)| h)
                .min()
                .unwrap_or(line);
            self.caret = Some((header, col.min(self.line_len(header))));
        }
    }

    fn recompute_visible(&mut self) {
        // Every change to the lines or the folds comes through here.
        self.generation = next_generation();
        if self.collapsed.is_empty() {
            self.visible.clear();
            return;
        }
        let n = self.lines.len();
        let mut hidden = vec![false; n];
        for &(h, e) in &self.folds {
            if self.collapsed.contains(&h) {
                for slot in hidden.iter_mut().take((e + 1).min(n)).skip(h + 1) {
                    *slot = true;
                }
            }
        }
        self.visible = (0..n).filter(|&i| !hidden[i]).collect();
    }

    /// Absolute scroll offset that brings `line` (1-based) near the top,
    /// keeping a few lines of context above it — or the top of the file,
    /// when the line is in view there with room below it: a short file was
    /// scrolled past its first lines (its imports) for a target already on
    /// the first screen.
    pub fn scroll_offset_for(&self, line: Option<usize>, line_height: f32) -> f32 {
        match line {
            Some(l) => {
                // Work in display rows so collapsed folds above the target are
                // accounted for. `l` is 1-based; keep ~3 rows of context above
                // — below the sticky headers pinned over the top of the view
                // for the line there: three rows down from a line inside four
                // nested blocks, the target was under their headers.
                let row = self.row_of(l.saturating_sub(1));
                if self.viewport_measured
                    && row.saturating_add(4) as f32 * line_height <= self.viewport_h
                {
                    return 0.0;
                }
                // No further than puts the last line at the view's foot: a
                // jump near the end of a short file left its first lines
                // scrolled away above, and the view below mostly empty.
                let max_y = self.most_scroll(line_height);
                let mut top = row.saturating_sub(3);
                for _ in 0..8 {
                    let pinned = self.sticky_at_row(top).len();
                    if top == 0 || row >= top + pinned {
                        break;
                    }
                    top = row.saturating_sub(3 + pinned);
                }
                (top as f32 * line_height).clamp(0.0, max_y.max(0.0))
            }
            None => 0.0,
        }
    }

    /// Absolute scroll offset that brings `line` (1-based) to the middle of
    /// the view: what begins on it — a function, a type — in the middle,
    /// all of it, when all of it fits with room to spare; the line itself
    /// in the middle when nothing begins on it. It runs to `end`, 1-based,
    /// where that is known — a symbol's, from the index — else, `end` 0, as
    /// far as what folds from the line. What is too long to fit is put
    /// where a jump puts it ([`Self::scroll_offset_for`]): its head near
    /// the top, the most of it in view — as is anything before the view has
    /// been measured.
    pub fn scroll_offset_centring(&self, line: Option<usize>, end: usize, line_height: f32) -> f32 {
        let Some(l) = line else {
            return 0.0;
        };
        if !self.viewport_measured || self.viewport_h <= 0.0 || self.rows_are_its_own() {
            return self.scroll_offset_for(line, line_height);
        }
        let l0 = l.saturating_sub(1);
        let first = self.row_of(l0);
        let end0 = if end > l && end <= self.lines.len() {
            Some(end - 1)
        } else {
            // What folds from it, and what follows straight on from that:
            // a signature over several lines folds apart from the body its
            // last line heads.
            let mut end = self.fold_at(l0).map(|(_, end)| end);
            for _ in 0..4 {
                match end.and_then(|end| self.fold_at(end + 1)) {
                    Some((_, further)) => end = Some(further),
                    None => break,
                }
            }
            end
        };
        let last = end0.map_or(first, |end| self.row_of(end).max(first));
        let rows = (last - first + 1) as f32;
        // Room kept above it for the headers pinned over the top of the
        // view, and as much below: nearly as tall as the view, it is not
        // in its middle but under them.
        if (rows + 8.0) * line_height > self.viewport_h {
            return self.scroll_offset_for(line, line_height);
        }
        let middle = (first as f32 + rows / 2.0) * line_height;
        let top = middle - self.viewport_h / 2.0;
        // By whole rows, as every jump scrolls.
        let top = (top / line_height).round() * line_height;
        top.clamp(0.0, self.most_scroll(line_height).max(0.0))
    }

    /// The furthest a jump scrolls: the last line at the foot of the view,
    /// as measured — or, not measured yet, the last line at its top.
    pub fn most_scroll(&self, line_height: f32) -> f32 {
        let rows = self.content_rows();
        let last_at_top = rows.saturating_sub(1) as f32 * line_height;
        // A notebook's rendered cells are not its lines' height: no view-
        // based limit is right for it.
        if self.bounds_h > 0.0 && !self.rows_are_its_own() {
            last_at_top.min((rows as f32 * line_height - self.bounds_h).max(0.0))
        } else {
            last_at_top.max(0.0)
        }
    }

    /// The view's height, `height`, as just measured: kept, and where the
    /// view must scroll to now, if anywhere — no further than puts the last
    /// line at the view's foot ([`Self::most_scroll`]):
    ///
    /// - made taller (the window enlarged, a panel shut) while the reader
    ///   was not past the file's end: a file that then fit began at line 9,
    ///   and a longer one at the foot of a short view kept its last lines
    ///   at the top over an empty view;
    /// - measured for the first time, where a jump scrolled before the view
    ///   had a height to keep the last line at its foot by.
    ///
    /// A long file the reader scrolled past its end stays so, a view that
    /// shrank moves nothing, and a notebook's rendered cells are not its
    /// lines' height.
    pub fn measured(&mut self, height: f32, line_height: f32) -> Option<f32> {
        // A view laid out to nothing (a window minimized) has no foot: kept,
        // the next real height read as a first measure, and pulled a reader
        // scrolled past the end back up.
        if height <= 0.0 {
            return None;
        }
        let first = self.bounds_h <= 0.0;
        let grew = !first && height > self.bounds_h + 0.5;
        // Where the foot was before: the reader at or above it was not
        // past the end.
        let was_most = self.most_scroll(line_height);
        self.bounds_h = height;
        if self.rows_are_its_own() {
            return None;
        }
        let most = self.most_scroll(line_height);
        let moves = first || (grew && self.scroll_y <= was_most + 0.5);
        (moves && self.scroll_y > most + 0.5).then(|| {
            self.scroll_y = most;
            most
        })
    }

    /// Select the whole document, from its first character to its last.
    pub fn select_all(&mut self) {
        let last = self.lines.len().saturating_sub(1);
        self.visual = None;
        self.selection = Some(((0, 0), (last, self.line_len(last))));
    }

    /// Selection endpoints in document order (start ≤ end), if non-empty.
    pub fn selection_ordered(&self) -> Option<(Pos, Pos)> {
        let (a, b) = self.selection?;
        if a == b {
            return None; // a bare caret is not a selection
        }
        Some(if a <= b { (a, b) } else { (b, a) })
    }

    /// Selected text as raw source, mapping display columns back to source
    /// bytes (tabs were expanded for display, so columns ≠ byte offsets).
    pub fn selected_text(&self) -> Option<String> {
        let ((sl, sc), (el, ec)) = self.selection_ordered()?;
        if sl == el {
            let line = self.source_line(sl).unwrap_or("");
            let (a, b) = (col_to_byte(line, sc), col_to_byte(line, ec));
            return Some(line.get(a..b).unwrap_or("").to_string());
        }
        let mut out = String::new();
        for i in sl..=el {
            let line = self.source_line(i).unwrap_or("");
            if i == sl {
                out.push_str(&line[col_to_byte(line, sc)..]);
            } else if i == el {
                out.push('\n');
                out.push_str(&line[..col_to_byte(line, ec)]);
            } else {
                out.push('\n');
                out.push_str(line);
            }
        }
        // All of it is the file as it is: its last line end too, which no
        // line shown has.
        let all = (sl, sc) == (0, 0) && el + 1 == self.lines.len() && ec == self.line_len(el);
        if all && self.source.ends_with('\n') {
            out.push('\n');
        }
        Some(out)
    }

    /// The line (1-based) that best represents "where the reader is":
    /// caret, else selection start, else jump target, else first visible line.
    pub fn current_line(&self, line_height: f32) -> usize {
        if let Some(line) = self.page_line() {
            return line;
        }
        if let Some((line, _)) = self.caret {
            return line + 1;
        }
        if let Some(((sl, _), _)) = self.selection_ordered() {
            return sl + 1;
        }
        if let Some(t) = self.target_line {
            return t;
        }
        // The top of the viewport is a display ROW; with folds collapsed
        // above it that is not the source line (a bookmark placed from here
        // landed that many lines too high).
        self.line_at_row((self.scroll_y / line_height) as usize) + 1
    }

    /// How many lines the source has, folded or not.
    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    /// Raw source line (0-based), if present, as `str::lines` would yield it
    /// (without its `\n` / `\r\n` terminator). O(line), not O(file).
    pub fn source_line(&self, line0: usize) -> Option<&str> {
        let start = *self.line_starts.get(line0)?;
        let rest = &self.source[start..];
        Some(match rest.find('\n') {
            Some(nl) => rest[..nl].strip_suffix('\r').unwrap_or(&rest[..nl]),
            None => rest,
        })
    }

    /// The byte of `source` at display column `col` of line `line0`
    /// (0-based); none past the last line.
    pub fn byte_at(&self, line0: usize, col: Col) -> Option<usize> {
        let line = self.source_line(line0)?;
        Some(self.line_starts[line0] + col.to_offset(line, PositionEncoding::Utf8))
    }

    /// Display length (in columns) of line `i`, tabs already expanded.
    pub fn line_len(&self, i: usize) -> usize {
        self.lines.get(i).map_or(0, |l| display_cols(l, usize::MAX))
    }

    /// The LSP character offset of display column `col` on 0-based line
    /// `line0` of this document, in the server's encoding `enc` (0 when the
    /// line does not exist). Test-only: the app converts through
    /// [`Col::to_offset`] where it has the line in hand.
    #[cfg(test)]
    pub fn lsp_character(&self, line0: usize, col: Col, enc: PositionEncoding) -> usize {
        self.source_line(line0)
            .map_or(0, |raw| col.to_offset(raw, enc))
    }

    /// The display column of the LSP character offset `character` (in the
    /// server's encoding `enc`) on 0-based line `line0` of this document.
    /// Test-only, like [`Viewer::lsp_character`].
    #[cfg(test)]
    pub fn col_from_lsp(&self, line0: usize, character: usize, enc: PositionEncoding) -> Col {
        Col::from_offset(self.source_line(line0).unwrap_or(""), character, enc)
    }

    /// The display-column span `[start, end)` of an LSP range `start..end`
    /// (character offsets in `enc`) on 0-based line `line0` — never empty, so
    /// a zero-width diagnostic still marks one column.
    pub fn lsp_span(
        &self,
        line0: usize,
        start: usize,
        end: usize,
        enc: PositionEncoding,
    ) -> (Col, Col) {
        let raw = self.source_line(line0).unwrap_or("");
        let c0 = Col::from_offset(raw, start, enc);
        let c1 = Col::from_offset(raw, end, enc).max(Col(c0.0 + 1));
        (c0, c1)
    }

    fn line_chars(&self, i: usize) -> Vec<char> {
        self.lines
            .get(i)
            .map(|l| l.spans.iter().flat_map(|(t, _)| t.chars()).collect())
            .unwrap_or_default()
    }

    /// Move the block cursor by one motion (Vim-style, read-only). Movement
    /// leaves any visual selection.
    pub fn move_caret(&mut self, motion: Motion) {
        let last_line = self.lines.len().saturating_sub(1);
        let (mut line, mut col) = self.caret.unwrap_or((0, 0));
        match motion {
            Motion::Left => col = col.saturating_sub(1),
            Motion::Right => col = (col + 1).min(self.line_len(line)),
            Motion::Up => {
                line = self.prev_visible(line);
                col = col.min(self.line_len(line));
            }
            Motion::Down => {
                line = self.next_visible(line, last_line);
                col = col.min(self.line_len(line));
            }
            Motion::LineStart => col = 0,
            Motion::LineEnd => col = self.line_len(line),
            // The file's very start, as Ctrl+Home goes in any editor: the
            // column kept from where the caret was put it at column 23 of
            // line 1.
            Motion::FileStart => {
                line = 0;
                col = 0;
            }
            // The file's very end, as Ctrl+End goes in any editor — its last
            // column too, as Ctrl+Home goes to the first: the column kept put
            // it at column 5 of the last line.
            Motion::FileEnd => {
                line = self.visible.last().copied().unwrap_or(last_line);
                col = self.line_len(line);
            }
            Motion::LastLine => {
                line = self.visible.last().copied().unwrap_or(last_line);
                col = self
                    .line_text(line + 1)
                    .chars()
                    .take_while(|c| c.is_whitespace())
                    .count()
                    .min(self.line_len(line));
            }
            Motion::WordForward => (line, col) = self.word_forward(line, col, last_line),
            Motion::WordBack => (line, col) = self.word_back(line, col),
            Motion::WordEnd => (line, col) = self.word_end(line, col, last_line),
            Motion::FirstNonBlank => col = self.first_non_blank(line),
            Motion::ParagraphForward => {
                // Off the blank lines the caret is among, then on to the
                // next one — or the file's end.
                while self.is_blank(line) {
                    let next = self.next_visible(line, last_line);
                    if next == line {
                        break;
                    }
                    line = next;
                }
                while !self.is_blank(line) {
                    let next = self.next_visible(line, last_line);
                    if next == line {
                        break;
                    }
                    line = next;
                }
                col = if self.is_blank(line) {
                    0
                } else {
                    self.line_len(line)
                };
            }
            Motion::ParagraphBack => {
                while self.is_blank(line) {
                    let prev = self.prev_visible(line);
                    if prev == line {
                        break;
                    }
                    line = prev;
                }
                while !self.is_blank(line) {
                    let prev = self.prev_visible(line);
                    if prev == line {
                        break;
                    }
                    line = prev;
                }
                col = 0;
            }
            Motion::MatchBracket => {
                let chars = self.line_chars(line);
                let pair = (col..chars.len())
                    .filter(|&c| matches!(chars[c], '(' | ')' | '[' | ']' | '{' | '}'))
                    .find_map(|c| self.matching_bracket(line, c));
                if let Some((l, c)) = pair {
                    // Its pair may be folded away: a caret there is not drawn.
                    self.reveal(l);
                    (line, col) = (l, c);
                }
            }
            Motion::ToLine(to) => {
                line = to.min(last_line);
                self.reveal(line);
                col = self.first_non_blank(line);
            }
        }
        self.caret = Some((line, col));
        self.selection = None;
        self.extend_visual();
    }

    /// Whether line `line` (from 0) holds nothing but blanks.
    fn is_blank(&self, line: usize) -> bool {
        self.lines
            .get(line)
            .is_none_or(|l| l.spans.iter().all(|(text, _)| text.trim().is_empty()))
    }

    /// The first column of `line` that is not blank; its end, if all of it
    /// is.
    pub(crate) fn first_non_blank(&self, line: usize) -> usize {
        self.line_chars(line)
            .iter()
            .take_while(|c| c.is_whitespace())
            .count()
            .min(self.line_len(line))
    }

    /// A selection made from the keys follows the caret: from where it
    /// began to the caret, the character under each end taken with it, as
    /// vim's is — or the whole of every line between them. Called after
    /// every move of the caret that a key made; nothing to do without one.
    pub fn extend_visual(&mut self) {
        let Some(visual) = self.visual else {
            return;
        };
        let caret = self.caret.unwrap_or(visual.anchor);
        let (from, to) = if visual.anchor <= caret {
            (visual.anchor, caret)
        } else {
            (caret, visual.anchor)
        };
        self.selection = Some(if visual.lines {
            ((from.0, 0), (to.0, self.line_len(to.0)))
        } else {
            (from, (to.0, (to.1 + 1).min(self.line_len(to.0))))
        });
    }

    /// What a selection made from the keys holds, as vim yanks it: whole
    /// lines, each with its line end — an empty one too — or the
    /// characters between its ends.
    pub fn visual_text(&self) -> Option<String> {
        let visual = self.visual?;
        if !visual.lines {
            return self.selected_text();
        }
        let caret = self.caret.unwrap_or(visual.anchor);
        Some(self.lines_text(visual.anchor.0.min(caret.0), visual.anchor.0.max(caret.0)))
    }

    /// Lines `first..=last` (from 0) as they are in the file, each with
    /// its line end.
    pub fn lines_text(&self, first: usize, last: usize) -> String {
        let mut out = String::new();
        for line in first..=last.min(self.line_count().saturating_sub(1)) {
            out.push_str(self.source_line(line).unwrap_or(""));
            out.push('\n');
        }
        out
    }

    /// Whether the file is read as lines of code in the code view — not as
    /// a rendered document, a notebook's cells, or a picture: what the
    /// caret's keys and the jump labels are for.
    pub fn reads_as_code(&self) -> bool {
        self.media.is_none() && self.shows_lines()
    }

    /// Where a jump label goes on each of `rows` (display rows, folds
    /// counted): the start of every word there, as `w` stops at them —
    /// no further right than `max_col`, where a line runs out of view.
    /// But a word of one letter with the next word hard against it (`a.b`,
    /// "a file"): a label of two letters on it ran into the next word's,
    /// and the two read as one. The next word's label is a step from it.
    pub fn word_starts(&self, rows: std::ops::Range<usize>, max_col: usize) -> Vec<Pos> {
        let is_word = analyze::is_ident_char;
        let mut out = Vec::new();
        for row in rows {
            if row >= self.content_rows() {
                break;
            }
            let line = self.line_at_row(row);
            let chars = self.line_chars(line);
            let on_line = out.len();
            // Whether the last word kept took the place of the one before
            // it: it is not given up in turn (`a.b.c` keeps `b`).
            let mut took = false;
            for (c, ch) in chars.iter().enumerate().take(max_col) {
                if !is_word(*ch) || (c > 0 && is_word(chars[c - 1])) {
                    continue;
                }
                let against = out.len() > on_line && out.last().is_some_and(|&(_, b)| b + 2 == c);
                if against && took {
                    took = false;
                    continue;
                }
                if against {
                    out.pop();
                }
                took = against;
                out.push((line, c));
            }
        }
        out
    }

    /// Next visible line below `line` (skips folded-away lines).
    fn next_visible(&self, line: usize, last_line: usize) -> usize {
        if self.visible.is_empty() {
            return (line + 1).min(last_line);
        }
        match self.visible.binary_search(&line) {
            Ok(idx) => self.visible.get(idx + 1).copied().unwrap_or(line),
            Err(idx) => self.visible.get(idx).copied().unwrap_or(line),
        }
    }

    /// Previous visible line above `line` (skips folded-away lines).
    fn prev_visible(&self, line: usize) -> usize {
        if self.visible.is_empty() {
            return line.saturating_sub(1);
        }
        match self.visible.binary_search(&line) {
            Ok(idx) | Err(idx) => idx
                .checked_sub(1)
                .and_then(|i| self.visible.get(i).copied())
                .unwrap_or(line),
        }
    }

    fn word_forward(&self, line: usize, col: usize, last_line: usize) -> (usize, usize) {
        let is_word = analyze::is_ident_char;
        let chars = self.line_chars(line);
        let mut c = col;
        // Skip the rest of the current word, then any gap.
        while c < chars.len() && is_word(chars[c]) {
            c += 1;
        }
        while c < chars.len() && !is_word(chars[c]) {
            c += 1;
        }
        // Over a fold, not into it. The physically next line can be folded
        // away, and landing on it put the caret on a line that is not drawn —
        // it simply vanished from the screen. `Up`/`Down` already move this
        // way; `w`/`b` were the two motions that did not.
        if c >= chars.len() && line < last_line {
            let next = self.next_visible(line, last_line);
            return if next == line { (line, c) } else { (next, 0) };
        }
        (line, c)
    }

    fn word_back(&self, line: usize, col: usize) -> (usize, usize) {
        let is_word = analyze::is_ident_char;
        if col == 0 && line > 0 {
            // Over a fold, as in `word_forward`.
            let prev = self.prev_visible(line);
            if prev != line {
                return (prev, self.line_len(prev));
            }
            return (line, col);
        }
        let chars = self.line_chars(line);
        let mut c = col.min(chars.len());
        while c > 0 && !is_word(chars[c - 1]) {
            c -= 1;
        }
        while c > 0 && is_word(chars[c - 1]) {
            c -= 1;
        }
        (line, c)
    }

    /// The last character of the word the caret is in, or — at its end
    /// already, or between words — of the next one, over a fold as
    /// `word_forward` goes. Nothing further: the caret stays.
    fn word_end(&self, line: usize, col: usize, last_line: usize) -> (usize, usize) {
        let is_word = analyze::is_ident_char;
        let (mut at, mut chars) = (line, self.line_chars(line));
        let mut c = col + 1;
        loop {
            while c < chars.len() && !is_word(chars[c]) {
                c += 1;
            }
            if c < chars.len() {
                break;
            }
            let next = self.next_visible(at, last_line);
            if next == at {
                return (line, col);
            }
            at = next;
            chars = self.line_chars(at);
            c = 0;
        }
        while c + 1 < chars.len() && is_word(chars[c + 1]) {
            c += 1;
        }
        (at, c)
    }

    /// Whether line `line0` (from 0) holds code: something but blanks and
    /// comments. "Why is this line here?" asked of a blank line paid to be
    /// told it was a blank separator.
    pub fn has_code(&self, line0: usize) -> bool {
        self.lines.get(line0).is_some_and(|l| {
            l.spans.iter().any(|(text, style)| {
                !text.trim().is_empty() && !style.is_some_and(crate::highlight::style_is_comment)
            })
        })
    }

    /// Plain text of a line (cleaned spans, concatenated), for previews.
    pub fn line_text(&self, line: usize) -> String {
        self.lines
            .get(line.saturating_sub(1))
            .map(|l| l.spans.iter().map(|(t, _)| t.as_str()).collect::<String>())
            .unwrap_or_default()
    }
}

/// Map a display column to a UTF-8 byte offset in the raw source line.
/// Display text expands tabs to four columns and strips CR, so a display
/// column does not equal a byte offset; this walks the raw line applying the
/// same expansion. Clamps to the line length when the column runs past the end.
fn col_to_byte(raw_line: &str, display_col: usize) -> usize {
    Col(display_col).to_offset(raw_line, PositionEncoding::Utf8)
}

/// Byte offset where each line of `source` starts, with `str::lines`
/// semantics: a final `\n` does not open another (empty) line.
fn line_starts_of(source: &str) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut pos = 0usize;
    while pos < source.len() {
        starts.push(pos);
        match source[pos..].find('\n') {
            Some(nl) => pos += nl + 1,
            None => break,
        }
    }
    starts
}

/// Display columns of one display line (tabs already expanded, so one char
/// is one column), counted no further than `limit` — the one line-length
/// measure the viewer and the code view share. ASCII spans, nearly all of
/// code, are measured by their byte length.
pub fn display_cols(line: &HlLine, limit: usize) -> usize {
    let mut n = 0usize;
    for (text, _) in &line.spans {
        if n >= limit {
            break;
        }
        n += if text.is_ascii() {
            text.len().min(limit - n)
        } else {
            text.chars().take(limit - n).count()
        };
    }
    n
}

/// Widest line, measured in display characters (chars, tabs already expanded).
fn max_cols_of(lines: &[HlLine]) -> usize {
    lines
        .iter()
        .map(|l| display_cols(l, usize::MAX))
        .max()
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::highlight::plain_lines;

    const LH: f32 = 20.0;

    /// What a view begins with is read at its beginning and what it ends with
    /// at its end, however little it scrolls; between, a third down it. No
    /// line is passed over on the way.
    #[test]
    fn a_scrolled_view_is_read_from_its_first_line_to_its_last() {
        let height = 600.0;
        assert_eq!(read_at(0.0, 3000.0, height), 0.0);
        assert_eq!(read_at(1500.0, 3000.0, height), 200.0);
        assert_eq!(read_at(3000.0, 3000.0, height), height);
        // (As far as a view is dragged past either end.)
        assert_eq!(read_at(-80.0, 3000.0, height), 0.0);
        assert_eq!(read_at(3080.0, 3000.0, height), height);
        assert_eq!(read_at(0.0, 0.0, height), 0.0);
        for most in [40.0, 599.0, 600.0, 601.0, 790.0, 5000.0] {
            let mut read = 0.0;
            for y in 0..=most as usize {
                let at = y as f32 + read_at(y as f32, most, height);
                assert!(
                    at >= read && at - read < LH,
                    "{y} of {most}: {read} to {at}"
                );
                read = at;
            }
            assert_eq!(read, most + height, "{most}");
        }
    }

    fn viewer_with_lines(n: usize) -> Viewer {
        let source: String = (0..n).map(|i| format!("line {i}\n")).collect();
        let lines = plain_lines(&source);
        Viewer::new(
            PathBuf::from("/tmp/x.txt"),
            "x.txt".into(),
            None,
            Arc::new(source),
            lines,
        )
    }

    /// A wide buffer whose first and last lines carry the enclosing braces, so
    /// a match from the caret has to cross the whole file.
    fn viewer_with_braces(rows: usize, width: usize) -> Viewer {
        let filler = "x".repeat(width);
        let mut source = String::from("{\n");
        for _ in 0..rows {
            source.push_str(&filler);
            source.push('\n');
        }
        source.push_str("}\n");
        let lines = plain_lines(&source);
        Viewer::new(
            PathBuf::from("/tmp/wide.txt"),
            "wide.txt".into(),
            None,
            Arc::new(source),
            lines,
        )
    }

    /// Skim folds a function's body, not its parameters: a signature that
    /// runs over several lines heads a region of its own first, and Skim
    /// folded that and left the body open. A short function right before
    /// another does not take the next one's body for its own.
    #[test]
    fn skim_folds_the_body_not_a_long_signature() {
        let source = "fn total(\n    items: &[u32],\n    tax: u32,\n) -> u32 {\n    \
                      let sum: u32 = items.iter().sum();\n    sum * tax\n}\n\
                      fn one() -> u32 { 1 }\nfn two() -> u32 {\n    2\n}\n";
        let lines = plain_lines(source);
        let mut v = Viewer::new(
            PathBuf::from("/tmp/total.rs"),
            "total.rs".into(),
            Some("rust"),
            Arc::new(source.to_string()),
            lines,
        );
        // The parameters' region and the body's both open within the first
        // lines of `total`.
        assert!(v.is_fold_header(0) && v.is_fold_header(3), "{:?}", v.folds);
        v.skim_bodies(&[(0, usize::MAX), (7, usize::MAX), (8, usize::MAX)]);
        assert!(v.collapsed.contains(&3), "the body: {:?}", v.collapsed);
        assert!(!v.collapsed.contains(&0), "not the parameters");
        // `one` is a line of its own: nothing of `two`'s is folded for it.
        assert!(v.collapsed.contains(&8));
        assert_eq!(v.collapsed.len(), 2, "{:?}", v.collapsed);
    }

    /// A function of one line just before a block of others — `mod tests`,
    /// an `impl` — does not take the block for its body: Skim folds the
    /// block's functions, not the block, whether or not it knows where each
    /// function ends.
    #[test]
    fn skim_folds_no_block_round_other_functions() {
        let source = "fn one() -> u32 { 1 }\n\nmod tests {\n    fn two() -> u32 {\n        \
                      2\n    }\n}\n";
        let lines = plain_lines(source);
        let viewer = || {
            Viewer::new(
                PathBuf::from("/tmp/blocks.rs"),
                "blocks.rs".into(),
                Some("rust"),
                Arc::new(source.to_string()),
                lines.clone(),
            )
        };
        let mut v = viewer();
        assert!(v.is_fold_header(2) && v.is_fold_header(3), "{:?}", v.folds);
        v.skim_bodies(&[(0, 0), (3, 5)]);
        assert_eq!(v.collapsed.iter().copied().collect::<Vec<_>>(), [3]);
        let mut v = viewer();
        v.skim_bodies(&[(0, usize::MAX), (3, usize::MAX)]);
        assert_eq!(
            v.collapsed.iter().copied().collect::<Vec<_>>(),
            [3],
            "its end not known"
        );
    }

    /// Skim is on with every body folded and every signature in sight, and
    /// pressed short of that it folds the rest: one body of two folded by
    /// hand lit it, and the press then opened that one. A block folded
    /// round the functions (Fold All) is opened: the bodies folded inside
    /// it, unseen, and nothing changed on screen.
    #[test]
    fn skim_is_every_body_folded_and_every_signature_in_sight() {
        let source = "impl A {\n    fn one() -> u32 {\n        1\n    }\n    \
                      fn two() -> u32 {\n        2\n    }\n}\n";
        let mut v = Viewer::new(
            PathBuf::from("/tmp/skim.rs"),
            "skim.rs".into(),
            Some("rust"),
            Arc::new(source.to_string()),
            plain_lines(source),
        );
        let functions = [(1, 3), (4, 6)];
        assert_eq!(v.skim_state(&functions), Some(false));
        // One of the two, folded by hand.
        v.toggle_fold(1);
        assert_eq!(v.skim_state(&functions), Some(false), "half is not all");
        v.skim_bodies(&functions);
        assert!(v.collapsed.contains(&1) && v.collapsed.contains(&4));
        assert_eq!(v.skim_state(&functions), Some(true));
        // Fold All shuts the `impl` over them: no list of signatures.
        v.collapse_all();
        assert_eq!(v.skim_state(&functions), Some(false));
        v.skim_bodies(&functions);
        assert!(
            !v.collapsed.contains(&0),
            "the block round them stayed shut"
        );
        assert!(v.collapsed.contains(&1) && v.collapsed.contains(&4));
        assert_eq!(v.skim_state(&functions), Some(true));
        // Pressed again, it opens them.
        v.skim_bodies(&functions);
        assert!(v.collapsed.is_empty(), "{:?}", v.collapsed);
        // No body to fold: nothing for Skim to do.
        assert_eq!(v.skim_state(&[]), None);
        assert_eq!(v.skim_state(&[(7, 7)]), None);
    }

    /// What is folded stays folded where its lines go: a line added above
    /// (an import, by another editor) left each fold a line over its
    /// signature, and a skimmed file came back open.
    #[test]
    fn folds_follow_their_lines_through_a_reload() {
        let source = "fn one() -> u32 {\n    1\n}\nfn two() -> u32 {\n    2\n}\n";
        let mut v = Viewer::new(
            PathBuf::from("/tmp/reload.rs"),
            "reload.rs".into(),
            Some("rust"),
            Arc::new(source.to_string()),
            plain_lines(source),
        );
        let folded = |v: &Viewer| {
            let mut at: Vec<usize> = v.collapsed.iter().copied().collect();
            at.sort_unstable();
            at
        };
        v.skim_bodies(&[(0, 2), (3, 5)]);
        assert_eq!(folded(&v), [0, 3]);
        let edited = format!("use std::fmt;\n\n{source}");
        v.caret = Some((1, 0));
        v.reload(Arc::new(edited.clone()), plain_lines(&edited));
        assert_eq!(folded(&v), [2, 5]);
        assert!(v.skimmed(&[(2, 4), (5, 7)]));
        // A folded block gone from the file is folded no more.
        let less = "use std::fmt;\n\nfn two() -> u32 {\n    2\n}\n".to_string();
        v.reload(Arc::new(less.clone()), plain_lines(&less));
        assert_eq!(folded(&v), [2]);
    }

    /// A Markdown file's text folds by what it says: a section under its
    /// heading, a fenced block, a `<details>`. Nothing of it is indented,
    /// and its text folded nowhere; the same words in a file of another
    /// kind still do not.
    #[test]
    fn a_markdown_files_text_folds_under_its_headings() {
        let source = "# T\n\nintro\n\n## A\n\n```sh\nls\n```\n\n<details>\nmore\n</details>\n";
        let read = |name: &str| {
            Viewer::new(
                PathBuf::from(format!("/tmp/{name}")),
                name.into(),
                None,
                Arc::new(source.to_string()),
                plain_lines(source),
            )
        };
        let mut v = read("README.md");
        assert_eq!(v.folds, [(0, 12), (4, 12), (6, 7), (10, 11)]);
        assert!(read("notes.txt").folds.is_empty());
        // Folded as any other: its lines under the heading are out of view,
        // and it is still so with the file read again.
        v.toggle_fold(4);
        assert_eq!(v.visible_rows(), Some(&[0, 1, 2, 3, 4][..]));
        v.set_lines(Arc::new(plain_lines(source)));
        assert_eq!(v.folds, [(0, 12), (4, 12), (6, 7), (10, 11)]);
    }

    /// The code view's caches know a document by its generation, which moves
    /// on with its lines and its folds, and is never shared: a buffer the
    /// allocator put at the old one's address, with as many lines, must not
    /// pass for the old text.
    #[test]
    fn the_generation_moves_with_the_lines_and_the_folds() {
        let mut v = viewer_with_braces(3, 4);
        let other = viewer_with_braces(3, 4);
        assert_ne!(v.generation(), other.generation(), "never shared");
        let before = v.generation();
        v.set_lines(Arc::new(plain_lines("{\n    yy\n    yy\n    yy\n}\n")));
        assert!(v.fold_header_set.contains(&0), "an indented body folds");
        let reloaded = v.generation();
        assert_ne!(reloaded, before, "new lines, new generation");
        let lines = v.lines_generation();
        v.toggle_fold(0);
        assert_ne!(v.generation(), reloaded, "a fold changes what is drawn");
        assert_eq!(v.lines_generation(), lines, "not the lines");
        let folded = v.generation();
        let _ = v.matching_bracket(0, 0);
        assert_eq!(v.generation(), folded, "reading it changes nothing");
    }

    /// The highlight set is rebuilt on every repaint, so an un-memoized match
    /// re-walked the whole enclosing region for a caret that had not moved.
    #[test]
    fn a_repeated_bracket_lookup_is_not_a_repeated_scan() {
        let v = viewer_with_braces(1000, 280);
        let last = v.lines.len() - 1;
        assert_eq!(
            v.matching_bracket(0, 0),
            Some((last, 0)),
            "the caret is on the opening brace"
        );

        let started = std::time::Instant::now();
        for _ in 0..1000 {
            assert_eq!(v.matching_bracket(0, 0), Some((last, 0)));
        }
        let waited = started.elapsed();
        // One scan of this buffer is milliseconds, so a thousand of them is
        // seconds. Anything near that means the memo is not being consulted.
        assert!(
            waited < std::time::Duration::from_millis(500),
            "1000 repeats took {waited:?}, which is a rescan every time"
        );
    }

    /// The memo describes ONE buffer. Replacing the content must drop it, or
    /// the highlight would keep pointing at a brace that is no longer there.
    #[test]
    fn replacing_the_buffer_drops_both_memos() {
        let mut v = viewer_with_braces(3, 4);
        let last = v.lines.len() - 1;
        assert_eq!(v.matching_bracket(0, 0), Some((last, 0)));
        assert_eq!(v.occurrences("xxxx", 500).len(), 3);

        // Same caret, same word, different content: the closing brace moves up
        // and the word disappears.
        let source = String::from("{\nyyyy\n}\n");
        v.set_lines(Arc::new(plain_lines(&source)));
        assert_eq!(
            v.matching_bracket(0, 0),
            Some((2, 0)),
            "a stale memo would still name the old closing line"
        );
        assert!(
            v.occurrences("xxxx", 500).is_empty(),
            "a stale memo would still report the old word's hits"
        );
    }

    #[test]
    fn source_line_agrees_with_str_lines() {
        for src in [
            "",
            "\n",
            "one",
            "one\n",
            "one\ntwo",
            "a\r\nb\r\n",
            "lone\rcr\nnext\n",
            "\n\nthird\n",
            "日本\n😀x\r\n\ttab\n",
            "trailing cr\r",
        ] {
            let v = Viewer::new(
                PathBuf::from("/tmp/s.txt"),
                "s.txt".into(),
                None,
                Arc::new(src.to_string()),
                plain_lines(src),
            );
            let expected: Vec<&str> = src.lines().collect();
            for (i, want) in expected.iter().enumerate() {
                assert_eq!(v.source_line(i), Some(*want), "line {i} of {src:?}");
            }
            assert_eq!(
                v.source_line(expected.len()),
                None,
                "past the end of {src:?}"
            );
        }
    }

    /// Display columns ↔ LSP offsets in both encodings, on a line where they
    /// all differ: a tab (1 byte, 1 unit, 4 columns), CJK (3 bytes, 1 unit),
    /// an astral emoji (4 bytes, a 2-unit surrogate pair), a CR (0 columns).
    #[test]
    fn column_offsets_round_trip_in_both_encodings() {
        use super::{Col, PositionEncoding::*};
        let line = "\t日😀x\ry";
        // (display col, utf-8 offset, utf-16 offset) of each char start up to
        // the CR (the CR and `y` share column 7; the column maps to the CR).
        let table = [(0, 0, 0), (4, 1, 1), (5, 4, 2), (6, 8, 4), (7, 9, 5)];
        for &(col, b, u) in &table {
            assert_eq!(Col(col).to_offset(line, Utf8), b, "col {col} → utf-8");
            assert_eq!(Col(col).to_offset(line, Utf16), u, "col {col} → utf-16");
            assert_eq!(Col::from_offset(line, b, Utf8), Col(col), "utf-8 {b} → col");
            assert_eq!(
                Col::from_offset(line, u, Utf16),
                Col(col),
                "utf-16 {u} → col"
            );
        }
        // `y` sits at display column 7 (the CR is zero-width) and UTF-16 6.
        assert_eq!(Col::from_offset(line, 6, Utf16), Col(7));
        assert_eq!(Col(8).to_offset(line, Utf16), 7, "end of line");
        // An offset splitting the surrogate pair (or a UTF-8 sequence) never
        // lands mid-character: it resolves past the emoji.
        assert_eq!(Col::from_offset(line, 3, Utf16), Col(6));
        assert_eq!(Col::from_offset(line, 6, Utf8), Col(6));
        // A column inside the tab's expansion resolves past the tab.
        assert_eq!(Col(2).to_offset(line, Utf16), 1);
        // Past the end clamps to the line.
        assert_eq!(Col(99).to_offset(line, Utf8), line.len());
        assert_eq!(Col::from_offset(line, 99, Utf16), Col(8));
    }

    /// The typed crossings apply the encoding to a line of the document: the
    /// same answers as the raw conversions, with `PositionEncoding` (the
    /// language client's own type) rather than a `utf16: bool`.
    #[test]
    fn lsp_positions_convert_through_the_documents_lines() {
        use super::{Col, PositionEncoding::*};
        let src = "fn f() {}\n\t日😀x = 1;\n";
        let v = Viewer::new(
            PathBuf::from("/tmp/l.rs"),
            "l.rs".into(),
            None,
            Arc::new(src.to_string()),
            plain_lines(src),
        );
        // `x` on line 1: display column 6; UTF-8 byte 8; UTF-16 unit 4.
        assert_eq!(v.lsp_character(1, Col(6), Utf8), 8);
        assert_eq!(v.lsp_character(1, Col(6), Utf16), 4);
        assert_eq!(v.col_from_lsp(1, 4, Utf16), Col(6));
        assert_eq!(v.col_from_lsp(1, 8, Utf8), Col(6));
        // A diagnostic range is never empty, and a missing line is column 0.
        assert_eq!(v.lsp_span(1, 4, 4, Utf16), (Col(6), Col(7)));
        assert_eq!(v.lsp_span(1, 1, 4, Utf16), (Col(4), Col(6)));
        assert_eq!(v.lsp_character(9, Col(3), Utf8), 0);
        assert_eq!(v.col_from_lsp(9, 3, Utf8), Col(0));
        // The encoding's own measure agrees with the column walk.
        let prefix = "\t日😀";
        assert_eq!(Utf16.units_in(prefix), 4);
        assert_eq!(Utf8.units_in(prefix), 8);
        assert_eq!(usize::from(Col(6)), 6);
    }

    /// Of the dimmed lines, the `#[cfg(...)]` that heads each dimmed run is
    /// the one that says why: kept with its predicate, to be drawn undimmed
    /// with the reason beside it. One inside a run (gated already by an
    /// outer one) does not head it, and other languages have none.
    #[test]
    fn the_cfg_heading_a_dimmed_run_says_why() {
        let src = "#[cfg(windows)]\nmod win {\n    #[cfg(test)]\n    fn t() {}\n}\n#[cfg(unix)]\nfn u() {}\n";
        let mut v = Viewer::new(
            PathBuf::from("/tmp/a.rs"),
            "a.rs".into(),
            Some("rust"),
            Arc::new(src.to_string()),
            plain_lines(src),
        );
        v.set_inactive_lines(HashSet::from([0, 1, 2, 3, 4]));
        assert_eq!(
            v.inactive_heads().iter().collect::<Vec<_>>(),
            [(&0, &"windows".to_string())]
        );
        assert!(
            v.inactive_lines().contains(&0),
            "still among the inactive lines"
        );
        v.set_inactive_lines(HashSet::new());
        assert!(v.inactive_heads().is_empty());
        let mut c = Viewer::new(
            PathBuf::from("/tmp/a.c"),
            "a.c".into(),
            Some("c"),
            Arc::new(src.to_string()),
            plain_lines(src),
        );
        c.set_inactive_lines(HashSet::from([0, 1]));
        assert!(c.inactive_heads().is_empty());
    }

    /// The code view's annotation summary is kept on the viewer and refreshed
    /// where its inputs change — hints, inactive lines, folds, content — so
    /// a view build never recomputes it; each refresh equals a derivation
    /// from scratch.
    #[test]
    fn the_annotation_summary_follows_hints_inactive_lines_and_folds() {
        use crate::codeview::annotations_of;
        let src = "fn a() {\n    x();\n}\nfn b() {\n    y();\n}\n";
        let mut v = Viewer::new(
            PathBuf::from("/tmp/a.rs"),
            "a.rs".into(),
            None,
            Arc::new(src.to_string()),
            plain_lines(src),
        );
        let derived = |v: &Viewer| {
            annotations_of(
                &v.lines,
                Some(&v.inlay_hints),
                Some(&v.inactive_lines),
                Some(&v.collapsed),
            )
        };
        assert_eq!(v.annotations(), derived(&v));
        let blank = v.annotations();

        v.set_inlay_hints(HashMap::from([(1, vec![(5, ": Unit".to_string())])]));
        let hinted = v.annotations();
        assert_eq!(hinted, derived(&v));
        assert_ne!(hinted.signature, blank.signature);
        assert_eq!(hinted.hinted_cols, "    x();".len() + ": Unit".len());

        // Same width, different label: still a different signature.
        v.set_inlay_hints(HashMap::from([(1, vec![(5, ": Uint".to_string())])]));
        assert_ne!(v.annotations().signature, hinted.signature);

        v.set_inactive_lines(HashSet::from([4]));
        assert_eq!(v.annotations(), derived(&v));

        v.toggle_fold(3); // collapse `fn b() {`
        let folded = v.annotations();
        assert_eq!(folded, derived(&v));
        assert_eq!(folded.collapsed_cols, "fn b() {".len() + 3);
        v.expand_all();
        assert_eq!(v.annotations().collapsed_cols, 0);

        // A reload drops hints and dimming, and the summary with them.
        v.reload(Arc::new(src.to_string()), plain_lines(src));
        assert_eq!(v.annotations(), blank);
    }

    #[test]
    fn display_cols_counts_to_a_limit() {
        let lines = plain_lines("ab日本cd\n");
        assert_eq!(display_cols(&lines[0], usize::MAX), 6);
        assert_eq!(display_cols(&lines[0], 3), 3);
        assert_eq!(display_cols(&lines[0], 0), 0);
        let long = plain_lines(&"x".repeat(10_000));
        assert_eq!(display_cols(&long[0], 4098), 4098);
    }

    /// With folds collapsed above the viewport, the line "where the reader
    /// is" is the source line shown at the top row, not the row number.
    #[test]
    fn current_line_maps_the_top_row_through_folds() {
        let src = "fn a() {\n    x();\n    y();\n}\nfn b() {\n    z();\n}\n";
        let mut v = Viewer::new(
            PathBuf::from("/tmp/f.rs"),
            "f.rs".into(),
            None,
            Arc::new(src.to_string()),
            plain_lines(src),
        );
        v.toggle_fold(0); // hides lines 1..=2
        assert_eq!(v.visible_rows(), Some(&[0, 3, 4, 5, 6][..]));
        v.scroll_y = 2.0 * LH; // row 2 at the top: `fn b() {` (line 4)
        assert_eq!(v.current_line(LH), 5, "1-based line 5, not row 3");
    }

    #[test]
    fn scroll_offset_keeps_context_above_target() {
        let v = viewer_with_lines(1000);
        assert_eq!(v.scroll_offset_for(Some(100), LH), 96.0 * LH);
        assert_eq!(v.scroll_offset_for(Some(1), LH), 0.0);
        assert_eq!(v.scroll_offset_for(None, LH), 0.0);
        // Clamped to content height.
        let small = viewer_with_lines(5);
        assert!(small.scroll_offset_for(Some(1_000_000), LH) <= 5.0 * LH);
    }

    /// A target on the first screen, room below it, keeps the file at its
    /// top (a short file lost its first lines to the context rule) — once
    /// the view's height is measured; the guess a pane starts with says
    /// nothing about what is in view.
    #[test]
    fn a_target_on_the_first_screen_keeps_the_file_at_its_top() {
        let mut v = viewer_with_lines(1000);
        v.viewport_h = 20.0 * LH;
        assert_eq!(v.scroll_offset_for(Some(6), LH), 2.0 * LH, "unmeasured");
        v.viewport_measured = true;
        assert_eq!(v.scroll_offset_for(Some(6), LH), 0.0);
        assert_eq!(v.scroll_offset_for(Some(16), LH), 0.0);
        // Too near the bottom edge to read with what follows it.
        assert_eq!(v.scroll_offset_for(Some(18), LH), 14.0 * LH);
        assert_eq!(v.scroll_offset_for(Some(100), LH), 96.0 * LH);
    }

    /// A jump near the end of a short file stops with its last line at the
    /// view's foot: the 33rd line of a 38-line file put lines 30 to 38 at
    /// the top, the 29 before them scrolled away and the view below empty.
    #[test]
    fn a_jump_near_the_end_keeps_the_last_line_at_the_foot() {
        let mut v = viewer_with_lines(38);
        v.viewport_h = 20.0 * LH;
        v.viewport_measured = true;
        // Not measured exactly: as before, the last line may reach the top.
        assert_eq!(v.scroll_offset_for(Some(33), LH), 29.0 * LH);
        v.bounds_h = 20.0 * LH;
        assert_eq!(v.most_scroll(LH), 18.0 * LH);
        assert_eq!(v.scroll_offset_for(Some(33), LH), 18.0 * LH);
        // A file that fits is never scrolled.
        v.bounds_h = 40.0 * LH;
        assert_eq!(v.most_scroll(LH), 0.0);
        assert_eq!(v.scroll_offset_for(Some(33), LH), 0.0);
    }

    /// The view made taller until the file fits brings it back to its
    /// start; a long file scrolled past its end, a view that shrank and a
    /// notebook are left where they are.
    #[test]
    fn a_view_grown_to_fit_the_file_shows_it_from_its_start() {
        let mut v = viewer_with_lines(28);
        assert_eq!(v.measured(10.0 * LH, LH), None, "a first measure");
        v.scroll_y = 8.0 * LH;
        assert_eq!(v.measured(30.0 * LH, LH), Some(0.0));
        assert_eq!(v.scroll_y, 0.0);
        // Shrinking moves nothing.
        v.scroll_y = 5.0 * LH;
        assert_eq!(v.measured(12.0 * LH, LH), None);
        // A long file past its end, the view grown but still too short.
        let mut long = viewer_with_lines(2000);
        long.measured(20.0 * LH, LH);
        long.scroll_y = 1999.0 * LH;
        assert_eq!(long.measured(25.0 * LH, LH), None);
        assert_eq!(long.scroll_y, 1999.0 * LH);
    }

    /// A longer file read at its foot, the view grown — a panel shut —
    /// keeps its last line at the foot: its last lines stayed at the top
    /// over an empty view. A jump made before the view was measured comes
    /// down to the foot once it is.
    #[test]
    fn a_view_grown_at_the_files_foot_keeps_the_last_line_there() {
        let mut v = viewer_with_lines(38);
        v.measured(10.0 * LH, LH);
        // At the foot: lines 29 to 38 in view.
        v.scroll_y = 28.0 * LH;
        assert_eq!(v.measured(22.0 * LH, LH), Some(16.0 * LH));
        assert_eq!(v.scroll_y, 16.0 * LH);
        // Above the foot and still above it: left where it is.
        v.scroll_y = 4.0 * LH;
        assert_eq!(v.measured(25.0 * LH, LH), None);
        // A jump to line 34, the view not yet measured: the last line at
        // its top, until it is.
        let mut jumped = viewer_with_lines(38);
        jumped.scroll_y = 33.0 * LH;
        assert_eq!(jumped.measured(20.0 * LH, LH), Some(18.0 * LH));
        // A view laid out to nothing and back is no first measure: a reader
        // past the end stays there.
        let mut past = viewer_with_lines(2000);
        past.measured(20.0 * LH, LH);
        past.scroll_y = 1999.0 * LH;
        assert_eq!(past.measured(0.0, LH), None);
        assert_eq!(past.measured(20.0 * LH, LH), None);
        assert_eq!(past.scroll_y, 1999.0 * LH);
    }

    #[test]
    fn char_selection_orders_endpoints_and_extracts_text() {
        let mut v = viewer_with_lines(10);
        assert_eq!(v.selected_text(), None);

        // Dragged upwards/backwards: head before anchor.
        v.selection = Some(((3, 2), (1, 4)));
        assert_eq!(v.selection_ordered(), Some(((1, 4), (3, 2))));
        // "line 1"[4..] = " 1", full "line 2", "line 3"[..2] = "li".
        assert_eq!(v.selected_text().unwrap(), " 1\nline 2\nli");
    }

    #[test]
    fn single_line_selection_and_bare_caret() {
        let mut v = viewer_with_lines(10);
        // Same anchor and head is a caret, not a selection.
        v.selection = Some(((2, 3), (2, 3)));
        assert_eq!(v.selection_ordered(), None);
        assert_eq!(v.selected_text(), None);
        // A real single-line span.
        v.selection = Some(((2, 1), (2, 4)));
        assert_eq!(v.selected_text().unwrap(), "ine"); // "line 2"[1..4]
    }

    #[test]
    fn char_offset_inverse_roundtrips() {
        use super::PositionEncoding::Utf8;
        // "\tlet" displays as "    let"; byte 1 ('l') is display col 4.
        assert_eq!(Col::from_offset("\tlet", 1, Utf8), Col(4));
        assert_eq!(Col(4).to_offset("\tlet", Utf8), 1);
        // Plain ascii is identity.
        assert_eq!(Col::from_offset("hello", 3, Utf8), Col(3));
    }

    #[test]
    fn selected_text_maps_tabs_to_source_bytes() {
        let source = "\tlet x = 1;\n".to_string();
        let lines = plain_lines(&source);
        let mut v = Viewer::new(
            PathBuf::from("/tmp/t.rs"),
            "t.rs".into(),
            None,
            Arc::new(source),
            lines,
        );
        // Display "    let ...": tab shows as 4 columns. Columns 4..7 = "let".
        v.selection = Some(((0, 4), (0, 7)));
        assert_eq!(v.selected_text().unwrap(), "let");
    }

    #[test]
    fn cursor_motions() {
        // Lines: "line 0".."line 9", each 6 display columns.
        let mut v = viewer_with_lines(10);
        v.caret = Some((0, 0));

        v.move_caret(Motion::Right);
        assert_eq!(v.caret, Some((0, 1)));
        v.move_caret(Motion::Down);
        assert_eq!(v.caret, Some((1, 1)));
        v.move_caret(Motion::LineEnd);
        assert_eq!(v.caret, Some((1, 6))); // "line 1" is 6 cols
        v.move_caret(Motion::Right); // clamped at line end
        assert_eq!(v.caret, Some((1, 6)));
        v.move_caret(Motion::LineStart);
        assert_eq!(v.caret, Some((1, 0)));
        v.move_caret(Motion::Left); // clamped at col 0
        assert_eq!(v.caret, Some((1, 0)));
        v.move_caret(Motion::LastLine); // vim's G: the last line, where its text starts
        assert_eq!(v.caret, Some((9, 0)));
        v.move_caret(Motion::FileEnd); // the end of the last line
        assert_eq!(v.caret, Some((9, 6)));
        v.move_caret(Motion::Down); // clamped at last line
        assert_eq!(v.caret, Some((9, 6)));
        v.move_caret(Motion::FileStart);
        assert_eq!(v.caret, Some((0, 0)));
        // Word motion within "line 0": "line" then "0".
        v.move_caret(Motion::WordForward);
        assert_eq!(v.caret, Some((0, 5))); // start of "0"
    }

    #[test]
    fn folding_projects_rows_and_moves_caret() {
        let src = "impl Foo {\n    fn bar() {\n        a();\n        b();\n    }\n}\n";
        let lines = plain_lines(src);
        let mut v = Viewer::new(
            PathBuf::from("/tmp/f.rs"),
            "f.rs".into(),
            None,
            Arc::new(src.to_string()),
            lines,
        );
        // No folds collapsed: identity projection.
        assert_eq!(v.visible_rows(), None);
        assert_eq!(v.content_rows(), 6);
        assert_eq!(v.row_of(4), 4);

        // Collapse the inner fn (header line 1 hides lines 2..=3).
        assert!(v.is_fold_header(1));
        v.toggle_fold(1);
        assert_eq!(v.visible_rows(), Some(&[0, 1, 4, 5][..]));
        assert_eq!(v.content_rows(), 4);
        // Line 4 now sits on display row 2.
        assert_eq!(v.row_of(4), 2);
        assert_eq!(v.line_at_row(2), 4);

        // A caret inside the collapsed body is pulled up to the header.
        v.caret = Some((3, 2));
        v.toggle_fold(1); // expand
        v.toggle_fold(1); // collapse again with caret inside
        assert_eq!(v.caret, Some((1, 2.min(v.line_len(1)))));

        // reveal() expands the fold hiding a target line.
        v.reveal(3);
        assert_eq!(v.visible_rows(), None);
    }

    #[test]
    fn reload_keeps_caret_and_clamps_on_shrink() {
        let src = "aaa\nbbbbbbbbbb\nccc\n";
        let mut v = Viewer::new(
            PathBuf::from("/tmp/r.rs"),
            "r.rs".into(),
            None,
            Arc::new(src.to_string()),
            plain_lines(src),
        );
        v.caret = Some((1, 6));
        // Same line count, middle line still long enough → caret unchanged.
        let src2 = "aaa\nBBBBBBBBBBBBBB\nccc\n";
        v.reload(Arc::new(src2.to_string()), plain_lines(src2));
        assert_eq!(v.caret, Some((1, 6)));
        // Middle line shrinks below the caret column → column clamps to its end.
        let src3 = "aaa\nbb\nccc\n";
        v.reload(Arc::new(src3.to_string()), plain_lines(src3));
        assert_eq!(v.caret, Some((1, 2)));
    }

    /// A jump keeps its target clear of the sticky headers drawn over the
    /// top of the view: three rows of context below a line four blocks
    /// deep had the target under those blocks' headers.
    #[test]
    fn a_jump_target_is_not_under_the_sticky_headers() {
        let mut source = String::new();
        for (depth, line) in [
            (0, "class Cart:"),
            (1, "def add(self, item):"),
            (2, "for existing in self.items:"),
            (3, "if existing.name == item.name:"),
            (4, "existing.quantity += 1"),
            (4, "return"),
            (2, "self.items.append(item)"),
            (0, ""),
            (1, "def subtotal(self):"),
            (2, "return 0"),
        ] {
            source.push_str(&format!("{}{line}\n", "    ".repeat(depth)));
        }
        for _ in 0..60 {
            source.push_str("x = 1\n");
        }
        let lines = plain_lines(&source);
        let v = Viewer::new(
            PathBuf::from("/tmp/cart.py"),
            "cart.py".into(),
            None,
            Arc::new(source),
            lines,
        );
        for target in 1..=10 {
            let top = (v.scroll_offset_for(Some(target), LH) / LH).round() as usize;
            let pinned = v.sticky_at_row(top).len();
            let row = v.row_of(target - 1);
            assert!(
                row >= top + pinned,
                "line {target} at row {row} under {pinned} headers pinned from row {top}"
            );
        }
    }

    /// A block that ends among the lines under the pinned headers is not
    /// pinned over what follows it: `def subtotal` was pinned over `def
    /// total`, as if one were inside the other.
    #[test]
    fn a_header_is_not_pinned_over_the_block_after_it() {
        let source = "class Cart:\n    def subtotal(self):\n        a = 1\n        return a\n\n    def total(self):\n        return 2\n";
        let v = Viewer::new(
            PathBuf::from("/tmp/cart.py"),
            "cart.py".into(),
            None,
            Arc::new(source.to_string()),
            plain_lines(source),
        );
        // Row 2 (`a = 1`) at the top: `class Cart` and `def subtotal` would
        // cover rows 2 and 3, and row 4 — the blank before `def total` — is
        // past `subtotal`'s end.
        assert_eq!(v.sticky_at_row(2), vec![0]);
        // Deep inside a block, both stay pinned.
        let deep = "class A:\n    def f(self):\n        a = 1\n        b = 2\n        c = 3\n        d = 4\n";
        let v = Viewer::new(
            PathBuf::from("/tmp/a.py"),
            "a.py".into(),
            None,
            Arc::new(deep.to_string()),
            plain_lines(deep),
        );
        assert_eq!(v.sticky_at_row(2), vec![0, 1]);
        // Scrolled on until the last line is the first in view: no header
        // covers it, nor the line before it with the last line under it.
        assert_eq!(v.sticky_at_row(5), Vec::<usize>::new());
        assert_eq!(v.sticky_at_row(4), vec![0]);
    }

    /// A function laid out by rustfmt — `where` and a lone `{` under its
    /// signature — pins its `fn` line over its body, not the `{`.
    #[test]
    fn a_body_under_a_where_clause_pins_its_fn_line() {
        let source = "impl X {\n    pub fn ser<S>(&self, s: S) -> R\n    where\n        S: Ser,\n    {\n        a();\n        b();\n        c();\n        d();\n    }\n}\n";
        let v = Viewer::new(
            PathBuf::from("/tmp/x.rs"),
            "x.rs".into(),
            Some("rust"),
            Arc::new(source.to_string()),
            plain_lines(source),
        );
        // `a();` (line 5) at the top: `impl X {` and the `fn` over it.
        assert_eq!(v.sticky_at_row(5), vec![0, 1]);
        // The fold itself still opens on the `{`: Skim folds the body.
        assert!(v.is_fold_header(4), "{:?}", v.folds);
    }

    #[test]
    fn current_line_prefers_caret_then_target() {
        let mut v = viewer_with_lines(100);
        v.scroll_y = 50.0 * LH;
        assert_eq!(v.current_line(LH), 51);
        v.target_line = Some(7);
        assert_eq!(v.current_line(LH), 7);
        v.caret = Some((11, 0));
        assert_eq!(v.current_line(LH), 12);
    }
}

#[cfg(test)]
mod fold_motion_tests {
    use super::*;
    use crate::highlight::plain_lines;

    /// A viewer over `n` lines with `hidden` folded away.
    fn viewer_with_fold(n: usize, hidden: &[usize]) -> Viewer {
        let source: String = (0..n).map(|i| format!("word{i}\n")).collect();
        let lines = plain_lines(&source);
        let mut v = Viewer::new(
            PathBuf::from("/tmp/x.txt"),
            "x.txt".into(),
            None,
            Arc::new(source),
            lines,
        );
        v.visible = (0..n).filter(|i| !hidden.contains(i)).collect();
        v
    }

    /// `w` and `b` cross folds instead of landing inside them. Stepping onto a
    /// folded-away line put the caret on a line that is not drawn, so it
    /// disappeared from the screen.
    #[test]
    fn word_motions_skip_folded_lines() {
        // Lines 1..=3 are folded away; 0 and 4 are visible.
        let mut v = viewer_with_fold(6, &[1, 2, 3]);
        let last = 5;

        // Forward from the end of line 0 lands on 4, not 1.
        assert_eq!(v.word_forward(0, v.line_len(0), last), (4, 0));
        // Back from the start of line 4 lands on 0, at its end.
        assert_eq!(v.word_back(4, 0), (0, v.line_len(0)));

        // With nothing folded the behaviour is unchanged.
        v.visible = Vec::new();
        assert_eq!(v.word_forward(0, v.line_len(0), last), (1, 0));
        assert_eq!(v.word_back(4, 0), (3, v.line_len(3)));
    }

    /// At the first/last visible line there is nowhere to go, and the caret
    /// must stay put rather than step into a hidden line.
    #[test]
    fn word_motions_stop_at_the_visible_edges() {
        let v = viewer_with_fold(4, &[1, 2, 3]);
        // Only line 0 is visible: forward has nowhere to land.
        assert_eq!(v.word_forward(0, v.line_len(0), 3), (0, v.line_len(0)));
        // And back from column 0 of the first line stays.
        assert_eq!(v.word_back(0, 0), (0, 0));
    }
}

/// The path a notebook's script is known by to its language server: the
/// notebook's own with `.py` after it (`analysis.ipynb.py`), beside it so
/// that its imports resolve as the notebook's do. Never written to disk:
/// the server is sent its text.
pub fn notebook_script_path(notebook: &std::path::Path) -> PathBuf {
    let mut name = notebook.as_os_str().to_owned();
    name.push(".py");
    PathBuf::from(name)
}

/// The notebook a path a language server answered with is the script of
/// (`analysis.ipynb.py` → `analysis.ipynb`); any other path as it is.
pub fn from_server_path(path: PathBuf) -> PathBuf {
    let script = path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.ends_with(".ipynb.py"));
    match script {
        true => path.with_extension(""),
        false => path,
    }
}
