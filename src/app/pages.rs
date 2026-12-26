//! A file read as a page: a Markdown file as it is rendered, which it is read
//! as at once, and a LaTeX or a Typst file as it would be set, made of the
//! project round it and off the window's thread (`app::documents`) — with no
//! TeX run, and none needed.
//!
//! The reader is at one place of a file whichever way it is read: turned to
//! its source it opens at the line its page was read at, and back; a jump to
//! a line scrolls the page to the block written there, and marks it. Such a
//! place is a block of the page and how far down it the view begins
//! (`mddoc::Seen`): what is above it may grow — a picture read, a formula set
//! — without the page moving under the reader.

use std::sync::Mutex;

use crate::app::documents::around::Asked;
use crate::app::prelude::*;
use crate::editor::mddoc::Doc;
use crate::ui::Scroll;
use crate::viewer::{PageOf, Turned, Within};
use crate::*;

/// A page made off the window's thread, handed to it: taken once.
#[derive(Clone)]
pub struct MadePage(Arc<Mutex<Option<Doc>>>);

impl std::fmt::Debug for MadePage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MadePage").finish_non_exhaustive()
    }
}

impl MadePage {
    fn of(doc: Option<Doc>) -> Self {
        MadePage(Arc::new(Mutex::new(doc)))
    }

    fn take(&self) -> Option<Doc> {
        self.0.lock().ok()?.take()
    }
}

/// Where a page is read from when it is read from its beginning.
const TOP: (usize, f32) = (0, f32::NEG_INFINITY);

/// How many rows of code an arrow key moves a page by.
const KEY_ROWS: f32 = 2.0;

impl Viewer {
    /// Have it, read as its page, go to `line` (1-based) of its file: to the
    /// block there, which is marked — or to its source, where the page has
    /// nothing of the line. With no line, to its beginning.
    pub(crate) fn page_to(&mut self, line: Option<usize>) {
        self.page.at_caret = line.is_some();
        let Some(doc) = self.shows_page().cloned() else {
            return;
        };
        match line {
            Some(line) if !self.page_has(&doc, line) => {
                self.show_source = true;
                self.page_scrolled();
            }
            // (Before its first block is its beginning, and no block.)
            line => {
                let item = line.and_then(|line| {
                    let item = doc.item_at(None, line)?;
                    (doc.line_of(item) <= line).then_some(item)
                });
                self.page_to_item(item);
            }
        }
    }

    /// Whether `doc`, its page, has what `line` is of: not what a paper sets
    /// up before its text, nor a command it defines. (Its first line is its
    /// beginning.)
    fn page_has(&self, doc: &Doc, line: usize) -> bool {
        if line <= 1 || !self.has_page_made() {
            return true;
        }
        let own = doc.spots.iter().filter(|s| s.place.file.is_none());
        let begins = own.map(|s| s.place.line).min();
        let round = self
            .symbols
            .iter()
            .filter(|s| (s.line..=s.end_line).contains(&line));
        let of = round.min_by_key(|s| s.end_line - s.line);
        let is_text = of.is_none_or(|s| clew_core::passages::known(&s.kind).is_some());
        is_text && begins.is_some_and(|begins| begins <= line)
    }

    /// Have its page go to its block `item`, and mark it; with none, to its
    /// beginning. What is folded over the block is opened: a jump lands on
    /// what is shown.
    fn page_to_item(&mut self, item: Option<usize>) {
        if let Some((item, doc)) = item.zip(self.md.clone()) {
            for key in doc.closed_over(item, &self.page.flipped) {
                self.page.flip(key);
            }
        }
        self.page.gone_to = item;
        self.page.turned = None;
        self.page.goal = Some(match item {
            None | Some(0) => TOP,
            Some(item) => (item, -ui::OVER),
        });
    }

    /// Have its page go to what a link calls `name`, where it has one.
    pub(crate) fn page_to_name(&mut self, name: &str) {
        let Some(doc) = self.shows_page() else {
            return;
        };
        if let Some(item) = doc.named(name) {
            let line = doc.line_of(item);
            self.target_line = Some(line);
            self.caret = Some((line - 1, 0));
            self.page.at_caret = true;
            self.page_to_item(Some(item));
        }
    }

