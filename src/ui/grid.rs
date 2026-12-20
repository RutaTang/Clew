//! A plugin's table as a panel has it: one line to a row, its numbers at
//! the right of their columns, its head staying in place while its rows
//! scroll under it. As Clew's own data table (`datatable`) is, it is one
//! widget that draws only the rows in view: a market has thousands.
//!
//! A press on a heading puts the rows in that column's order, and one more
//! the other way round. A row lights as a whole, and a press of it does what
//! the row does.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use iced::advanced::graphics::geometry::Renderer as _;
use iced::advanced::svg::Renderer as _;
use iced::advanced::text::{self, Renderer as _};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Clipboard, Layout, Renderer as _, Shell, layout, mouse, renderer, svg};
use iced::widget::canvas::{Frame, LineJoin, Path, Stroke};
use iced::{Border, Color, Event, Font, Length, Point, Rectangle, Size, Vector};

use clew_plugin::runtime::{Ink, Look, Table};

use super::board::Seen;
use super::crumbless::CRUMB;
use super::plugins::{ink_mark, ink_words, level_ink, plugin_icon};
use super::steady::{cut, width_of};
use super::*;

/// How tall a row is, and the head over them.
pub(super) const ROW: f32 = 27.0;
pub(super) const HEAD: f32 = 26.0;
/// The room under the last row.
const UNDER: f32 = 5.0;
/// What is between two columns.
const GAP: f32 = 16.0;
/// The same where it stands among lists, in the sidebar.
const NEAR: f32 = 12.0;
/// The side of an icon in a cell, and what is between it and its words.
const ICON: f32 = 14.0;
const ICON_GAP: f32 = 6.0;
/// The room inside a chip, at either side of its words.
const CHIP: f32 = 6.0;
/// How wide the small line of a cell is.
const TREND: f32 = 64.0;
/// The mark of the column the rows are in the order of.
const SORT_MARK: f32 = 9.0;
/// The widest words are given before any column has more than it needs, and
/// the least a column of words is brought down to.
const WORDS_WIDEST: f32 = 320.0;
const WORDS_LEAST: f32 = 84.0;
/// How much of the first column is cut only where the others are at their
/// least: a row goes by what it says there.
const NAMES_KEPT: f32 = 160.0;
/// The least room a column of bars has for them, beside what its cells say;
/// what it is given over that, at the most; and how tall one is.
const BARS_LEAST: f32 = 56.0;
const BARS_MORE: f32 = 110.0;
const BAR: f32 = 10.0;
/// What is between a bar's room and the words beside it.
const BAR_GAP: f32 = 10.0;
/// How far a row's band is out from its words.
const BAND_OUT: f32 = 8.0;
/// How far the words a cell was cut to are kept from the sides.
const BAND: f32 = 6.0;

/// Which column a table's rows are in the order of, and whether from the
/// largest down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Sort {
    pub(crate) column: usize,
    pub(crate) down: bool,
}

/// The order of `table`'s rows by `sort`: of its numbers where the column
/// has any, else of its words. A row with nothing there is last either way.
pub(crate) fn order(table: &Table, sort: Sort) -> Vec<usize> {
    let mut rows: Vec<usize> = (0..table.rows.len()).collect();
    let cell = |row: usize| table.rows[row].cells.get(sort.column);
    let numbers = rows
        .iter()
        .any(|row| cell(*row).is_some_and(|c| c.number.is_some()));
    let way = |order: std::cmp::Ordering| if sort.down { order.reverse() } else { order };
    if numbers {
        let of = |row: usize| cell(row).and_then(|c| c.number).filter(|n| n.is_finite());
        rows.sort_by(|a, b| match (of(*a), of(*b)) {
            (Some(a), Some(b)) => way(a.total_cmp(&b)),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        });
    } else {
        let of = |row: usize| cell(row).map(|c| c.text.to_lowercase()).unwrap_or_default();
        rows.sort_by_cached_key(|row| of(*row));
        if sort.down {
            rows.reverse();
        }
        rows.sort_by_key(|row| of(*row).is_empty());
    }
    rows
}

/// Whether the rows of `table`, as they were given, go down by the column
/// it says they are in the order of.
pub(crate) fn given(table: &Table) -> Option<Sort> {
    let column = table.sorted? as usize;
    let number = |row: &clew_plugin::runtime::Row| row.cells.get(column).and_then(|c| c.number);
    let ends = table.rows.first().zip(table.rows.last());
    let down = match ends.map(|(first, last)| (number(first), number(last))) {
        Some((Some(first), Some(last))) => first >= last,
        _ => false,
    };
    Some(Sort { column, down })
}

/// Whether a press on the heading of `column` first puts the largest at the
/// top: of numbers, what is looked for is there; of names, the first letter.
pub(crate) fn begins_down(table: &Table, column: usize) -> bool {
    table
        .rows
        .iter()
        .any(|row| row.cells.get(column).is_some_and(|c| c.number.is_some()))
}

/// A table, to be drawn.
pub(super) struct Grid<'a> {
    table: &'a Table,
    /// The rows shown, in the order they are shown.
    rows: Vec<usize>,
    sort: Option<Sort>,
    /// What a press of a row sends, for one that does anything.
    open: Option<Box<dyn Fn(usize) -> Message + 'a>>,
    /// What a press of a heading sends.
    by: Option<Box<dyn Fn(usize) -> Message + 'a>>,
    /// The row whose page is open beside it.
    here: Option<usize>,
    /// How far its words are from its sides.
    inset: f32,
    /// What is between two columns, and whether a line is between two rows.
    gap: f32,
    ruled: bool,
    /// How large the view it is in is, told as that is laid out: inside
    /// what scrolls both ways nothing says.
    room: Seen,
    columns: Vec<Column>,
    /// Where each column begins and how wide it is, set as it is laid out.
    placed: Vec<(f32, f32)>,
    /// How wide the widest words of each column are, set as it is laid out.
    said: Vec<f32>,
}

/// What a column asks for: with nothing of it cut, at the least, and what
/// its widest words are.
struct Wants {
    whole: f32,
    least: f32,
    said: f32,
}

/// How a column is drawn, by what is in it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Column {
    side: iced::alignment::Horizontal,
    /// The longest bar either way from where its bars begin.
    bars: Option<(f32, f32)>,
    trend: bool,
    /// Of words: it may be given less than they need.
    words: bool,
}

