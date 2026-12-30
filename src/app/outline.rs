//! What the file being read is made of, as the Outline lists it: a code
//! file's functions and types, a document's headings, a data file's keys —
//! each to go to, and the one the reader is in lit, followed as they read.
//!
//! Code, data, LaTeX and Typst are listed by their symbols
//! (`clew_core::outline`), a Markdown file by the headings of its page
//! (`editor::mddoc`). Those are no symbols: nothing of them is explained,
//! ticked off or indexed. A notebook has the headings of its text over its
//! cells of code.

use clew_core::outline::{ImplBlock, heading_level};
use clew_core::passages::kind::HEADING;

use crate::app::prelude::*;
use crate::app::{OutlineEntry, outline_entries};
use crate::editor::mddoc;
use crate::editor::viewer::read_at;
use crate::ui::Same;
use crate::*;

/// One part of a file: a row of its outline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Part {
    pub name: String,
    /// Its name as a search reads it.
    lower: String,
    /// What it is, said before its name. A heading says so by itself, and
    /// so does a key.
    pub kind: Option<String>,
    pub tone: Tone,
    /// How deep it is, and in which part.
    pub depth: usize,
    holder: Option<usize>,
    /// Its first line and its last, from 1.
    pub line: usize,
    end: usize,
}

/// How a part's name is set among the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    /// A heading over all the rest.
    Title,
    Plain,
    /// One read after those: a heading further down, the key of a key.
    Quiet,
    /// One with nothing in it, where others of its kind hold something.
    Faint,
}

impl Part {
    fn new(name: String, line: usize, end: usize) -> Part {
        Part {
            lower: name.to_lowercase(),
            name,
            kind: None,
            tone: Tone::Plain,
            depth: 0,
            holder: None,
            line,
            end: end.max(line),
        }
    }
}

/// A file's parts, in the order they are in it.
#[derive(Debug, Clone, Default)]
pub(crate) struct Outline {
    pub parts: Arc<Vec<Part>>,
    /// Whether they have been read: until then there may be some.
    pub read: bool,
    /// Whether a comment over a part is that part's: it is in code.
    commented: bool,
}

/// Where the reader is in an outline.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Here {
    /// The part being read.
    pub part: Option<usize>,
    /// The one its list is kept at: the last to have begun there. Between
    /// two methods the class is what is read, and that may be far above.
    pub row: usize,
}

/// What an [`Outline`] was read of: a file, its text, and how many symbols
/// there are of it, once they are in.
#[derive(Debug, PartialEq)]
pub(crate) struct ReadOf {
    abs: PathBuf,
    text: Same<String>,
    symbols: Option<usize>,
}

/// The Outline view, as the reader has it.
#[derive(Debug, Default)]
pub struct OutlineView {
    /// What is typed in its search.
    pub query: String,
    /// The file it lists.
    of: Option<PathBuf>,
    /// How far down its list is, and where that is being scrolled to: only
    /// the rows near the two are built.
    pub scroll: f32,
    pub goes_to: Option<f32>,
    /// The row last kept in view.
    kept: Option<usize>,
    /// The part last gone to from it, and the caret that put: of two that
    /// begin on one line, the one pressed is the one read.
    gone_to: Option<(usize, Option<(usize, usize)>)>,
}

/// Headings, each in the last one before it of a higher level, and what
/// else comes under them.
#[derive(Default)]
struct Headed {
    parts: Vec<Part>,
    /// Those still open, outermost first, each with its level.
    open: Vec<(usize, usize)>,
}

impl Headed {
    fn heading(&mut self, level: usize, mut part: Part) {
        while let Some((_, over)) = self.open.pop_if(|(above, _)| *above >= level) {
            let over = &mut self.parts[over];
            over.end = part.line.saturating_sub(1).max(over.line);
        }
        part.depth = self.open.len();
        part.holder = self.open.last().map(|&(_, over)| over);
        self.open.push((level, self.parts.len()));
        self.parts.push(part);
    }

    fn under(&mut self, mut part: Part) {
        part.depth = self.open.len();
        part.holder = self.open.last().map(|&(_, over)| over);
        self.parts.push(part);
    }

    fn parts(mut self) -> Vec<Part> {
        let headings = self.parts.iter_mut().filter(|part| part.kind.is_none());
        set_tones(headings, true);
        self.parts
    }
}

