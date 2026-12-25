//! Where each file was being read as another took its pane, so that it is
//! read there again when it comes back.
//!
//! A pane shows one file, and a file opened starts at its top: gone to
//! another file and back — a press in the Files view, Back, a link followed
//! and returned from — the reader was at the top again, the place they were
//! reading lost. So the place is kept as the file leaves
//! ([`App::keep_place`]) and taken up as it is shown again
//! ([`App::back_where_left`]), unless that open asks for a place of its
//! own: a line jumped to, a name on it, a heading.
//!
//! The trail goes back to stops, and a stop is a line. Back to the stop a
//! file was left at shows it as it was left there, wherever the view had
//! been scrolled to since; Back to another stop of the file is a jump to
//! that line, as it was.
//!
//! What is kept is of a file's text: its lines, or the page it is read as.
//! A picture, a PDF, a table of data and a notebook's cells open as they
//! did.

use crate::app::prelude::*;
use crate::*;

/// Where a file was being read as it left its pane.
#[derive(Debug, Clone, PartialEq)]
pub struct Left {
    /// The trail's stop it was left at, by the line that stop is of: `None`
    /// where the trail was not at the file.
    stop: Option<Option<usize>>,
    caret: Option<(usize, usize)>,
    /// Its lines: the one at the view's top, from 0, and how far down it
    /// the view began — in points, of lines `line_height` tall.
    top: (usize, f32),
    line_height: f32,
    /// How far across its lines were scrolled.
    across: f32,
    /// Its page, where that was what was read: the block at the view's top
    /// and how far down it the view began.
    page: Option<(usize, f32)>,
    /// The line (from 1) the page was read at.
    read: Option<usize>,
}

/// What an open says of the trail (`App::open_file`), kept for its pane
/// until its file is shown there. A load that no open started
/// (`App::load_into`) says that the trail did not ask.
#[derive(Debug, Clone, Default)]
pub struct Leaving {
    /// The trail's stop the reader was at as the open was asked for.
    pub stop: Option<Loc>,
    /// Whether the trail itself asked — Back, Forward, a row of it: a stop
    /// gone back to, not a line jumped to.
    pub by_trail: bool,
}

impl Left {
    /// Where `v` is read, its lines `line_height` tall and the trail at
    /// `stop`. `None` for what is not kept: no text, a table, cells.
    fn of(v: &Viewer, line_height: f32, stop: Option<&Loc>) -> Option<Left> {
        if v.media.is_some() || v.shows_data().is_some() || v.shows_cells().is_some() {
            return None;
        }
        let line_height = line_height.max(1.0);
        let row = (v.scroll_y.max(0.0) / line_height).floor();
        let into = v.scroll_y.max(0.0) - row * line_height;
        let seen = v.page.seen.get();
        // (A page still on its way to where a jump sent it is left there.)
        let page = v
            .shows_page()
            .map(|_| v.page.goal.unwrap_or((seen.top, seen.into)));
        Some(Left {
            stop: stop.filter(|loc| loc.path == v.abs).map(|loc| loc.line),
            caret: v.caret,
            top: (v.line_at_row(row as usize), into),
            line_height,
            across: v.scroll_x,
            page,
            read: v.page_line(),
        })
    }

    /// Whether an open of its file at `target` (a line from 1, or none)
    /// shows it where it was left: one that asks for no line, or the
    /// trail's own back to the stop it was left at.
    fn is_asked_for(&self, target: Option<usize>, by_trail: bool) -> bool {
        match (by_trail, self.stop) {
            (true, Some(stop)) => stop == target,
            _ => target.is_none(),
        }
    }

