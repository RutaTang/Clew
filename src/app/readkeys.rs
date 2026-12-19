//! The reading keys past the caret's own motions (`app::keys`), as vim has
//! them: a number typed before a key, the view moved about the caret, the
//! find bar stepped from the caret, a selection made from the keys and
//! copied, and labels on the words in view to jump to one. All of it
//! reads: nothing here changes a file.

use crate::app::prelude::*;
use crate::viewer::{self, Pos, Visual};
use crate::*;

/// The letters a jump label is made of: the home row's first, as the hand
/// rests.
const JUMP_LETTERS: &[u8] = b"asdfjklghqwertyuiopzxcvbnm";

/// How far right on a line a word is given a label: past it, a line has
/// run out of any view.
const JUMP_MAX_COL: usize = 240;

/// The most times a key is repeated by the number typed before it.
const MOST_TIMES: usize = 9_999;

/// The jump labels up over the code: each one's letters and where it goes.
#[derive(Debug)]
pub(crate) struct CodeJump {
    /// The pane they are on, and the document they were dealt for: gone
    /// with either.
    pane: usize,
    doc: crate::find::DocId,
    targets: Vec<(String, Pos)>,
    /// What has been typed of a label.
    typed: String,
}

/// Where in the view the caret's line is put (`zt`, `zz`, `zb`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CaretPlace {
    Top,
    Middle,
    Bottom,
}

/// The digit `typed` is, if it is one.
fn single_digit(typed: &str) -> Option<usize> {
    let mut chars = typed.chars();
    let digit = chars.next()?.to_digit(10)?;
    chars.next().is_none().then_some(digit as usize)
}

/// Labels for `n` places, in the order given: one letter for as many as
/// there are letters to spare, two for the rest — three, past every pair
/// — and none the start of another: a label typed is a place, at once.
/// Every place has one: a word in view with none was a word `s` could
/// not reach.
pub(crate) fn jump_codes(n: usize) -> Vec<String> {
    let k = JUMP_LETTERS.len();
    let mut codes: Vec<String> = JUMP_LETTERS
        .iter()
        .map(|&l| (l as char).to_string())
        .collect();
    // Where the longest labels begin: only they are made longer.
    let mut longest = 0;
    while codes.len() < n {
        // Each label given up for the `k` it begins adds `k - 1`: as few
        // as make enough, from the last — the furthest places.
        let give_up = (n - codes.len()).div_ceil(k - 1).min(codes.len() - longest);
        let begun = codes.split_off(codes.len() - give_up);
        longest = codes.len();
        for prefix in begun {
            for &l in JUMP_LETTERS {
                codes.push(format!("{prefix}{}", l as char));
            }
        }
    }
    codes.truncate(n);
    codes
}