    /// Have the caret be at block `item` of its page: where that is written
    /// or, of a file taken in, where that file is. `at`: the line and the
    /// column there, where it is not the block's beginning.
    pub(crate) fn caret_to_item(&mut self, item: usize, at: Option<(usize, usize)>) {
        let Some(doc) = self.shows_page().cloned() else {
            return;
        };
        let own = (doc.line_of(item) - 1, 0);
        let place = doc.place_of(item);
        let file = place.and_then(|place| Some((place.file.as_deref()?, place.line)));
        self.page.within = file.map(|(rel, line)| Within {
            rel: rel.to_string(),
            at: at.unwrap_or((line.saturating_sub(1), 0)),
            caret: own,
        });
        self.caret = Some(own);
        self.page.at_caret = true;
        self.selection = None;
        self.visual = None;
    }

    /// Mark block `item` of its page, as a jump there does; and have the page
    /// go to it, where it is not in view.
    pub(crate) fn mark_item(&mut self, item: usize) {
        let Some(line) = self.shows_page().map(|doc| doc.line_of(item)) else {
            return;
        };
        let seen = self.page.seen.get();
        self.target_line = Some(line);
        match (seen.top..=seen.foot).contains(&item) {
            true => self.page.gone_to = Some(item),
            false => self.page_to_item(Some(item)),
        }
    }

    /// The reader scrolled its page: it goes nowhere by itself any more.
    fn page_scrolled(&mut self) {
        self.page.goal = None;
        self.page.turned = None;
        self.page.at_caret = false;
    }

    /// Show its page, at what was read of its source.
    fn turn_to_page(&mut self, line_height: f32) {
        let Some(doc) = self.md.clone() else {
            return;
        };
        let goal = match self.page.turned {
            Some(Turned::FromPage(seen, y)) if (y - self.scroll_y).abs() < 1.0 => {
                (seen.top, seen.into)
            }
            _ => {
                // The line the caret is on, as high in the view as it is;
                // scrolled out of it, the first in view.
                let over = |line: usize| self.row_of(line) as f32 * line_height - self.scroll_y;
                let seen = 0.0..(self.viewport_h - line_height).max(line_height);
                let caret = self.caret.map(|(line, _)| (line, over(line)));
                let top = self.line_at_row((self.scroll_y / line_height) as usize);
                let in_view = caret.filter(|(_, y)| seen.contains(y));
                let (line, y) = in_view.unwrap_or((top, 0.0));
                match doc.item_at(None, line + 1) {
                    None | Some(0) => TOP,
                    Some(item) => (item, -y.max(ui::OVER)),
                }
            }
        };
        self.show_source = false;
        self.page.wanted = false;
        self.page.goal = Some(goal);
        self.page.gone_to = self.target_line.and_then(|line| doc.item_at(None, line));
        self.page.turned = Some(Turned::FromSource(self.scroll_y));
    }

    /// Show its source, at what was read of its page.
    fn turn_to_source(&mut self, line_height: f32) {
        let seen = self.page.seen.get();
        let top = self.shows_page().map(|doc| doc.line_of(seen.top));
        let read = top.zip(self.page_line());
        self.show_source = true;
        self.page.wanted = false;
        self.page.goal = None;
        match (self.page.turned, read) {
            (Some(Turned::FromSource(y)), _) => self.scroll_y = y,
            (_, Some((top, line))) => {
                if self.caret.is_none_or(|(at, _)| at + 1 != line) {
                    self.caret = Some((line - 1, 0));
                    self.selection = None;
                }
                self.reveal(line - 1);
                let y = match seen.top {
                    0 => 0.0,
                    _ => self.scroll_offset_for(Some(top), line_height),
                };
                // The caret's line is in view, as its block was.
                let under = (self.row_of(line - 1) + 1) as f32 * line_height;
                self.scroll_x = 0.0;
                self.scroll_y = match under <= y + self.viewport_h {
                    true => y,
                    false => self.scroll_offset_for(Some(line), line_height),
                };
            }
            _ => {}
        }
        self.page.turned = Some(Turned::FromPage(seen, self.scroll_y));
    }
}