/// Headings (or a data file's keys) by how deep they are: a title over the
/// rest of them, what is under those, and what is further down.
fn set_tones<'a>(parts: impl Iterator<Item = &'a mut Part>, headings: bool) {
    let parts: Vec<&mut Part> = parts.filter(|part| part.tone == Tone::Plain).collect();
    let over_others = parts.iter().any(|part| part.depth > 0);
    for part in parts {
        part.tone = match (part.depth, headings) {
            (0, true) if over_others => Tone::Title,
            (0, _) | (1, true) => Tone::Plain,
            _ => Tone::Quiet,
        };
    }
}

/// A Markdown file's parts: `doc`'s headings, of a text of `lines` lines.
fn of_headings(doc: &mddoc::Doc, lines: usize) -> Vec<Part> {
    let mut headed = Headed::default();
    for heading in &doc.headings {
        let part = Part::new(heading.words.clone(), doc.line_of(heading.item), lines);
        headed.heading(heading.level, part);
    }
    headed.parts()
}

/// A notebook's parts: the headings of its text, and under each its cells of
/// code, which `symbols` names by their first lines.
fn of_cells(book: &NotebookDoc, symbols: &[Symbol], lines: usize) -> Vec<Part> {
    let mut headed = Headed::default();
    let mut named = symbols.iter().filter(|s| s.kind == "cell").peekable();
    for cell in &book.cells {
        match cell.kind.as_str() {
            "code" => {
                let Some(said) = named.next_if(|s| s.line == cell.proj_line) else {
                    continue;
                };
                if !cell.source.trim().is_empty() {
                    let mut part = Part::new(said.name.clone(), said.line, said.end_line);
                    part.tone = Tone::Quiet;
                    headed.under(part);
                }
            }
            "markdown" => {
                let doc = mddoc::parse(&cell.source, "");
                for heading in &doc.headings {
                    let line = cell.proj_line + doc.line_of(heading.item) - 1;
                    let part = Part::new(heading.words.clone(), line, lines);
                    headed.heading(heading.level, part);
                }
            }
            _ => {}
        }
    }
    headed.parts()
}

/// An HTML page's parts, by its `symbols`: its headings, each of the level
/// its tag on that `text` line says, and under each what else has a name to
/// be gone to by. An element that begins with a heading is that heading's.
fn of_elements<'a>(symbols: &[Symbol], lines: usize, text: impl Fn(usize) -> &'a str) -> Vec<Part> {
    let heads = |s: &&Symbol| s.kind == "section";
    let heading_lines: Vec<usize> = symbols.iter().filter(heads).map(|s| s.line).collect();
    let mut headed = Headed::default();
    for symbol in symbols {
        let mut part = Part::new(symbol.name.clone(), symbol.line, symbol.end_line);
        if heads(&symbol) {
            part.end = lines.max(part.line);
            let level = heading_level(text(symbol.line), &symbol.name);
            headed.heading(level.unwrap_or(1), part);
            continue;
        }
        let begins = symbol.line..=symbol.end_line.min(symbol.line + 1);
        let next = heading_lines.partition_point(|line| line < begins.start());
        if heading_lines
            .get(next)
            .is_some_and(|line| begins.contains(line))
        {
            continue;
        }
        if !heading_lines.is_empty() {
            part.tone = Tone::Quiet;
        }
        headed.under(part);
    }
    headed.parts()
}

/// The parts of a file in `lang` by its `symbols`, each `impl` and the like
/// of `groups` over what is in it.
fn of_symbols(symbols: &[Symbol], groups: &[ImplBlock], lang: Option<&str>) -> Vec<Part> {
    // A stylesheet's rules and a data file's keys say what they are.
    let is_code = lang.is_none_or(highlight::is_code);
    let mut parts: Vec<Part> = Vec::with_capacity(symbols.len() + groups.len());
    // The last part at each depth: what holds the next one down.
    let mut last: Vec<usize> = Vec::new();
    for entry in outline_entries(symbols, groups) {
        let (OutlineEntry::Group { depth, .. } | OutlineEntry::Symbol { depth, .. }) = entry;
        last.truncate(depth);
        let holder = last.last().copied();
        let mut part = match entry {
            OutlineEntry::Group { group, .. } => {
                let block = &groups[group];
                let mut part = Part::new(block.label.clone(), block.line, block.end_line);
                part.kind = Some(block.kind.to_string());
                part.tone = Tone::Faint;
                part
            }
            OutlineEntry::Symbol { index, .. } => {
                let symbol = &symbols[index];
                let mut part = Part::new(symbol.name.clone(), symbol.line, symbol.end_line);
                part.kind = (is_code && symbol.kind != HEADING)
                    .then(|| kind_in(symbol, holder, &parts).to_string());
                part
            }
        };
        part.depth = depth;
        part.holder = holder;
        // A block with something in it is told from one without.
        if let Some(holder) = holder.filter(|&holder| parts[holder].tone == Tone::Faint) {
            parts[holder].tone = Tone::Quiet;
        }
        last.push(parts.len());
        parts.push(part);
    }
    let is_document = lang
        .and_then(highlight::Lang::from_key)
        .is_some_and(highlight::Lang::is_document);
    let is_data = matches!(lang, Some("json" | "yaml" | "toml"));
    if is_document || is_data {
        let unmarked = parts.iter_mut().filter(|part| part.kind.is_none());
        set_tones(unmarked, is_document);
    }
    parts
}