impl App {
    /// A key pressed where the code has the keys, that nothing before it
    /// in `App::handle_key` took: the caret's motions, a number before
    /// one, and what goes with reading — folds, the view about the caret,
    /// the search stepped, a selection made and copied, the jump labels.
    pub(crate) fn reading_key(
        &mut self,
        key: &keyboard::Key,
        modifiers: keyboard::Modifiers,
    ) -> Task<Message> {
        use keyboard::Key;
        use keyboard::key::Named;
        use viewer::Motion;

        // Ctrl with a letter, where Ctrl is not the command key — a Mac's
        // keyboard: half a screen and a whole one, and back and forward
        // through where the reader has been. A chord bound to a command
        // ran before this; on Linux and Windows, where Ctrl is the command
        // key, none of these reaches here.
        if modifiers.control()
            && let Key::Character(c) = key.as_ref()
        {
            self.clear_pending_keys();
            return match c {
                "d" => self.scroll_half_pages(1),
                "u" => self.scroll_half_pages(-1),
                "f" => self.scroll_pages(1),
                "b" => self.scroll_pages(-1),
                "o" => self.update(Message::Reading(ReadingMsg::GoBack)),
                "i" => self.update(Message::Reading(ReadingMsg::GoForward)),
                _ => Task::none(),
            };
        }

        // Two-key `g` prefix: gg / gd / gr / gi / gy / gc / ge.
        if self.pending_g {
            self.pending_g = false;
            let count = self.pending_count.take();
            return match key.as_ref() {
                Key::Character("g") => match count {
                    Some(line) => self.go_to_line_by_key(line),
                    None => self.move_cursor(Motion::FileStart),
                },
                Key::Character("d") => self.goto_at_cursor(GotoKind::Definition),
                Key::Character("r") => self.goto_at_cursor(GotoKind::References),
                Key::Character("i") => self.goto_at_cursor(GotoKind::Implementation),
                Key::Character("y") => self.goto_at_cursor(GotoKind::TypeDefinition),
                Key::Character("c") => self.update(Message::Calls(CallsMsg::Requested)),
                Key::Character("e") => self.insight_at_cursor(),
                _ => Task::none(),
            };
        }
        // Two-key `z` prefix: folds (za toggle, zR open all, zM close all)
        // and the caret's line put in the view (zz middle, zt top, zb foot).
        if self.pending_z {
            self.clear_pending_keys();
            return match key.as_ref() {
                Key::Character("a") => self.fold_toggle_at_cursor(),
                Key::Character("R") => self.fold_all(false),
                Key::Character("M") => self.fold_all(true),
                Key::Character("z") => self.scroll_caret_to(CaretPlace::Middle),
                Key::Character("t") => self.scroll_caret_to(CaretPlace::Top),
                Key::Character("b") => self.scroll_caret_to(CaretPlace::Bottom),
                _ => Task::none(),
            };
        }
        // `yy`: the caret's line copied, or as many as the number before.
        if self.pending_y {
            self.pending_y = false;
            let count = self.pending_count.take();
            return match key.as_ref() {
                Key::Character("y") => self.yank_lines(count.unwrap_or(1)),
                _ => Task::none(),
            };
        }
        // A number before a key.
        if let Key::Character(c) = key.as_ref()
            && let Some(digit) = single_digit(c)
            && self.count_digit(digit)
        {
            return Task::none();
        }
        // What is selected: being made from the keys, or by the pointer.
        let (visual, selected) = self.active_viewer().map_or((false, false), |v| {
            let selected = v.selection_ordered().is_some_and(|(from, to)| from != to);
            (v.visual.is_some(), selected)
        });
        match key.as_ref() {
            Key::Character("g") => {
                self.pending_g = true;
                return Task::none();
            }
            Key::Character("z") => {
                self.pending_z = true;
                return Task::none();
            }
            // With nothing selected, `y` waits for its second.
            Key::Character("y") if !visual && !selected => {
                self.pending_y = true;
                return Task::none();
            }
            _ => {}
        }
        let count = self.pending_count.take();
        let times = count.unwrap_or(1);
        match key.as_ref() {
            Key::Character("h") | Key::Named(Named::ArrowLeft) => {
                self.move_cursor_times(Motion::Left, times)
            }
            Key::Character("l") | Key::Named(Named::ArrowRight) => {
                self.move_cursor_times(Motion::Right, times)
            }
            Key::Character("k") | Key::Named(Named::ArrowUp) => {
                self.move_cursor_times(Motion::Up, times)
            }
            Key::Character("j") | Key::Named(Named::ArrowDown) => {
                self.move_cursor_times(Motion::Down, times)
            }
            Key::Character("w") => self.move_cursor_times(Motion::WordForward, times),
            Key::Character("b") => self.move_cursor_times(Motion::WordBack, times),
            Key::Character("e") => self.move_cursor_times(Motion::WordEnd, times),
            // (A page has no line to go along: Home and End are its own.)
            Key::Character("0" | "^" | "$") if self.pages_on_screen().is_some() => Task::none(),
            Key::Character("0") => self.move_cursor(Motion::LineStart),
            Key::Character("^") => self.move_cursor(Motion::FirstNonBlank),
            Key::Character("$") => self.move_cursor(Motion::LineEnd),
            // `G` the last line; `30G` line 30.
            Key::Character("G") => match count {
                Some(line) => self.go_to_line_by_key(line),
                None => self.move_cursor(Motion::LastLine),
            },
            Key::Character("}") => self.move_cursor_times(Motion::ParagraphForward, times),
            Key::Character("{") => self.move_cursor_times(Motion::ParagraphBack, times),
            // `%` the bracket's pair; `50%` half way down the file.
            Key::Character("%") => match count {
                Some(percent) => {
                    let lines = self.pdf_on_screen().map(|pdf| pdf.pages.len());
                    let lines = lines
                        .or_else(|| self.active_viewer().map(Viewer::line_count))
                        .unwrap_or(1);
                    let line = (percent.min(100) * lines).div_ceil(100).max(1);
                    self.go_to_line_by_key(line)
                }
                None => self.move_cursor(Motion::MatchBracket),
            },
            // The find bar, to type in; then its matches stepped from the
            // caret, and the word at the caret looked for.
            Key::Character("/") => self.find_from_code(),
            Key::Character("n") => self.find_from_caret(true, times),
            Key::Character("N") => self.find_from_caret(false, times),
            Key::Character("*") => self.find_word_at_caret(true, times),
            Key::Character("#") => self.find_word_at_caret(false, times),
            // A selection from the keys, and what is selected copied.
            Key::Character("v") => self.toggle_visual(false),
            Key::Character("V") => self.toggle_visual(true),
            Key::Character("y") if visual => self.yank_visual(),
            Key::Character("y") => self.on_copy_selection(),
            Key::Character("Y") => self.yank_lines(times),
            // A page is read on by a view, as in every reader of pages; the
            // code is read by its caret.
            Key::Named(Named::Space) => {
                let views = times as f32 * if modifiers.shift() { -1.0 } else { 1.0 };
                self.scroll_page_on_screen(ui::Scroll::Views(views))
                    .unwrap_or_else(Task::none)
            }
            // Labels on the words in view, to jump to one.
            Key::Character("s") => self.start_code_jump(),
            // Vim's `K`: what the word at the caret is.
            Key::Character("K") => self.toggle_peek_at_caret(),
            _ => Task::none(),
        }
    }

