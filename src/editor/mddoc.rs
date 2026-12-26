//! A markdown file read as a document, as GitHub shows a README.
//!
//! iced's reader drops HTML, and READMEs are full of it: the title of one
//! set in a `<div align="center">` was not there at all, nor its logo, nor
//! the bold line under it. Here the HTML a README uses — headings,
//! paragraphs, bold and italic words, code, links, pictures, line breaks,
//! rules, lists, a `<details>`' summary — is read as the markdown it stands
//! for, and what a centred block holds is kept centred. Each code block's
//! lines are highlighted once, as the code view highlights them.
//!
//! Mathematics is read as GitHub reads it: `$…$` in a line, `$$…$$` and a
//! fenced block named `math` on their own. So is what GitHub leaves as it is
//! written: LaTeX's environments with no dollars round them, as notebooks
//! have them, and its brackets in a file that uses them
//! (`richmd::brackets_read`). iced's reader knows none of it, so each formula
//! is handed to it as the word that stands for it (`crate::formula`). One of
//! lines of its own is read whole before markdown reads them
//! ([`lines_of_a_formula`]): a `- b` in it was a list's item.
//!
//! What GitHub reads past markdown's own is read too: a `<details>` folds
//! under its summary, and a section under its heading ([`Fold`]); a footnote
//! is a number set high that leads to its text at the page's end; an HTML
//! table is a table; a quote that begins `[!NOTE]` is a note; an emoji
//! written by its name is the emoji; and a block fenced as `mermaid` is
//! drawn (`App::draw_mermaid`).
//!
//! Each of its blocks is known by the line it is written at ([`Spot`]), and
//! each heading by the name a link in the page gives it: a page is opened at
//! a line, and left for its source where it was read. So is the page of a
//! LaTeX or a Typst file ([`laid`]), which is written as markdown first.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use iced::widget::markdown::{self, Bullet, Item, set_apart};
use iced::widget::{image, svg};
use pulldown_cmark::{Alignment, CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

use clew_core::passages::page::Place;

use crate::editor::media::Film;
use crate::formula::{self, Formula};
use crate::highlight::HlLine;
use crate::richmd;

/// A markdown document, ready to draw.
#[derive(Debug)]
pub struct Doc {
    /// The text it is of, by its hash: made again of the same, it is the
    /// same page.
    pub text: u64,
    /// Its runs of items, in order, each centred or not.
    pub blocks: Vec<Block>,
    /// Each code block's lines, highlighted, by the block's code.
    pub code: HashMap<String, Vec<HlLine>>,
    /// The width an `<img width=…>` asked for, by the picture's address.
    pub widths: HashMap<String, f32>,
    /// What a `<picture>` shows in the place of its `<img>` on a light page
    /// and on a dark one, by the `<img>`'s address.
    schemes: HashMap<String, Schemes>,
    /// The folder the file is in, from the project's top: empty at the
    /// top, else ending in `/`. Its relative links and pictures are read
    /// from there, as GitHub reads them.
    pub dir: String,
    /// Its pictures on the web, by address, each once: downloaded to be
    /// drawn (`app::webpics`).
    pub web: Vec<String>,
    /// Its formulas, each once, in the order they are met, to be typeset
    /// (`app::formulas`).
    pub math: Vec<Formula>,
    /// Every one of them has been typeset, or found not to be TeX: noted
    /// by what typesets them, so a document is looked through once.
    pub math_done: Cell<bool>,
    /// Where its items are written: those that begin a block, in the page's
    /// order.
    pub spots: Vec<Spot>,
    /// Its headings, in order: what its outline lists.
    pub headings: Vec<Heading>,
    /// What of it folds, in the order of what heads each: a `<details>`
    /// under its summary, a section under its heading.
    pub folds: Vec<Fold>,
    /// Its diagrams, each once: what Mermaid draws, by the key its drawing
    /// is kept under, with its text (`App::draw_mermaid`).
    pub diagrams: Vec<(u64, String)>,
    /// The item each of its headings and anchors is, by the name a link
    /// gives it: `#getting-started`.
    names: HashMap<String, usize>,
    /// Its pictures in the project, each read once it is drawn, and again
    /// once its file has changed.
    drawings: RefCell<HashMap<PathBuf, (Stamp, Option<Drawing>)>>,
    /// How many pixels more are drawn for those that are PDFs.
    room: Cell<usize>,
}

/// How many pixels are drawn for a document's pictures that are PDFs: some
/// forty figures. One after them is named by its words.
const MOST_DRAWN: usize = 48_000_000;

/// A heading of a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    /// How many `#` it has: 1 for a title.
    pub level: usize,
    /// Its words, in one line, for a list that draws letters and nothing
    /// else: a formula in them as one writes it without TeX (`L²`).
    pub words: String,
    /// Which of the document's items it is.
    pub item: usize,
}

/// A part of a document that folds under what heads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fold {
    /// The item that heads it, and stays: a summary, a heading.
    pub head: usize,
    /// The item after the last it hides.
    pub end: usize,
    /// Whether it is a `<details>`, and not a heading's section.
    pub details: bool,
    /// Whether the file has it open: a section, and a `<details open>`.
    pub open: bool,
    /// What it is known by, the file read again: its heading's name, or its
    /// summary's words.
    pub key: u64,
}

impl Fold {
    /// Whether it is open: `flipped` are those the reader turned from how
    /// the file has them.
    pub fn is_open(&self, flipped: &HashSet<u64>) -> bool {
        self.open != flipped.contains(&self.key)
    }

    /// Whether `item` is of what it hides, folded.
    pub fn hides(&self, item: usize) -> bool {
        self.head < item && item < self.end
    }
}

/// Marks left in the markdown a file is rewritten as, each a paragraph of
/// its own that is read and not shown ([`Kept`]), in a private character no
/// file is written with: where a `<details>` begins — closed, or open — and
/// where it ends; where its `<summary>` does; and where an HTML table
/// stands, with which of the tables it is after it.
const DETAILS: char = '\u{10F120}';
const DETAILS_OPEN: char = '\u{10F121}';
const DETAILS_END: char = '\u{10F122}';
const SUMMARY: char = '\u{10F123}';
const SUMMARY_END: char = '\u{10F124}';
const TABLE: char = '\u{10F125}';

/// Where one of a document's items is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spot {
    /// Which of all its items it is, from 0.
    pub item: usize,
    pub place: Place,
}

/// What is in view of a document, by its items.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Seen {
    /// The item at the top, and how far down it the view begins: less than
    /// nothing where the item begins below that.
    pub top: usize,
    pub into: f32,
    /// The one a third of the way down the view, where it is read.
    pub third: usize,
    /// The one it is read at as it is scrolled to its ends
    /// (`viewer::read_at`), and where those are.
    pub read: usize,
    pub begins: f32,
    pub ends: f32,
    /// The last one that begins in the view.
    pub foot: usize,
}

/// When a file was last written, and how long it is: another of either and
/// it is another picture.
type Stamp = (Option<SystemTime>, u64);

/// A picture in the project, as its file is now.
#[derive(Debug, Clone)]
pub enum Drawing {
    Svg(svg::Handle),
    Raster {
        handle: image::Handle,
        /// What it is played from, where it is a GIF.
        film: Option<Film>,
        /// Its size in pixels, from its file's head.
        width: f32,
        height: f32,
    },
}

impl Drawing {
    /// The picture in the file at `path`: `None` where there is none read
    /// here. `room`: how many pixels more the document may have drawn for it.
    fn read(path: &Path, stamp: Stamp, room: &Cell<usize>) -> Option<Drawing> {
        let is = |kind: &str| {
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(kind))
        };
        if is("svg") {
            return Some(Drawing::Svg(svg::Handle::from_memory(
                std::fs::read(path).ok()?,
            )));
        }
        if is("pdf") {
            return Drawing::of_pdf(std::fs::read(path).ok()?, room);
        }
        let size = imagesize::size(path).ok()?;
        if size.width == 0 || size.height == 0 {
            return None;
        }
        // The renderer reads it in the background, and keeps it by its id:
        // that of a path is the path's, and a file drawn over was shown as
        // it had been. This one's is the file's as it is now, the same
        // however often the document is read again.
        let handle = image::Handle::Path(
            image::Handle::from_path(format!("{}\0{stamp:?}", path.display())).id(),
            path.to_path_buf(),
        );
        Some(Drawing::Raster {
            film: Film::of(&handle),
            handle,
            width: size.width as f32,
            height: size.height as f32,
        })
    }

    /// The first page of a PDF, what a paper's figures are mostly in: as
    /// large as it is in print, and drawn fine enough for the sharpest
    /// screens. `None` where the system has nothing that draws one, and
    /// for one `room` is not enough for.
    fn of_pdf(bytes: Vec<u8>, room: &Cell<usize>) -> Option<Drawing> {
        use crate::editor::pdf;
        /// A screen's pixels to a point.
        const POINT: f32 = 96.0 / 72.0;
        const WIDEST: f32 = 1200.0;
        let bytes = std::sync::Arc::new(bytes);
        let page = *pdf::pages(&bytes)?.first()?;
        if page.width < 1.0 || page.height < 1.0 {
            return None;
        }
        let width = (page.width * POINT).min(WIDEST);
        let takes = 4.0 * width * width * page.height / page.width;
        let left = room.get().checked_sub(takes as usize)?;
        let (w, h, pixels) = pdf::draw(&bytes, 0, (2.0 * width) as u32)?;
        room.set(left);
        Some(Drawing::Raster {
            film: None,
            handle: image::Handle::from_rgba(w, h, pixels),
            width,
            height: page.height * width / page.width,
        })
    }
}

/// The addresses a `<picture>`'s `<source>`s give for a light page and for a
/// dark one.
#[derive(Debug, Clone, Default)]
struct Schemes {
    light: Option<String>,
    dark: Option<String>,
}

/// The TeX of what stands between a formula's dollars: `None` where it is no
/// formula, and stays as it is written. `after` is what follows it.
///
/// In a line it is none where a dollar of it is a price's or a variable's
/// ([`formula::may_end`], [`formula::is_a_prices`]), or it holds an end of a
/// link's words; nor with a backtick between the two: a price before code
/// with a dollar in it, the code read as the formula's end. But a pair of
/// backticks just inside the dollars is how GitHub has TeX written that
/// markdown would read, and goes. And in a table (`row`) a bar is written
/// `\\|`, where in TeX that is a double one.
fn formula_tex(tex: &str, inline: bool, beside: [&str; 2], row: bool) -> Option<String> {
    let [before, after] = beside;
    let begins = !formula::is_a_prices(before, tex);
    if inline && !(begins && formula::may_end(tex, after) && !parts_a_link(tex, after)) {
        return None;
    }
    let quoted = tex.strip_prefix('`').and_then(|t| t.strip_suffix('`'));
    let tex = quoted.filter(|_| inline).unwrap_or(tex);
    let formula = !tex.contains('`') && !tex.trim().is_empty();
    formula.then(|| match row {
        true => tex.replace("\\|", "|"),
        false => tex.to_string(),
    })
}

/// How many characters of a link's words are looked through for their end.
const LINK_WORDS: usize = 300;

/// Whether `tex`, with `after` it, holds one end of a link's words and not
/// the other: `$data, see [$data](#data)`, `[for $5](a.md), or 6$`. The link
/// was lost.
fn parts_a_link(tex: &str, after: &str) -> bool {
    let mut open = 0;
    for (at, c) in tex.char_indices() {
        match c {
            '[' => open += 1,
            ']' if open > 0 => open -= 1,
            ']' if tex[at + 1..].starts_with('(') => return true,
            _ => {}
        }
    }
    if open == 0 {
        return false;
    }
    // Of those left open the last is the first to end.
    let mut open = 1;
    for (at, c) in after.char_indices().take(LINK_WORDS) {
        match c {
            '[' => open += 1,
            ']' => open -= 1,
            _ => {}
        }
        if open == 0 {
            return after[at + 1..].starts_with(['(', '[']);
        }
    }
    false
}

/// The TeX of the formula that begins at `at` in `source` and has lines of
/// its own, and where it ends. Markdown takes one apart where a line of it
/// begins as something of markdown's does, with a minus, a `>` or a `=`; and
/// knows none where there are no dollars (`\begin{align}`).
///
/// `searched`: how far nothing was found to end one, so that it is not looked
/// for again from each line on the way there.
fn lines_of_a_formula(source: &str, at: usize, searched: &mut usize) -> Option<(String, usize)> {
    let text = &source[at..];
    let dollars = text.starts_with("$$");
    if at < *searched || !(dollars || formula::begins_environment(text)) {
        return None;
    }
    let before = &source[source[..at].rfind('\n').map_or(0, |n| n + 1)..at];
    if !formula::may_begin(before) {
        return None;
    }
    // A blank line ends it, as it ends all of markdown's.
    let words = |line: &&str| {
        !line
            .trim_matches(|c: char| c.is_whitespace() || c == '>')
            .is_empty()
    };
    let lines = text.split_inclusive('\n').take_while(words);
    let text = &text[..lines.map(str::len).sum()];
    let found = match dollars {
        true => text[2..]
            .find("$$")
            .map(|long| (&text[2..2 + long], long + 4)),
        false => formula::environment(text).map(|long| (&text[..long], long)),
    };
    let Some((tex, long)) = found.filter(|(tex, _)| !tex.trim().is_empty()) else {
        *searched = at + text.len();
        return None;
    };
    let (tex, marks) = formula::with_stops(&richmd::unquoted(tex, before), &text[long..]);
    formula::ends_line(&text[long..]).then_some((tex, at + long + marks))
}

/// Whether a fence's info names mathematics: its first word, as GitHub
/// reads a block fenced as `math`.
fn fence_is_math(info: &str) -> bool {
    info.split(|c: char| c == ',' || c == '{' || c.is_whitespace())
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case("math"))
}

impl Doc {
    /// The picture in the file at `path`, as the file is now: `None` for one
    /// that is not there, or is no picture read here.
    pub fn drawing(&self, path: &Path) -> Option<Drawing> {
        let file = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
        let stamp = (file.modified().ok(), file.len());
        let mut drawings = self.drawings.borrow_mut();
        match drawings.get(path) {
            Some((read, drawing)) if *read == stamp => drawing.clone(),
            _ => {
                let drawing = Drawing::read(path, stamp, &self.room);
                drawings.insert(path.to_path_buf(), (stamp, drawing.clone()));
                drawing
            }
        }
    }

    /// Read the pictures it has from `root`, its project's folder: before it
    /// is drawn, and off the window's thread.
    pub fn read_pictures(&self, root: &Path) {
        for block in &self.blocks {
            every_picture(&block.items, &mut |url| {
                for url in [true, false].map(|light| self.shown(url, light)) {
                    if let Some(rel) = picture_in_project(&self.dir, url) {
                        self.drawing(&root.join(rel));
                    }
                }
            });
        }
    }

    /// How many items it has.
    pub fn items(&self) -> usize {
        self.blocks.iter().map(|block| block.items.len()).sum()
    }

    /// The line of its own file item `item` is written at, or the last
    /// before it that is: a file taken in is where it is taken in.
    pub fn line_of(&self, item: usize) -> usize {
        let before = self.spots.partition_point(|s| s.item <= item);
        let own = self.spots[..before]
            .iter()
            .rev()
            .find(|s| s.place.file.is_none());
        own.map_or(1, |s| s.place.line)
    }