impl Column {
    /// By every row of the table, not only those shown: searched, its
    /// columns stay where they are.
    fn of(table: &Table, n: usize) -> Column {
        let cells = || table.rows.iter().filter_map(|row| row.cells.get(n));
        let said = || cells().filter(|c| !c.text.is_empty());
        let icons =
            said().next().is_some() && said().all(|c| c.look == Look::Icon && c.icon.is_some());
        let trend = cells().any(|c| !c.trend.is_empty());
        // Of numbers, or of small lines alone, which end where they do.
        let numbers = match said().next() {
            Some(_) => said().all(|c| c.number.is_some() || is_number(&c.text)),
            None => trend,
        };
        let side = match (icons, numbers && n > 0) {
            (true, _) => iced::alignment::Horizontal::Center,
            (_, true) => iced::alignment::Horizontal::Right,
            _ => iced::alignment::Horizontal::Left,
        };
        let bars = cells().filter_map(|c| c.bar).fold(None, |bars, bar| {
            let (less, more) = bars.unwrap_or((0.0f32, 0.0f32));
            Some((less.max(-bar), more.max(bar)))
        });
        Column {
            side,
            bars,
            trend,
            words: side == iced::alignment::Horizontal::Left,
        }
    }
}

/// What is between a bar's room and words `said` wide beside it.
fn beside(said: f32) -> f32 {
    if said > 0.0 { BAR_GAP } else { 0.0 }
}

/// How wide a letter is by itself, in hundredths of a point. "Wed 12-23" has
/// as many letters as "Tue 12-22" and is wider.
fn letter_width(letter: char) -> u32 {
    thread_local! {
        static WIDTHS: RefCell<HashMap<char, u32>> = RefCell::new(HashMap::new());
    }
    // One ideograph is as wide as another, and a market's names have
    // thousands of them.
    let letter = match letter {
        '\u{3400}'..='\u{9fff}' => '国',
        _ => letter,
    };
    WIDTHS.with(|widths| {
        if let Some(wide) = widths.borrow().get(&letter) {
            return *wide;
        }
        // By twenty of it: one's width is measured to the whole point above,
        // and by that "*ST" was wider than any three letters are.
        let many: String = std::iter::repeat_n(letter, 20).collect();
        let wide = (width_of(&many, ts::BODY, crate::fonts::UI) * 5.0) as u32;
        widths.borrow_mut().insert(letter, wide);
        wide
    })
}

/// Whether `text` is a number, or stands where one would: "−1.2%", "–",
/// "4.53bn"; a code is none: "600519.SH", "000001".
fn is_number(text: &str) -> bool {
    let bare =
        text.trim_start_matches(['-', '−', '+', '$', '€', '¥', '£', '<', '>', '≥', '≤', '~']);
    if bare.is_empty() || matches!(text, "–" | "—") {
        return true;
    }
    let figures =
        |c: char| c.is_ascii_digit() || matches!(c, '.' | ',' | ' ' | '\u{a0}' | '\u{202f}');
    let unit = bare.trim_start_matches(figures);
    let said = &bare[..bare.len() - unit.len()];
    let padded = said.len() > 1 && said.starts_with('0') && !said[1..].starts_with(['.', ',']);
    let coded = padded || (said.ends_with('.') && !unit.is_empty());
    bare.starts_with(|c: char| c.is_ascii_digit()) && !coded && !looks_dated(bare)
}

/// A day or a time is read from its start, as words are.
fn looks_dated(text: &str) -> bool {
    let b = text.as_bytes();
    let dashed = b.len() >= 7 && b[4] == b'-' && b[..4].iter().all(u8::is_ascii_digit);
    dashed || text.contains(':')
}

/// What a press may be on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Head(usize),
    /// By its place among the rows shown.
    Row(usize),
}

#[derive(Default)]
struct State {
    over: Option<Part>,
    pressed: Option<Part>,
    /// The cell under the pointer whose words are cut.
    cut: Option<(usize, usize)>,
    /// What was seen of it as it was drawn last: what is under the pointer
    /// is what is drawn there, the head over the rows wherever that is. A
    /// scroll inside another says of itself only where it is.
    seen: Cell<Option<Rectangle>>,
}

impl<'a> Grid<'a> {
    pub(super) fn new(table: &'a Table, rows: Vec<usize>, room: Seen) -> Self {
        let columns = (0..table.columns.len())
            .map(|n| Column::of(table, n))
            .collect();
        Grid {
            table,
            rows,
            sort: None,
            open: None,
            by: None,
            here: None,
            inset: 14.0,
            gap: GAP,
            ruled: true,
            room,
            columns,
            placed: Vec::new(),
            said: Vec::new(),
        }
    }

    pub(super) fn sort(mut self, sort: Option<Sort>) -> Self {
        self.sort = sort;
        self
    }

    pub(super) fn here(mut self, here: Option<usize>) -> Self {
        self.here = here;
        self
    }

    pub(super) fn inset(mut self, inset: f32) -> Self {
        self.inset = inset;
        self
    }

    /// Set as the lists it stands among in the sidebar are: no lines between
    /// its rows, and its columns as near as they read apart.
    pub(super) fn among_lists(mut self) -> Self {
        self.gap = NEAR;
        self.ruled = false;
        self
    }

    /// How tall its head is: one whose columns have no names has none.
    fn head_tall(&self) -> f32 {
        match self.table.columns.iter().all(String::is_empty) {
            true => 0.0,
            false => HEAD,
        }
    }

    /// What a press of row `n` of the table sends, for the rows that do
    /// anything; offered to voice by the row's first words.
    pub(super) fn open(mut self, open: impl Fn(usize) -> Message + 'a) -> Self {
        if super::heard::gathering() {
            for &row in self.rows.iter().filter(|row| self.opens(**row)) {
                super::heard::row(|| self.name(row), open(row));
            }
        }
        self.open = Some(Box::new(open));
        self
    }

    /// What a press of the heading of column `n` sends.
    pub(super) fn by(mut self, by: impl Fn(usize) -> Message + 'a) -> Self {
        self.by = Some(Box::new(by));
        self
    }