    /// No key waits for another: a prefix typed (`g`, `z`, `y`) and a
    /// number typed before a key are forgotten, as by any key that is not
    /// theirs.
    pub(crate) fn clear_pending_keys(&mut self) {
        self.pending_g = false;
        self.pending_z = false;
        self.pending_y = false;
        self.pending_count = None;
    }

    /// A digit typed where the code has the keys: one more of the number
    /// before a key. `0` begins none — it is the line's start.
    pub(crate) fn count_digit(&mut self, digit: usize) -> bool {
        if digit == 0 && self.pending_count.is_none() {
            return false;
        }
        let so_far = self.pending_count.unwrap_or(0);
        self.pending_count = Some((so_far.saturating_mul(10).saturating_add(digit)).min(9_999_999));
        true
    }

    /// The caret is where a key put it: its selection goes with it, the
    /// view follows — no further than brings its line in, above the Ask
    /// pill — and so does what tells of the line it is on.
    fn caret_moved_by_key(&mut self) -> Task<Message> {
        let pane = self.proj.active;
        let line_height = self.line_height();
        let seen_h = self.code_seen_h(pane);
        let Some(v) = self.active_viewer_mut() else {
            return Task::none();
        };
        v.extend_visual();
        let (line, _) = v.caret.unwrap_or((0, 0));
        let top = v.row_of(line) as f32 * line_height;
        let bottom = top + line_height;
        if top < v.scroll_y {
            v.scroll_y = top;
        } else if bottom > v.scroll_y + seen_h {
            v.scroll_y = bottom - seen_h;
        }
        let y = v.scroll_y;
        self.reader_moved_caret(pane);
        let x = self.across_to_caret(pane);
        let scroll = operation::scroll_to(ui::code_scroll_id(pane), AbsoluteOffset { x, y });
        let follow = self.follow_caret(scroll);
        Task::batch([follow, self.sync_reading_context()])
    }

    /// Move the active pane's caret by `motion`, `times` over (`5j`).
    pub(crate) fn move_cursor_times(
        &mut self,
        motion: viewer::Motion,
        times: usize,
    ) -> Task<Message> {
        if let Some(scrolled) = self.move_on_page(motion, times) {
            return scrolled;
        }
        let Some(v) = self.active_viewer_mut() else {
            return Task::none();
        };
        for _ in 0..times.clamp(1, MOST_TIMES) {
            let before = v.caret;
            v.move_caret(motion);
            // Nowhere further to go: the rest would go nowhere either.
            if v.caret == before {
                break;
            }
        }
        self.caret_moved_by_key()
    }

    /// Go to line `line` (from 1), as a number before `G` or `gg` asks: a
    /// jump, which Back returns from — under a selection made from the
    /// keys, its other end, the selection kept.
    pub(crate) fn go_to_line_by_key(&mut self, line: usize) -> Task<Message> {
        let selecting = self.active_viewer().is_some_and(|v| v.visual.is_some());
        if selecting {
            return self.move_cursor_times(viewer::Motion::ToLine(line.saturating_sub(1)), 1);
        }
        self.update(Message::Editor(EditorMsg::GotoLineNumber(line)))
    }