    /// The item that `line` of `file` is in — none: of the page's own file —
    /// or the one before it, where nothing of the line is shown. `None` for a
    /// file the page has nothing of.
    pub fn item_at(&self, file: Option<&str>, line: usize) -> Option<usize> {
        let of_it = || {
            self.spots
                .iter()
                .filter(|s| s.place.file.as_deref() == file)
        };
        let nearest = of_it().map(|s| s.place.line).filter(|at| *at <= line).max();
        let nearest = nearest.or_else(|| of_it().map(|s| s.place.line).min())?;
        of_it().find(|s| s.place.line == nearest).map(|s| s.item)
    }

    /// Where item `item` is written, or the last before it that says.
    pub fn place_of(&self, item: usize) -> Option<&Place> {
        let before = self.spots.partition_point(|s| s.item <= item);
        Some(&self.spots.get(before.checked_sub(1)?)?.place)
    }

    /// The fold its item `item` heads.
    pub fn fold_at(&self, item: usize) -> Option<&Fold> {
        let at = self.folds.binary_search_by_key(&item, |f| f.head).ok()?;
        Some(&self.folds[at])
    }

    /// Which of its items are folded away, `flipped` being the folds the
    /// reader turned from how the file has them.
    pub fn hidden(&self, flipped: &HashSet<u64>) -> Vec<bool> {
        let mut hidden = vec![false; self.items()];
        for fold in self.folds.iter().filter(|f| !f.is_open(flipped)) {
            let end = fold.end.min(hidden.len());
            hidden[(fold.head + 1).min(end)..end].fill(true);
        }
        hidden
    }

    /// The folds to turn for `item` to be shown: those closed over it.
    pub fn closed_over(&self, item: usize, flipped: &HashSet<u64>) -> Vec<u64> {
        let closed = |f: &&Fold| f.hides(item) && !f.is_open(flipped);
        self.folds.iter().filter(closed).map(|f| f.key).collect()
    }

    /// `item`, or what stands for it while it is folded away: what heads
    /// the outermost closed fold over it.
    pub fn shown_for(&self, item: usize, flipped: &HashSet<u64>) -> usize {
        let closed = |f: &&Fold| f.hides(item) && !f.is_open(flipped);
        let head = self.folds.iter().filter(closed).map(|f| f.head).min();
        match head {
            Some(head) if head < item => self.shown_for(head, flipped),
            _ => item,
        }
    }

    /// The item a link in the page calls `name`: `getting-started`.
    pub fn named(&self, name: &str) -> Option<usize> {
        let found = self
            .names
            .get(name)
            .or_else(|| self.names.get(&name.to_lowercase()));
        found.copied()
    }

    /// The address of the picture to show for the `<img>` at `url`, on a
    /// light page or a dark one.
    pub fn shown<'a>(&'a self, url: &'a str, light: bool) -> &'a str {
        shown(&self.schemes, url, light)
    }
}

fn shown<'a>(schemes: &'a HashMap<String, Schemes>, url: &'a str, light: bool) -> &'a str {
    schemes
        .get(url)
        .and_then(|of| if light { &of.light } else { &of.dark }.as_deref())
        .unwrap_or(url)
}

/// A run of a document's items, centred or not.
#[derive(Debug)]
pub struct Block {
    pub centered: bool,
    pub items: Vec<Item>,
}

/// A document is made off the window's thread, and given to it whole.
const _: fn() = || {
    fn is_sent<T: Send>() {}
    is_sent::<Doc>();
};

/// Read `source`, the markdown file at `rel` in its project.
pub fn parse(source: &str, rel: &str) -> Doc {
    let ends: Vec<usize> = source.match_indices('\n').map(|(at, _)| at).collect();
    read(source, rel, &|at| {
        vec![Place {
            file: None,
            line: ends.partition_point(|end| *end < at) + 1,
        }]
    })
}

/// Read `text`, the page of the file at `rel` written as markdown, in which
/// what is written at each of `places` begins at its byte.
pub fn laid(text: &str, rel: &str, places: &[(usize, Place)]) -> Doc {
    read(text, rel, &|at| {
        let from = places.partition_point(|(begins, _)| *begins < at);
        let here = places[from..]
            .iter()
            .take_while(|(begins, _)| *begins == at);
        here.map(|(_, place)| place.clone()).collect()
    })
}

/// The names of a document's headings and anchors, each the item it is.
#[derive(Default)]
struct Named {
    names: HashMap<String, usize>,
    /// How many headings there were of each name.
    many: HashMap<String, usize>,
}

impl Named {
    /// A heading of these words, named as GitHub names it: its letters and
    /// numbers in lower case, with a hyphen for a space — and for the second
    /// of two alike, a number after it.
    fn heading(&mut self, words: &str, item: usize) -> String {
        let kept = |c: &char| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_');
        let name: String = words.trim().to_lowercase().chars().filter(kept).collect();
        let name = name.replace(' ', "-");
        let many = self.many.entry(name.clone()).or_insert(0);
        let called = match *many {
            0 => name,
            n => format!("{name}-{n}"),
        };
        *many += 1;
        self.names.entry(called.clone()).or_insert(item);
        called
    }
}

/// The words of `text`, with the word that stands for each formula in them.
fn read_words(text: &markdown::Text) -> String {
    let spans = text.spans(crate::theme::document_markdown_settings_at(16.0).style);
    spans.iter().map(|span| span.text.as_ref()).collect()
}

/// `words`, of a heading, in one line and in letters alone: each formula in
/// them as a LaTeX section's title has it in its outline (`$\ell^2$` is
/// `ℓ²`) — or as it is written, where that says nothing.
fn in_letters(words: &str) -> String {
    let said = |piece: &str| match Formula::of_word(piece) {
        Some(formula) => {
            let said = clew_core::latex::plain_text(&format!("${}$", formula.tex));
            match said.is_empty() {
                true => formula.written(),
                false => said,
            }
        }
        None => piece.to_string(),
    };
    let said: String = formula::parted(words).into_iter().map(said).collect();
    said.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The link definitions a piece of a document may use: each run and block of
/// it is read on its own, and a `[docs]: …` at the end is used all through
/// it.
struct Definitions(HashMap<String, String>);

impl Definitions {
    /// A label as it is looked up: its case and its spaces are nothing.
    fn label(written: &str) -> String {
        let words: Vec<&str> = written.split_whitespace().collect();
        words.join(" ").to_lowercase()
    }

    /// `piece`, with the definitions of the labels in it before it: of two of
    /// one label the file's first counts, wherever another is written.
    fn with<'a>(&self, piece: &'a str) -> std::borrow::Cow<'a, str> {
        // (What a file says of itself is read at its start alone.)
        let of_itself = piece.starts_with("---") || piece.starts_with("+++");
        if self.0.is_empty() || !piece.contains('[') || of_itself {
            return piece.into();
        }
        let mut used = Vec::new();
        for (end, _) in piece.match_indices(']') {
            let Some(begin) = piece[..end].rfind('[') else {
                continue;
            };
            let label = Definitions::label(&piece[begin + 1..end]);
            if self.0.contains_key(&label) && !used.contains(&label) {
                used.push(label);
            }
        }
        if used.is_empty() {
            return piece.into();
        }
        let mut out = String::new();
        for label in used {
            out.push_str(&format!("[{label}]: <{}>\n", self.0[&label]));
        }
        out.push('\n');
        out.push_str(piece);
        out.into()
    }
}

/// Read `source`, of the file at `rel`; `places` says where what begins at a
/// byte of it is written, where something does: where the file is taken in
/// that it is the first of, and where it is in that.
fn read(source: &str, rel: &str, places: &dyn Fn(usize) -> Vec<Place>) -> Doc {
    let dir = rel
        .rfind('/')
        .map_or(String::new(), |i| rel[..=i].to_string());
    let hash = {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hasher = DefaultHasher::new();
        source.hash(&mut hasher);
        hasher.finish()
    };
    let mut runs = Runs::default();
    let mut in_brackets = formula::all_in(source);
    let (read, moved) = richmd::brackets_read(source, &mut in_brackets);
    let source = &*read;
    runs.note(in_brackets);
    // As the Import Graph reads the file for its links; and its footnotes.
    let options = clew_core::markdown::options() | Options::ENABLE_FOOTNOTES;
    let parser = Parser::new_ext(source, options);
    let definitions = Definitions(
        parser
            .reference_definitions()
            .iter()
            .filter(|(_, def)| !def.dest.contains(['<', '>', '\n']))
            .map(|(label, def)| (Definitions::label(label), def.dest.to_string()))
            .collect(),
    );
    let mut at = 0;
    let mut depth = 0usize;
    // The fenced block of mathematics being read: where it stands in the
    // file, and its TeX so far.
    let mut fenced: Option<(std::ops::Range<usize>, String)> = None;
    // Whether the words being read are a table's, or code.
    let mut in_table = false;
    let mut in_code = false;
    let mut searched = 0;
    for (event, range) in parser.into_offset_iter() {
        match &event {
            Event::Start(Tag::Table(_)) => in_table = true,
            Event::End(TagEnd::Table) => in_table = false,
            Event::Start(Tag::CodeBlock(_)) => in_code = true,
            Event::End(TagEnd::CodeBlock) => in_code = false,
            _ => {}
        }
        // A block of the page begins, at the start of its line: one of code
        // is told by how far in it is.
        if depth == 0 && range.start >= at && matches!(event, Event::Start(_) | Event::Rule) {
            let begins = source[..range.start]
                .trim_end_matches([' ', '\t'])
                .len()
                .max(at);
            runs.push(&source[at..begins]);
            at = begins;
            runs.block(places(moved.was(range.start)));
        }
        if matches!(event, Event::Text(_))
            && range.start >= at
            && !in_table
            && !in_code
            && let Some((tex, end)) = lines_of_a_formula(source, range.start, &mut searched)
        {
            runs.push(&source[at..range.start]);
            runs.math(&tex, false);
            at = end;
            continue;
        }
        match event {
            // A formula, in a line or on its own: in its place, the word
            // that stands for it.
            Event::InlineMath(ref tex) | Event::DisplayMath(ref tex) if range.start >= at => {
                let inline = matches!(event, Event::InlineMath(_));
                let beside = [&source[..range.start], &source[range.end..]];
                let Some(tex) = formula_tex(tex, inline, beside, in_table) else {
                    continue;
                };
                runs.push(&source[at..range.start]);
                at = range.end;
                // A table's row has no line to give one that asks for its
                // own.
                if inline || in_table {
                    runs.math(&tex, true);
                } else {
                    let (tex, long) = formula::with_stops(&tex, &source[at..]);
                    runs.math(&tex, false);
                    at += long;
                }
            }
            // A fenced block named `math` is a formula on its own.
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info)))
                if range.start >= at && fence_is_math(&info) =>
            {
                fenced = Some((range, String::new()));
                depth += 1;
            }
            Event::Text(text) if fenced.is_some() => {
                if let Some((_, tex)) = fenced.as_mut() {
                    tex.push_str(&text);
                }
            }
            Event::End(TagEnd::CodeBlock) if fenced.is_some() => {
                if let Some((block, tex)) = fenced.take() {
                    runs.push(&source[at..block.start]);
                    runs.math(&tex, false);
                    // The line the block ended is ended still.
                    if source[..block.end].ends_with('\n') {
                        runs.push("\n");
                    }
                    at = block.end;
                }
                depth = depth.saturating_sub(1);
            }
            // An emoji written by its name (`:tada:`), as GitHub reads one.
            Event::Text(_) if !in_code && range.start >= at => {
                if let std::borrow::Cow::Owned(with) = super::emoji::named(&source[range.clone()]) {
                    runs.push(&source[at..range.start]);
                    runs.push(&with);
                    at = range.end;
                }
            }
            // A footnote is referred to: its number, set high, which leads
            // to what it says.
            Event::FootnoteReference(ref label) if range.start >= at => {
                runs.push(&source[at..range.start]);
                runs.refer(label);
                at = range.end;
            }
            // What a footnote says is read apart, past its label, and stands
            // after all else (`Runs::end_notes`).
            Event::Start(Tag::FootnoteDefinition(ref label)) if depth == 0 && range.start >= at => {
                let labelled = source[range.clone()].find("]:");
                at = labelled.map_or(at, |n| (range.start + n + 2).max(at));
                runs.footnote(label);
                depth += 1;
            }
            Event::End(TagEnd::FootnoteDefinition) if depth == 1 && runs.noting.is_some() => {
                if at < range.end {
                    runs.push(&source[at..range.end]);
                    at = range.end;
                }
                runs.footnote_ends();
                depth = 0;
            }
            // A block of HTML at the top of the file: read as markdown, and
            // where it opens a centred block, what follows centred until
            // that block is closed.
            Event::Start(Tag::HtmlBlock) => {
                if depth == 0 && range.start >= at {
                    runs.push(&source[at..range.start]);
                    let headed = |by: usize| places(moved.was(range.start + by));
                    runs.html(&source[range.clone()], Html::Block(&headed));
                    at = range.end;
                }
                depth += 1;
            }
            // A tag in a line of text: the markdown it stands for, in the
            // line. A `<br>` the line ends at already breaks it.
            Event::InlineHtml(_) if range.start >= at => {
                runs.push(&source[at..range.start]);
                let line_ends = source[range.end..].starts_with(['\n', '\r']);
                runs.html(&source[range.clone()], Html::Inline { line_ends });
                at = range.end;
            }
            Event::Start(_) => depth += 1,
            Event::End(_) => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    runs.push(&source[at..]);
    runs.end_notes();
    let mut named = Named::default();
    let mut headings = Vec::new();
    let mut spots = Vec::new();
    // Every heading at the page's top: its item, its level and its name.
    let mut levels: Vec<(usize, usize, String)> = Vec::new();
    let mut kept = Kept {
        marked: runs.marks,
        definitions: &definitions,
        tables: &runs.tables,
        open: Vec::new(),
        folds: Vec::new(),
    };
    // The item each of the blocks begins with.
    let mut first = Vec::with_capacity(runs.begun.len());
    let mut blocks: Vec<Block> = Vec::new();
    let mut many = 0;
    for (run, (centered, text)) in runs.runs.iter().enumerate() {
        let begun = &runs.begun[first.len()..];
        let begun = &begun[..begun.partition_point(|b| b.run == run)];
        let mut items: Vec<Item> = Vec::new();
        let mut read = |text: &str, items: &mut Vec<Item>| {
            let text = definitions.with(text);
            kept.take(markdown::parse(&text), items, many);
        };
        read(
            &text[..begun.first().map_or(text.len(), |b| b.at)],
            &mut items,
        );
        for (i, block) in begun.iter().enumerate() {
            let item = many + items.len();
            first.push(item);
            let ends = begun.get(i + 1).map_or(text.len(), |next| next.at);
            read(&text[block.at..ends], &mut items);
            if many + items.len() > item {
                let places = block.places.iter().cloned();
                spots.extend(places.map(|place| Spot { item, place }));
            }
        }
        for (i, item) in items.iter().enumerate() {
            if let Item::Heading(level, words) = item {
                let (item, words) = (many + i, read_words(words));
                let name = named.heading(&formula::as_written(&words), item);
                levels.push((item, *level as usize, name));
                // (A logo alone is a heading of no words.)
                let words = in_letters(&words);
                if !words.is_empty() {
                    headings.push(Heading {
                        level: *level as usize,
                        words,
                        item,
                    });
                }
            }
        }
        many += items.len();
        if !items.is_empty() {
            let centered = *centered;
            blocks.push(Block { centered, items });
        }
    }
    let mut names = named.names;
    for (name, block) in &runs.anchors {
        if let Some(item) = first.get(*block) {
            names.entry(name.clone()).or_insert(*item);
        }
    }
    let mut code = HashMap::new();
    let mut web = Vec::new();
    let mut diagrams = Vec::new();
    for block in &blocks {
        highlight_code(&block.items, &mut code);
        web_pictures(&block.items, &runs.schemes, &mut web);
        mermaid_in(&block.items, &mut diagrams);
    }
    let folds = {
        let flat: Vec<&Item> = blocks.iter().flat_map(|block| &block.items).collect();
        folds_of(kept.ended(many), &levels, &flat)
    };
    Doc {
        text: hash,
        folds,
        diagrams,
        blocks,
        code,
        widths: runs.widths,
        schemes: runs.schemes,
        dir,
        web,
        math_done: Cell::new(runs.formulas.is_empty()),
        math: runs.formulas,
        drawings: RefCell::default(),
        spots,
        headings,
        names,
        room: Cell::new(MOST_DRAWN),
    }
}