impl crate::viewer::Page {
    /// Turn the fold known by `key`: shut if it is open, opened if it is
    /// shut.
    pub(crate) fn flip(&mut self, key: u64) {
        if !self.flipped.remove(&key) {
            self.flipped.insert(key);
        }
    }
}

impl App {
    /// `v`, a file just opened, read as files of its language were last: as
    /// its page, or as its source.
    pub(crate) fn take_page_form(&self, v: &mut Viewer) {
        let as_page = |lang| self.read_as_pages.contains(lang) && !self.has_no_page(v);
        if v.has_page_made() && v.lang_key.is_some_and(as_page) {
            v.show_source = false;
        }
    }

    /// Whether `pane`'s page is what is drawn there, with no view over it.
    fn page_is_drawn(&self, pane: usize) -> bool {
        let over = || ui::time_travel_on_screen(self).is_some() || ui::diff_on_screen(self);
        let shown = |v: &Viewer| v.shows_page().is_some();
        self.proj.panes[pane].as_ref().is_some_and(shown)
            && ui::pane_cover(self).is_none()
            && !(pane == self.proj.active && over())
    }

    /// The pane being read, where a page is what it shows.
    pub(crate) fn page_on_screen(&self) -> Option<usize> {
        Some(self.proj.active).filter(|&pane| self.page_is_drawn(pane))
    }

    /// What scrolls the page being read, or the pages of a PDF: no lines of
    /// text to go along, so what moves a caret moves them.
    pub(crate) fn pages_on_screen(&self) -> Option<iced::widget::Id> {
        if let Some(pane) = self.page_on_screen() {
            return Some(ui::doc_scroll_id(pane));
        }
        self.pdf_on_screen()?;
        Some(ui::code_scroll_id(self.proj.active))
    }

    /// The PDF being read.
    pub(crate) fn pdf_on_screen(&self) -> Option<&crate::editor::media::Pdf> {
        let media = self.active_viewer()?.media.as_ref()?;
        match &media.body {
            crate::editor::media::Body::Pdf(pdf) if ui::pane_cover(self).is_none() => Some(pdf),
            _ => None,
        }
    }

    /// The PDF being read, at its page `number`, from 1 (`30G`).
    pub(crate) fn go_to_pdf_page(&mut self, number: usize) -> Task<Message> {
        let room = self.active_viewer().and_then(|v| v.media.as_ref()?.room);
        let (Some(pdf), Some(room)) = (self.pdf_on_screen(), room) else {
            return Task::none();
        };
        let page = number.clamp(1, pdf.pages.len().max(1)) - 1;
        let y = pdf.top_at(page, room);
        self.scroll_pdf(self.proj.active, y)
    }

    /// Whether there is nothing in `v`, a LaTeX or a Typst file, to make a
    /// page of: commands it defines, and no text.
    pub(crate) fn has_no_page(&self, v: &Viewer) -> bool {
        use clew_core::highlight::Lang;
        use clew_core::passages;
        if v.page.of.is_some() {
            return v.md.is_none();
        }
        // Until it is made, as its outline says.
        let lang = v.lang_key.and_then(Lang::from_key).unwrap_or(Lang::Latex);
        let takes = |module: &str| passages::order::taken_in(module, lang).is_some();
        let edges = self.proj.import_graph.imports(&v.abs);
        v.highlighted
            && !v.symbols.iter().any(|s| passages::known(&s.kind).is_some())
            && !edges.iter().any(|edge| takes(&edge.specifier))
    }

    /// Turn `pane`'s file from its page to its source, or back.
    pub(crate) fn turn_page(&mut self, pane: usize) -> Task<Message> {
        let line_height = self.line_height();
        let Some(v) = self.proj.panes.get(pane).and_then(Option::as_ref) else {
            return Task::none();
        };
        let made = v.has_page_made();
        if v.show_source && made && self.has_no_page(v) {
            return Task::none();
        }
        let lang = v.lang_key.filter(|_| made);
        let Some(v) = self.proj.panes[pane].as_mut() else {
            return Task::none();
        };
        let to_source = !v.show_source;
        match to_source {
            true => v.turn_to_source(line_height),
            // Shown once it is there (`sync_pages`). Pressed again before
            // that: not wanted after all.
            false => v.page.wanted = !v.page.wanted,
        }
        if let Some(lang) = lang {
            match v.page.wanted {
                true => self.read_as_pages.insert(lang),
                false => self.read_as_pages.remove(lang),
            };
        }
        match to_source {
            true => self.restore_code_scroll(pane),
            false => Task::none(),
        }
    }