    /// Scroll the active pane by `halves` half screens, the caret going as
    /// far (`Ctrl-d`, `Ctrl-u`).
    pub(crate) fn scroll_half_pages(&mut self, halves: i32) -> Task<Message> {
        if let Some(task) = self.scroll_page_on_screen(ui::Scroll::Views(0.5 * halves as f32)) {
            return task;
        }
        let line_height = self.line_height();
        if self.active_viewer().is_none() {
            return Task::none();
        }
        let seen_h = self.code_seen_h(self.proj.active);
        let half = (((seen_h / line_height).floor() as i64) / 2).max(1);
        self.scroll_rows(half * i64::from(halves))
    }

    /// Scroll the active pane so that the caret's line is at the top of
    /// the view, in its middle or at its foot (`zt`, `zz`, `zb`): the
    /// caret stays on its line. At the top, under the headers pinned over
    /// the view for it; at the foot, above the Ask pill.
    pub(crate) fn scroll_caret_to(&mut self, place: CaretPlace) -> Task<Message> {
        if self.pages_on_screen().is_some() {
            return Task::none();
        }
        let pane = self.proj.active;
        let line_height = self.line_height();
        let seen_h = self.code_seen_h(pane);
        let Some(v) = self.active_viewer_mut() else {
            return Task::none();
        };
        let Some((line, _)) = v.caret else {
            return Task::none();
        };
        let row = v.row_of(line);
        let seen_rows = (seen_h / line_height).floor().max(1.0) as usize;
        let first = match place {
            CaretPlace::Top => {
                let mut first = row;
                for _ in 0..8 {
                    let pinned = v.sticky_at_row(first).len();
                    if first == 0 || row >= first + pinned {
                        break;
                    }
                    first = row.saturating_sub(pinned);
                }
                first
            }
            CaretPlace::Middle => row.saturating_sub(seen_rows.saturating_sub(1) / 2),
            CaretPlace::Bottom => (row + 1).saturating_sub(seen_rows),
        };
        // As far as the view scrolls: on past the end, until the last line
        // is the first in view (`scroll_rows`).
        let most = v.content_rows().saturating_sub(1);
        let y = first.min(most) as f32 * line_height;
        v.scroll_y = y;
        let x = v.scroll_x;
        self.reader_moved_caret(pane);
        operation::scroll_to(ui::code_scroll_id(pane), AbsoluteOffset { x, y })
    }

    // ------------------------------------------------------------ search

    /// Open the find bar from the code (`/`): what is typed is looked for
    /// from the caret on, and Enter gives the keys back to the code
    /// (`FindState::from_caret`).
    fn find_from_code(&mut self) -> Task<Message> {
        let caret = self.active_viewer().and_then(|v| v.caret);
        let task = self.update(Message::Editor(EditorMsg::FindOpened));
        if self.proj.find.open && !self.code_focused {
            self.proj.find.from_caret = Some(caret.unwrap_or((0, 0)));
        }
        task
    }

    /// Step to the next match of what was last searched for, from the
    /// caret — the one before it, going back — `times` over, round the
    /// file's ends (`n`, `N`). The find bar is shown for it, its field
    /// left alone: the matches are lit and counted there, and the keys
    /// stay the code's for the next step. Nothing searched for yet, the
    /// bar opens to be typed in, as `/` opens it.
    pub(crate) fn find_from_caret(&mut self, forward: bool, times: usize) -> Task<Message> {
        if self.proj.find.query.is_empty() {
            return self.find_from_code();
        }
        let from = self.active_viewer().and_then(|v| v.caret).unwrap_or((0, 0));
        self.find_from(from, forward, times)
    }

    /// [`Self::find_from_caret`], from `from`.
    fn find_from(&mut self, from: Pos, forward: bool, times: usize) -> Task<Message> {
        if self.active_viewer().is_none() {
            return Task::none();
        }
        if !self.proj.find.open {
            self.proj.find.open = true;
            // Every fold open, as the bar opens them: a match is not
            // stepped to unseen.
            if let Some(v) = self.active_viewer_mut() {
                v.expand_all();
            }
        }
        self.recompute_find();
        let find = &mut self.proj.find;
        let n = find.matches.len();
        if n == 0 {
            return Task::none();
        }
        let first = if forward {
            find.matches
                .iter()
                .position(|&(line, col, _)| (line, col) > from)
                .unwrap_or(0)
        } else {
            find.matches
                .iter()
                .rposition(|&(line, col, _)| (line, col) < from)
                .unwrap_or(n - 1)
        };
        let more = (times.max(1) - 1) % n;
        find.current = if forward {
            (first + more) % n
        } else {
            (first + n - more) % n
        };
        self.jump_to_find_match()
    }