/// The pictures on the web among `items`, each once: what a light page shows,
/// and a dark one.
fn web_pictures(items: &[Item], schemes: &HashMap<String, Schemes>, web: &mut Vec<String>) {
    every_picture(items, &mut |url| {
        for url in [true, false].map(|light| shown(schemes, url, light)) {
            let lower = url.to_ascii_lowercase();
            if (lower.starts_with("https://") || lower.starts_with("http://"))
                && !web.iter().any(|u| u == url)
            {
                web.push(url.to_string());
            }
        }
    });
}

/// The address of each picture among `items`, nested ones too, given to
/// `take`.
fn every_picture(items: &[Item], take: &mut impl FnMut(&str)) {
    for item in items {
        match item {
            Item::Image { url, .. } => take(url),
            Item::List { bullets, .. } => {
                for bullet in bullets {
                    let (Bullet::Point { items } | Bullet::Task { items, .. }) = bullet;
                    every_picture(items, take);
                }
            }
            Item::Quote(items) | Item::Alert { items, .. } => every_picture(items, take),
            Item::Table { columns, rows } => {
                for column in columns {
                    every_picture(&column.header, take);
                }
                for cell in rows.iter().flat_map(|row| &row.cells) {
                    every_picture(cell, take);
                }
            }
            _ => {}
        }
    }
}

/// Whether a fence's info names Mermaid: its first word.
pub fn fence_is_mermaid(info: &str) -> bool {
    info.split(|c: char| c == ',' || c == '{' || c.is_whitespace())
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case("mermaid"))
}

/// The diagrams among `items`, nested ones too: each block fenced as
/// `mermaid`, once, by the key its drawing is kept under.
fn mermaid_in(items: &[Item], diagrams: &mut Vec<(u64, String)>) {
    for item in items {
        match item {
            Item::CodeBlock {
                language: Some(info),
                code,
                ..
            } if fence_is_mermaid(info) => {
                let key = crate::ai::richmd::mermaid_key(code);
                if !diagrams.iter().any(|(known, _)| *known == key) {
                    diagrams.push((key, code.clone()));
                }
            }
            Item::List { bullets, .. } => {
                for bullet in bullets {
                    let (Bullet::Point { items } | Bullet::Task { items, .. }) = bullet;
                    mermaid_in(items, diagrams);
                }
            }
            Item::Quote(items) | Item::Alert { items, .. } => mermaid_in(items, diagrams),
            _ => {}
        }
    }
}

/// The mark `item` is, where it is one ([`DETAILS`]): a paragraph of the
/// mark alone, and after a table's, which of the tables it is.
fn mark_of(item: &Item) -> Option<(char, usize)> {
    let Item::Paragraph(words) = item else {
        return None;
    };
    let words = read_words(words);
    let mut chars = words.trim().chars();
    let mark = chars.next().filter(|c| (DETAILS..=TABLE).contains(c))?;
    let rest = chars.as_str();
    match mark {
        TABLE => Some((mark, rest.parse().ok()?)),
        _ => rest.is_empty().then_some((mark, 0)),
    }
}

/// What stands for the summary of a `<details>` that has none, as a browser
/// says it.
fn summary_of_none() -> Item {
    let said = crate::tr!("Details");
    let mut parsed = markdown::parse(said);
    parsed.next().expect("a word is a paragraph")
}

/// How deep in one another HTML tables are read: one deeper is left out.
const TABLES_DEEP: usize = 6;

/// The items of `text`, a table's cell: the tables marked in it built, and
/// what else is marked there (a `<details>` folds at the page's top alone)
/// shown as it stands.
fn items_within(
    text: &str,
    definitions: &Definitions,
    tables: &[TableRead],
    deep: usize,
) -> Vec<Item> {
    let mut items = Vec::new();
    for item in markdown::parse(&definitions.with(text)) {
        match mark_of(&item) {
            Some((TABLE, which)) if deep < TABLES_DEEP => {
                items.extend(table_of(tables.get(which), definitions, tables, deep + 1));
            }
            Some(_) => {}
            None => items.push(item),
        }
    }
    items
}

/// The table read as `read`, of the HTML: its first row heads it — set bold
/// where the file has it of `<th>`s, and else as any other, a table with no
/// heading having its rows alike. `None` for one of no cells.
fn table_of(
    read: Option<&TableRead>,
    definitions: &Definitions,
    tables: &[TableRead],
    deep: usize,
) -> Option<Item> {
    let read = read?;
    let mut rows = read.rows.iter().filter(|row| !row.is_empty());
    let first = rows.next()?;
    let wide = read.rows.iter().map(Vec::len).max()?;
    let cell = |text: &str| items_within(text, definitions, tables, deep);
    let heading = |cell_read: &CellRead| {
        let words = cell_read.text.trim();
        match cell_read.heads && !words.is_empty() && !words.contains('\n') {
            true => cell(&format!("**{words}**")),
            false => cell(words),
        }
    };
    let aligned = |column: usize| {
        let cells = read.rows.iter().filter_map(|row| row.get(column));
        let said = cells.map(|c| c.align).find(|a| *a != Alignment::None);
        said.unwrap_or(Alignment::None)
    };
    let columns = (0..wide).map(|column| markdown::Column {
        header: first.get(column).map_or_else(Vec::new, &heading),
        alignment: aligned(column),
    });
    let columns = columns.collect();
    let cells_of = |row: &Vec<CellRead>| markdown::Row {
        cells: (0..wide)
            .map(|column| {
                row.get(column)
                    .map_or_else(Vec::new, |c| cell(c.text.trim()))
            })
            .collect(),
    };
    let rows = rows.map(cells_of).collect();
    Some(Item::Table { columns, rows })
}

/// What the marks left in the markdown say ([`DETAILS`]), as the items they
/// stand among are read in their order.
struct Kept<'a> {
    /// Whether any mark was left: with none, nothing is looked for.
    marked: bool,
    definitions: &'a Definitions,
    tables: &'a [TableRead],
    /// The `<details>` open where the reading is, the innermost last.
    open: Vec<Opened>,
    /// Those read: with no key yet ([`folds_of`]).
    folds: Vec<Fold>,
}

/// A `<details>` being read.
struct Opened {
    /// Whether the file has it open.
    shown: bool,
    /// The item that heads it, once that is read.
    head: Option<usize>,
    /// Where its summary began, while that is being read.
    summary: Option<usize>,
}

impl Kept<'_> {
    /// Take `parsed` into `items`, `before` items having been read before
    /// those: the marks among them read and left out.
    fn take(&mut self, parsed: impl Iterator<Item = Item>, items: &mut Vec<Item>, before: usize) {
        if !self.marked {
            items.extend(parsed);
            return;
        }
        for item in parsed {
            let at = before + items.len();
            match mark_of(&item) {
                Some((mark @ (DETAILS | DETAILS_OPEN), _)) => {
                    // (One that begins another with no summary of its own
                    // has what stands for one before it.)
                    self.heads(items, before);
                    self.open.push(Opened {
                        shown: mark == DETAILS_OPEN,
                        head: None,
                        summary: None,
                    });
                }
                Some((SUMMARY, _)) => {
                    if let Some(top) = self.open.last_mut()
                        && top.head.is_none()
                    {
                        top.summary = Some(at);
                    }
                }
                Some((SUMMARY_END, _)) => self.summary_ends(items, before),
                Some((DETAILS_END, _)) => self.ends(items, before),
                Some((TABLE, which)) => {
                    let table = table_of(self.tables.get(which), self.definitions, self.tables, 1);
                    if let Some(table) = table {
                        self.heads(items, before);
                        items.push(table);
                    }
                }
                Some(_) => {}
                None => {
                    self.heads(items, before);
                    items.push(item);
                }
            }
        }
    }

    /// The summary being read ends: what it began with heads its details,
    /// or — an empty one — what stands for none.
    fn summary_ends(&mut self, items: &mut Vec<Item>, before: usize) {
        let Some(top) = self.open.last_mut() else {
            return;
        };
        if let Some(began) = top.summary.take() {
            if before + items.len() == began {
                items.push(summary_of_none());
            }
            top.head = Some(began);
        }
    }

    /// An item is read next: the innermost details, having no summary, gets
    /// what stands for one before it.
    fn heads(&mut self, items: &mut Vec<Item>, before: usize) {
        if let Some(top) = self.open.last_mut()
            && top.head.is_none()
            && top.summary.is_none()
        {
            top.head = Some(before + items.len());
            items.push(summary_of_none());
        }
    }

    /// The innermost details ends.
    fn ends(&mut self, items: &mut Vec<Item>, before: usize) {
        self.summary_ends(items, before);
        self.heads(items, before);
        let Some(top) = self.open.pop() else {
            return;
        };
        if let Some(head) = top.head {
            self.folds.push(Fold {
                head,
                end: before + items.len(),
                details: true,
                open: top.shown,
                key: 0,
            });
        }
    }

    /// The details read, the page having `many` items: one the file leaves
    /// open ends with the page.
    fn ended(mut self, many: usize) -> Vec<Fold> {
        while let Some(top) = self.open.pop() {
            let head = top.head.or(top.summary).filter(|head| *head < many);
            if let Some(head) = head {
                self.folds.push(Fold {
                    head,
                    end: many,
                    details: true,
                    open: top.shown,
                    key: 0,
                });
            }
        }
        self.folds
    }
}

/// What folds in a page: its `details`, each known by its summary's words,
/// and the section under each of its headings (`levels`: the item each is,
/// its level and its name) — up to the next heading of its level or a
/// higher one, and no further than the `<details>` it is in. `items`: the
/// page's, all of them.
fn folds_of(
    mut details: Vec<Fold>,
    levels: &[(usize, usize, String)],
    items: &[&Item],
) -> Vec<Fold> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let key = |of: (&str, &str, usize)| {
        let mut hasher = DefaultHasher::new();
        of.hash(&mut hasher);
        hasher.finish()
    };
    details.sort_by_key(|fold| fold.head);
    details.dedup_by_key(|fold| fold.head);
    let mut met: HashMap<String, usize> = HashMap::new();
    for fold in &mut details {
        let words = match items.get(fold.head) {
            Some(Item::Paragraph(words) | Item::Heading(_, words)) => read_words(words),
            _ => String::new(),
        };
        let nth = met.entry(words.clone()).or_insert(0);
        fold.key = key(("details", words.as_str(), *nth));
        *nth += 1;
    }
    let mut folds = details.clone();
    for (at, (head, level, name)) in levels.iter().enumerate() {
        if details.iter().any(|fold| fold.head == *head) {
            continue;
        }
        let within = details.iter().filter(|fold| fold.hides(*head));
        let bound = within.map(|fold| fold.end).min().unwrap_or(items.len());
        // (A heading in a `<details>` this one is not in ends nothing of
        // it: it is folded away with that.)
        let beside = |item: usize| {
            details
                .iter()
                .all(|fold| !fold.hides(item) || fold.hides(*head))
        };
        let next = levels[at + 1..]
            .iter()
            .find(|(item, other, _)| other <= level && beside(*item));
        let end = next.map_or(bound, |(item, _, _)| (*item).min(bound));
        if end > head + 1 {
            folds.push(Fold {
                head: *head,
                end,
                details: false,
                open: true,
                key: key(("section", name.as_str(), 0)),
            });
        }
    }
    folds.sort_by_key(|fold| fold.head);
    folds
}

/// The code blocks among `items`, nested ones too, highlighted into `code`.
fn highlight_code(items: &[Item], code: &mut HashMap<String, Vec<HlLine>>) {
    for item in items {
        match item {
            Item::CodeBlock {
                language,
                code: text,
                ..
            } => {
                code.entry(text.clone()).or_insert_with(|| {
                    // The fence's first word names the language: "rust,ignore",
                    // "js {1,3}".
                    let lang = language.as_deref().and_then(|info| {
                        let word = info
                            .split(|c: char| c == ',' || c == '{' || c.is_whitespace())
                            .next()?;
                        crate::highlight::lang_for_fence(word)
                    });
                    crate::highlight::highlight_lines(text.strip_suffix('\n').unwrap_or(text), lang)
                });
            }
            Item::List { bullets, .. } => {
                for bullet in bullets {
                    let (Bullet::Point { items } | Bullet::Task { items, .. }) = bullet;
                    highlight_code(items, code);
                }
            }
            Item::Quote(items) | Item::Alert { items, .. } => highlight_code(items, code),
            Item::Table { columns, rows } => {
                for column in columns {
                    highlight_code(&column.header, code);
                }
                for cell in rows.iter().flat_map(|row| &row.cells) {
                    highlight_code(cell, code);
                }
            }
            _ => {}
        }
    }
}

/// The file rewritten as markdown alone, in runs, each centred or not.
#[derive(Default)]
struct Runs {
    runs: Vec<(bool, String)>,
    /// How deep in a centred block the HTML read so far is: 0 outside one.
    centered: usize,
    /// The links open in the HTML, each with where it goes (`None`: an
    /// anchor, `<a name=…>`, which goes nowhere).
    links: Vec<Option<String>>,
    /// What an HTML block has been read into, not yet added to a run.
    pending: String,
    widths: HashMap<String, f32>,
    schemes: HashMap<String, Schemes>,
    /// What the `<source>`s of the `<picture>` being read give: `None`
    /// outside one.
    picture: Option<Schemes>,
    /// The file's formulas, each once, and which have been met.
    formulas: Vec<Formula>,
    met: HashSet<u64>,
    /// The blocks of the file, where the runs have them.
    begun: Vec<Begun>,
    /// Where the block is written that begins with what is written next.
    begins: Option<Vec<Place>>,
    /// The anchors, `<a name=…>`, each with which of the blocks it is in, or
    /// before.
    anchors: Vec<(String, usize)>,
    /// Whether a mark was left in the markdown ([`DETAILS`]).
    marks: bool,
    /// The HTML tables being read, the innermost last; and those read, each
    /// a mark in the markdown with its number here.
    tabling: Vec<TableRead>,
    tables: Vec<TableRead>,
    /// Where the outermost of the tables being read is written.
    table_begins: Option<Vec<Place>>,
    /// The footnote being read: its label, what it says so far, and where
    /// it is written.
    noting: Option<(String, String, Vec<Place>)>,
    /// The footnotes referred to, in the order they first are; and what
    /// each of the file's says.
    referred: Vec<String>,
    notes: HashMap<String, (String, Vec<Place>)>,
}

/// An HTML table as it is read: its rows, each cell's markdown.
#[derive(Default)]
struct TableRead {
    rows: Vec<Vec<CellRead>>,
    /// Whether a row of it is being read, and a cell of that.
    in_row: bool,
    in_cell: bool,
    /// Whether what is being read is in its `<thead>`.
    in_head: bool,
}