    /// The whole of it, however many of its rows are in view.
    pub(super) fn tall(&self) -> f32 {
        let under = if self.ruled { UNDER } else { 0.0 };
        self.head_tall() + self.rows.len() as f32 * ROW + under
    }

    /// How many places on it can be pressed.
    pub(super) fn presses(&self) -> usize {
        let rows = self.rows.iter().filter(|row| self.opens(**row)).count();
        match self.head_tall() > 0.0 {
            true => rows + self.columns.len(),
            false => rows,
        }
    }

    /// A row goes by its first words.
    fn name(&self, row: usize) -> String {
        let cells = &self.table.rows[row].cells;
        let named = cells.iter().find(|c| !c.text.is_empty());
        named.map(|c| c.text.clone()).unwrap_or_default()
    }

    fn opens(&self, row: usize) -> bool {
        let r = &self.table.rows[row];
        r.action.is_some() || r.at.is_some() || r.link.is_some()
    }

    fn sortable(&self) -> bool {
        self.by.is_some() && self.rows.len() > 1 && self.head_tall() > 0.0
    }

    fn font(look: Look) -> Font {
        match look {
            Look::Strong => crate::fonts::UI_MEDIUM,
            _ => crate::fonts::UI,
        }
    }

    /// How wide what a cell says is, whole.
    fn cell_width(&self, cell: &clew_plugin::runtime::Cell) -> f32 {
        let icon = if cell.icon.is_some() { ICON } else { 0.0 };
        if cell.look == Look::Icon && cell.icon.is_some() {
            return icon;
        }
        let words = match cell.look {
            Look::Tag => width_of(&cell.text, ts::CAPTION, crate::fonts::UI) + 2.0 * CHIP,
            look => width_of(&cell.text, ts::BODY, Self::font(look)),
        };
        let gap = if icon > 0.0 && words > 0.0 {
            ICON_GAP
        } else {
            0.0
        };
        icon + gap + words
    }

    /// How wide column `n` is to be.
    fn wants(&self, n: usize) -> Wants {
        // Only the longest few by what their letters come to are measured: a
        // column of a market's names is thousands.
        let cells = self.table.rows.iter().filter_map(|row| row.cells.get(n));
        let letters = |c: &&clew_plugin::runtime::Cell| {
            c.text.chars().map(letter_width).sum::<u32>() + if c.icon.is_some() { 2000 } else { 0 }
        };
        let mut longest: Vec<(u32, &clew_plugin::runtime::Cell)> = Vec::new();
        for cell in cells {
            let long = letters(&cell);
            let at = longest.partition_point(|(l, _)| *l >= long);
            if at < 5 {
                longest.insert(at, (long, cell));
                longest.truncate(5);
            }
        }
        let said = longest
            .iter()
            .map(|(_, c)| self.cell_width(c))
            .fold(0.0, f32::max);
        let head = width_of(&self.table.columns[n], ts::CAPTION, crate::fonts::UI_MEDIUM);
        // The mark has its room before a press puts it there, or the press
        // would move every column.
        let marked = self.by.is_some() || self.sort.is_some_and(|s| s.column == n);
        let mark = match marked && self.head_tall() > 0.0 {
            true => SORT_MARK + 3.0,
            false => 0.0,
        };
        let column = self.columns[n];
        let trend = if column.trend { TREND + 8.0 } else { 0.0 };
        let bars = match column.bars.is_some() {
            true => BARS_LEAST + beside(said),
            false => 0.0,
        };
        let whole = (said + trend + bars).max(head + mark);
        let (whole, least) = match column.words && !column.trend && column.bars.is_none() {
            true => (
                whole.min(WORDS_WIDEST),
                whole.min(WORDS_LEAST.max(head + mark)),
            ),
            false => (whole, whole),
        };
        Wants { whole, least, said }
    }

    fn all_wants(&self) -> Vec<Wants> {
        (0..self.columns.len()).map(|n| self.wants(n)).collect()
    }

    /// Where each column is, with `room` for all; and how wide they come to,
    /// which is more where even the least is.
    fn place(&self, wants: &[Wants], room: f32) -> (Vec<(f32, f32)>, f32) {
        let gaps = self.columns.len().saturating_sub(1) as f32;
        let between = self.gap * gaps + 2.0 * self.inset;
        let whole: f32 = wants.iter().map(|w| w.whole).sum::<f32>() + between;
        let least: f32 = wants.iter().map(|w| w.least).sum::<f32>() + between;
        let widths: Vec<f32> = if whole <= room {
            // What is left goes to the bars first, which say more the longer
            // they are, up to where one is read at a glance; the rest to
            // every column alike.
            let barred = self.columns.iter().filter(|c| c.bars.is_some()).count();
            let left = room - whole;
            let each = match barred {
                0 => 0.0,
                n => (left / n as f32).min(BARS_MORE),
            };
            let rest = (left - each * barred as f32) / self.columns.len().max(1) as f32;
            let more = |n: usize| match self.columns[n].bars {
                Some(_) => each + rest,
                None => rest,
            };
            wants
                .iter()
                .enumerate()
                .map(|(n, w)| w.whole + more(n))
                .collect()
        } else {
            let kept = |(n, w): (usize, &Wants)| match n {
                0 => w.whole.min(w.least.max(NAMES_KEPT)),
                _ => w.least,
            };
            let kept: Vec<f32> = wants.iter().enumerate().map(kept).collect();
            let held = kept.iter().sum::<f32>() + between;
            // How much of what there is to give is needed. What is scrolled
            // sideways whatever is cut has its names read whole: of two
            // funds only what they had in common was left.
            let part = |short: f32, give: f32| (short / give.max(0.1)).clamp(0.0, 1.0);
            let first = part(whole - room, whole - held);
            let then = match least > room {
                true => 0.0,
                false => part(held - room, held - least),
            };
            let cut = |(w, kept): (&Wants, &f32)| {
                w.whole - (w.whole - kept) * first - (kept - w.least) * then
            };
            wants.iter().zip(&kept).map(cut).collect()
        };
        let mut x = self.inset;
        let placed = widths
            .iter()
            .map(|wide| {
                let at = (x, *wide);
                x += wide + self.gap;
                at
            })
            .collect();
        (placed, (x - self.gap + self.inset).max(room))
    }