    /// Search for the word at the caret, whole, and step to its next
    /// place — the one before, going back (`*`, `#`).
    pub(crate) fn find_word_at_caret(&mut self, forward: bool, times: usize) -> Task<Message> {
        let Some(v) = self.active_viewer() else {
            return Task::none();
        };
        let Some((line, col)) = v.caret else {
            return Task::none();
        };
        let Some((start, _)) = crate::analyze::word_range_at(&v.lines, line, col) else {
            return Task::none();
        };
        let Some(word) = crate::analyze::word_at(&v.lines, line, col) else {
            return Task::none();
        };
        let find = &mut self.proj.find;
        find.query = word;
        // Whole words for this word, unless the reader had it on already.
        find.word_by_star |= !find.whole_word;
        find.whole_word = true;
        find.regex = false;
        // From the word's own start: going back from inside it, the word
        // itself is not the one before.
        self.find_from((line, start), forward, times)
    }

    // ------------------------------------------------------------ selection

    /// Begin a selection from the keys at the caret — of characters
    /// (`v`), or of whole lines (`V`) — or end the one being made; the
    /// other key turns one into the other.
    pub(crate) fn toggle_visual(&mut self, lines: bool) -> Task<Message> {
        if self.pages_on_screen().is_some() {
            return Task::none();
        }
        let pane = self.proj.active;
        let Some(v) = self.active_viewer_mut() else {
            return Task::none();
        };
        match v.visual {
            Some(visual) if visual.lines == lines => {
                v.visual = None;
                v.selection = None;
            }
            Some(visual) => {
                v.visual = Some(Visual { lines, ..visual });
                v.extend_visual();
            }
            None => {
                let anchor = v.caret.unwrap_or((0, 0));
                v.caret = Some(anchor);
                v.visual = Some(Visual { anchor, lines });
                v.extend_visual();
            }
        }
        self.reader_moved_caret(pane);
        Task::none()
    }

    /// End a selection being made from the keys, if there is one: said
    /// whether there was (Esc ends it before anything under it).
    pub(crate) fn end_visual(&mut self) -> bool {
        let Some(v) = self.active_viewer_mut() else {
            return false;
        };
        if v.visual.take().is_none() {
            return false;
        }
        v.selection = None;
        true
    }

    /// Copy a selection made from the keys (`y`): it ends, the caret at
    /// its start, as vim leaves it.
    pub(crate) fn yank_visual(&mut self) -> Task<Message> {
        let Some(v) = self.active_viewer_mut() else {
            return Task::none();
        };
        let Some(text) = v.visual_text() else {
            return Task::none();
        };
        let start = v.selection_ordered().map(|(from, _)| from);
        v.visual = None;
        v.selection = None;
        if let Some(start) = start {
            v.caret = Some(start);
        }
        self.copied(text)
    }

    /// Copy the caret's line, and `lines - 1` after it (`yy`, `Y`).
    pub(crate) fn yank_lines(&mut self, lines: usize) -> Task<Message> {
        let Some(v) = self.active_viewer() else {
            return Task::none();
        };
        let (line, _) = v.caret.unwrap_or((0, 0));
        let text = v.lines_text(line, line.saturating_add(lines.max(1) - 1));
        self.copied(text)
    }

    /// `text` to the clipboard, the status line saying how much.
    fn copied(&mut self, text: String) -> Task<Message> {
        if text.is_empty() {
            return Task::none();
        }
        let n = text.lines().count().max(1);
        self.status = trn!("Copied 1 line", "Copied {n} lines", n);
        iced::clipboard::write(text)
    }

    // ------------------------------------------------------------ jump