/// A cell of an HTML table.
struct CellRead {
    text: String,
    /// Whether it heads its column: a `<th>`, or one in the `<thead>`.
    heads: bool,
    align: Alignment,
}

/// Where a block of the file begins in its run.
struct Begun {
    run: usize,
    at: usize,
    places: Vec<Place>,
}

/// How a piece of HTML stands in the file.
#[derive(Clone, Copy)]
enum Html<'a> {
    /// A block of its own, between blank lines: with where what begins at a
    /// byte of it is written.
    Block(&'a dyn Fn(usize) -> Vec<Place>),
    /// A tag in a line of text; `line_ends`: the line ends right after it.
    Inline { line_ends: bool },
}

/// The HTML elements that hold a block: what is in one opened centred is
/// centred, and the block nests through them.
const HOLDERS: [&str; 12] = [
    "div", "p", "center", "section", "details", "h1", "h2", "h3", "h4", "h5", "h6", "article",
];

impl Runs {
    /// A formula, where it stands: the word that stands for it, and the
    /// formula noted to be typeset.
    fn math(&mut self, tex: &str, inline: bool) {
        let formula = Formula::new(tex, inline);
        if formula.tex.is_empty() {
            return;
        }
        self.push(&formula.word());
        self.note(vec![formula]);
    }

    /// Note `formulas`, those not met before, to be typeset.
    fn note(&mut self, formulas: Vec<Formula>) {
        for formula in formulas {
            if self.met.insert(formula.key) {
                self.formulas.push(formula);
            }
        }
    }

    /// A block of the file begins with what is written next.
    fn block(&mut self, places: Vec<Place>) {
        self.begins = Some(places);
    }

    /// A heading of an HTML block begins here, written at `places`: a block
    /// of its own, as one written in markdown is. Two in one `<div>` were
    /// both where that begins.
    fn heading(&mut self, places: Vec<Place>) {
        // (One in a table's cell, or in a footnote, is of that.)
        if places.is_empty() || !self.tabling.is_empty() || self.noting.is_some() {
            return;
        }
        self.flush();
        // What it is in, with nothing before it, begins with it.
        let begins = self.begins.get_or_insert_default();
        begins.extend(places);
        begins.dedup();
    }

    /// The place here is called `name` by the page's links.
    fn anchor(&mut self, name: &str) {
        let block = match self.begins {
            Some(_) => self.begun.len(),
            None => self.begun.len().saturating_sub(1),
        };
        self.anchors.push((name.to_string(), block));
    }

    /// A footnote is referred to by `label`: its number, set high, which
    /// leads to what it says ([`Runs::end_notes`]).
    fn refer(&mut self, label: &str) {
        let known = self.referred.iter().position(|l| l == label);
        let number = known.map_or(self.referred.len(), |at| at) + 1;
        if known.is_none() {
            self.referred.push(label.to_string());
            // Where the way back from it leads.
            self.anchor(&format!("fnref-{number}"));
        }
        let (high, level) = set_apart::HIGH;
        self.push(&format!("{high}[{number}](#fn-{number}){level}"));
    }

    /// What the footnote `label` says is written next.
    fn footnote(&mut self, label: &str) {
        let places = self.begins.take().unwrap_or_default();
        self.noting = Some((label.to_string(), String::new(), places));
    }

    /// The footnote being read ends.
    fn footnote_ends(&mut self) {
        if let Some((label, said, places)) = self.noting.take() {
            self.notes.entry(label).or_insert((said, places));
        }
    }

    /// The footnotes referred to, after all else as GitHub has them: under
    /// a rule, each by its number, with the way back to where it is
    /// referred to. One nothing refers to is left out.
    fn end_notes(&mut self) {
        let referred = std::mem::take(&mut self.referred);
        let said = referred.iter().enumerate();
        let said = said.filter_map(|(at, label)| Some((at + 1, self.notes.remove(label)?)));
        let said: Vec<_> = said.collect();
        if said.is_empty() {
            return;
        }
        self.centered = 0;
        self.begins = Some(Vec::new());
        self.push("\n\n---\n\n");
        for (number, (said, places)) in said {
            self.begins = Some(places);
            self.anchor(&format!("fn-{number}"));
            let marker = format!("{number}. ");
            // Its later lines are written four spaces in: here, as far in
            // as its number puts them.
            let lines = said.trim().lines().map(|line| {
                let spaces = line.len() - line.trim_start_matches(' ').len();
                &line[spaces.min(4)..]
            });
            let lines: Vec<&str> = lines.collect();
            let said = lines.join(&format!("\n{}", " ".repeat(marker.len())));
            self.push(&format!("{marker}{said} [\u{21A9}](#fnref-{number})\n\n"));
        }
    }

    /// A cell of the table being read ends, where one is open: what was
    /// read of it is its.
    fn end_cell(&mut self) {
        self.flush();
        if let Some(table) = self.tabling.last_mut() {
            table.in_cell = false;
        }
    }

    /// A tag of an HTML table: its rows and cells are read apart
    /// ([`TableRead`]), and where it ends it stands in the markdown as a
    /// mark ([`TABLE`]).
    fn table_tag(&mut self, tag: &HtmlTag) {
        match (tag.name.as_str(), tag.closing) {
            ("table", false) => {
                // What came before it in its block is before it — or, in a
                // cell, that cell's.
                self.flush();
                if self.tabling.is_empty() {
                    self.table_begins = self.begins.take();
                }
                self.tabling.push(TableRead::default());
            }
            ("table", true) => {
                self.end_cell();
                let Some(table) = self.tabling.pop() else {
                    return;
                };
                let mark = format!("\n\n{TABLE}{}\n\n", self.tables.len());
                self.tables.push(table);
                self.marks = true;
                if self.tabling.is_empty() {
                    self.begins = self.table_begins.take();
                }
                self.push(&mark);
            }
            ("tr", closing) => {
                self.end_cell();
                if let Some(table) = self.tabling.last_mut() {
                    table.in_row = !closing;
                    if !closing {
                        table.rows.push(Vec::new());
                    }
                }
            }
            ("td" | "th", false) => {
                self.end_cell();
                let Some(table) = self.tabling.last_mut() else {
                    return;
                };
                if !table.in_row {
                    table.rows.push(Vec::new());
                    table.in_row = true;
                }
                let align = match tag.attr("align").map(str::to_ascii_lowercase).as_deref() {
                    Some("center") => Alignment::Center,
                    Some("right") => Alignment::Right,
                    Some("left") => Alignment::Left,
                    _ => Alignment::None,
                };
                let heads = tag.name == "th" || table.in_head;
                if let Some(row) = table.rows.last_mut() {
                    row.push(CellRead {
                        text: String::new(),
                        heads,
                        align,
                    });
                    table.in_cell = true;
                }
            }
            (name, closing) => {
                self.end_cell();
                if let Some(table) = self.tabling.last_mut()
                    && name == "thead"
                {
                    table.in_head = !closing;
                }
            }
        }
    }

    /// Add markdown to the run being written: a new run where the
    /// centring changed.
    fn push(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        // What is in an HTML table is a cell's — or between two, and
        // nothing.
        if let Some(table) = self.tabling.last_mut() {
            let in_cell = table.in_cell;
            let row = table.rows.last_mut().filter(|_| in_cell);
            if let Some(cell) = row.and_then(|row| row.last_mut()) {
                cell.text.push_str(text);
            }
            return;
        }
        // What a footnote says is kept apart.
        if let Some((_, said, _)) = self.noting.as_mut() {
            said.push_str(text);
            return;
        }
        // Blank lines between two blocks are no run of their own: a logo's
        // centred block and the centred title after it are one run.
        if text.trim().is_empty() {
            if let Some((_, run)) = self.runs.last_mut() {
                run.push_str(text);
            }
            return;
        }
        let centered = self.centered > 0;
        if self.runs.last().is_none_or(|(c, _)| *c != centered) {
            self.runs.push((centered, String::new()));
        }
        let last = self.runs.len() - 1;
        let run = &mut self.runs[last].1;
        if let Some(places) = self.begins.take() {
            self.begun.push(Begun {
                run: last,
                at: run.len(),
                places,
            });
        }
        run.push_str(text);
    }

    /// What an HTML block was read into, as its own markdown blocks: each
    /// line trimmed (an indented one is code in markdown), one blank line
    /// at most between them, and the formulas in them read.
    fn flush(&mut self) {
        let pending = std::mem::take(&mut self.pending);
        let mut out = String::new();
        let mut blank = true;
        for line in pending.lines().map(str::trim) {
            if line.is_empty() {
                if !blank {
                    out.push('\n');
                }
                blank = true;
            } else {
                out.push_str(line);
                out.push('\n');
                blank = false;
            }
        }
        let mut formulas = Vec::new();
        let out = richmd::in_dollars(out.trim(), &mut formulas);
        self.note(formulas);
        if !out.is_empty() {
            self.push(&format!("\n\n{out}\n\n"));
        }
    }

    /// Read `html` as markdown.
    fn html(&mut self, html: &str, how: Html<'_>) {
        let mut rest = html;
        while !rest.is_empty() {
            if let Some(after) = rest.strip_prefix("<!--") {
                rest = after.find("-->").map_or("", |i| &after[i + 3..]);
                continue;
            }
            if let Some(tag) = HtmlTag::read(rest) {
                if let Html::Block(places) = how
                    && tag.is_heading()
                    && !tag.closing
                {
                    self.heading(places(html.len() - rest.len()));
                }
                rest = &rest[tag.len..];
                self.tag(&tag, how);
                continue;
            }
            // Words, up to the next tag; a '<' that opens none is a word.
            // Looked for past their first character whole: one byte on is
            // inside a character of more than one, and no place to cut at.
            let first = rest.chars().next().map_or(0, char::len_utf8);
            let end = rest[first..].find('<').map_or(rest.len(), |i| i + first);
            let words = &rest[..end];
            rest = &rest[end..];
            match how {
                // Spaces and line ends in HTML are one space.
                Html::Block(_) => {
                    let lead = words.starts_with(char::is_whitespace);
                    let trail = words.ends_with(char::is_whitespace);
                    let inner = words.split_whitespace().collect::<Vec<_>>().join(" ");
                    let inner = super::emoji::named(&inner);
                    if lead && !self.pending.ends_with([' ', '\n']) {
                        self.pending.push(' ');
                    }
                    self.pending.push_str(&inner);
                    if trail && !inner.is_empty() {
                        self.pending.push(' ');
                    }
                }
                Html::Inline { .. } => self.pending.push_str(words),
            }
        }
        match how {
            Html::Block(_) => self.flush(),
            Html::Inline { .. } => {
                let pending = std::mem::take(&mut self.pending);
                self.push(&pending);
            }
        }
    }

    /// The markdown one tag stands for, and the centring it opens or closes.
    fn tag(&mut self, tag: &HtmlTag, how: Html<'_>) {
        let name = tag.name.as_str();
        if let Some(called) = tag.attr("id").or_else(|| tag.attr("name"))
            && !tag.closing
            && !called.is_empty()
        {
            self.anchor(called);
        }
        let block = matches!(how, Html::Block(_));
        let of_table = [
            "table", "thead", "tbody", "tfoot", "tr", "td", "th", "caption", "colgroup", "col",
        ];
        if of_table.contains(&name) && (block || !self.tabling.is_empty()) {
            self.table_tag(tag);
            return;
        }
        let holder = HOLDERS.contains(&name);
        if block && holder && !tag.closing {
            if self.centered > 0 {
                self.centered += 1;
            } else if name == "center"
                || tag
                    .attr("align")
                    .is_some_and(|a| a.eq_ignore_ascii_case("center"))
            {
                // What came before is not centred.
                self.flush();
                self.centered = 1;
            }
        }
        let words: String = match (name, tag.closing) {
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", false) => {
                let level = usize::from(name.as_bytes()[1] - b'0');
                format!("\n\n{} ", "#".repeat(level))
            }
            // A `<details>` and its summary, each end of them a mark: it
            // folds under the summary ([`Kept`]). In a line of text there is
            // nothing to fold, and the summary is set bold.
            ("details", closing) if block => {
                self.marks = true;
                let mark = match (closing, tag.attr("open").is_some()) {
                    (true, _) => DETAILS_END,
                    (false, true) => DETAILS_OPEN,
                    (false, false) => DETAILS,
                };
                format!("\n\n{mark}\n\n")
            }
            ("summary", closing) if block => {
                self.marks = true;
                let mark = if closing { SUMMARY_END } else { SUMMARY };
                format!("\n\n{mark}\n\n")
            }
            ("summary", false) => "\n\n**".into(),
            ("summary", true) => "**\n\n".into(),
            (
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p" | "div" | "center" | "section"
                | "article" | "details" | "table" | "tr" | "ul" | "ol" | "figure" | "blockquote",
                _,
            ) => "\n\n".into(),
            ("td" | "th", false) => " ".into(),
            ("li", false) => "\n- ".into(),
            ("li", true) => "\n".into(),
            ("hr", _) => "\n\n***\n\n".into(),
            ("br", _) => {
                let line = self.pending.rsplit('\n').next().unwrap_or("");
                match how {
                    _ if line.trim().is_empty() && block => "\n".into(),
                    // A break in a line: markdown's own, a '\' before its end.
                    Html::Inline { line_ends: true } => "\\".into(),
                    _ => "\\\n".into(),
                }
            }
            ("b" | "strong", _) => "**".into(),
            ("i" | "em", _) => "*".into(),
            ("code" | "kbd" | "tt" | "samp", _) => "`".into(),
            ("del" | "s" | "strike", _) => "~~".into(),
            // What markdown has no way to write, as marks its reader knows
            // (`set_apart`).
            ("mark", closing) => ends_of(set_apart::MARKED, closing),
            ("u" | "ins", closing) => ends_of(set_apart::UNDERLINED, closing),
            ("sup", closing) => ends_of(set_apart::HIGH, closing),
            ("sub", closing) => ends_of(set_apart::LOW, closing),
            ("a", false) => {
                let href = tag
                    .attr("href")
                    .filter(|h| !h.is_empty() && !h.contains(['<', '>', '\n']))
                    .map(str::to_string);
                let opens = if href.is_some() { "[" } else { "" };
                self.links.push(href);
                opens.into()
            }
            ("a", true) => match self.links.pop().flatten() {
                Some(href) => format!("](<{href}>)"),
                None => String::new(),
            },
            ("picture", closing) => {
                self.picture = (!closing).then(Schemes::default);
                String::new()
            }
            // Those that go by the page's light or dark; one by its width or
            // by a kind of file is the `<img>`'s, which every reader draws.
            ("source", false) => {
                let media: String = tag
                    .attr("media")
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .split_whitespace()
                    .collect();
                // The first of the addresses, each for a denser screen.
                let first = tag
                    .attr("srcset")
                    .and_then(|s| s.split_whitespace().next())
                    .map(|s| s.trim_end_matches(','))
                    .filter(|s| !s.is_empty() && !s.contains(['<', '>']));
                if let (Some(of), Some(url)) = (self.picture.as_mut(), first) {
                    let place = match media.as_str() {
                        "(prefers-color-scheme:dark)" => Some(&mut of.dark),
                        "(prefers-color-scheme:light)" => Some(&mut of.light),
                        _ => None,
                    };
                    if let Some(place) = place {
                        place.get_or_insert_with(|| url.to_string());
                    }
                }
                String::new()
            }
            ("img", _) => match tag.attr("src").filter(|s| !s.contains(['<', '>', '\n'])) {
                Some(src) if !src.is_empty() => {
                    if let Some(of) = self.picture.take()
                        && (of.light.is_some() || of.dark.is_some())
                    {
                        self.schemes.insert(src.to_string(), of);
                    }
                    if let Some(width) = tag.attr("width").and_then(pixels) {
                        self.widths.insert(src.to_string(), width);
                    }
                    let alt: String = tag
                        .attr("alt")
                        .unwrap_or("")
                        .chars()
                        .filter(|c| !matches!(c, '[' | ']' | '\n'))
                        .collect();
                    format!("![{alt}](<{src}>)")
                }
                _ => String::new(),
            },
            _ => String::new(),
        };
        self.pending.push_str(&words);
        if block && holder && tag.closing && self.centered > 0 {
            if self.centered == 1 {
                // The centred block's own words, centred.
                self.flush();
            }
            self.centered -= 1;
        }
    }
}