    /// Put `v`, the file read anew, where this was left, its lines
    /// `line_height` tall.
    fn put(&self, v: &mut Viewer, line_height: f32) {
        // (The file may be shorter than it was.)
        let last = v.line_count().saturating_sub(1);
        let within = |(line, col): (usize, usize)| {
            let line = line.min(last);
            // (A column is one on screen, where a tab is four: limited to
            // the letters the line has, a caret past tabs moved left.)
            let most = v.line_len(line);
            (line, col.min(most))
        };
        v.caret = self.caret.map(within);
        v.selection = None;
        let scale = line_height / self.line_height;
        let (top, into) = self.top;
        let furthest = v.content_rows().saturating_sub(1) as f32 * line_height;
        let lines_at = |v: &Viewer, line: usize, into: f32| {
            (v.row_of(line.min(last)) as f32 * line_height + into).clamp(0.0, furthest)
        };
        v.scroll_x = self.across * scale;
        v.scroll_y = lines_at(v, top, into * scale);
        let as_page = v.shows_page().is_some() || v.awaits_page();
        match (self.page, as_page) {
            // Its page, at the block it was at.
            (Some(place), true) => {
                v.page.goal = Some(place);
                v.page.gone_to = None;
                v.page.turned = None;
                v.page.at_caret = false;
            }
            // Read as its source then and as its page now: the block the
            // line at the top is of.
            (None, true) => {
                let item = v.shows_page().and_then(|doc| doc.item_at(None, top + 1));
                v.page.goal = item.filter(|&item| item > 0).map(|item| (item, -ui::OVER));
                v.page.gone_to = None;
                v.page.turned = None;
                v.page.at_caret = false;
            }
            // Read as its page then and as its source now: the line the
            // page was read at.
            (Some(_), false) => {
                if let Some(line) = self.read {
                    v.scroll_x = 0.0;
                    v.scroll_y = v
                        .scroll_offset_for(Some(line.min(last + 1)), line_height)
                        .clamp(0.0, furthest);
                }
            }
            (None, false) => {}
        }
    }
}

impl App {
    /// `pane`'s file is leaving it — for `incoming`, or with the pane, for
    /// none — the trail at `stop`: where it is read is kept, for when it is
    /// shown again. Not where the file stays, read anew.
    pub(crate) fn keep_place(&mut self, pane: usize, incoming: Option<&Path>, stop: Option<&Loc>) {
        let line_height = self.line_height();
        let Some(v) = self.proj.panes.get(pane).and_then(Option::as_ref) else {
            return;
        };
        if incoming == Some(v.abs.as_path()) {
            return;
        }
        match Left::of(v, line_height, stop) {
            Some(left) => self.proj.left.insert(v.abs.clone(), left),
            None => self.proj.left.remove(&v.abs),
        };
    }

    /// [`Self::keep_place`] as an open's file takes the pane: the stop is
    /// the one that open left ([`Leaving`]).
    pub(crate) fn keep_place_for(&mut self, pane: usize, incoming: &Path) {
        let stop = self
            .proj
            .leaving
            .get(pane)
            .and_then(|open| open.stop.clone());
        self.keep_place(pane, Some(incoming), stop.as_ref());
    }

    /// `pane`'s file, just read to be shown at `target` (a line from 1, or
    /// none), put where it was left — its caret, its lines, its page —
    /// where the open asks for no place of its own. Whether it was.
    pub(crate) fn back_where_left(
        &mut self,
        pane: usize,
        target: Option<usize>,
        named: bool,
    ) -> bool {
        let line_height = self.line_height();
        // A heading of it (`named`), a name on the line, or the view's
        // middle, is asked for.
        let placed = named || self.proj.landing.is_some() || self.proj.centred.is_some();
        let by_trail = self
            .proj
            .leaving
            .get(pane)
            .is_some_and(|open| open.by_trail);
        let Some(v) = self.proj.panes.get_mut(pane).and_then(Option::as_mut) else {
            return false;
        };
        // Taken whether it is gone back to or not: it is of the file as it
        // was left, and the file is here again.
        let Some(left) = self.proj.left.remove(&v.abs) else {
            return false;
        };
        let kept = v.media.is_none() && v.shows_data().is_none() && v.shows_cells().is_none();
        if placed || !kept || !left.is_asked_for(target, by_trail) {
            return false;
        }
        left.put(v, line_height);
        true
    }
}