/// What a Blood file names through a type or a namespace
/// (`fn Line.total`, `fn kv.internal.open`, `struct std.rand.Rng`) by that
/// whole name: it stands apart from what it belongs to, so nothing over it
/// in the list says whose it is. `text`: a line's.
fn as_written<'a>(parts: &mut [Part], text: impl Fn(usize) -> &'a str) {
    for part in parts {
        // (Not a namespace, an `impl`, a variant or a test: their names
        // are whole, and a test's title may be anything.)
        let named_by_path = matches!(
            part.kind.as_deref(),
            Some(
                "function"
                    | "method"
                    | "struct"
                    | "enum"
                    | "trait"
                    | "type"
                    | "interface"
                    | "class"
                    | "constant"
            )
        );
        if named_by_path && let Some(name) = clew_core::blood::written_name(text(part.line)) {
            part.name = name.to_string();
        }
    }
}

/// What `symbol`, in the part `holder`, is said to be: a class's function is
/// its method.
fn kind_in<'a>(symbol: &'a Symbol, holder: Option<usize>, parts: &[Part]) -> &'a str {
    if symbol.kind != "function" {
        return &symbol.kind;
    }
    let mut holder = holder;
    while let Some(at) = holder.filter(|&at| parts[at].end < symbol.end_line) {
        holder = parts[at].holder;
    }
    match holder.and_then(|at| parts[at].kind.as_deref()) {
        Some("class" | "struct" | "interface" | "trait") => "method",
        _ => &symbol.kind,
    }
}

/// What begins a line that stands over a part and is that part's: of a
/// comment, of an attribute or a decorator, of a template's parameters.
const OVER_A_PART: [&str; 15] = [
    "//", "/*", "*", "#", "--", "@", "%", ";", "\"\"\"", "'''", "<!--", "{-", "(*", "[", "template",
];
/// The most lines over a part that are looked through for where those begin.
const OVER_AT_MOST: usize = 400;