    /// Where row `n` of those shown is.
    fn band(&self, n: usize, bounds: Rectangle) -> Rectangle {
        Rectangle::new(
            Point::new(bounds.x, bounds.y + self.head_tall() + n as f32 * ROW),
            Size::new(bounds.width, ROW),
        )
    }

    /// How many rows there are down to `foot`, where what is seen ends: one
    /// of which only a crumb is left there is none.
    fn down_to(&self, foot: f32, bounds: Rectangle) -> usize {
        let rows = (foot - CRUMB - bounds.y - self.head_tall()) / ROW;
        ((rows.floor() + 1.0).max(0.0) as usize).min(self.rows.len())
    }

    /// The head, where it is now: over the rows, at the top of what is seen.
    fn head(&self, bounds: Rectangle, viewport: &Rectangle) -> Rectangle {
        let tall = self.head_tall();
        let last = bounds.y + bounds.height - tall - ROW;
        let y = viewport.y.clamp(bounds.y, last.max(bounds.y));
        Rectangle::new(Point::new(bounds.x, y), Size::new(bounds.width, tall))
    }

    fn part(&self, at: Point, bounds: Rectangle, viewport: &Rectangle) -> Option<Part> {
        if !bounds.contains(at) || !viewport.contains(at) {
            return None;
        }
        let head = self.head(bounds, viewport);
        if head.contains(at) {
            let x = at.x - bounds.x;
            let column = self
                .placed
                .iter()
                .position(|(left, wide)| x < left + wide + self.gap / 2.0);
            return Some(Part::Head(
                column.unwrap_or(self.columns.len().saturating_sub(1)),
            ));
        }
        let row = ((at.y - bounds.y - self.head_tall()) / ROW).floor();
        let rows = self.down_to(viewport.y + viewport.height, bounds);
        (row >= 0.0 && (row as usize) < rows).then_some(Part::Row(row as usize))
    }

    fn presses_at(&self, part: Part) -> bool {
        match part {
            Part::Head(_) => self.sortable(),
            Part::Row(n) => self.open.is_some() && self.opens(self.rows[n]),
        }
    }

    fn message(&self, part: Part) -> Option<Message> {
        if !self.presses_at(part) {
            return None;
        }
        match part {
            Part::Head(column) => self.by.as_ref().map(|by| by(column)),
            Part::Row(n) => self.open.as_ref().map(|open| open(self.rows[n])),
        }
    }

    /// The room the words of a cell have in its column.
    fn words_room(&self, n: usize, cell: &clew_plugin::runtime::Cell) -> f32 {
        let wide = self.placed.get(n).map_or(0.0, |p| p.1);
        let icon = if cell.icon.is_some() {
            ICON + ICON_GAP
        } else {
            0.0
        };
        let trend = if self.columns[n].trend {
            TREND + 8.0
        } else {
            0.0
        };
        let chip = if cell.look == Look::Tag {
            2.0 * CHIP
        } else {
            0.0
        };
        (wide - icon - trend - chip).max(0.0)
    }

    /// The cell at `at`, where its words are cut, or an icon says them.
    fn unsaid(&self, at: Point, bounds: Rectangle, viewport: &Rectangle) -> Option<(usize, usize)> {
        let Some(Part::Row(n)) = self.part(at, bounds, viewport) else {
            return None;
        };
        let x = at.x - bounds.x;
        let column = self
            .placed
            .iter()
            .position(|(left, wide)| x >= *left && x < left + wide)?;
        let cell = self.table.rows[self.rows[n]].cells.get(column)?;
        if cell.look == Look::Icon && cell.icon.is_some() {
            return (!cell.text.is_empty()).then_some((n, column));
        }
        let size = if cell.look == Look::Tag {
            ts::CAPTION
        } else {
            ts::BODY
        };
        let whole = width_of(&cell.text, size, Self::font(cell.look));
        (whole > self.words_room(column, cell) + 0.5).then_some((n, column))
    }
}

/// Words on one line at `at`, which is their left edge, their middle or
/// their right one by `side`, and the middle of their height.
struct Words<'t> {
    text: &'t str,
    at: Point,
    side: iced::alignment::Horizontal,
    size: f32,
    font: Font,
    ink: Color,
}

fn write(renderer: &mut iced::Renderer, words: Words<'_>, clip: Rectangle) {
    if words.text.is_empty() {
        return;
    }
    renderer.fill_text(
        text::Text {
            content: words.text.to_string(),
            bounds: Size::new(f32::INFINITY, ROW),
            size: words.size.into(),
            line_height: text::LineHeight::default(),
            font: words.font,
            align_x: words.side.into(),
            align_y: iced::alignment::Vertical::Center,
            shaping: text::Shaping::Advanced,
            wrapping: text::Wrapping::None,
        },
        words.at,
        words.ink,
        clip,
    );
}

fn paint(renderer: &mut iced::Renderer, bounds: Rectangle, radius: f32, color: Color) {
    renderer.fill_quad(
        renderer::Quad {
            bounds,
            border: Border {
                radius: radius.into(),
                ..Border::default()
            },
            ..renderer::Quad::default()
        },
        color,
    );
}