/// The mark that begins what `marks` set apart, or the one that ends it.
fn ends_of(marks: (char, char), closing: bool) -> String {
    match closing {
        true => marks.1.into(),
        false => marks.0.into(),
    }
}

/// A width in pixels, as `<img width=…>` gives one: `120` or `120px` (and
/// `100px;`, as a list of contributors is often written); a share of the
/// page (`50%`) is none.
fn pixels(width: &str) -> Option<f32> {
    let width = width.trim().trim_end_matches(';').trim_end();
    let n: f32 = width.trim_end_matches("px").parse().ok()?;
    (n.is_finite() && n > 0.0).then_some(n)
}

/// An HTML tag: its name, lower-cased, whether it closes, its attributes,
/// and how long it is.
struct HtmlTag {
    name: String,
    closing: bool,
    attrs: Vec<(String, String)>,
    len: usize,
}

impl HtmlTag {
    /// The tag `text` starts with, if it starts with one.
    fn read(text: &str) -> Option<HtmlTag> {
        let bytes = text.as_bytes();
        if bytes.first() != Some(&b'<') {
            return None;
        }
        let mut i = 1;
        let closing = bytes.get(1) == Some(&b'/');
        if closing {
            i += 1;
        }
        let start = i;
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-') {
            i += 1;
        }
        // `<https://…>` is no tag, but a link.
        let ends = |b: &u8| b.is_ascii_whitespace() || matches!(b, b'/' | b'>');
        if i == start || !bytes[start].is_ascii_alphabetic() || !bytes.get(i).is_some_and(ends) {
            return None;
        }
        let name = text[start..i].to_ascii_lowercase();
        let mut attrs = Vec::new();
        loop {
            while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
                i += 1;
            }
            match bytes.get(i) {
                None => return None,
                Some(b'>') => {
                    i += 1;
                    break;
                }
                _ => {}
            }
            let key_start = i;
            while i < bytes.len()
                && !bytes[i].is_ascii_whitespace()
                && !matches!(bytes[i], b'=' | b'>' | b'/')
            {
                i += 1;
            }
            let key = text[key_start..i].to_ascii_lowercase();
            let mut value = String::new();
            if bytes.get(i) == Some(&b'=') {
                i += 1;
                match bytes.get(i) {
                    Some(&quote @ (b'"' | b'\'')) => {
                        let end = text[i + 1..].find(quote as char)? + i + 1;
                        value = text[i + 1..end].to_string();
                        i = end + 1;
                    }
                    _ => {
                        let value_start = i;
                        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>'
                        {
                            i += 1;
                        }
                        value = text[value_start..i].to_string();
                    }
                }
            }
            if !key.is_empty() {
                attrs.push((key, value));
            }
        }
        Some(HtmlTag {
            name,
            closing,
            attrs,
            len: i,
        })
    }

    /// Whether it is a heading's, `<h1>` to `<h6>`.
    fn is_heading(&self) -> bool {
        matches!(self.name.as_bytes(), [b'h', b'1'..=b'6'])
    }

    fn attr(&self, key: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.trim())
    }
}

/// Where a link in the file at `dir` goes, from the project's top: a
/// relative one read from the file's folder, as GitHub reads it; one from
/// the repository's top (`/docs/x.md`) from the project's; anything else —
/// a web address, an anchor in the page — as written.
pub fn resolve_link(dir: &str, url: &str) -> String {
    if url.contains("://") || url.starts_with('#') || url.contains(':') {
        return url.to_string();
    }
    let (path, fragment) = match url.split_once('#') {
        Some((path, fragment)) => (path, Some(fragment)),
        None => (url, None),
    };
    let path = match path.strip_prefix('/') {
        Some(from_top) => Some(from_top.to_string()),
        None => normalize(&format!("{dir}{path}")),
    };
    match (path, fragment) {
        (Some(path), Some(fragment)) => format!("{path}#{fragment}"),
        (Some(path), None) => path,
        // Out of the project: as written, for the opener to refuse.
        (None, _) => url.to_string(),
    }
}

/// Whether a link to `url` leaves Clew when pressed: an address of the
/// web or of another program (`https:`, `mailto:`), not a file of the
/// project, a place in the page, or a line Clew itself cites (`clew:`).
pub fn leaves_clew(url: &str) -> bool {
    clew_core::markdown::is_outside(url) && !url.trim_start().starts_with("clew:")
}

/// The project file a picture at `url` in the file at `dir` is: `None`
/// for one on the web, and for one outside the project.
pub fn picture_in_project(dir: &str, url: &str) -> Option<String> {
    if url.contains(':') || url.starts_with("//") {
        return None;
    }
    let path = url.split(['?', '#']).next()?;
    let rel = match path.strip_prefix('/') {
        Some(from_top) => normalize(from_top)?,
        None => normalize(&format!("{dir}{path}"))?,
    };
    clew_core::statefile::safe_rel(&rel).then_some(rel)
}