impl Outline {
    /// Where one who reads line `line` (from 1) is. `text`: a line's.
    fn at<'a>(&self, line: usize, text: impl Fn(usize) -> &'a str) -> Here {
        let parts = &self.parts;
        let begun = parts.partition_point(|part| part.line <= line);
        let last = begun.checked_sub(1);
        let row = last.unwrap_or(0);
        // The innermost that holds the line; of several that begin on it,
        // the first.
        let mut within = last;
        while let Some(at) = within.filter(|&at| parts[at].end < line) {
            within = parts[at].holder;
        }
        if within.is_some_and(|at| parts[at].line == line) {
            let first = parts.partition_point(|part| part.line < line);
            within = Some(first);
        }
        let here = Here { part: within, row };
        if !self.commented {
            return here;
        }
        // Between two parts of it, the comment over the next one is that
        // one's, and the empty lines under the one before are its end: the
        // class was read there, and the list went up to it and back at each
        // method passed.
        let mut before = last.filter(|_| within != last);
        while let Some(at) = before.filter(|&at| parts[at].holder != within) {
            before = parts[at].holder;
        }
        let after = match (before, within) {
            (Some(at), _) => parts[at].end,
            (None, Some(at)) => parts[at].line,
            (None, None) => 0,
        };
        let is_empty = |line: usize| text(line).trim().is_empty();
        if let Some(next) = parts.get(begun).filter(|next| next.holder == within) {
            let from = next.line.saturating_sub(OVER_AT_MOST).max(after + 1);
            let over = (from..next.line).rev().take_while(|&line| !is_empty(line));
            let begins = over.filter(|&line| {
                let text = text(line).trim_start();
                OVER_A_PART.iter().any(|mark| text.starts_with(mark))
            });
            if begins.last().is_some_and(|begins| begins <= line) {
                return Here {
                    part: Some(begun),
                    row: begun,
                };
            }
        }
        match before {
            Some(at) if (after + 1..=line).all(is_empty) => Here {
                part: Some(at),
                row,
            },
            _ => here,
        }
    }

    /// The rows to list for `words`: each part they find, said so, and what
    /// holds those. `None` while nothing is looked for.
    pub(crate) fn found(&self, words: &[String]) -> Option<Vec<(usize, bool)>> {
        if words.is_empty() {
            return None;
        }
        let mut listed = vec![None; self.parts.len()];
        for (at, part) in self.parts.iter().enumerate() {
            if !words.iter().all(|word| part.lower.contains(word.as_str())) {
                continue;
            }
            listed[at] = Some(true);
            let mut holder = part.holder;
            while let Some(at) = holder.filter(|&at| listed[at].is_none()) {
                listed[at] = Some(false);
                holder = self.parts[at].holder;
            }
        }
        let rows = listed.into_iter().enumerate();
        Some(rows.filter_map(|(at, found)| Some((at, found?))).collect())
    }
}

impl App {
    /// The parts of the file being read, if one is.
    pub(crate) fn outline(&self) -> Option<Arc<Outline>> {
        let v = self.active_viewer()?;
        let of = ReadOf {
            abs: v.abs.clone(),
            text: Same(v.source.clone()),
            symbols: v.highlighted.then_some(v.symbols.len()),
        };
        let memo = &self.proj.view_memo.outline;
        // What was listed of it before it was written again.
        let before = memo.held(|of, was| (of.abs == v.abs).then(|| was.clone()));
        Some(memo.get_or(of, || self.read_outline(v, before.flatten())))
    }

    fn read_outline(&self, v: &Viewer, before: Option<Outline>) -> Outline {
        let lines = v.lines.len();
        let all = |parts: Vec<Part>| Outline {
            parts: Arc::new(parts),
            read: true,
            commented: false,
        };
        if let Some(book) = &v.notebook {
            return all(of_cells(book, &v.symbols, lines));
        }
        if let Some(doc) = v.md.as_ref().filter(|_| !v.has_page_made()) {
            return all(of_headings(doc, lines));
        }
        if !v.highlighted && v.lang_key.is_some_and(highlight::has_outline) {
            // Its symbols are on their way: those of its text as it was
            // stand until then.
            return before.unwrap_or_default();
        }
        if v.lang_key == Some("html") {
            let text = |line: usize| v.source_line(line - 1).unwrap_or("");
            return all(of_elements(&v.symbols, lines, text));
        }
        let mut parts = of_symbols(&v.symbols, &self.outline_groups(v), v.lang_key);
        if v.lang_key == Some("blood") {
            let text = |line: usize| v.source_line(line - 1).unwrap_or("");
            as_written(&mut parts, text);
        }
        Outline {
            commented: v.lang_key.is_some_and(highlight::is_code),
            ..all(parts)
        }
    }

    /// Where the reader is in `outline`, that of the file being read.
    pub(crate) fn outline_here(&self, outline: &Outline) -> Here {
        let Some(v) = self.active_viewer() else {
            return Here::default();
        };
        let Some((line, put)) = self.line_read(v, outline) else {
            return Here::default();
        };
        // Gone to from here, and not left since.
        if let Some((part, caret)) = self.proj.outline.gone_to
            && put
            && caret == v.caret
            && outline.parts.get(part).is_some_and(|p| p.line == line)
        {
            return Here {
                part: Some(part),
                row: part,
            };
        }
        // (A place kept of the file as it was may be past its end.)
        let line = line.min(v.line_count().max(1));
        outline.at(line, |line| v.source_line(line - 1).unwrap_or(""))
    }