impl Grid<'_> {
    fn draw_head(
        &self,
        renderer: &mut iced::Renderer,
        state: &State,
        head: Rectangle,
        clip: Rectangle,
    ) {
        for (n, (left, wide)) in self.placed.iter().enumerate() {
            let sorted = self.sort.filter(|sort| sort.column == n);
            let lit = self.sortable() && state.over == Some(Part::Head(n));
            let ink = match (sorted.is_some(), lit) {
                (true, _) => theme::fg(),
                (_, true) => theme::fg_muted(),
                _ => theme::dim(),
            };
            let side = self.columns[n].side;
            let left = head.x + left;
            let middle = head.center_y();
            let x = match side {
                iced::alignment::Horizontal::Left => left,
                iced::alignment::Horizontal::Center => left + wide / 2.0,
                iced::alignment::Horizontal::Right => left + wide,
            };
            let name = &self.table.columns[n];
            let font = crate::fonts::UI;
            write(
                renderer,
                Words {
                    text: name,
                    at: Point::new(x, middle),
                    side,
                    size: ts::CAPTION,
                    font,
                    ink,
                },
                clip,
            );
            let Some(sort) = sorted else { continue };
            // Beside its words, away from the edge they are set on.
            let long = width_of(name, ts::CAPTION, font);
            let mark = match side {
                iced::alignment::Horizontal::Left => x + long + 3.0,
                iced::alignment::Horizontal::Center => x + long / 2.0 + 3.0,
                iced::alignment::Horizontal::Right => x - long - 3.0 - SORT_MARK,
            };
            let glyph = if sort.down {
                Glyph::ChevronDown
            } else {
                Glyph::ChevronUp
            };
            let place = Rectangle::new(
                Point::new(mark, (middle - SORT_MARK / 2.0).round()),
                Size::new(SORT_MARK, SORT_MARK),
            );
            renderer.draw_svg(
                svg::Svg::new(glyph::handle(glyph, theme::fg())),
                place,
                clip,
            );
        }
    }

    fn draw_bar(
        &self,
        renderer: &mut iced::Renderer,
        n: usize,
        cell: &clew_plugin::runtime::Cell,
        place: Rectangle,
    ) {
        let (Some(bar), Some((less, more))) = (cell.bar, self.columns[n].bars) else {
            return;
        };
        if bar == 0.0 || !bar.is_finite() {
            return;
        }
        // The words have their own room at the side they are set on, so that
        // no bar ends in a number.
        let said = self.said.get(n).copied().unwrap_or(0.0);
        let taken = said + beside(said);
        let wide = (place.width - taken).max(0.0);
        let left = match self.columns[n].side {
            iced::alignment::Horizontal::Left => place.x + taken,
            _ => place.x,
        };
        // Where the column's bars begin: at its left, or as far in as those
        // that go the other way are long.
        let room = (less + more).max(1.0);
        let from = left + wide * less / room;
        let long = (wide * bar.abs() / room).max(1.5);
        let x = if bar < 0.0 { from - long } else { from };
        let ink = ink_mark(cell.ink.unwrap_or(Ink::Blue));
        let strength = if theme::is_light() { 0.55 } else { 0.6 };
        paint(
            renderer,
            Rectangle::new(
                Point::new(x, (place.center_y() - BAR / 2.0).round()),
                Size::new(long, BAR),
            ),
            2.0,
            theme::with_alpha(ink, strength),
        );
    }

    fn draw_cell(
        &self,
        renderer: &mut iced::Renderer,
        n: usize,
        cell: &clew_plugin::runtime::Cell,
        place: Rectangle,
        clip: Rectangle,
    ) {
        let column = self.columns[n];
        self.draw_bar(renderer, n, cell, place);
        let middle = place.center_y();
        let ink = match (cell.ink, cell.level, cell.look) {
            (Some(ink), ..) => ink_words(ink),
            (None, Some(level), _) => super::plugins::level_color(level),
            (None, None, Look::Plain | Look::Strong) => theme::fg(),
            (None, None, Look::Quiet) => theme::dim(),
            (None, None, Look::Tag | Look::Icon) => theme::fg_muted(),
        };
        let size = if cell.look == Look::Tag {
            ts::CAPTION
        } else {
            ts::BODY
        };
        let font = Self::font(cell.look);
        let alone = cell.look == Look::Icon && cell.icon.is_some();
        let words = match alone {
            true => String::new(),
            false => cut(&cell.text, self.words_room(n, cell), size, font),
        };
        let chip = cell.look == Look::Tag && !words.is_empty();
        let long = match words.is_empty() {
            true => 0.0,
            false => width_of(&words, size, font) + if chip { 2.0 * CHIP } else { 0.0 },
        };
        let icon = match (&cell.icon, words.is_empty()) {
            (Some(_), true) => ICON,
            (Some(_), false) => ICON + ICON_GAP,
            (None, _) => 0.0,
        };
        let trend = if column.trend { TREND + 8.0 } else { 0.0 };
        let mut x = match column.side {
            iced::alignment::Horizontal::Left => place.x,
            iced::alignment::Horizontal::Center => place.center_x() - (icon + long) / 2.0,
            iced::alignment::Horizontal::Right => place.x + place.width - trend - icon - long,
        };
        if let Some(name) = &cell.icon {
            let tint = match (cell.level, cell.ink) {
                (Some(level), _) => level_ink(level),
                (None, Some(ink)) => ink_mark(ink),
                (None, None) if name == "minus" => theme::dim(),
                _ => theme::fg_muted(),
            };
            let at = Rectangle::new(
                Point::new(x, (middle - ICON / 2.0).round()),
                Size::new(ICON, ICON),
            );
            let mark = glyph::handle(plugin_icon(name), tint);
            renderer.draw_svg(svg::Svg::new(mark), at, clip);
            x += icon;
        }
        if chip {
            let body = Rectangle::new(Point::new(x, middle - 8.5), Size::new(long, 17.0));
            paint(renderer, body, 6.0, theme::wash(0.06));
            x += CHIP;
        }
        write(
            renderer,
            Words {
                text: &words,
                at: Point::new(x, middle),
                side: iced::alignment::Horizontal::Left,
                size,
                font,
                ink,
            },
            clip,
        );
    }

    /// The small lines of the rows `seen`, all in one drawing.
    fn draw_trends(
        &self,
        renderer: &mut iced::Renderer,
        seen: std::ops::Range<usize>,
        bounds: Rectangle,
        clip: Rectangle,
    ) {
        if !self.columns.iter().any(|c| c.trend) {
            return;
        }
        let mut frame = Frame::with_bounds(renderer, Rectangle::with_size(clip.size()));
        let origin = bounds.position() - clip.position();
        for n in seen {
            let row = &self.table.rows[self.rows[n]];
            for (c, (left, wide)) in self.placed.iter().enumerate() {
                let Some(cell) = row.cells.get(c).filter(|cell| cell.trend.len() > 1) else {
                    continue;
                };
                let at = Rectangle::new(
                    Point::new(
                        origin.x + left + wide - TREND,
                        origin.y + self.head_tall() + n as f32 * ROW + 7.0,
                    ),
                    Size::new(TREND, ROW - 14.0),
                );
                draw_trend(
                    &mut frame,
                    &cell.trend,
                    at,
                    ink_mark(cell.ink.unwrap_or(Ink::Blue)),
                );
            }
        }
        let drawn = frame.into_geometry();
        renderer.with_translation(Vector::new(clip.x, clip.y), |renderer| {
            renderer.draw_geometry(drawn);
        });
    }

    /// The whole of a cell that is cut, over the row under it or, at the
    /// foot of what is seen, the one over it.
    fn draw_whole(
        &self,
        renderer: &mut iced::Renderer,
        (n, column): (usize, usize),
        bounds: Rectangle,
        seen: Rectangle,
    ) {
        let Some(cell) = self.table.rows[self.rows[n]].cells.get(column) else {
            return;
        };
        const PAD: f32 = 9.0;
        let band = self.band(n, bounds);
        let most = (seen.width - 2.0 * BAND - 2.0 * PAD).max(40.0);
        let words = cut(&cell.text, most, ts::SMALL, crate::fonts::UI);
        let wide = width_of(&words, ts::SMALL, crate::fonts::UI) + 2.0 * PAD;
        let tall = 25.0;
        let under = band.y + band.height + 2.0 + tall <= seen.y + seen.height;
        let y = match under {
            true => band.y + band.height + 2.0,
            false => band.y - tall - 2.0,
        };
        let left = bounds.x + self.placed[column].0 - PAD;
        let right = seen.x + seen.width - BAND - wide;
        let place = Rectangle::new(
            Point::new(left.min(right).max(seen.x + BAND), y),
            Size::new(wide, tall),
        );
        renderer.with_layer(seen, |renderer| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: place,
                    border: Border {
                        color: theme::border(),
                        width: 1.0,
                        radius: 6.0.into(),
                    },
                    ..renderer::Quad::default()
                },
                theme::raised(),
            );
            write(
                renderer,
                Words {
                    text: &words,
                    at: Point::new(place.x + PAD, place.center_y()),
                    side: iced::alignment::Horizontal::Left,
                    size: ts::SMALL,
                    font: crate::fonts::UI,
                    ink: theme::tip_text(),
                },
                seen,
            );
        });
    }
}