    /// The pages in the panes: those that are read, made — again where their
    /// file or what is round it changed — and each scrolled to where it is
    /// to be read. A file is opened, and gone to a line of, from many places;
    /// this runs after every update, and where nothing is to be done is a
    /// comparison.
    pub(crate) fn sync_pages(&mut self) -> Option<Task<Message>> {
        let mut tasks = Vec::new();
        for pane in 0..self.proj.panes.len() {
            tasks.extend(self.make_page(pane));
            self.show_wanted(pane);
            tasks.extend(self.reach_goal(pane));
        }
        if self.pages_await_diagrams() {
            tasks.push(self.draw_mermaid());
        }
        (!tasks.is_empty()).then(|| Task::batch(tasks))
    }

    /// Whether a page on screen has a diagram nothing has been asked to
    /// draw: one drawn, one being drawn and one that could not be are none.
    fn pages_await_diagrams(&self) -> bool {
        let explain = &self.proj.explain;
        let asked = |key: &u64| {
            explain.svgs.contains_key(key)
                || explain.svg_failed.contains_key(key)
                || explain.svg_drawing.contains(key)
        };
        let pages = self.proj.panes.iter().flatten();
        let mut diagrams = pages
            .filter_map(|v| v.shows_page())
            .flat_map(|doc| &doc.diagrams);
        diagrams.any(|(key, _)| !asked(key))
    }

    /// Whether every diagram of `doc` is drawn, or cannot be: it stands as
    /// long as it will be.
    fn diagrams_stand(&self, doc: &Doc) -> bool {
        let explain = &self.proj.explain;
        let stands =
            |key: &u64| explain.svgs.contains_key(key) || explain.svg_failed.contains_key(key);
        doc.diagrams.iter().all(|(key, _)| stands(key))
    }

    fn make_page(&mut self, pane: usize) -> Option<Task<Message>> {
        let v = self.proj.panes[pane].as_ref()?;
        let read = !v.show_source || v.page.wanted;
        if !read || !v.has_page_made() || v.page.asked.is_some() {
            return None;
        }
        let project = self.proj.project.as_ref();
        let around = || Some((project?.files.clone(), self.documents(v)?, self.reader()?));
        let Some((files, documents, reader)) = around() else {
            // Nothing to make it of: its source.
            let v = self.proj.panes[pane].as_mut()?;
            v.show_source = true;
            v.page.wanted = false;
            return Some(self.restore_code_scroll(pane));
        };
        let of = PageOf {
            source: v.source.clone(),
            project: (
                self.proj.symbol_index_rev,
                self.proj.import_graph_rev,
                files.len(),
            ),
        };
        // (While the project is read for the first time, what is round the
        // file changes by the moment: what it refers to is named once it is
        // all known.)
        let same = |made: &PageOf| match self.proj.indexing {
            true => Arc::ptr_eq(&made.source, &of.source),
            false => *made == of,
        };
        if v.page.of.as_ref().is_some_and(same) {
            return None;
        }
        let abs = v.abs.clone();
        let asked = Asked {
            file: abs.clone(),
            source: v.source.clone(),
            files,
        };
        for v in self.proj.panes.iter_mut().flatten() {
            if v.abs == abs && Arc::ptr_eq(&v.source, &of.source) {
                v.page.asked = Some(of.clone());
            }
        }
        Some(Task::perform(
            async move { MadePage::of(documents.page(asked, reader).await) },
            move |page| {
                Message::Editor(EditorMsg::PageMade {
                    abs: abs.clone(),
                    of: of.clone(),
                    page,
                })
            },
        ))
    }