    /// The line of `v` being read (from 1), and whether the reader put
    /// themself there: the caret's, while that is in view — on a page, which
    /// shows none, until it is scrolled — else the one it is scrolled to
    /// (`viewer::read_at`).
    fn line_read(&self, v: &Viewer, outline: &Outline) -> Option<(usize, bool)> {
        let caret = v.caret.map(|(line, _)| line + 1);
        let put = caret.filter(|_| v.page.at_caret);
        let seen = v.page.seen.get();
        if let Some(doc) = v.shows_page() {
            if let Some(line) = put {
                return Some((line, true));
            }
            let line = doc.line_of(seen.read);
            // One that begins with a picture is read as its title.
            let begun = outline.parts.first().is_some_and(|p| p.line <= line);
            let line = if begun { line } else { doc.line_of(seen.third) };
            return Some((line, false));
        }
        if let Some(book) = v.shows_cells() {
            if let Some(line) = put {
                return Some((line, true));
            }
            let line = book.cells.get(seen.read)?.proj_line;
            let next = book.cells.get(seen.read + 1);
            let next = next.map_or(usize::MAX, |c| c.proj_line);
            // A text is read as what it is headed.
            let first = outline.parts.partition_point(|p| p.line < line);
            let first = outline.parts.get(first).map(|p| p.line);
            let line = first.filter(|&line| line < next).unwrap_or(line);
            return Some((line, false));
        }
        if let Some(data) = v.shows_data() {
            let (line, put) = data.line_read(v.scroll_y, self.line_height())?;
            return Some((line + 1, put));
        }
        let pane = self.proj.active;
        let gone = |line: &usize| self.in_view(pane, &v.abs, line - 1, false) == Some(false);
        if let Some(line) = caret.filter(|line| !gone(line)) {
            return Some((line, true));
        }
        let line_height = self.line_height();
        let down = read_at(v.scroll_y, v.most_scroll(line_height), v.viewport_h);
        let row = ((v.scroll_y + down) / line_height) as usize;
        let row = row.min(v.content_rows().saturating_sub(1));
        Some((v.line_at_row(row) + 1, false))
    }

    /// Whether the Outline is on screen.
    pub(crate) fn outline_shows(&self) -> bool {
        self.show_left_sidebar && self.sidebar == SidebarTab::Outline
    }

    /// The Outline's list while it shows: begun afresh for another file, and
    /// kept where the reader is as they read on. Run after every update, and
    /// where nothing moved a comparison.
    pub(crate) fn sync_outline(&mut self) -> Option<Task<Message>> {
        if !self.outline_shows() {
            // Shown again, its list is at its top.
            let view = &mut self.proj.outline;
            (view.scroll, view.goes_to, view.kept) = (0.0, None, None);
            return None;
        }
        let abs = self.active_viewer().map(|v| &v.abs);
        if self.proj.outline.of.as_ref() != abs {
            self.proj.outline = OutlineView {
                of: abs.cloned(),
                ..OutlineView::default()
            };
        }
        if !self.proj.outline.query.trim().is_empty() {
            // What a search found is read from its top.
            self.proj.outline.kept = None;
            return None;
        }
        let outline = self.outline().filter(|outline| !outline.parts.is_empty())?;
        let row = self.outline_here(&outline).row;
        if self.proj.outline.kept.replace(row) == Some(row) {
            return None;
        }
        let top = row as f32 * ui::TREE_ROW_H;
        self.proj.outline.goes_to = Some(top);
        Some(ui::follow(ui::outline_list_id(), top, top + ui::TREE_ROW_H))
    }

    /// Go to part `at` of the file being read.
    pub(crate) fn outline_go(&mut self, at: usize) -> Task<Message> {
        let line = self.outline().and_then(|o| Some(o.parts.get(at)?.line));
        let Some(line) = line else {
            return Task::none();
        };
        let gone = self.on_outline_jump(line);
        let caret = self.active_viewer().and_then(|v| v.caret);
        // (Its row was pressed, so the list is not moved under the pointer.)
        self.proj.outline.gone_to = Some((at, caret));
        self.proj.outline.kept = Some(at);
        gone
    }

    /// What is typed in the Outline's search.
    pub(crate) fn outline_search(&mut self, query: String) -> Task<Message> {
        self.proj.outline.query = query;
        self.proj.outline.goes_to = None;
        self.proj.outline.scroll = 0.0;
        operation::scroll_to(ui::outline_list_id(), AbsoluteOffset { x: 0.0, y: 0.0 })
    }