/// `path` with its `.` and `..` read: `None` where it climbs out of the
/// project.
fn normalize(path: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::widget::markdown::HeadingLevel;

    /// The words of a paragraph or heading, as they would be shown.
    fn words(text: &markdown::Text) -> String {
        let style = crate::theme::document_markdown_settings_at(16.0).style;
        text.spans(style)
            .iter()
            .map(|s| s.text.to_string())
            .collect()
    }

    /// The words of `text`, a formula in them as it is written.
    fn words_of(text: &markdown::Text) -> String {
        formula::as_written(&read_words(text)).into_owned()
    }

    /// What each block of `doc` begins with, and where it is written.
    fn spots(doc: &Doc) -> Vec<String> {
        let items: Vec<&Item> = doc.blocks.iter().flat_map(|b| &b.items).collect();
        let said = |spot: &Spot| {
            let words = match items[spot.item] {
                Item::Heading(_, text) | Item::Paragraph(text) => words_of(text),
                Item::List { .. } => "a list".to_string(),
                Item::CodeBlock { code, .. } => format!("code {}", code.trim()),
                Item::Image { url, .. } => format!("picture {url}"),
                Item::Quote(_) => "a quote".to_string(),
                Item::Alert { .. } => "a note".to_string(),
                Item::Rule => "a rule".to_string(),
                Item::Table { .. } => "a table".to_string(),
            };
            let file = spot
                .place
                .file
                .as_deref()
                .map_or(String::new(), |f| format!("{f}:"));
            format!("{file}{} {words}", spot.place.line)
        };
        doc.spots.iter().map(said).collect()
    }

    const PLACES: &str = r#"<a name="top"></a>
# Tea & *Cakes*

First
words.

<!-- left out
-->
<div align="center">

![A](a.png) Of it.

</div>

\[
 x
- y
\]

## Use
- a

  b
- c

***

    let x = 1;

> quoted <a id="here"></a>

| a | b |
| - | - |
| 1 | 2 |

## Use
"#;

    /// Each block is known by the line it is written at, whatever of the
    /// file before it is left out or read into another.
    #[test]
    fn each_block_is_known_by_its_line() {
        let doc = parse(PLACES, "README.md");
        assert_eq!(
            spots(&doc),
            [
                "2 Tea & Cakes",
                "4 First words.",
                "11 picture a.png",
                "15 $$x - y$$",
                "20 Use",
                "21 a list",
                "26 a rule",
                "28 code let x = 1;",
                "30 a quote",
                "32 a table",
                "36 Use",
            ]
        );
        // A line of a block is in it, and one that shows nothing in the one
        // before.
        let items = |line: usize| doc.item_at(None, line);
        assert_eq!((items(1), items(3), items(5)), (Some(0), Some(0), Some(1)));
        assert_eq!(
            (items(8), items(24), items(99)),
            (Some(1), Some(6), Some(11))
        );
        assert_eq!(doc.item_at(Some("other.md"), 1), None);
        let line = |item: usize| doc.place_of(item).map(|place| place.line);
        // (The words after the picture are of its block.)
        assert_eq!(
            (line(0), line(2), line(3), line(11)),
            (Some(2), Some(11), Some(11), Some(36))
        );
    }

    /// A link in the page names a heading as GitHub does, or an anchor.
    #[test]
    fn a_heading_goes_by_the_name_a_link_gives_it() {
        let doc = parse(PLACES, "README.md");
        assert_eq!(doc.named("tea--cakes"), Some(0));
        assert_eq!(doc.named("top"), Some(0));
        assert_eq!(doc.named("use"), Some(5));
        assert_eq!(doc.named("Use-1"), Some(11));
        assert_eq!(doc.named("here"), Some(9));
        assert_eq!(doc.named("cakes"), None);
        let named = |heading: &str, name: &str| {
            let doc = parse(&format!("Words.\n\n## {heading}\n"), "README.md");
            assert_eq!(doc.named(name), Some(1), "{heading}");
        };
        named("What's `new` in 1.2?", "whats-new-in-12");
        named("快速开始", "快速开始");
        named("Build & _Test_ it_all", "build--test-it_all");
    }

    /// `doc`'s headings: the line each is at, its level as it is written,
    /// and its words.
    fn headings(doc: &Doc) -> Vec<String> {
        let said = |h: &Heading| {
            let marks = "#".repeat(h.level);
            format!("{} {marks} {}", doc.line_of(h.item), h.words)
        };
        doc.headings.iter().map(said).collect()
    }

    /// A document's headings are kept as they read, each with its level and
    /// where it is: underlined ones too, and not a comment in code.
    #[test]
    fn a_documents_headings() {
        let doc = parse(
            "---\ntitle: Tea\n---\n# Tea & *Cakes*\n\nWords.\n\nBrewing\n-------\n\n\
             ```sh\n# not one\n```\n\n### Use `brew()` of [the docs](a.md)\n\n\
             #### \n\n> ## Quoted\n\n# ![logo](l.svg)\n\n## 快速 开始 ##\n",
            "README.md",
        );
        assert_eq!(
            headings(&doc),
            [
                "4 # Tea & Cakes",
                "8 ## Brewing",
                "15 ### Use brew() of the docs",
                "23 ## 快速 开始",
            ]
        );
    }

    /// A formula in a heading is letters in its outline, which draws no
    /// others: as a section's title is of a LaTeX file.
    #[test]
    fn a_formula_in_a_heading_is_in_letters() {
        let doc = parse(
            "# The $\\ell^2$ norm of $x_t$\n\n## Prices $\\pi_{t}$\n\n\
             ## Costs $5 and $6\n\n## $$\\sum_{i} a_i$$\n",
            "README.md",
        );
        let words: Vec<&str> = doc.headings.iter().map(|h| h.words.as_str()).collect();
        assert_eq!(
            words,
            ["The ℓ² norm of xₜ", "Prices πₜ", "Costs $5 and $6", "∑ᵢ aᵢ",]
        );
        // A link to it is named as GitHub names it, all the same.
        assert_eq!(doc.named("the-ell2-norm-of-x_t"), Some(0));
    }

    /// The headings a readme writes in HTML, each where it is written: two
    /// in one block were both at the line the block begins at.
    #[test]
    fn a_heading_in_html_is_where_it_is_written() {
        let doc = parse(
            "<div align=\"center\">\n  <img src=\"logo.svg\">\n\n  <h1>Tea &amp; Co</h1>\n  \
             <h3>Brews <b>it</b></h3>\n  <p>Fast.</p>\n</div>\n\n\
             <h2 align=\"center\">One</h2>\n<h2 id=\"two\">Two</h2>\nWords.\n\n## Use\n",
            "README.md",
        );
        assert_eq!(
            headings(&doc),
            [
                "4 # Tea & Co",
                "5 ### Brews it",
                "9 ## One",
                "10 ## Two",
                "13 ## Use",
            ]
        );
        // What it is in begins with it, where nothing is before it there.
        let doc = parse("Words.\n\n<div>\n<h1>Tea</h1>\n</div>\n", "README.md");
        assert_eq!(headings(&doc), ["4 # Tea"]);
        assert_eq!([2, 3, 4, 9].map(|line| doc.item_at(None, line)), {
            let (words, title) = (Some(0), Some(1));
            [words, title, title, title]
        });
        // And a link's name for one is of it, not of the one before.
        let doc = parse(
            "<h2>One</h2>\n<h2 id=\"two\">Two</h2>\n<p id=\"on\">On.</p>\n",
            "README.md",
        );
        let item = |words: &str| {
            let of = |h: &&Heading| h.words == words;
            doc.headings.iter().find(of).map(|h| h.item)
        };
        assert_eq!(doc.named("two"), item("Two"));
    }

    /// The blocks of a page written as markdown are where the page says.
    #[test]
    fn a_page_laid_out_is_where_its_places_say() {
        let text = "## One\n\n<div align=\"center\">\n\nTwo.\n\n</div>\n\nThree.";
        let place = |file: Option<&str>, line| Place {
            file: file.map(Into::into),
            line,
        };
        let at = |words: &str| text.find(words).unwrap();
        let places = [
            (at("## One"), place(None, 3)),
            // Of a file taken in at the sixth line.
            (at("Two."), place(None, 6)),
            (at("Two."), place(Some("b.tex"), 1)),
            (at("Three."), place(None, 9)),
        ];
        let doc = laid(text, "a.tex", &places);
        assert_eq!(spots(&doc), ["3 One", "6 Two.", "b.tex:1 Two.", "9 Three."]);
        assert_eq!(doc.item_at(Some("b.tex"), 7), Some(1));
        assert_eq!(doc.item_at(None, 5), Some(0));
        assert_eq!(doc.item_at(None, 6), Some(1));
        assert_eq!(doc.place_of(1), Some(&place(Some("b.tex"), 1)));
        assert_eq!([0, 1, 2].map(|item| doc.line_of(item)), [3, 6, 9]);
    }

    /// Four spaces before it are all that says a block is code: it was an
    /// empty one, and its lines began the paragraph after it.
    #[test]
    fn code_is_told_by_its_indent_alone() {
        let doc = parse("Run:\n\n    cc a.c\n      -o a\n\nThen go.\n", "README.md");
        let [
            Item::Paragraph(_),
            Item::CodeBlock { code, .. },
            Item::Paragraph(then),
        ] = &doc.blocks[0].items[..]
        else {
            panic!("{:?}", doc.blocks);
        };
        assert_eq!(code, "cc a.c\n  -o a\n");
        assert_eq!(words(then), "Then go.");
        assert!(doc.code.contains_key(code));
    }

    /// Of two definitions of a label the file's first counts, wherever the
    /// link and the other are.
    #[test]
    fn a_links_label_is_defined_once() {
        let doc = parse(
            "See [The  Docs] and [it][b].\n\n[b]: second.md\n\n[the docs]: <a b.md>\n[b]: third.md\n",
            "README.md",
        );
        let [Item::Paragraph(text)] = &doc.blocks[0].items[..] else {
            panic!("{:?}", doc.blocks);
        };
        let style = crate::theme::document_markdown_settings_at(16.0).style;
        let spans = text.spans(style);
        let links: Vec<&str> = spans.iter().filter_map(|s| s.link.as_deref()).collect();
        assert_eq!(links, ["a b.md", "second.md"], "{spans:?}");
    }

    /// A README's centred title block — a heading and a bold line in a
    /// `<div align="center">` — is there, centred; the badges above it
    /// are pictures, each with the link round it.
    #[test]
    fn a_centred_html_title_is_read_and_centred() {
        let doc = parse(
            "[![Crates.io](https://img.shields.io/crates/v/x)](https://crates.io/crates/x)\n\
             [![Docs](https://img.shields.io/badge/docs-blue)](https://docs.rs/x)\n\
             <div align=\"center\">\n  <h1>nano-vectordb-rs</h1>\n  \
             <p><strong>A simple vector database</strong></p>\n</div>\n\n\
             ## Installation\n\nRun it.\n",
            "README.md",
        );
        assert_eq!(doc.blocks.len(), 3, "{doc:#?}");
        assert!(!doc.blocks[0].centered);
        let pictures: Vec<&str> = doc.blocks[0]
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Image { url, .. } => Some(url.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            pictures,
            [
                "https://img.shields.io/crates/v/x",
                "https://img.shields.io/badge/docs-blue"
            ]
        );
        let title = &doc.blocks[1];
        assert!(title.centered);
        match &title.items[..] {
            [Item::Heading(HeadingLevel::H1, h), Item::Paragraph(p)] => {
                assert_eq!(words(h), "nano-vectordb-rs");
                assert_eq!(words(p), "A simple vector database");
            }
            other => panic!("{other:#?}"),
        }
        assert!(!doc.blocks[2].centered);
        assert!(matches!(
            doc.blocks[2].items[0],
            Item::Heading(HeadingLevel::H2, _)
        ));
    }

    /// Words before a picture are shown, as the heading or the paragraph
    /// they are: `# Tea ![build](…)` had no title. Pictures begin a line
    /// where their paragraph does or a line break is, and nowhere else.
    #[test]
    fn words_before_a_picture_are_kept_and_each_paragraph_is_a_line() {
        let doc = parse(
            "# Tea ![build](b.svg)\n\nSee ![a](a.svg) here\n\n\
             [![c](c.svg)](https://c.dev)\n![d](d.svg)\n\n\
             <a href=\"https://e.dev\"><img src=\"e.svg\"></a>\n\n\
             <img src=\"f.svg\"><br><img src=\"g.svg\">\n\n# ![logo](h.svg) Set\n",
            "README.md",
        );
        let said: Vec<String> = doc
            .blocks
            .iter()
            .flat_map(|b| &b.items)
            .map(|item| match item {
                Item::Heading(_, text) => format!("# {}", words(text).trim()),
                Item::Paragraph(text) => words(text).trim().to_string(),
                Item::Image {
                    url, begins_line, ..
                } => format!("{}{url}", if *begins_line { "/" } else { "+" }),
                other => panic!("{other:#?}"),
            })
            .collect();
        let expected = [
            "# Tea", "/b.svg", "See", "/a.svg", "here", "/c.svg", "+d.svg", "/e.svg", "/f.svg",
            "/g.svg", "/h.svg", "# Set",
        ];
        assert_eq!(said, expected, "{doc:#?}");
    }

    /// A centred block opened in one HTML block and closed in another
    /// centres the markdown between them; a logo's width is kept.
    #[test]
    fn markdown_between_a_centred_block_and_its_end_is_centred() {
        let doc = parse(
            "<p align=\"center\">\n<img src=\"docs/logo.png\" width=\"120\" alt=\"Logo\">\n</p>\n\n\
             <div align=\"center\">\n\n# Tea\n\nBrews it.\n\n</div>\n\nAfter.\n",
            "README.md",
        );
        let centred: Vec<bool> = doc.blocks.iter().map(|b| b.centered).collect();
        assert_eq!(centred, [true, false], "{doc:#?}");
        let items = &doc.blocks[0].items;
        assert!(matches!(&items[0], Item::Image { url, .. } if url == "docs/logo.png"));
        assert!(matches!(&items[1], Item::Heading(HeadingLevel::H1, h) if words(h) == "Tea"));
        assert_eq!(doc.widths.get("docs/logo.png"), Some(&120.0));
        assert!(matches!(&doc.blocks[1].items[0], Item::Paragraph(p) if words(p) == "After."));
    }

    /// HTML in a line of text is the markdown it stands for: bold words,
    /// a link, a break that keeps one paragraph.
    #[test]
    fn html_in_a_line_is_its_markdown() {
        let doc = parse(
            "Made <b>fast</b> by <a href=\"https://x.dev\">us</a>.<br>\nNext line.\n",
            "README.md",
        );
        match &doc.blocks[0].items[..] {
            [Item::Paragraph(p)] => {
                assert_eq!(words(p), "Made fast by us.\nNext line.");
                let style = crate::theme::document_markdown_settings_at(16.0).style;
                let spans = p.spans(style);
                let fast = spans.iter().find(|s| s.text == "fast").unwrap();
                assert_eq!(fast.font.map(|f| f.weight), Some(iced::font::Weight::Bold));
                let us = spans.iter().find(|s| s.text == "us").unwrap();
                assert_eq!(us.link.as_deref(), Some("https://x.dev"));
            }
            other => panic!("{other:#?}"),
        }
    }

    /// Words in HTML need not be ASCII: a link's 简体中文 in a centred
    /// block, bold words of Chinese in a line, an accent after a tag. The
    /// next tag was looked for one byte into the words, which is inside
    /// such a character — and the window ended with the project whose
    /// README linked its translations.
    #[test]
    fn words_in_html_need_not_be_ascii() {
        let style = crate::theme::document_markdown_settings_at(16.0).style;
        let doc = parse(
            "<p align=\"center\">\n  <a href=\"https://x.dev/en\">English</a>&nbsp;&nbsp;\n  \
             <a href=\"https://x.dev/zh\">简体中文</a>\n</p>\n\n\
             读 <b>文档</b>。<br>\nPuis <i>étape</i> deux.\n",
            "README.md",
        );
        assert!(doc.blocks[0].centered, "{doc:#?}");
        let link_of = |text: &str| -> Option<String> {
            doc.blocks.iter().flat_map(|b| &b.items).find_map(|item| {
                let Item::Paragraph(p) = item else {
                    return None;
                };
                p.spans(style)
                    .iter()
                    .find(|s| s.text == text)
                    .and_then(|s| s.link.clone())
            })
        };
        assert_eq!(link_of("English").as_deref(), Some("https://x.dev/en"));
        assert_eq!(link_of("简体中文").as_deref(), Some("https://x.dev/zh"));
        let line = doc
            .blocks
            .iter()
            .flat_map(|b| &b.items)
            .find_map(|item| match item {
                Item::Paragraph(p) if words(p).starts_with('读') => Some(p),
                _ => None,
            })
            .expect("the line of text");
        assert_eq!(words(line), "读 文档。\nPuis étape deux.");
        let bold = line.spans(style);
        let bold = bold
            .iter()
            .find(|s| s.text == "文档")
            .expect("the bold words");
        assert_eq!(bold.font.map(|f| f.weight), Some(iced::font::Weight::Bold));
        // Nor does anything else about a tag: whatever is around one, in
        // any place, is read to its end.
        for odd in [
            "简",
            "<简",
            "<<简>",
            "</简>",
            "<b>简",
            "简<b",
            "<a href='简'>简</a>简",
            "<a 简=\"é\" é>é</a>",
            "<!--简-->é<!--é",
            "<img alt=é src=简.png>",
            "é<br>é<br/>é",
            "<div align=\"center\">é\n\n简\n\n</div>é",
            "😀<b>😀</b>😀",
        ] {
            let _ = parse(odd, "README.md");
            let _ = parse(&format!("{odd}\n\n{odd} text {odd}\n"), "README.md");
        }
    }

    /// Every markdown file under the folder `MD_PROBE` names, read: to
    /// see that none ends the reader. Not a test of anything; without it,
    /// it passes.
    #[test]
    #[ignore = "needs MD_PROBE"]
    fn probe_every_markdown_file_of_a_folder() {
        let Some(root) = std::env::var_os("MD_PROBE").map(std::path::PathBuf::from) else {
            eprintln!("skipped: MD_PROBE is not set");
            return;
        };
        let mut folders = vec![root.clone()];
        let (mut read, mut failed) = (0usize, Vec::new());
        // Its headings, and those at a line that reads as none.
        let (mut headed, mut astray) = (0usize, Vec::new());
        while let Some(folder) = folders.pop() {
            let Ok(entries) = std::fs::read_dir(&folder) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_dir() {
                    if !matches!(name.as_str(), ".git" | "target" | "node_modules") {
                        folders.push(path);
                    }
                    continue;
                }
                let markdown = path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                    matches!(e.to_ascii_lowercase().as_str(), "md" | "markdown" | "mdx")
                });
                if !kind.is_file() || !markdown {
                    continue;
                }
                let Ok(source) = std::fs::read_to_string(&path) else {
                    continue;
                };
                let rel = path
                    .strip_prefix(&root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                read += 1;
                let Ok(doc) = std::panic::catch_unwind(|| parse(&source, &rel)) else {
                    failed.push(rel);
                    continue;
                };
                let lines: Vec<&str> = source.lines().collect();
                for heading in &doc.headings {
                    headed += 1;
                    let at = doc.line_of(heading.item) - 1;
                    let line = lines.get(at).copied().unwrap_or_default();
                    let under = lines[(at + 1).min(lines.len())..].iter();
                    let underlined = under
                        .take_while(|line| !line.trim().is_empty())
                        .any(|line| line.trim().trim_matches(['=', '-']).is_empty());
                    if !line.trim_start().starts_with('#')
                        && !line.to_ascii_lowercase().contains("<h")
                        && !underlined
                    {
                        astray.push(format!("{rel}:{} {:?} {line:?}", at + 1, heading.words));
                    }
                }
            }
        }
        eprintln!(
            "{read} markdown files read, {} ended the reader; {headed} headings, {} astray",
            failed.len(),
            astray.len()
        );
        for said in astray.iter().take(40) {
            eprintln!("  {said}");
        }
        assert!(failed.is_empty(), "{failed:#?}");
    }

    /// A link defined at the end of the file is used in a run read on its
    /// own; a code block is highlighted by its fence's language.
    #[test]
    fn definitions_reach_every_run_and_code_is_highlighted() {
        let doc = parse(
            "<div align=\"center\">\n\n[Docs][docs]\n\n</div>\n\n\
             ```rust,ignore\nfn main() {}\n```\n\n[docs]: https://docs.rs/x\n",
            "README.md",
        );
        let link = match &doc.blocks[0].items[0] {
            Item::Paragraph(p) => {
                let style = crate::theme::document_markdown_settings_at(16.0).style;
                p.spans(style).iter().find_map(|s| s.link.clone())
            }
            other => panic!("{other:#?}"),
        };
        assert_eq!(link.as_deref(), Some("https://docs.rs/x"));
        let lines = doc.code.get("fn main() {}\n").expect("highlighted");
        assert_eq!(lines.len(), 1);
        assert!(
            lines[0]
                .spans
                .iter()
                .any(|(t, style)| t == "fn" && style.is_some()),
            "{lines:?}"
        );
    }

    /// A file's formulas are read as GitHub reads them — `$…$` in a line,
    /// `$$…$$` and a block fenced as `math` on their own — each noted
    /// once, in the order they are met, and each in its place among the
    /// words as the word that stands for it. A price is no formula, nor is
    /// what is written in code.
    #[test]
    fn formulas_are_read_as_github_reads_them() {
        let doc = parse(
            "Let $x^2$ be, and $x^2$ again:\n\n$$ \\int_0^1\n  f $$\n\n\
             ```math\na \\\\\nb\n```\n\nIt costs $5 or $10, and `$c$` is code.\n",
            "notes.md",
        );
        let read: Vec<(&str, bool)> = doc
            .math
            .iter()
            .map(|formula| (formula.tex.as_str(), formula.inline))
            .collect();
        assert_eq!(
            read,
            [("x^2", true), ("\\int_0^1 f", false), ("a \\\\ b", false)]
        );
        assert!(!doc.math_done.get(), "none of them is typeset");
        let style = crate::theme::document_markdown_settings_at(16.0).style;
        let paragraphs: Vec<&markdown::Text> = doc.blocks[0]
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Paragraph(text) => Some(text),
                _ => None,
            })
            .collect();
        let written = |text: &markdown::Text| formula::as_written(&words(text)).into_owned();
        assert_eq!(written(paragraphs[0]), "Let $x^2$ be, and $x^2$ again:");
        assert_eq!(written(paragraphs[1]), "$$\\int_0^1 f$$");
        assert_eq!(written(paragraphs[2]), "$$a \\\\ b$$");
        let last = paragraphs.last().expect("the prices");
        assert_eq!(words(last), "It costs $5 or $10, and $c$ is code.");
        // A file with none has none to wait for.
        let plain = parse("No formula, only $5.\n", "notes.md");
        assert!(plain.math.is_empty() && plain.math_done.get());
        // In a link's words a formula is in the link.
        let doc = parse("[On $x$](https://example.com/x), then $y$.\n", "notes.md");
        let read: Vec<&str> = doc.math.iter().map(|math| math.tex.as_str()).collect();
        assert_eq!(read, ["x", "y"]);
        let Item::Paragraph(text) = &doc.blocks[0].items[0] else {
            panic!("{:#?}", doc.blocks[0].items[0]);
        };
        let spans = text.spans(style);
        assert_eq!(formula::as_written(&spans[0].text), "On $x$");
        assert_eq!(spans[0].link.as_deref(), Some("https://example.com/x"));
        assert_eq!(formula::as_written(&spans[1].text), ", then $y$.");
        assert_eq!(spans[1].link, None);
    }

    /// The formulas of `source`, in the order they are met: each one's TeX,
    /// and whether it is in a line.
    fn maths(source: &str) -> Vec<(String, bool)> {
        parse(source, "notes.md")
            .math
            .into_iter()
            .map(|formula| (formula.tex, formula.inline))
            .collect()
    }

    /// A formula is found in a table's cell, in a quote and in a list. In a
    /// table a bar in it is written `\\|`, and one that asks for a line of its
    /// own gets none.
    #[test]
    fn formulas_are_found_wherever_words_are() {
        let found = maths(
            "| a |\n| --- |\n| $P(x \\| y)$ and $$z$$ |\n\n> $q$\n> $$\n> r\n> $$\n\n- $l$\n",
        );
        let found: Vec<(&str, bool)> = found.iter().map(|(tex, i)| (tex.as_str(), *i)).collect();
        assert_eq!(
            found,
            [
                ("P(x | y)", true),
                ("z", true),
                ("q", true),
                ("r", false),
                ("l", true)
            ]
        );
    }

    /// A formula's lines are its own, whatever markdown would make of them: a
    /// list of a minus, a quote of a `>`, a heading of a `=` under a line. So
    /// are those of an environment, which needs no dollars. The comma after
    /// one is set in it. A blank line in one ends it, as GitHub reads it.
    #[test]
    fn the_lines_of_a_formula_are_read_whole() {
        for (source, tex) in [
            ("$$\na = b\n- c\n$$\n", "a = b - c"),
            ("$$\na\n+ b\n$$,\n", "a + b ,"),
            ("$$\nx\n> 0\n$$\n", "x > 0"),
            ("$$\na\n=\nb\n$$\n", "a = b"),
            ("$$\na \\\\\n1. b\n$$\n", "a \\\\ 1. b"),
            ("> $$\n> a\n> - b\n> $$\n", "a - b"),
            ("- So\n\n  $$\n  a\n  - b\n  $$\n", "a - b"),
            ("So $$a$$, and\n", "a,"),
            (
                "So\n\\begin{align}\na &= b \\\\\n- c\n\\end{align}.\nthen\n",
                "\\begin{align} a &= b \\\\ - c .\\end{align}",
            ),
        ] {
            assert_eq!(maths(source), [(tex.into(), false)], "{source}");
        }
        for none in [
            "$$\na\n\n- b\n$$\n",
            "```\n$$\n- a\n$$\n```\n",
            "    \\begin{align}\n    a\n    \\end{align}\n",
            "Write \\begin{align} and \\end{align}.\n",
            "\\begin{itemize}\n\\item a\n\\end{itemize}\n",
        ] {
            assert_eq!(maths(none), [], "{none}");
        }
        // What is round it is as it was.
        let doc = parse("# So\n\n$$\na\n- b\n$$\n\n- one\n- two\n", "notes.md");
        match &doc.blocks[0].items[..] {
            [
                Item::Heading(..),
                Item::Paragraph(_),
                Item::List { bullets, .. },
            ] => {
                assert_eq!(bullets.len(), 2);
            }
            other => panic!("{other:#?}"),
        }
    }

    /// A formula in a block of HTML is read as one in the words round it is,
    /// a centred one centred. A link in angle brackets there is a link, where
    /// it was taken for a tag and was gone.
    #[test]
    fn formulas_in_html_are_read() {
        let doc = parse(
            "<p align=\"center\">$E = mc^2$, for $5 or $10</p>\n\n\
             <div>$$x\\,y$$.</div>\n\n<p>See <https://example.com>.</p>\n",
            "notes.md",
        );
        let read: Vec<String> = doc.math.iter().map(Formula::written).collect();
        assert_eq!(read, ["$E = mc^2$", "$$x\\,y.$$"]);
        assert!(doc.blocks[0].centered);
        let Some(Item::Paragraph(text)) = doc.blocks[0].items.first() else {
            panic!("{:#?}", doc.blocks[0].items);
        };
        assert_eq!(
            formula::as_written(&words(text)),
            "$E = mc^2$, for $5 or $10"
        );
        let Some(Item::Paragraph(text)) = doc.blocks[1].items.last() else {
            panic!("{:#?}", doc.blocks[1].items);
        };
        assert_eq!(link_in(text).as_deref(), Some("https://example.com"));
    }

    /// The address of the first link in `text`.
    fn link_in(text: &markdown::Text) -> Option<String> {
        let style = crate::theme::document_markdown_settings_at(16.0).style;
        text.spans(style).iter().find_map(|span| span.link.clone())
    }

    /// An answer kept in a file has its formulas in LaTeX's brackets, and is
    /// read in them, in its HTML too.
    #[test]
    fn an_answer_kept_in_a_file_is_read_in_its_brackets() {
        let kept = "Let \\(x\\) be:\n\n\\[\n\\frac{x}{2}\n\\]\n\n<p>\\(z\\)</p>\n";
        let mut found = maths(kept);
        found.sort();
        assert_eq!(
            found,
            [
                ("\\frac{x}{2}".into(), false),
                ("x".into(), true),
                ("z".into(), true)
            ]
        );
        let doc = parse(kept, "notes.md");
        let Some(Item::Paragraph(text)) = doc.blocks[0].items.last() else {
            panic!("{:#?}", doc.blocks[0].items);
        };
        assert_eq!(words(text), Formula::new("z", true).word());
        assert_eq!(maths("Run irb \\(interactive Ruby\\).\n"), []);
    }

    /// Two prices are none, however close they stand; TeX in backticks inside
    /// its dollars, as GitHub has it written where markdown would read it, is
    /// one.
    #[test]
    fn what_is_between_two_dollars_is_not_always_a_formula() {
        for none in [
            "It is $5/$10 a seat.",
            "From $1,000-$2,000.",
            "Pay $10, or `$c$`.",
            "It was 5$, now 6$.",
        ] {
            assert_eq!(maths(none), [], "{none}");
        }
        assert_eq!(
            maths("So $`a_1 * b_2`$ it is."),
            [("a_1 * b_2".into(), true)]
        );
        // A link whose words hold one of them is a link still.
        for source in [
            "_$data_: support [$data references](#a).",
            "[It costs $5](#a), or 6$.",
        ] {
            assert_eq!(maths(source), [], "{source}");
            let doc = parse(source, "notes.md");
            let Item::Paragraph(text) = &doc.blocks[0].items[0] else {
                panic!("{:#?}", doc.blocks[0].items);
            };
            assert_eq!(link_in(text).as_deref(), Some("#a"), "{source}");
        }
    }

    /// A relative link is read from the file's folder, one from the top
    /// from the project's; a web address, an anchor, and one out of the
    /// project are as written. A picture out of the project, or on the
    /// web, is no file of it.
    #[test]
    fn links_and_pictures_are_read_from_the_files_folder() {
        assert_eq!(resolve_link("docs/", "guide.md"), "docs/guide.md");
        assert_eq!(resolve_link("docs/", "../LICENSE"), "LICENSE");
        assert_eq!(resolve_link("docs/", "./api.md#L4"), "docs/api.md#L4");
        assert_eq!(resolve_link("docs/", "/src/lib.rs"), "src/lib.rs");
        assert_eq!(resolve_link("", "https://x.dev/a"), "https://x.dev/a");
        assert_eq!(resolve_link("docs/", "#install"), "#install");
        assert_eq!(resolve_link("", "../../etc/passwd"), "../../etc/passwd");
        assert_eq!(
            picture_in_project("docs/", "img/a.png?raw=true"),
            Some("docs/img/a.png".into())
        );
        assert_eq!(
            picture_in_project("", "/assets/logo.svg"),
            Some("assets/logo.svg".into())
        );
        assert_eq!(picture_in_project("", "../outside.png"), None);
        assert_eq!(picture_in_project("", "https://x.dev/a.png"), None);
        assert_eq!(picture_in_project("", "data:image/png;base64,AAAA"), None);
    }

    /// A PNG's head, all that is read of one here.
    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut file = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        file.extend(width.to_be_bytes());
        file.extend(height.to_be_bytes());
        file.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
        file
    }

    /// A picture drawn over is another picture: the renderer keeps what it
    /// drew by the picture's id, and a README went on showing its old button
    /// after the file was drawn anew under the same name. One left as it was
    /// is the same picture however often the document is read again, so it
    /// does not blink at every edit of the text.
    #[test]
    fn a_picture_is_read_again_once_its_file_has_changed() {
        let dir = crate::app::tests::test_dir("mddoc-pictures");
        std::fs::create_dir_all(&dir).unwrap();
        let (button, shot) = (dir.join("button.svg"), dir.join("shot.png"));
        std::fs::write(&button, "<svg fill='red'/>").unwrap();
        std::fs::write(&shot, png(40, 20)).unwrap();
        let svg = |doc: &Doc| match doc.drawing(&button) {
            Some(Drawing::Svg(handle)) => handle.id(),
            other => panic!("{other:?}"),
        };
        let raster = |doc: &Doc| match doc.drawing(&shot) {
            Some(Drawing::Raster {
                handle,
                width,
                height,
                ..
            }) => (handle.id(), width, height),
            other => panic!("{other:?}"),
        };
        let doc = parse("![](button.svg) ![](shot.png)", "README.md");
        let (was_svg, was_raster) = (svg(&doc), raster(&doc));
        assert_eq!((was_raster.1, was_raster.2), (40.0, 20.0));
        // As they were: the same, in the document read again too.
        let again = parse("# New words\n\n![](button.svg) ![](shot.png)", "README.md");
        for doc in [&doc, &again] {
            assert_eq!(svg(doc), was_svg);
            assert_eq!(raster(doc), was_raster);
        }
        // Drawn over, the SVG as long as it was.
        let later = SystemTime::now() + std::time::Duration::from_secs(5);
        for (path, bytes) in [
            (&button, b"<svg fill='tan'/>".to_vec()),
            (&shot, png(80, 20)),
        ] {
            std::fs::write(path, bytes).unwrap();
            let file = std::fs::File::options().write(true).open(path).unwrap();
            file.set_modified(later).unwrap();
        }
        assert_ne!(svg(&doc), was_svg);
        let now = raster(&doc);
        assert_ne!(now.0, was_raster.0);
        assert_eq!((now.1, now.2), (80.0, 20.0));
        // Half written, it is no picture; whole again, it is one. Gone, it
        // is none.
        std::fs::write(&shot, b"\x89PNG").unwrap();
        assert!(doc.drawing(&shot).is_none());
        std::fs::write(&shot, png(10, 10)).unwrap();
        assert_eq!(raster(&doc).1, 10.0);
        std::fs::remove_file(&shot).unwrap();
        assert!(doc.drawing(&shot).is_none());
    }

    /// A `<picture>` shows its `<source>` for the page's light or dark, as
    /// GitHub does, and its `<img>` where it has none: for one the dark page
    /// drew the light page's, black on black. Its picture's link, words and
    /// width are the `<img>`'s.
    #[test]
    fn a_picture_for_a_dark_page_is_shown_on_one() {
        let line = "<a href=\"https://x.dev/get\"><picture><source \
                    media=\"(prefers-color-scheme: dark)\" srcset=\"get.dark.svg\">\
                    <img alt=\"Get\" src=\"get.svg\" width=\"90\"></picture></a>\n";
        let block = "<p align=\"center\">\n  <picture>\n    \
                     <source media=\"(min-width: 600px)\" srcset=\"wide.png\">\n    \
                     <source media=\"(Prefers-Color-Scheme:Dark)\" \
                     srcset=\"https://x.dev/d.png 1x, https://x.dev/d2.png 2x\">\n    \
                     <source media=\"(prefers-color-scheme: light)\" srcset=\"l.png\">\n    \
                     <img src=\"https://x.dev/any.png\">\n  </picture>\n</p>\n";
        let doc = parse(&format!("{line}\n{block}\n![](after.png)\n"), "README.md");
        let mut urls = Vec::new();
        for item in doc.blocks.iter().flat_map(|b| &b.items) {
            if let Item::Image { url, .. } = item {
                urls.push(url.as_str());
            }
        }
        assert_eq!(urls, ["get.svg", "https://x.dev/any.png", "after.png"]);
        assert_eq!(doc.widths.get("get.svg"), Some(&90.0));
        let shown = |light| {
            urls.iter()
                .map(|url| doc.shown(url, light))
                .collect::<Vec<_>>()
        };
        assert_eq!(shown(true), ["get.svg", "l.png", "after.png"]);
        assert_eq!(
            shown(false),
            ["get.dark.svg", "https://x.dev/d.png", "after.png"]
        );
        // What either page shows is downloaded, and not what neither does.
        assert_eq!(doc.web, ["https://x.dev/d.png"]);
        // A `<source>` in no `<picture>` — a video's — is none of it.
        let doc = parse(
            "<source media=\"(prefers-color-scheme: dark)\" srcset=\"v.png\">\n\n\
             <img src=\"a.png\">\n",
            "README.md",
        );
        assert_eq!(doc.shown("a.png", false), "a.png");
    }

    /// What each of `doc`'s items says, for a test to read: a paragraph's
    /// or a heading's words as they are shown, and of the others what they
    /// are.
    fn said(doc: &Doc) -> Vec<String> {
        let one = |item: &Item| match item {
            Item::Heading(_, text) | Item::Paragraph(text) => words(text),
            Item::List { .. } => "a list".to_string(),
            Item::CodeBlock { code, .. } => format!("code {}", code.trim()),
            Item::Image { url, .. } => format!("picture {url}"),
            Item::Quote(_) => "a quote".to_string(),
            Item::Alert { .. } => "a note".to_string(),
            Item::Rule => "a rule".to_string(),
            Item::Table { .. } => "a table".to_string(),
        };
        doc.blocks.iter().flat_map(|b| &b.items).map(one).collect()
    }

    /// The folds of `doc`: what heads each, the item after the last it
    /// hides, whether it is a `<details>`, and whether the file has it open.
    fn folds(doc: &Doc) -> Vec<(usize, usize, bool, bool)> {
        let one = |f: &Fold| (f.head, f.end, f.details, f.open);
        doc.folds.iter().map(one).collect()
    }

    /// A `<details>` folds under its summary, closed till it is opened
    /// unless the file has it `open`: all of one was always shown, under a
    /// summary set in bold. The marks it is read by are no words of the page.
    #[test]
    fn a_details_folds_under_its_summary() {
        let source = "Before.\n\n<details>\n<summary>More <b>here</b></summary>\n\nHidden words.\n\n- a\n\n</details>\n\nAfter.\n";
        let doc = parse(source, "README.md");
        assert_eq!(
            said(&doc),
            ["Before.", "More here", "Hidden words.", "a list", "After."]
        );
        assert_eq!(folds(&doc), [(1, 4, true, false)]);
        let key = doc.folds[0].key;
        assert_eq!(doc.fold_at(1).map(|f| f.key), Some(key));
        assert!(doc.fold_at(2).is_none());
        let (as_written, turned) = (HashSet::new(), HashSet::from([key]));
        assert_eq!(doc.hidden(&as_written), [false, false, true, true, false]);
        assert_eq!(doc.hidden(&turned), [false; 5]);
        // Where each is written: the summary where its `<details>` is,
        // the line that heads the fold in the file's text.
        assert_eq!(doc.line_of(1), 3);
        assert_eq!(doc.line_of(2), 6);
        assert_eq!(doc.line_of(4), 12);

        // One the file has open, and one with no summary of its own.
        let doc = parse("<details open>\nShown.\n</details>\n", "README.md");
        assert_eq!(said(&doc), ["Details", "Shown."]);
        assert_eq!(folds(&doc), [(0, 2, true, true)]);
        assert_eq!(doc.hidden(&as_written), [false, false]);
        assert_eq!(
            doc.hidden(&HashSet::from([doc.folds[0].key])),
            [false, true]
        );

        // One in another; and a heading for a summary heads no section too.
        let source = "<details>\n<summary>\n\n### Out\n\n</summary>\n\nfirst\n\n<details>\n<summary>In</summary>\n\nsecond\n\n</details>\n\n</details>\n\nlast\n";
        let doc = parse(source, "README.md");
        assert_eq!(said(&doc), ["Out", "first", "In", "second", "last"]);
        assert_eq!(folds(&doc), [(0, 4, true, false), (2, 4, true, false)]);
        let (out, inner) = (doc.folds[0].key, doc.folds[1].key);
        assert_eq!(
            doc.hidden(&HashSet::from([out])),
            [false, false, false, true, false]
        );
        assert_eq!(doc.closed_over(3, &as_written), [out, inner]);
        assert_eq!(doc.shown_for(3, &as_written), 0);
        assert_eq!(doc.shown_for(3, &HashSet::from([out])), 2);

        // One with no summary that begins with another has what stands for
        // its summary before that.
        let doc = parse(
            "<details>\n<details>\n<summary>In</summary>\n\nwords\n\n</details>\n</details>\n",
            "README.md",
        );
        assert_eq!(said(&doc), ["Details", "In", "words"]);
        assert_eq!(folds(&doc), [(0, 3, true, false), (1, 3, true, false)]);

        // Two with the same summary are known apart, and each is known the
        // same with other words before it.
        let twice = "<details><summary>More</summary>\n\na\n\n</details>\n\n<details><summary>More</summary>\n\nb\n\n</details>\n";
        let doc = parse(twice, "README.md");
        let keys: Vec<u64> = doc.folds.iter().map(|f| f.key).collect();
        assert_eq!(keys.len(), 2);
        assert_ne!(keys[0], keys[1]);
        let later = parse(&format!("New words.\n\n{twice}"), "README.md");
        assert_eq!(later.folds.iter().map(|f| f.key).collect::<Vec<_>>(), keys);

        let private = |c: char| ('\u{10F100}'..='\u{10F1FF}').contains(&c);
        for page in [source, twice] {
            let words = said(&parse(page, "README.md")).concat();
            assert!(!words.contains(private), "{words:?}");
        }
    }

    /// A section folds under its heading, up to the next of its level or
    /// above, open as the file has it; a heading with nothing under it
    /// folds nothing. It is known by its heading's name.
    #[test]
    fn a_section_folds_under_its_heading() {
        let source = "# T\n\nintro\n\n## A\n\na\n\n### B\n\nb\n\n## C\n\n## D\n\nd\n";
        let doc = parse(source, "README.md");
        assert_eq!(
            said(&doc),
            ["T", "intro", "A", "a", "B", "b", "C", "D", "d"]
        );
        assert_eq!(
            folds(&doc),
            [
                (0, 9, false, true),
                (2, 6, false, true),
                (4, 6, false, true),
                (7, 9, false, true),
            ]
        );
        let (t, a) = (doc.folds[0].key, doc.folds[1].key);
        let as_written = HashSet::new();
        assert_eq!(doc.hidden(&as_written), [false; 9]);
        let turned = HashSet::from([a]);
        assert_eq!(
            doc.hidden(&turned),
            [false, false, false, true, true, true, false, false, false]
        );
        // What a jump into it opens, and what stands for it till then.
        assert_eq!(doc.closed_over(5, &turned), [a]);
        assert_eq!(doc.closed_over(2, &turned), [] as [u64; 0]);
        assert_eq!(doc.shown_for(5, &turned), 2);
        assert_eq!(doc.shown_for(7, &turned), 7);
        assert_eq!(doc.shown_for(5, &HashSet::from([a, t])), 0);

        let later = parse(&format!("New words.\n\n{source}"), "README.md");
        assert_eq!(later.fold_at(3).map(|f| f.key), Some(a));

        // A section in a `<details>` ends with it, and one before it is not
        // ended by a heading in it.
        let source = "## Out\n\ntext\n\n<details>\n<summary>S</summary>\n\n# In\n\nbody\n\n</details>\n\nafter\n";
        let doc = parse(source, "README.md");
        assert_eq!(said(&doc), ["Out", "text", "S", "In", "body", "after"]);
        assert_eq!(
            folds(&doc),
            [
                (0, 6, false, true),
                (2, 5, true, false),
                (3, 5, false, true)
            ]
        );
    }

    /// A footnote's reference is its number, set high and a link to the
    /// note, and the notes are listed at the page's end in the order they
    /// are first referred to, each with a way back: a page showed `[^1]`
    /// and the note where it was written.
    #[test]
    fn footnotes_are_numbered_and_listed_at_the_end() {
        let source = "One[^a] two[^b] one again[^a].\n\n[^b]: Second.\n[^a]: First.\n\n    More of it.\n[^c]: Not referred to.\n\nLast words.\n";
        let doc = parse(source, "README.md");
        assert_eq!(
            said(&doc),
            [
                "One1 two2 one again1.",
                "Last words.",
                "a rule",
                "a list",
                "a list"
            ]
        );
        let style = crate::theme::document_markdown_settings_at(16.0).style;
        let Item::Paragraph(first) = &doc.blocks[0].items[0] else {
            panic!("{:?}", doc.blocks[0].items[0]);
        };
        let referred: Vec<(String, String, Option<iced::font::Stretch>)> = first
            .spans(style)
            .iter()
            .filter_map(|s| {
                let stretch = s.font.map(|f| f.stretch);
                Some((s.text.to_string(), s.link.clone()?, stretch))
            })
            .collect();
        let high = Some(markdown::HIGH_STRETCH);
        assert_eq!(
            referred,
            [
                ("1".to_string(), "#fn-1".to_string(), high),
                ("2".to_string(), "#fn-2".to_string(), high),
                ("1".to_string(), "#fn-1".to_string(), high),
            ]
        );
        // Each note is where a link to it goes, and its reference where
        // the way back does.
        assert_eq!(doc.named("fn-1"), Some(3));
        assert_eq!(doc.named("fn-2"), Some(4));
        assert_eq!(doc.named("fnref-1"), Some(0));
        assert_eq!(doc.named("fnref-2"), Some(0));
        let items: Vec<&Item> = doc.blocks.iter().flat_map(|b| &b.items).collect();
        let note = |item: &Item| -> (Option<u64>, Vec<String>, Vec<String>) {
            let Item::List { start, bullets } = item else {
                panic!("{item:?}");
            };
            let [Bullet::Point { items }] = &bullets[..] else {
                panic!("{bullets:?}");
            };
            let mut told = Vec::new();
            let mut back = Vec::new();
            for item in items {
                let Item::Paragraph(text) = item else {
                    panic!("{item:?}");
                };
                told.push(words(text));
                back.extend(text.spans(style).iter().filter_map(|s| s.link.clone()));
            }
            (*start, told, back)
        };
        let (number, told, back) = note(items[3]);
        assert_eq!(number, Some(1));
        assert_eq!(told, ["First.", "More of it. \u{21a9}"]);
        assert_eq!(back, ["#fnref-1"]);
        let (number, told, back) = note(items[4]);
        assert_eq!(number, Some(2));
        assert_eq!(told, ["Second. \u{21a9}"]);
        assert_eq!(back, ["#fnref-2"]);
        // Each is known by the line it is written at.
        assert_eq!(doc.line_of(3), 4);
        assert_eq!(doc.line_of(4), 3);

        // A page with no reference has no list, and no rule.
        let doc = parse("Words.\n\n[^a]: Never referred to.\n", "README.md");
        assert_eq!(said(&doc), ["Words."]);
    }

    /// A table written in HTML is a table: its rows were set one cell
    /// under another, as paragraphs. Its head is what `<th>` says, in bold,
    /// or its first row as it is; a column is set as its cells ask.
    #[test]
    fn a_table_in_html_is_read_as_a_table() {
        let cell = |items: &[Item]| -> String {
            let one = |item: &Item| match item {
                Item::Paragraph(text) => words(text),
                other => format!("{other:?}"),
            };
            items.iter().map(one).collect::<Vec<_>>().join(" / ")
        };
        let read = |source: &str| -> (Vec<String>, Vec<Vec<String>>, Vec<Alignment>, bool) {
            let doc = parse(source, "README.md");
            let items: Vec<&Item> = doc.blocks.iter().flat_map(|b| &b.items).collect();
            let Some(Item::Table { columns, rows }) = items.first() else {
                panic!("{items:?}");
            };
            let style = crate::theme::document_markdown_settings_at(16.0).style;
            let bold = columns.iter().all(|column| match &column.header[..] {
                [Item::Paragraph(text)] => text
                    .spans(style)
                    .iter()
                    .all(|s| s.font.map(|f| f.weight) == Some(iced::font::Weight::Bold)),
                _ => false,
            });
            (
                columns.iter().map(|c| cell(&c.header)).collect(),
                rows.iter()
                    .map(|row| row.cells.iter().map(|c| cell(c)).collect())
                    .collect(),
                columns.iter().map(|c| c.alignment).collect(),
                bold,
            )
        };
        let source = "<table>\n<thead><tr><th>Name</th><th align=\"right\">Stars</th></tr></thead>\n<tbody>\n<tr><td>clew</td><td>5</td></tr>\n<tr><td><i>other</i></td><td>12,000</td></tr>\n</tbody>\n</table>\n\nAfter.\n";
        let (head, rows, set, bold) = read(source);
        assert_eq!(head, ["Name", "Stars"]);
        assert_eq!(rows, [["clew", "5"], ["other", "12,000"]]);
        assert!(matches!(set[..], [Alignment::None, Alignment::Right]));
        assert!(bold, "a head's cells");
        assert_eq!(said(&parse(source, "README.md")), ["a table", "After."]);

        // One with no head: its first row heads it, as it is written.
        let (head, rows, set, bold) = read(
            "<table><tr><td align=\"center\">a</td><td>b</td></tr><tr><td>c</td><td>d</td></tr></table>\n",
        );
        assert_eq!(head, ["a", "b"]);
        assert_eq!(rows, [["c", "d"]]);
        assert!(matches!(set[..], [Alignment::Center, Alignment::None]));
        assert!(!bold);

        // Markdown in a cell, between blank lines, is read as markdown.
        let (head, rows, ..) = read(
            "<table>\n<tr>\n<td>\n\n**Bold** and `code`\n\n</td>\n<td>plain</td>\n</tr>\n<tr><td>x</td><td>y</td></tr>\n</table>\n",
        );
        assert_eq!(head, ["Bold and code", "plain"]);
        assert_eq!(rows, [["x", "y"]]);
    }

    /// An emoji's name between colons is the emoji, as on GitHub, in words
    /// and in HTML; in code it is what is written, and so is a name that is
    /// none.
    #[test]
    fn an_emojis_name_is_the_emoji() {
        let source = ":rocket: ships, `:rocket:` stays, :nosuchname: too, at 12:30:45.\n\n<p>:tada: in HTML</p>\n\n```\n:rocket:\n```\n";
        assert_eq!(
            said(&parse(source, "README.md")),
            [
                "\u{1f680} ships, :rocket: stays, :nosuchname: too, at 12:30:45.",
                "\u{1f389} in HTML",
                "code :rocket:",
            ]
        );
    }

    /// A quote that names its kind is a note of that kind (`> [!NOTE]`),
    /// its first line read and not shown; any other quote is a quote.
    #[test]
    fn a_quote_that_names_its_kind_is_a_note() {
        use markdown::BlockQuoteKind as Kind;
        let kinds = [
            ("NOTE", Kind::Note),
            ("TIP", Kind::Tip),
            ("IMPORTANT", Kind::Important),
            ("WARNING", Kind::Warning),
            ("CAUTION", Kind::Caution),
        ];
        for (name, kind) in kinds {
            let doc = parse(&format!("> [!{name}]\n> Take *care*.\n"), "README.md");
            match &doc.blocks[0].items[..] {
                [Item::Alert { kind: read, items }] => {
                    assert!(*read == kind, "{name}: {read:?}");
                    match &items[..] {
                        [Item::Paragraph(text)] => assert_eq!(words(text), "Take care."),
                        other => panic!("{name}: {other:?}"),
                    }
                }
                other => panic!("{name}: {other:?}"),
            }
        }
        for plain in ["> Take care.\n", "> [!NOSUCH]\n> Take care.\n"] {
            let doc = parse(plain, "README.md");
            assert!(
                matches!(&doc.blocks[0].items[..], [Item::Quote(_)]),
                "{plain:?}: {:?}",
                doc.blocks[0].items
            );
        }
    }

    /// An address written bare is a link, as GitHub makes it one: up to the
    /// point or bracket after it that is the sentence's, and to the Chinese
    /// written against it. One in code is code, and a link that names its
    /// address is not linked twice.
    #[test]
    fn an_address_written_bare_is_a_link() {
        let source = "See https://example.com/a_b(c), (http://b.org/x) and www.example.org. Not `https://in.code`, [named](https://x.dev) or awww.x.org; \u{89c1}https://example.com/\u{8def}\u{5f84}\u{3002}\n";
        let doc = parse(source, "README.md");
        let [Item::Paragraph(text)] = &doc.blocks[0].items[..] else {
            panic!("{:?}", doc.blocks[0].items);
        };
        let style = crate::theme::document_markdown_settings_at(16.0).style;
        let spans = text.spans(style);
        let links: Vec<(&str, &str)> = spans
            .iter()
            .filter_map(|s| Some((&*s.text, s.link.as_deref()?)))
            .collect();
        assert_eq!(
            links,
            [
                ("https://example.com/a_b(c)", "https://example.com/a_b(c)"),
                ("http://b.org/x", "http://b.org/x"),
                ("www.example.org", "http://www.example.org"),
                ("named", "https://x.dev"),
                ("https://example.com/", "https://example.com/"),
            ]
        );
        assert_eq!(
            words(text),
            source
                .trim_end()
                .replace('`', "")
                .replace("[named](https://x.dev)", "named")
        );
    }

    /// A block fenced as `mermaid` is a diagram to draw, known by the key
    /// its drawing is kept under; one drawn twice in a page is drawn once.
    #[test]
    fn a_block_fenced_as_mermaid_is_a_diagram() {
        for info in ["mermaid", "Mermaid", "mermaid {init}", "mermaid,x"] {
            assert!(fence_is_mermaid(info), "{info}");
        }
        for info in ["", "mermaidx", "rust", "text mermaid"] {
            assert!(!fence_is_mermaid(info), "{info}");
        }
        let chart = "graph LR\n  A --> B\n";
        let source = format!(
            "```mermaid\n{chart}```\n\n- In a list:\n\n  ```Mermaid\n  graph TD\n    C --> D\n  ```\n\n```rust\nfn main() {{}}\n```\n\n```mermaid\n{chart}```\n"
        );
        let doc = parse(&source, "README.md");
        let read: Vec<&str> = doc.diagrams.iter().map(|(_, text)| text.trim()).collect();
        assert_eq!(read, ["graph LR\n  A --> B", "graph TD\n  C --> D"]);
        for (key, text) in &doc.diagrams {
            assert_eq!(*key, crate::ai::richmd::mermaid_key(text));
        }
        assert!(
            parse("```rust\nfn main() {}\n```\n", "README.md")
                .diagrams
                .is_empty()
        );
    }

    /// What HTML sets apart is set apart: `<sub>` low and `<sup>` high,
    /// `<mark>` washed, `<u>` and `<ins>` underlined. Each read as the words
    /// round it.
    #[test]
    fn what_html_sets_apart_is_set_apart() {
        let doc = parse(
            "H<sub>2</sub>O, x<sup>2</sup>, <mark>marked</mark>, <u>under</u> and <ins>in</ins>; **<mark>both</mark>**.\n",
            "README.md",
        );
        let [Item::Paragraph(text)] = &doc.blocks[0].items[..] else {
            panic!("{:?}", doc.blocks[0].items);
        };
        assert_eq!(words(text), "H2O, x2, marked, under and in; both.");
        let style = crate::theme::document_markdown_settings_at(16.0).style;
        let spans = text.spans(style);
        let set: Vec<(&str, Option<iced::font::Stretch>, bool, bool)> = spans
            .iter()
            .map(|s| {
                let stretch = s.font.map(|f| f.stretch);
                let plain = stretch == Some(iced::font::Stretch::Normal);
                let stretch = stretch.filter(|_| !plain);
                (&*s.text, stretch, s.highlight.is_some(), s.underline)
            })
            .collect();
        let (low, high) = (Some(markdown::LOW_STRETCH), Some(markdown::HIGH_STRETCH));
        assert_eq!(
            set,
            [
                ("H", None, false, false),
                ("2", low, false, false),
                ("O, x", None, false, false),
                ("2", high, false, false),
                (", ", None, false, false),
                ("marked", None, true, false),
                (", ", None, false, false),
                ("under", None, false, true),
                (" and ", None, false, false),
                ("in", None, false, true),
                ("; ", None, false, false),
                ("both", None, true, false),
                (".", None, false, false),
            ]
        );
        let both = spans.iter().find(|s| s.text == "both").unwrap();
        assert_eq!(both.font.map(|f| f.weight), Some(iced::font::Weight::Bold));
    }
}