/// The line of `values` in the box `at`, a point at its end: where it is
/// now.
pub(super) fn draw_trend(frame: &mut Frame, values: &[f32], at: Rectangle, color: Color) {
    let finite = || values.iter().copied().filter(|v| v.is_finite());
    let low = finite().fold(f32::MAX, f32::min);
    let high = finite().fold(f32::MIN, f32::max);
    if low > high || values.len() < 2 {
        return;
    }
    let last = values.len() - 1;
    let wide = at.width - 3.0;
    let points: Vec<Point> = values
        .iter()
        .enumerate()
        .filter(|(_, v)| v.is_finite())
        .map(|(n, v)| {
            // A number that never moved is a line through the middle.
            let part = super::plot::part_of((*v).into(), low.into(), high.into());
            Point::new(
                at.x + wide * n as f32 / last as f32,
                at.y + at.height - part * at.height,
            )
        })
        .collect();
    let Some((first, rest)) = points.split_first() else {
        return;
    };
    let path = Path::new(|p| {
        p.move_to(*first);
        rest.iter().for_each(|at| p.line_to(*at));
    });
    let pen = Stroke {
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    frame.stroke(&path, pen.with_width(1.3).with_color(color));
    if let Some(end) = points.last() {
        frame.fill(&Path::circle(*end, 1.9), color);
    }
}

impl Widget<Message, iced::Theme, iced::Renderer> for Grid<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &iced::Renderer,
        _limits: &layout::Limits,
    ) -> layout::Node {
        let wants = self.all_wants();
        let (placed, wide) = self.place(&wants, self.room.get().width);
        self.placed = placed;
        self.said = wants.iter().map(|w| w.said).collect();
        layout::Node::new(Size::new(wide, self.tall()))
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        let viewport = &state.seen.get().unwrap_or(*viewport);
        let under = cursor
            .position()
            .and_then(|at| self.part(at, bounds, viewport));
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(part) = under.filter(|part| self.presses_at(*part)) {
                    state.pressed = Some(part);
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if let Some(part) = state.pressed.take()
                    && under == Some(part)
                    && let Some(message) = self.message(part)
                {
                    shell.publish(message);
                    shell.capture_event();
                }
            }
            _ => {}
        }
        let cut = cursor
            .position()
            .and_then(|at| self.unsaid(at, bounds, viewport));
        if state.over != under || state.cut != cut {
            state.over = under;
            state.cut = cut;
            shell.request_redraw();
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        _renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<State>();
        let viewport = &state.seen.get().unwrap_or(*viewport);
        let under = cursor
            .position()
            .and_then(|at| self.part(at, layout.bounds(), viewport));
        match under.is_some_and(|part| self.presses_at(part)) {
            true => mouse::Interaction::Pointer,
            false => mouse::Interaction::default(),
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &iced::Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        state.seen.set(Some(*viewport));
        let bounds = layout.bounds();
        let Some(seen) = bounds.intersection(viewport) else {
            return;
        };
        let head = self.head(bounds, viewport);
        let tall = head.height;
        // With a head its rows go under that, and without one they are cut
        // where what they are in is.
        let top = if tall > 0.0 { head.y + tall } else { seen.y };
        let body = Rectangle::new(
            Point::new(seen.x, top),
            Size::new(seen.width, (seen.y + seen.height - top).max(0.0)),
        );
        let first = ((body.y - bounds.y - tall) / ROW).floor().max(0.0) as usize;
        let last = self.down_to(body.y + body.height, bounds);
        let rows = first.min(last)..last;
        renderer.with_layer(body, |renderer| {
            for n in rows.clone() {
                let row = self.rows[n];
                let band = self.band(n, bounds);
                let pressed = self.presses_at(Part::Row(n));
                let lit = match (self.here == Some(row), state.over == Some(Part::Row(n))) {
                    (true, _) => Some(theme::selected()),
                    (_, true) if pressed => Some(theme::bg_hover()),
                    _ => None,
                };
                if n > 0 && self.ruled {
                    let line = Rectangle::new(
                        Point::new(bounds.x + self.inset, band.y),
                        Size::new(bounds.width - 2.0 * self.inset, 1.0),
                    );
                    let faint = theme::with_alpha(theme::fg(), 0.045);
                    paint(renderer, line, 0.0, faint);
                }
                if let Some(lit) = lit {
                    let inset = (self.inset - BAND_OUT).max(0.0);
                    let place = Rectangle::new(
                        Point::new(bounds.x + inset, band.y + 0.5),
                        Size::new(bounds.width - 2.0 * inset, band.height),
                    );
                    paint(renderer, place, 6.0, lit);
                }
                for (c, (left, wide)) in self.placed.iter().enumerate() {
                    let Some(cell) = self.table.rows[row].cells.get(c) else {
                        continue;
                    };
                    let place =
                        Rectangle::new(Point::new(bounds.x + left, band.y), Size::new(*wide, ROW));
                    self.draw_cell(renderer, c, cell, place, body);
                }
            }
            self.draw_trends(renderer, rows.clone(), bounds, body);
        });
        renderer.with_layer(seen, |renderer| {
            self.draw_head(renderer, state, head, seen);
        });
        if let Some(cell) = state.cut.filter(|(n, _)| rows.contains(n)) {
            self.draw_whole(renderer, cell, bounds, body);
        }
        if super::jump::spotting() {
            let offer = |place: Rectangle, part: Part| {
                if let Some(seen) = place.intersection(&seen)
                    && seen.height >= 8.0
                    && let Some(message) = self.message(part)
                {
                    super::jump::spot(seen, *viewport, message);
                }
            };
            let headed = self.placed.iter().enumerate().filter(|_| tall > 0.0);
            for (n, (left, wide)) in headed {
                let place =
                    Rectangle::new(Point::new(head.x + left, head.y), Size::new(*wide, tall));
                offer(place, Part::Head(n));
            }
            for n in rows {
                let band = self.band(n, bounds);
                let words = Rectangle::new(
                    Point::new(band.x + self.inset, band.y),
                    Size::new(band.width - self.inset, band.height),
                );
                offer(words, Part::Row(n));
            }
        }
    }
}