    /// The page of `abs`, as `of` made it, or the word that it has none:
    /// shown in the panes that wait for it, and in the place of the one it
    /// was before.
    pub(crate) fn on_page_made(
        &mut self,
        abs: &Path,
        of: &PageOf,
        page: &MadePage,
    ) -> Task<Message> {
        // Single-threaded UI state; Arc only for cheap clones (see
        // `Viewer::md`).
        #[allow(clippy::arc_with_non_send_sync)]
        let page = page.take().map(Arc::new);
        let mut sources = Vec::new();
        for (pane, slot) in self.proj.panes.iter_mut().enumerate() {
            let Some(v) = slot else { continue };
            if v.abs != abs || v.page.asked.as_ref() != Some(of) {
                continue;
            }
            v.page.asked = None;
            v.page.of = Some(of.clone());
            let waited = v.awaits_page();
            v.take_page(page.clone());
            if v.md.is_none() {
                // Nothing in it to read: its source.
                v.page.wanted = false;
                v.show_source = true;
            } else if waited && v.page.goal.is_none() {
                // (One left and back is to be where it was: `app::places`.)
                v.page_to(v.target_line);
            }
            if waited && v.show_source {
                sources.push(pane);
            }
        }
        Task::batch(
            sources
                .into_iter()
                .map(|pane| self.restore_code_scroll(pane)),
        )
    }

    /// The page `pane` is to be turned to, shown once it is there and its
    /// formulas are: its source stands until then, and no gaps.
    fn show_wanted(&mut self, pane: usize) {
        let line_height = self.line_height();
        let Some(v) = self.proj.panes[pane].as_mut().filter(|v| v.page.wanted) else {
            return;
        };
        let formulas = &self.formulas;
        if v.md
            .as_ref()
            .is_some_and(|doc| !formulas.mostly_coming(doc))
        {
            v.turn_to_page(line_height);
        }
    }

    /// Scroll `pane`'s page to where it is to be read, once it stands: with
    /// the formulas still on their way it is another length.
    fn reach_goal(&mut self, pane: usize) -> Option<Task<Message>> {
        if !self.page_is_drawn(pane) {
            return None;
        }
        let v = self.proj.panes[pane].as_ref()?;
        let (item, into) = v.page.goal?;
        let doc = v.shows_page()?;
        if self.formulas.mostly_coming(doc) {
            return None;
        }
        // What is folded away is read at what it is folded under.
        let item = doc.shown_for(item, &v.page.flipped);
        // (And once more when the last of them are in, and its diagrams.)
        let stands = doc.math_done.get() && self.diagrams_stand(doc);
        if stands && let Some(v) = self.proj.panes[pane].as_mut() {
            v.page.goal = None;
        }
        Some(ui::scroll_page_to(ui::doc_scroll_id(pane), item, into))
    }

    /// The reader scrolled `pane`, or the keys did.
    pub(crate) fn on_reader_scrolled(&mut self, pane: usize) {
        if let Some(v) = self.proj.panes.get_mut(pane).and_then(Option::as_mut) {
            v.page_scrolled();
        }
        self.reader_moved_caret(pane);
    }

    /// Scroll the page being read, or the PDF, where one is.
    pub(crate) fn scroll_page_on_screen(&mut self, by: Scroll) -> Option<Task<Message>> {
        let pages = self.pages_on_screen()?;
        self.on_reader_scrolled(self.proj.active);
        Some(ui::scroll_page(pages, by))
    }

    /// What a motion of the caret is on a page, which has none: the page
    /// scrolled.
    pub(crate) fn move_on_page(
        &mut self,
        motion: viewer::Motion,
        times: usize,
    ) -> Option<Task<Message>> {
        use viewer::Motion;
        let times = times as f32;
        let rows = times * KEY_ROWS * self.line_height();
        let by = match motion {
            Motion::Up => Scroll::By(-rows),
            Motion::Down => Scroll::By(rows),
            Motion::ParagraphBack => Scroll::Views(-0.5 * times),
            Motion::ParagraphForward => Scroll::Views(0.5 * times),
            Motion::FileStart | Motion::LineStart => Scroll::To(0.0),
            Motion::FileEnd | Motion::LastLine | Motion::LineEnd => Scroll::End,
            _ => return self.pages_on_screen().map(|_| Task::none()),
        };
        self.scroll_page_on_screen(by)
    }