    /// Put a label on every word in view (`s`): typed, the caret goes to
    /// its word — the nearest words have a single letter. Nothing to label,
    /// nothing comes up.
    pub(crate) fn start_code_jump(&mut self) -> Task<Message> {
        let pane = self.proj.active;
        let line_height = self.line_height();
        let Some(doc) = self.active_find_doc() else {
            return Task::none();
        };
        if ui::pane_cover(self).is_some() {
            return Task::none();
        }
        let Some(v) = self.active_viewer().filter(|v| v.reads_as_code()) else {
            return Task::none();
        };
        // Every row in view under the headers pinned over its top — the
        // one cut by the view's foot too, and those beside the Ask pill:
        // a row with no labels read as one `s` had missed.
        let top = v.scroll_y / line_height;
        let pinned = v.sticky_at_row(top as usize).len();
        let first = (top + pinned as f32).ceil() as usize;
        let last = (top + v.viewport_h.max(line_height) / line_height).ceil() as usize;
        let caret = v.caret.unwrap_or((v.line_at_row(first), 0));
        let mut places = v.word_starts(first..last.max(first), JUMP_MAX_COL);
        places.retain(|&at| at != caret);
        // Nearest first: by rows, then along the line.
        let caret_row = v.row_of(caret.0);
        places.sort_by_key(|&(line, col)| {
            (v.row_of(line).abs_diff(caret_row), col.abs_diff(caret.1))
        });
        let codes = jump_codes(places.len());
        let targets: Vec<(String, Pos)> = codes.into_iter().zip(places).collect();
        if targets.is_empty() {
            return Task::none();
        }
        self.code_jump = Some(CodeJump {
            pane,
            doc,
            targets,
            typed: String::new(),
        });
        Task::none()
    }

    /// Whether the jump labels are up over the code the keys are on now:
    /// put away, if what they were dealt for is no longer it.
    pub(crate) fn code_jump_up(&mut self) -> bool {
        let Some(jump) = &self.code_jump else {
            return false;
        };
        let still = self.code_focused
            && jump.pane == self.proj.active
            && self.active_find_doc().as_ref() == Some(&jump.doc)
            && ui::pane_cover(self).is_none()
            && !ui::active_overlay(self).is_some_and(|o| o.holds_keys());
        if !still {
            self.code_jump = None;
        }
        still
    }

    /// A key typed with the jump labels up: one more letter of a label —
    /// the caret goes there once it is one — or Backspace, which takes a
    /// letter back. Esc, and any key no label goes on with, puts them
    /// away, and does no more.
    pub(crate) fn code_jump_key(&mut self, key: &keyboard::Key) -> Task<Message> {
        use keyboard::Key;
        use keyboard::key::Named;
        let Some(jump) = self.code_jump.as_mut() else {
            return Task::none();
        };
        match key.as_ref() {
            Key::Named(Named::Backspace) if !jump.typed.is_empty() => {
                jump.typed.pop();
                return Task::none();
            }
            Key::Character(c) => {
                // A capital is its letter: with Caps Lock on, the labels
                // still answer.
                let typed = format!("{}{}", jump.typed, c.to_lowercase());
                if let Some(&(_, at)) = jump.targets.iter().find(|(code, _)| *code == typed) {
                    self.code_jump = None;
                    return self.jump_caret_to(at);
                }
                if jump
                    .targets
                    .iter()
                    .any(|(code, _)| code.starts_with(&typed))
                {
                    jump.typed = typed;
                    return Task::none();
                }
            }
            _ => {}
        }
        self.code_jump = None;
        Task::none()
    }

    /// The caret to `at`, where a label was: a selection being made from
    /// the keys goes there with it, any other is let go.
    fn jump_caret_to(&mut self, at: Pos) -> Task<Message> {
        let Some(v) = self.active_viewer_mut() else {
            return Task::none();
        };
        v.caret = Some(at);
        if v.visual.is_none() {
            v.selection = None;
        }
        self.caret_moved_by_key()
    }

    /// The labels to draw over `pane`'s code: what is left to type of each
    /// one that what was typed still leads to, where its word starts.
    pub(crate) fn code_jump_labels(&self, pane: usize, v: &Viewer) -> Vec<codeview::JumpLabel> {
        let Some(jump) = &self.code_jump else {
            return Vec::new();
        };
        if jump.pane != pane
            || pane != self.proj.active
            || !self.code_focused
            || jump.doc != (v.abs.clone(), v.lines_generation())
        {
            return Vec::new();
        }
        jump.targets
            .iter()
            .filter_map(|(code, (line, col))| {
                let left = code.strip_prefix(jump.typed.as_str())?;
                Some(codeview::JumpLabel {
                    line: *line,
                    col: *col,
                    code: left.to_string(),
                })
            })
            .collect()
    }
}