    /// Enter in the Outline's search: to the first part it found.
    pub(crate) fn outline_submitted(&mut self) -> Task<Message> {
        let words = ui::search_words(&self.proj.outline.query);
        let found = self.outline().and_then(|outline| outline.found(&words));
        match found.into_iter().flatten().find(|&(_, found)| found) {
            Some((part, _)) => self.outline_go(part),
            None => Task::none(),
        }
    }

    /// The Outline's list is `to` far down.
    pub(crate) fn outline_scrolled(&mut self, to: f32) {
        let near = self.window_height;
        let view = &mut self.proj.outline;
        view.scroll = to;
        view.goes_to.take_if(|at| (*at - to).abs() <= near);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clew_core::outline;

    /// The parts of `text` in `lang`, as a file of it has them.
    fn parts(text: &str, lang: &'static str) -> Vec<Part> {
        let symbols = outline::extract(text, lang);
        let groups = match lang {
            "rust" => outline::rust_impl_blocks(text),
            "rattle" => outline::rattle_impl_blocks(text),
            "haskell" => outline::haskell_instance_blocks(text),
            _ => Vec::new(),
        };
        let lines: Vec<&str> = text.lines().collect();
        match lang {
            "html" => of_elements(&symbols, lines.len(), |line| lines[line - 1]),
            _ => of_symbols(&symbols, &groups, Some(lang)),
        }
    }

    /// Each as `  fn total` (its depth, what it is, its name) and its tone's
    /// first letter.
    fn rows(parts: &[Part]) -> Vec<String> {
        let row = |part: &Part| {
            let kind = part.kind.as_deref().map(ui::short_kind);
            let kind = kind.map_or(String::new(), |kind| format!("{kind} "));
            let tone = format!("{:?}", part.tone);
            format!(
                "{}{kind}{} {}",
                "  ".repeat(part.depth),
                part.name,
                &tone[..1]
            )
        };
        parts.iter().map(row).collect()
    }

    fn of_markdown(text: &str) -> Vec<Part> {
        of_headings(&mddoc::parse(text, ""), text.lines().count())
    }

    const CART: &str = r#"//! A cart.

use std::fmt;

/// One thing.
pub struct Item {
    pub name: String,

    // In cents.
    pub price: u32,
}

impl Item {
    const NONE: u32 = 0;

    /// What it costs.
    ///
    #[must_use]
    pub fn cost(&self) -> u32 {
        self.price
    }


    pub fn free(&self) -> bool {
        self.price == 0
    }
}

impl fmt::Display for Item {}

static MANY: u32 = 1;
fn main() {
    run();
}

run!();
"#;

    /// A type's parts under it, an `impl`'s under that, quieter than the
    /// types, and one with nothing in it fainter still.
    #[test]
    fn a_code_files_parts_say_what_they_are() {
        let listed = rows(&parts(CART, "rust"));
        let expected = [
            "struct Item P",
            "  field name P",
            "  field price P",
            "impl Item Q",
            "  const NONE P",
            "  meth cost P",
            "  meth free P",
            "impl Display for Item F",
            "static MANY P",
            "fn main P",
        ];
        assert_eq!(listed, expected);
    }

    /// A class's function is its method, and a function in that one is none.
    #[test]
    fn a_classs_functions_are_its_methods() {
        let text = "class Shop:\n    def pay(self):\n        def rounded(x):\n            return x\n        return rounded(1)\n\n\ndef open_shop():\n    pass\n";
        assert_eq!(
            rows(&parts(text, "python")),
            [
                "class Shop P",
                "  meth pay P",
                "    fn rounded P",
                "fn open_shop P"
            ]
        );
    }

    /// A Blood function written apart from the type it belongs to is
    /// listed by its whole name, as the code names it; one inside what
    /// holds it by its own, under that.
    #[test]
    fn a_blood_function_is_listed_as_it_is_written() {
        let text = "namespace shop\n\npub struct Line {\n    qty: u64,\n}\n\npub fn Line.total(l: Line) -> u64 { l.qty }\n\npub fn shop.tax.rate(n: u64) -> u64 { n / 10 }\n\nimpl Priced for Line {\n    fn price(l: Self) -> u64 { l.qty }\n}\n\npub fn plain() -> u64 { 1 }\n";
        let lines: Vec<&str> = text.lines().collect();
        let mut parts = parts(text, "blood");
        as_written(&mut parts, |line| lines[line - 1]);
        assert_eq!(
            rows(&parts),
            [
                "mod shop P",
                "struct Line P",
                "meth Line.total P",
                "fn shop.tax.rate P",
                "impl Priced for Line P",
                "  meth price P",
                "fn plain P"
            ]
        );
        // A type or a constant named through a path too, as Blood's own
        // library names them under one `namespace std;` — and past the
        // attributes on a declaration's line.
        let text = "namespace std;\n\npub struct std.rand.Rng {\n    state: u64,\n}\n\npriv enum RunError.Kind { Soft }\n\npub const std.u64.MAX: u64 = 9;\n\n@inline pub fn std.rand.Rng.next(r: std.rand.Rng) -> u64 { r.state }\n\ntest \"fn A.b is no name\" { }\n";
        let lines: Vec<&str> = text.lines().collect();
        let mut by_path = self::parts(text, "blood");
        as_written(&mut by_path, |line| lines[line - 1]);
        let listed = rows(&by_path);
        let names: Vec<&str> = listed
            .iter()
            .map(|row| {
                row.trim_start()
                    .rsplit_once(' ')
                    .map_or("", |(name, _)| name)
            })
            .collect();
        assert_eq!(
            names,
            [
                "mod std",
                "struct std.rand.Rng",
                "enum RunError.Kind",
                "variant Soft",
                "const std.u64.MAX",
                "meth std.rand.Rng.next",
                "test fn A.b is no name",
            ]
        );
    }

    /// Headings, each in the one over it: a file may begin below the first
    /// level, and go down by two at once. One runs to the next of its level.
    #[test]
    fn a_documents_parts_are_its_headings() {
        let listed = of_markdown("# Tea\n\n## Green\n\nGood.\n\n#### Of $\\ell^2$\n\n## Black\n");
        assert_eq!(
            rows(&listed),
            ["Tea T", "  Green P", "    Of ℓ² Q", "  Black P"]
        );
        let ends: Vec<usize> = listed.iter().map(|part| part.end).collect();
        assert_eq!(ends, [9, 8, 8, 9]);

        // Two sections and no title: neither is over the other.
        assert_eq!(
            rows(&of_markdown("## Use\n\n## Licence\n")),
            ["Use P", "Licence P"]
        );
        assert_eq!(
            rows(&of_markdown("### Deep\n\n# Top\n\n## In it\n")),
            ["Deep T", "Top T", "  In it P"]
        );
        assert!(of_markdown("Words alone.\n").is_empty());
    }

    /// An HTML page's headings as a document's; what else has a name is under
    /// them, quieter, but for the element a heading begins. With no heading
    /// there, the names are all there is.
    #[test]
    fn an_html_pages_parts() {
        let page = "<nav id=\"menu\"></nav>\n<h1>Shop</h1>\n<section id=\"carts\">\n  <h2>Carts</h2>\n  <form id=\"pay\">\n  </form>\n</section>\n<h2 id=\"end\">The <b>end</b></h2>\n";
        let listed = parts(page, "html");
        assert_eq!(
            rows(&listed),
            [
                "#menu Q",
                "Shop T",
                "  Carts P",
                "    #pay Q",
                "  The end P"
            ]
        );
        let ends: Vec<usize> = listed.iter().map(|part| part.end).collect();
        assert_eq!(ends, [1, 8, 7, 6, 8]);
        let app = "<body>\n<div id=\"root\"></div>\n</body>\n";
        assert_eq!(rows(&parts(app, "html")), ["#root P"]);
    }

    /// A data file's keys are names alone, those of another quieter; so are
    /// a stylesheet's rules, whose `--ink` is no quieter than they are.
    #[test]
    fn keys_and_rules_are_their_names() {
        let json = "{\n  \"name\": \"shop\",\n  \"scripts\": {\n    \"build\": \"vite\"\n  }\n}\n";
        assert_eq!(
            rows(&parts(json, "json")),
            ["name P", "scripts P", "  build Q"]
        );
        let toml = "[package]\nname = \"shop\"\n\n[[bin]]\nname = \"pay\"\n";
        assert_eq!(
            rows(&parts(toml, "toml")),
            ["package P", "  name Q", "bin pay P"]
        );
        let css = ":root {\n  --ink: #000;\n}\n\nbody {\n  color: var(--ink);\n}\n";
        assert_eq!(rows(&parts(css, "css")), [":root P", "  --ink P", "body P"]);
    }

    /// A LaTeX file's headings are a document's, and its statements say what
    /// they are.
    #[test]
    fn a_papers_parts() {
        let tex = "\\newtheorem{theorem}{Theorem}\n\\begin{document}\n\\section{Sums}\n\\subsection{Of Carts}\n\\begin{theorem}[All of it]\nA cart is a sum.\n\\end{theorem}\n\\section{End}\n\\end{document}\n";
        assert_eq!(
            rows(&parts(tex, "latex")),
            [
                "env theorem P",
                "Sums T",
                "  Of Carts P",
                "    thm All of it P",
                "End T"
            ]
        );
    }

    /// What is lit for each line of a file.
    fn lit(text: &str, lang: &'static str, commented: bool) -> Vec<(usize, String)> {
        let outline = Outline {
            parts: Arc::new(parts(text, lang)),
            read: true,
            commented,
        };
        let lines: Vec<&str> = text.lines().collect();
        let mut runs: Vec<(usize, String)> = Vec::new();
        for line in 1..=lines.len() {
            let here = outline.at(line, |line| lines.get(line - 1).copied().unwrap_or(""));
            let name = here.part.map_or("", |part| &outline.parts[part].name);
            if runs.last().is_none_or(|(_, last)| last != name) {
                runs.push((line, name.to_string()));
            }
        }
        runs
    }

    /// The innermost part a line is in. What is written over a part is that
    /// part's, and the empty lines under it; code between two parts is the
    /// part's that holds them, or nobody's.
    #[test]
    fn the_part_a_line_of_code_is_in() {
        let expected = [
            (1, ""),
            (5, "Item"),
            (7, "name"),
            (9, "price"),
            (11, "Item"),
            (14, "NONE"),
            (16, "cost"),
            (24, "free"),
            (27, "Item"),
            (29, "Display for Item"),
            (31, "MANY"),
            (32, "main"),
            (36, ""),
        ];
        let expected = expected.map(|(line, name)| (line, name.to_string()));
        assert_eq!(lit(CART, "rust", true), expected);
    }

    /// Between two methods it is the one before, then the one after: never
    /// the class, whose row is far above. The list is kept at the last part
    /// begun all the same.
    #[test]
    fn the_list_is_kept_at_the_last_part_begun() {
        let outline = Outline {
            parts: Arc::new(parts(CART, "rust")),
            read: true,
            commented: true,
        };
        let lines: Vec<&str> = CART.lines().collect();
        let text = |line: usize| lines.get(line - 1).copied().unwrap_or("");
        let named = |at: usize| outline.parts[at].name.as_str();
        // The end of the `impl`: it is lit, and the list is at its last.
        let here = outline.at(27, text);
        assert_eq!(here.part.map(named), Some("Item"));
        assert_eq!(named(here.row), "free");
        assert_eq!(outline.at(1, text), Here { part: None, row: 0 });
        // After the last part, at that.
        assert_eq!(named(outline.at(36, text).row), "main");
    }

    /// Of several parts on one line, the first; and a file of one line is
    /// all its first's.
    #[test]
    fn of_several_on_one_line_the_first_is_read() {
        let json = "{\"b\": 1, \"a\": {\"c\": 2}}";
        assert_eq!(lit(json, "json", false), [(1, "b".to_string())]);
        let css = ".b { --x: 1px; }\n.a {}\n";
        assert_eq!(
            lit(css, "css", false),
            [(1, ".b".to_string()), (2, ".a".to_string())]
        );
    }

    /// A search lists what it finds under what holds it, its words in any
    /// order and any case, and says which is which.
    #[test]
    fn a_search_keeps_what_holds_what_it_finds() {
        let outline = Outline {
            parts: Arc::new(parts(CART, "rust")),
            read: true,
            commented: true,
        };
        let find = |words: &str| {
            let rows = outline.found(&ui::search_words(words))?;
            let name = |(at, found): (usize, bool)| (outline.parts[at].name.clone(), found);
            Some(rows.into_iter().map(name).collect::<Vec<_>>())
        };
        let row = |name: &str, found: bool| (name.to_string(), found);
        assert_eq!(find("  "), None);
        assert_eq!(
            find("COST"),
            Some(vec![row("Item", false), row("cost", true)])
        );
        assert_eq!(
            find("item display"),
            Some(vec![row("Display for Item", true)])
        );
        assert_eq!(find("nowhere"), Some(Vec::new()));
    }
}