    /// A press on block `item` of `pane`'s page: the reader is there, and
    /// the margin tells of what it is in.
    pub(crate) fn on_page_pressed(&mut self, pane: usize, item: usize) -> Task<Message> {
        if pane == 0 || self.proj.split {
            self.proj.active = pane;
        }
        self.code_focused = true;
        let Some(v) = self.proj.panes.get_mut(pane).and_then(Option::as_mut) else {
            return Task::none();
        };
        if v.shows_page().is_none() {
            return Task::none();
        }
        v.page_scrolled();
        v.caret_to_item(item, None);
        v.target_line = None;
        self.reader_moved_caret(pane);
        self.source_pressed();
        let follow = self.follow_caret(Task::none());
        Task::batch([follow, self.sync_reading_context()])
    }

    /// A link pressed in `pane`'s page: to a place of the page itself, or as
    /// any other.
    pub(crate) fn on_page_link(&mut self, pane: usize, url: String) -> Task<Message> {
        if pane == 0 || self.proj.split {
            self.proj.active = pane;
        }
        // The wash on what a jump landed on goes at this press as at any
        // on the page: a link to the web, or to nowhere, left it lit. (One
        // to a place of the page washes that place.)
        self.page_pressed_at(pane);
        let shown = self
            .active_viewer()
            .and_then(|v| Some((v, v.shows_page()?)));
        let item = shown.and_then(|(v, doc)| match url.split_once('#') {
            Some((path, name)) if path.is_empty() || path == v.rel => doc.named(name),
            // A place of a file the page has a part of: a section taken in,
            // a work it lists.
            _ => {
                let (rel, line) = url.strip_prefix("clew:")?.rsplit_once(':')?;
                doc.item_at(Some(rel), line.parse().ok()?)
            }
        });
        match item {
            Some(item) => self.go_in_page(item),
            None => self.on_open_link(url),
        }
    }

    /// A fold of `pane`'s page pressed, the one known by `key`: it is shut
    /// if it was open, and opened if it was shut. The page stays where it
    /// is read.
    pub(crate) fn on_page_fold(&mut self, pane: usize, key: u64) -> Task<Message> {
        if pane == 0 || self.proj.split {
            self.proj.active = pane;
        }
        self.code_focused = true;
        self.page_pressed_at(pane);
        if let Some(v) = self.proj.panes.get_mut(pane).and_then(Option::as_mut)
            && v.shows_page().is_some()
        {
            v.page.flip(key);
            v.page_scrolled();
        }
        Task::none()
    }

    /// A press somewhere on `pane`'s page: the wash on what a jump landed
    /// on goes, as it does at a press on a block or beside one.
    pub(crate) fn page_pressed_at(&mut self, pane: usize) {
        if let Some(v) = self.proj.panes.get_mut(pane).and_then(Option::as_mut)
            && v.shows_page().is_some()
        {
            v.target_line = None;
        }
    }

    /// Go to block `item` of the page on screen, as a jump does: Back
    /// returns from it.
    fn go_in_page(&mut self, item: usize) -> Task<Message> {
        let place = self.active_viewer().and_then(|v| {
            let line = v.shows_page()?.line_of(item);
            Some((v.abs.clone(), line))
        });
        let Some((abs, line)) = place else {
            return Task::none();
        };
        let opened = self.open_file(abs, Some(line), true);
        if let Some(v) = self.active_viewer_mut() {
            v.show_source = false;
            v.page_to_item(Some(item));
        }
        opened
    }
}

#[cfg(test)]
impl App {
    /// Make the page `pane` waits for, as its task does in the background.
    pub(crate) fn settle_page(&mut self, pane: usize) {
        let _ = self.make_page(pane);
        let v = self.proj.panes[pane].as_ref().expect("a file");
        let Some(of) = v.page.asked.clone() else {
            return;
        };
        let asked = Asked {
            file: v.abs.clone(),
            source: of.source.clone(),
            files: self.proj.project.as_ref().expect("a project").files.clone(),
        };
        let documents = self.documents(v).expect("its documents");
        let reader = self.reader().expect("a project to read");
        let abs = v.abs.clone();
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("a runtime");
        let page = MadePage::of(rt.block_on(documents.page(asked, reader)));
        let _ = self.update(Message::Editor(EditorMsg::PageMade { abs, of, page }));
        self.settle_formulas();
    }
}