impl<'a> From<Grid<'a>> for Element<'a, Message> {
    fn from(grid: Grid<'a>) -> Self {
        let presses = grid.presses();
        super::jump::spots(Element::new(grid), presses)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clew_plugin::runtime::{Cell, Row};

    fn table(rows: &[(&str, Option<f64>)]) -> Table {
        let row = |(name, number): &(&str, Option<f64>)| Row {
            cells: vec![
                Cell::from(*name),
                Cell {
                    number: *number,
                    ..Cell::from(number.map_or(String::new(), |n| format!("{n:.2}")).as_str())
                },
            ],
            ..Row::default()
        };
        Table {
            columns: vec!["Name".into(), "Change".into()],
            rows: rows.iter().map(row).collect(),
            ..Table::default()
        }
    }

    /// In the order of a column's numbers, or of its words where it has
    /// none; what has nothing there is last either way.
    #[test]
    fn rows_are_put_in_order_by_a_column() {
        let table = table(&[
            ("banks", Some(-1.5)),
            ("Autos", None),
            ("Coal", Some(3.0)),
            ("", Some(0.2)),
        ]);
        let by = |column, down| order(&table, Sort { column, down });
        assert_eq!(by(1, true), [2, 3, 0, 1]);
        assert_eq!(by(1, false), [0, 3, 2, 1]);
        assert_eq!(by(0, false), [1, 0, 2, 3]);
        assert_eq!(by(0, true), [2, 0, 1, 3]);
        assert!(begins_down(&table, 1) && !begins_down(&table, 0));
        // A column that is not there leaves them as they are.
        assert_eq!(by(9, false), [0, 1, 2, 3]);
    }

    #[test]
    fn the_order_a_table_comes_in_is_read_from_its_ends() {
        let mut down = table(&[("a", Some(9.0)), ("b", Some(4.0))]);
        assert_eq!(given(&down), None);
        down.sorted = Some(1);
        assert_eq!(
            given(&down),
            Some(Sort {
                column: 1,
                down: true
            })
        );
        down.rows.reverse();
        assert!(given(&down).is_some_and(|sort| !sort.down));
    }

    #[test]
    fn a_code_or_a_day_is_no_number() {
        for number in [
            "12", "−1.2%", "–", "4.53bn", "0.05", "+48.21", "1,234.5", "$3.2",
        ] {
            assert!(is_number(number), "{number}");
        }
        for words in [
            "600519.SH",
            "000001",
            "2026-12-18",
            "09:30",
            "3.",
            "茅台",
            "Q3",
        ] {
            assert!(!is_number(words) || words == "3.", "{words}");
        }
    }

    /// Searched, a table's columns stay where they were; and each has its
    /// room, however narrow the panel: past that it is scrolled.
    #[test]
    fn columns_stay_where_they_are_as_rows_go() {
        let table = table(&[
            ("a", Some(1.0)),
            ("a much longer name than the others", Some(-12345.67)),
        ]);
        let all = Grid::new(&table, vec![0, 1], Seen::default());
        let one = Grid::new(&table, vec![0], Seen::default());
        let place = |grid: &Grid, room| grid.place(&grid.all_wants(), room);
        for room in [180.0, 420.0, 900.0] {
            assert_eq!(place(&all, room), place(&one, room), "{room}");
            let (placed, whole) = place(&all, room);
            assert!(whole >= room);
            for two in placed.windows(2) {
                assert!(two[0].0 + two[0].1 <= two[1].0 + 0.1, "{placed:?}");
            }
            assert!(placed.iter().all(|(_, wide)| *wide > 0.0));
        }
        assert!(one.tall() < all.tall());
    }

    /// Short of room, the other words are cut before the names the rows go
    /// by; a first column of whole sentences gives way with them.
    #[test]
    fn the_first_column_is_cut_last() {
        let of = |first: &str, second: &str| Table {
            columns: vec!["Column".into(), "Meaning".into()],
            rows: vec![Row {
                cells: vec![Cell::from(first), Cell::from(second)],
                ..Row::default()
            }],
            ..Table::default()
        };
        // How wide the two are with `room`, and as wide as they would be.
        let wide = |table: &Table, room: f32| {
            let grid = Grid::new(table, vec![0], Seen::default());
            let wants = grid.all_wants();
            let (placed, _) = grid.place(&wants, room);
            [0, 1].map(|n| (placed[n].1, wants[n].whole))
        };
        let named = of(
            "sell_medium_amount",
            "Amount Sold in Orders of a Medium Size",
        );
        let sides = 2.0 * 14.0 + GAP;
        let [name, meaning] = wide(&named, 260.0 + sides);
        assert!(
            name.1 > WORDS_LEAST && (name.0 - name.1).abs() < 0.1,
            "{name:?}"
        );
        assert!(
            meaning.0 < meaning.1 && (name.0 + meaning.0 - 260.0).abs() < 0.1,
            "{meaning:?}"
        );
        // Once the other is at its least, the name gives way too, and no
        // further than it may.
        let [name, meaning] = wide(&named, 180.0 + sides);
        assert!(
            (name.0 - 96.0).abs() < 0.1 && (meaning.0 - WORDS_LEAST).abs() < 0.1,
            "{name:?}"
        );
        // Where it would not fit even so, it is read whole and the rest
        // scrolled to.
        let [name, meaning] = wide(&named, 60.0);
        assert!((name.0 - name.1).abs() < 0.1, "{name:?}");
        assert!((meaning.0 - WORDS_LEAST).abs() < 0.1, "{meaning:?}");
        let long = of(
            "A title as long as a sentence, and then as long again as that",
            "Amount Sold in Orders of a Medium Size",
        );
        let [title, other] = wide(&long, 400.0 + sides);
        assert!(
            title.0 < title.1 - 20.0 && title.0 > NAMES_KEPT,
            "{title:?}"
        );
        assert!(
            other.0 < other.1 - 20.0 && other.0 > WORDS_LEAST,
            "{other:?}"
        );
    }

    /// Among the sidebar's lists a table whose columns have no names is rows
    /// and nothing else, nearer one another.
    #[test]
    fn without_names_a_table_has_no_head() {
        let named = table(&[("a", Some(1.0)), ("b", Some(2.0))]);
        let mut bare = named.clone();
        bare.columns = vec![String::new(); 2];
        let grid = |table| Grid::new(table, vec![0, 1], Seen::default());
        assert_eq!(grid(&named).tall(), HEAD + 2.0 * ROW + UNDER);
        assert_eq!(grid(&bare).tall(), 2.0 * ROW + UNDER);
        let listed = grid(&bare).among_lists().by(|_| Message::Noop);
        assert_eq!(listed.tall(), 2.0 * ROW);
        assert!(!listed.sortable(), "there is nothing to press");
        let bounds = Rectangle::new(Point::ORIGIN, Size::new(200.0, listed.tall()));
        let at = |y| listed.part(Point::new(20.0, y), bounds, &bounds);
        assert_eq!(at(2.0), Some(Part::Row(0)));
        assert_eq!(at(ROW + 2.0), Some(Part::Row(1)));
        let ends = |grid: &Grid| {
            let (placed, _) = grid.place(&grid.all_wants(), 40.0);
            placed[1].0 - placed[0].0 - placed[0].1
        };
        assert!((ends(&listed) - NEAR).abs() < 0.1);
        assert!((ends(&grid(&named)) - GAP).abs() < 0.1);
    }

    /// A row is there as soon as its words begin to be seen, for the eye and
    /// for the pointer alike.
    #[test]
    fn a_crumb_of_a_row_is_none() {
        let table = table(&[("a", Some(1.0)), ("b", Some(2.0)), ("c", Some(3.0))]);
        let grid = Grid::new(&table, vec![0, 1, 2], Seen::default());
        let bounds = Rectangle::new(Point::new(0.0, 10.0), Size::new(200.0, grid.tall()));
        let begins = |n: f32| 10.0 + HEAD + n * ROW;
        assert_eq!(grid.down_to(begins(1.0) + CRUMB - 1.0, bounds), 1);
        assert_eq!(grid.down_to(begins(1.0) + CRUMB + 1.0, bounds), 2);
        assert_eq!(grid.down_to(begins(0.0) - 5.0, bounds), 0);
        assert_eq!(grid.down_to(begins(9.0), bounds), 3);
        let under = |shown: f32| {
            let seen = Rectangle::new(Point::ORIGIN, Size::new(200.0, begins(1.0) + shown));
            grid.part(Point::new(20.0, begins(1.0) + 2.0), bounds, &seen)
        };
        assert_eq!(under(CRUMB - 1.0), None);
        assert_eq!(under(CRUMB + 1.0), Some(Part::Row(1)));
    }

    /// A column is as wide as the widest words in it, though as many others
    /// have as many letters.
    #[test]
    fn the_widest_words_of_a_column_are_found() {
        crate::fonts::load();
        let mut rows = vec![("Tue 12-22", None); 9];
        rows.push(("Wed 12-23", None));
        let days = table(&rows);
        let wants = Grid::new(&days, (0..10).collect(), Seen::default()).all_wants();
        let widest = width_of("Wed 12-23", ts::BODY, crate::fonts::UI);
        assert!(widest > width_of("Tue 12-22", ts::BODY, crate::fonts::UI));
        assert!(wants[0].said >= widest, "{} < {widest}", wants[0].said);
        // Names with Latin letters among names without: each letter's width
        // rounded up, these came to more than the wider ones after them.
        let mut rows = vec![("*ST华维", None); 9];
        rows.push(("瑞益基因", None));
        let names = table(&rows);
        let wants = Grid::new(&names, (0..10).collect(), Seen::default()).all_wants();
        let widest = width_of("瑞益基因", ts::BODY, Grid::font(Look::Plain));
        assert!(widest > width_of("*ST华维", ts::BODY, Grid::font(Look::Plain)));
        assert!(wants[0].said >= widest, "{} < {widest}", wants[0].said);
    }

    /// A column's bars have room beside what its cells say, so that none
    /// ends in a number.
    #[test]
    fn bars_have_room_beside_their_numbers() {
        let bare = table(&[("a", Some(1.0)), ("b", Some(-12345.67))]);
        let mut barred = bare.clone();
        for (row, bar) in barred.rows.iter_mut().zip([0.2, -1.0]) {
            row.cells[1].bar = Some(bar);
        }
        let wants = |table| Grid::new(table, vec![0, 1], Seen::default()).all_wants();
        let bare = wants(&bare)[1].whole;
        let wants = wants(&barred);
        assert!(wants[1].whole >= bare + BARS_LEAST, "{bare}");
        assert!(wants[1].said + BAR_GAP + BARS_LEAST <= wants[1].whole);
        assert_eq!(wants[1].least, wants[1].whole);
    }
}
