//! A table, drawn: the names of its columns over it and the numbers of its
//! rows beside it, both staying in place while it scrolls under them.
//!
//! As the code view is ([`crate::codeview`]): the widget is as large as all
//! of the table, inside a scrollable, and draws only what is in view.

use std::borrow::Cow;

use iced::advanced::text::{self, Renderer as _};
use iced::advanced::widget::{Widget, tree};
use iced::advanced::{Clipboard, Layout, Renderer as _, Shell, layout, mouse, renderer, svg};
use iced::{Color, Event, Font, Length, Point, Rectangle, Size, Vector, keyboard};

use super::*;
use crate::app::data::{DataMsg, MenuOf};
use crate::editor::data::{self, CELL_PAD, Pick, Sheet, Spot};
use crate::find::FindState;
use clew_core::tables::CellKind;

/// How near a column's edge the pointer takes hold of it.
const EDGE: f32 = 4.0;
/// The row numbers' size beside the code's.
const NUMBER_SCALE: f32 = 11.5 / 13.0;
/// The side of the mark that says which way a column's order goes.
const SORT_MARK: f32 = 10.0;
/// How fast the view goes after a drag past its edge: as the code's does.
const DRAG_SCROLL_GAIN: f32 = 12.0;
const DRAG_SCROLL_LINES: (f32, f32) = (6.0, 150.0);

pub(super) struct DataTable<'a> {
    sheet: &'a Sheet,
    pane: usize,
    size: f32,
    row_h: f32,
    active: bool,
    finding: Option<&'a FindState>,
    foot: f32,
    frame: f32,
    /// Set as it is laid out: a character's width, and where each column
    /// begins.
    char_w: f32,
    edges: Vec<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Part {
    /// Where the names and the numbers meet.
    Corner,
    Head(usize),
    /// The right edge of a column's name.
    Edge(usize),
    Number(usize),
    Cell(Spot),
    /// Right of the last column, or under the last row.
    Blank,
}

#[derive(Debug, Clone, Copy)]
enum Dragged {
    Cells,
    Rows,
    /// A column's edge, and how far from it it was taken hold of.
    Width {
        column: usize,
        off: f32,
    },
}

#[derive(Debug, Clone, Copy)]
struct Drag {
    what: Dragged,
    /// The pointer, from the view's corner.
    at: Vector,
    seen: Point,
    moved: bool,
    scrolled: Option<std::time::Instant>,
    /// What it was last told to reach.
    told: Option<Spot>,
    /// Begun on a value kept hidden, and still on it.
    asks: bool,
}

#[derive(Default)]
struct State {
    drag: Option<Drag>,
    over: Option<Part>,
    click: Option<mouse::Click>,
    modifiers: keyboard::Modifiers,
}

impl<'a> DataTable<'a> {
    pub(super) fn new(sheet: &'a Sheet, pane: usize, size: f32, row_h: f32) -> Self {
        DataTable {
            sheet,
            pane,
            size,
            row_h,
            active: false,
            finding: None,
            foot: 0.0,
            frame: 0.0,
            char_w: 8.0,
            edges: Vec::new(),
        }
    }

    /// It has the keys.
    pub(super) fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub(super) fn finding(mut self, finding: Option<&'a FindState>) -> Self {
        self.finding = finding;
        self
    }

    /// What floats over its foot, which its last row is brought clear of.
    pub(super) fn foot(mut self, foot: f32) -> Self {
        self.foot = foot;
        self
    }

    pub(super) fn frame(mut self, frame: f32) -> Self {
        self.frame = frame;
        self
    }

    fn head_h(&self) -> f32 {
        data::head_h(self.row_h)
    }

    fn numbers_w(&self) -> f32 {
        self.sheet.numbers_w(self.char_w)
    }

    /// The cells in view: clear of the names and the numbers.
    fn body(&self, viewport: &Rectangle) -> Rectangle {
        let (left, top) = (self.numbers_w(), self.head_h());
        Rectangle {
            x: viewport.x + left,
            y: viewport.y + top,
            width: (viewport.width - left).max(0.0),
            height: (viewport.height - top).max(0.0),
        }
    }

    /// Where the first cell's corner is, scrolled as it is.
    fn origin(&self, bounds: Rectangle) -> Point {
        Point::new(bounds.x + self.numbers_w(), bounds.y + self.head_h())
    }

    /// The column at `x` from the first's left edge, or the nearest.
    fn column_at(&self, x: f32) -> usize {
        self.edges
            .partition_point(|&edge| edge <= x)
            .saturating_sub(1)
            .min(self.sheet.columns().saturating_sub(1))
    }

    fn row_at(&self, y: f32) -> usize {
        ((y.max(0.0) / self.row_h) as usize).min(self.sheet.rows().saturating_sub(1))
    }

    fn part_at(&self, p: Point, bounds: Rectangle, viewport: &Rectangle) -> Option<Part> {
        if !viewport.contains(p) {
            return None;
        }
        let body = self.body(viewport);
        let origin = self.origin(bounds);
        let (x, y) = (p.x - origin.x, p.y - origin.y);
        let end = self.edges.last().copied().unwrap_or(0.0);
        if p.y < body.y {
            if p.x < body.x {
                return Some(Part::Corner);
            }
            // The edge of the column it is in, or of the one before it.
            let column = self.column_at(x);
            let near = |column: usize| (self.edges[column + 1] - x).abs() <= EDGE;
            return Some(if near(column) {
                Part::Edge(column)
            } else if column > 0 && near(column - 1) {
                Part::Edge(column - 1)
            } else if x < end {
                Part::Head(column)
            } else {
                Part::Blank
            });
        }
        if y >= self.sheet.rows() as f32 * self.row_h {
            return Some(Part::Blank);
        }
        Some(match (p.x < body.x, x < end) {
            (true, _) => Part::Number(self.row_at(y)),
            (_, true) => Part::Cell((self.row_at(y), self.column_at(x))),
            _ => Part::Blank,
        })
    }

    /// The cell a drag is at: the last in view the way it went past it.
    fn dragged_to(&self, at: Vector, bounds: Rectangle, viewport: &Rectangle) -> Spot {
        let body = self.body(viewport);
        let origin = self.origin(bounds);
        let p = viewport.position() + at;
        let x = p.x.clamp(body.x, (body.x + body.width - 1.0).max(body.x));
        let y = p.y.clamp(body.y, (body.y + body.height - 1.0).max(body.y));
        (self.row_at(y - origin.y), self.column_at(x - origin.x))
    }

    /// How fast the view goes after a drag past its edge, in pixels a
    /// second.
    fn pull(&self, drag: &Drag, bounds: Rectangle, viewport: &Rectangle) -> Vector {
        let body = self.body(viewport);
        let p = viewport.position() + drag.at;
        let speed = |past: f32| {
            let (least, most) = DRAG_SCROLL_LINES;
            let pace = past.abs() * DRAG_SCROLL_GAIN;
            past.signum() * pace.clamp(least * self.row_h, most * self.row_h)
        };
        let past = |at: f32, from: f32, to: f32, before: f32, after: f32| {
            if at < from && before > 0.5 {
                speed(at - from)
            } else if at >= to && after > 0.5 {
                speed(at - to + 1.0)
            } else {
                0.0
            }
        };
        let (right, foot) = (viewport.x + viewport.width, viewport.y + viewport.height);
        let x = match drag.what {
            Dragged::Cells => past(
                p.x,
                body.x,
                right,
                viewport.x - bounds.x,
                bounds.x + bounds.width - right,
            ),
            _ => 0.0,
        };
        let y = past(
            p.y,
            body.y,
            foot,
            viewport.y - bounds.y,
            bounds.y + bounds.height - foot,
        );
        Vector::new(x, y)
    }

    fn act(&self, msg: DataMsg) -> Message {
        Message::Editor(EditorMsg::Data(self.pane, msg))
    }

    /// The characters there is room for in `width`.
    fn cols(&self, width: f32) -> usize {
        ((width / self.char_w) + 0.05).max(0.0) as usize
    }
}

/// `cell` as it is written in its place: what is missing said so.
fn shown(sheet: &Sheet, (row, column): Spot) -> (Cow<'_, str>, CellKind) {
    match sheet.seen(row, column) {
        (said, CellKind::Null) if said.is_empty() => ("null".into(), CellKind::Null),
        seen => seen,
    }
}

fn ink(kind: CellKind) -> Color {
    match kind {
        CellKind::Null => theme::dim(),
        CellKind::Nested => theme::fg_muted(),
        CellKind::Error => theme::danger(),
        CellKind::Warning => theme::warning(),
        _ => theme::code_fg(),
    }
}

/// One run of text of a table or a tree, on a row `row_h` tall at `y`.
pub(super) struct Run<'a> {
    pub text: &'a str,
    pub x: f32,
    pub y: f32,
    pub row_h: f32,
    pub size: f32,
    pub font: Font,
    pub ink: Color,
    pub right: bool,
}

pub(super) fn draw_run(renderer: &mut iced::Renderer, run: Run<'_>, clip: Rectangle) {
    if run.text.is_empty() {
        return;
    }
    renderer.fill_text(
        text::Text {
            content: run.text.to_string(),
            bounds: Size::new(f32::INFINITY, run.row_h),
            size: run.size.into(),
            line_height: text::LineHeight::Absolute(ts::MONO.normal(run.size).into()),
            font: run.font,
            align_x: if run.right {
                text::Alignment::Right
            } else {
                text::Alignment::Left
            },
            align_y: iced::alignment::Vertical::Top,
            shaping: if run.text.is_ascii() {
                text::Shaping::Basic
            } else {
                text::Shaping::Advanced
            },
            wrapping: text::Wrapping::None,
        },
        Point::new(
            run.x,
            ts::baseline_top(run.y, run.row_h, ts::MONO, run.size),
        ),
        run.ink,
        clip,
    );
}

pub(super) fn fill(renderer: &mut iced::Renderer, bounds: Rectangle, color: Color) {
    renderer.fill_quad(
        renderer::Quad {
            bounds,
            ..renderer::Quad::default()
        },
        color,
    );
}

impl Widget<Message, iced::Theme, iced::Renderer> for DataTable<'_> {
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
        _tree: &mut tree::Tree,
        _renderer: &iced::Renderer,
        _limits: &layout::Limits,
    ) -> layout::Node {
        self.char_w = crate::codeview::char_width(self.size);
        self.edges = self.sheet.edges(self.char_w);
        let width = self.numbers_w() + self.edges.last().copied().unwrap_or(0.0);
        let height = self.head_h() + self.sheet.rows() as f32 * self.row_h;
        // Room after the last column to take hold of its edge, and under
        // the last row for the bar that runs there.
        layout::Node::new(Size::new(width + 24.0, height + 14.0 + self.foot))
    }

    fn update(
        &mut self,
        tree: &mut tree::Tree,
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
        match event {
            Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                state.modifiers = *modifiers;
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let Some(at) = cursor.position() else {
                    return;
                };
                let Some(part) = self.part_at(at, bounds, viewport) else {
                    return;
                };
                let click = mouse::Click::new(at, mouse::Button::Left, state.click);
                state.click = Some(click);
                let extend = state.modifiers.shift();
                let drag = |what: Dragged, told: Option<Spot>| Drag {
                    what,
                    at: at - viewport.position(),
                    seen: viewport.position(),
                    moved: false,
                    scrolled: None,
                    told,
                    asks: !extend
                        && matches!(what, Dragged::Cells)
                        && told.is_some_and(|spot| self.sheet.keeps(spot).is_some()),
                };
                match part {
                    Part::Corner => shell.publish(self.act(DataMsg::PickAll)),
                    Part::Head(column) => shell.publish(self.act(DataMsg::Sort(column))),
                    Part::Edge(column) => {
                        if click.kind() == mouse::click::Kind::Double {
                            shell.publish(self.act(DataMsg::Fit(column)));
                        } else {
                            let edge = self.origin(bounds).x + self.edges[column + 1];
                            let off = at.x - edge;
                            state.drag = Some(drag(Dragged::Width { column, off }, None));
                        }
                    }
                    Part::Number(row) => {
                        state.drag = Some(drag(Dragged::Rows, Some((row, 0))));
                        shell.publish(self.act(DataMsg::PickRow { row, extend }));
                    }
                    Part::Cell(spot) => {
                        state.drag = Some(drag(Dragged::Cells, Some(spot)));
                        shell.publish(self.act(DataMsg::Pick { spot, extend }));
                    }
                    Part::Blank => {
                        shell.publish(Message::Editor(EditorMsg::PaneFocused(self.pane)));
                    }
                }
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                let Some(at) = cursor.position() else {
                    return;
                };
                let of = match self.part_at(at, bounds, viewport) {
                    Some(Part::Cell(spot)) => MenuOf::Cell(spot),
                    Some(Part::Number(row)) => MenuOf::Cell((row, 0)),
                    Some(Part::Head(column) | Part::Edge(column)) => MenuOf::Column(column),
                    _ => return,
                };
                let at = in_window(at, bounds, viewport);
                shell.publish(self.act(DataMsg::Menu {
                    of,
                    x: at.x - self.frame,
                    y: at.y - self.frame,
                }));
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let Some(drag) = state.drag.take() else {
                    return;
                };
                // A value kept hidden, pressed and let go of where it was:
                // shown, or hidden again.
                if let Drag {
                    what: Dragged::Cells,
                    told: Some(spot),
                    asks: true,
                    ..
                } = drag
                    && cursor
                        .position()
                        .and_then(|at| self.part_at(at, bounds, viewport))
                        == Some(Part::Cell(spot))
                {
                    shell.publish(self.act(DataMsg::Reveal(spot)));
                }
                shell.request_redraw();
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let Some(mut drag) = state.drag {
                    let Some(at) = cursor.land().position() else {
                        return;
                    };
                    drag.at = at - viewport.position();
                    drag.seen = viewport.position();
                    drag.moved = true;
                    if let Dragged::Width { column, off } = drag.what {
                        let left = self.origin(bounds).x + self.edges[column];
                        let width = at.x - off - left;
                        shell.publish(self.act(DataMsg::Width { column, width }));
                    } else {
                        self.reach(&mut drag, bounds, viewport, shell);
                        if self.pull(&drag, bounds, viewport) != Vector::ZERO {
                            shell.request_redraw();
                        }
                    }
                    state.drag = Some(drag);
                    return;
                }
                let over = cursor
                    .position()
                    .and_then(|at| self.part_at(at, bounds, viewport))
                    .filter(|part| !matches!(part, Part::Cell(_) | Part::Blank));
                if state.over != over {
                    state.over = over;
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::WheelScrolled { .. }) => {
                if let Some(drag) = &mut state.drag {
                    drag.moved = true;
                }
            }
            Event::Window(iced::window::Event::RedrawRequested(now)) => {
                let Some(mut drag) = state
                    .drag
                    .filter(|drag| drag.moved && !matches!(drag.what, Dragged::Width { .. }))
                else {
                    return;
                };
                if drag.seen != viewport.position() {
                    drag.seen = viewport.position();
                    self.reach(&mut drag, bounds, viewport, shell);
                }
                let pull = self.pull(&drag, bounds, viewport);
                if pull != Vector::ZERO {
                    let since = drag
                        .scrolled
                        .map_or(1.0 / 60.0, |at| (*now - at).as_secs_f32().min(0.05));
                    drag.scrolled = Some(*now);
                    shell.publish(Message::Editor(EditorMsg::DragScrolled {
                        pane: self.pane,
                        by: pull * since,
                    }));
                    shell.request_redraw();
                } else {
                    drag.scrolled = None;
                }
                state.drag = Some(drag);
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &tree::Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        _renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<State>();
        if let Some(Drag {
            what: Dragged::Width { .. },
            ..
        }) = state.drag
        {
            return mouse::Interaction::ResizingHorizontally;
        }
        let part = cursor
            .position()
            .and_then(|at| self.part_at(at, layout.bounds(), viewport));
        match part {
            Some(Part::Edge(_)) => mouse::Interaction::ResizingHorizontally,
            Some(Part::Head(_) | Part::Number(_) | Part::Corner) => mouse::Interaction::Pointer,
            Some(Part::Cell(spot)) if self.sheet.keeps(spot).is_some() => {
                mouse::Interaction::Pointer
            }
            Some(_) => mouse::Interaction::Idle,
            None => mouse::Interaction::None,
        }
    }

    fn draw(
        &self,
        tree: &tree::Tree,
        renderer: &mut iced::Renderer,
        _theme: &iced::Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let body = self.body(viewport);
        let origin = self.origin(bounds);
        let (rows, columns) = (self.sheet.rows(), self.sheet.columns());
        if columns == 0 {
            return;
        }
        let first_row = ((body.y - origin.y).max(0.0) / self.row_h) as usize;
        let last_row = (((body.y + body.height - origin.y) / self.row_h)
            .ceil()
            .max(0.0) as usize)
            .min(rows);
        let first_column = self.column_at(body.x - origin.x);
        let last_column = (self.column_at(body.x + body.width - origin.x) + 1).min(columns);
        let seen = Seen {
            rows: first_row..last_row.max(first_row),
            columns: first_column..last_column,
        };
        // The one cell picked, where there is more of it than its place
        // has room for.
        let cut = self
            .sheet
            .pick
            .filter(|pick| pick.is_one() && state.drag.is_none())
            .map(|pick| pick.head)
            .filter(|spot| seen.rows.contains(&spot.0) && seen.columns.contains(&spot.1))
            .filter(|&spot| self.is_cut(spot));
        renderer.with_layer(body, |renderer| {
            self.draw_cells(renderer, origin, body, &seen, cut.is_some());
        });
        self.draw_numbers(renderer, state, origin, viewport, body, &seen);
        self.draw_names(renderer, state, origin, viewport, body, &seen);
        if let Some(spot) = cut {
            self.draw_whole(renderer, spot, origin, body);
        }
    }
}

/// Where in the window `at` is, told as it is in a scrolled view: as far
/// along as the view is scrolled.
pub(super) fn in_window(at: Point, bounds: Rectangle, viewport: &Rectangle) -> Point {
    at - (viewport.position() - bounds.position())
}

/// What of the table is in view.
struct Seen {
    rows: std::ops::Range<usize>,
    columns: std::ops::Range<usize>,
}

impl DataTable<'_> {
    /// Tell what `drag` reaches now, where that is another cell.
    fn reach(
        &self,
        drag: &mut Drag,
        bounds: Rectangle,
        viewport: &Rectangle,
        shell: &mut Shell<'_, Message>,
    ) {
        let spot = self.dragged_to(drag.at, bounds, viewport);
        let spot = match drag.what {
            Dragged::Rows => (spot.0, 0),
            _ => spot,
        };
        if drag.told == Some(spot) {
            return;
        }
        drag.told = Some(spot);
        drag.asks = false;
        shell.publish(self.act(match drag.what {
            Dragged::Rows => DataMsg::PickRow {
                row: spot.0,
                extend: true,
            },
            _ => DataMsg::Pick { spot, extend: true },
        }));
    }

    fn cell_box(&self, (row, column): Spot, origin: Point) -> Rectangle {
        Rectangle {
            x: origin.x + self.edges[column],
            y: origin.y + row as f32 * self.row_h,
            width: self.edges[column + 1] - self.edges[column],
            height: self.row_h,
        }
    }

    /// The box of the cells `pick` holds, no further out than `body`: one of
    /// a million rows is no box to draw.
    fn pick_box(&self, pick: Pick, origin: Point, body: Rectangle) -> Option<Rectangle> {
        let (rows, columns) = pick.area();
        let from = self.cell_box((rows.start, columns.start), origin);
        let to = self.cell_box((rows.end - 1, columns.end - 1), origin);
        let out = 8.0;
        let left = from.x.max(body.x - out);
        let top = from.y.max(body.y - out);
        let right = (to.x + to.width).min(body.x + body.width + out);
        let foot = (to.y + to.height).min(body.y + body.height + out);
        (right > left && foot > top).then_some(Rectangle {
            x: left,
            y: top,
            width: right - left,
            height: foot - top,
        })
    }

    fn draw_cells(
        &self,
        renderer: &mut iced::Renderer,
        origin: Point,
        body: Rectangle,
        seen: &Seen,
        whole: bool,
    ) {
        let sheet = self.sheet;
        if let Some(pick) = sheet.pick.filter(|pick| !pick.is_one())
            && let Some(area) = self.pick_box(pick, origin, body)
        {
            let wash = theme::selection();
            let wash = match self.active {
                true => wash,
                false => theme::with_alpha(wash, wash.a * 0.6),
            };
            fill(renderer, area, wash);
        }
        // What the find bar found, under it.
        if let Some(finding) = self.finding {
            let from = finding
                .matches
                .partition_point(|found| found.0 < seen.rows.start + 1);
            let now = finding.current_match();
            for &found in finding.matches[from..]
                .iter()
                .take_while(|found| found.0 <= seen.rows.end)
            {
                let (row, column) = (found.0 - 1, found.1);
                if !seen.columns.contains(&column) {
                    continue;
                }
                let alpha = if now == Some(found) { 0.55 } else { 0.28 };
                let cell = self.cell_box((row, column), origin);
                fill(renderer, cell, theme::with_alpha(theme::find(), alpha));
            }
        }
        let line = theme::hairline();
        let end = origin.x + self.edges.last().copied().unwrap_or(0.0);
        let foot = origin.y + seen.rows.end as f32 * self.row_h;
        for row in seen.rows.clone() {
            let y = origin.y + (row + 1) as f32 * self.row_h - 1.0;
            let width = (end.min(body.x + body.width) - body.x).max(0.0);
            fill(renderer, strip(body.x, y, width, 1.0), line);
        }
        for column in seen.columns.clone() {
            let x = origin.x + self.edges[column + 1] - 1.0;
            fill(
                renderer,
                strip(x, body.y, 1.0, (foot - body.y).max(0.0)),
                line,
            );
        }
        for row in seen.rows.clone() {
            for column in seen.columns.clone() {
                let (written, kind) = shown(sheet, (row, column));
                if written.is_empty() {
                    continue;
                }
                let place = self.cell_box((row, column), origin);
                let room = place.width - 2.0 * CELL_PAD;
                let text = data::one_line(&written, self.cols(room).max(1));
                let right = sheet.is_numeric(column);
                draw_run(
                    renderer,
                    Run {
                        text: &text,
                        x: if right {
                            place.x + place.width - CELL_PAD
                        } else {
                            place.x + CELL_PAD
                        },
                        y: place.y,
                        row_h: self.row_h,
                        size: self.size,
                        font: crate::fonts::CODE,
                        ink: ink(kind),
                        right,
                    },
                    Rectangle {
                        width: place.width - 2.0,
                        ..place
                    },
                );
            }
        }
        // Where the keys go on from, and what they brought with them.
        if let Some(pick) = sheet.pick
            && !whole
            && let Some(area) = self.pick_box(pick, origin, body)
        {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: area.x - 1.0,
                        y: area.y - 1.0,
                        width: area.width + 1.0,
                        height: area.height + 1.0,
                    },
                    border: iced::Border {
                        color: self.edge_ink(),
                        width: 1.5,
                        radius: 2.0.into(),
                    },
                    ..renderer::Quad::default()
                },
                Color::TRANSPARENT,
            );
        }
    }

    fn edge_ink(&self) -> Color {
        match self.active {
            true => theme::accent(),
            false => theme::dim(),
        }
    }

    fn draw_numbers(
        &self,
        renderer: &mut iced::Renderer,
        state: &State,
        origin: Point,
        viewport: &Rectangle,
        body: Rectangle,
        seen: &Seen,
    ) {
        let width = self.numbers_w();
        let column = Rectangle {
            x: viewport.x,
            y: body.y,
            width,
            height: body.height,
        };
        let picked = self.sheet.pick.map(|pick| pick.area().0);
        renderer.with_layer(column, |renderer| {
            for row in seen.rows.clone() {
                let y = origin.y + row as f32 * self.row_h;
                let lit = picked.as_ref().is_some_and(|rows| rows.contains(&row))
                    || state.over == Some(Part::Number(row));
                draw_run(
                    renderer,
                    Run {
                        text: &self.sheet.number(row).to_string(),
                        x: viewport.x + width - CELL_PAD,
                        y,
                        row_h: self.row_h,
                        size: self.size * NUMBER_SCALE,
                        font: crate::fonts::CODE,
                        ink: if lit { theme::fg() } else { theme::dim() },
                        right: true,
                    },
                    strip(viewport.x, y, width, self.row_h),
                );
            }
            let foot = (origin.y + seen.rows.end as f32 * self.row_h).min(body.y + body.height);
            fill(
                renderer,
                strip(
                    viewport.x + width - 1.0,
                    body.y,
                    1.0,
                    (foot - body.y).max(0.0),
                ),
                theme::hairline(),
            );
        });
    }

    fn draw_names(
        &self,
        renderer: &mut iced::Renderer,
        state: &State,
        origin: Point,
        viewport: &Rectangle,
        body: Rectangle,
        seen: &Seen,
    ) {
        let height = self.head_h();
        let band = strip(viewport.x, viewport.y, viewport.width, height);
        let picked = self.sheet.pick.map(|pick| pick.area().1);
        let found = |column: usize| {
            let finding = self.finding?;
            let at = finding.matches.iter().position(|m| *m == (0, column, 0))?;
            Some(if finding.current == at { 0.55 } else { 0.28 })
        };
        renderer.with_layer(band, |renderer| {
            fill(renderer, band, theme::bg_panel());
            renderer.with_layer(
                Rectangle {
                    x: body.x,
                    width: body.width,
                    ..band
                },
                |renderer| {
                    for column in seen.columns.clone() {
                        let x = origin.x + self.edges[column];
                        let width = self.edges[column + 1] - self.edges[column];
                        let place = strip(x, viewport.y, width, height);
                        if state.over == Some(Part::Head(column)) && state.drag.is_none() {
                            fill(renderer, place, theme::bg_hover());
                        }
                        if self.finding.is_some()
                            && let Some(alpha) = found(column)
                        {
                            fill(renderer, place, theme::with_alpha(theme::find(), alpha));
                        }
                        let lit = picked.as_ref().is_some_and(|all| all.contains(&column));
                        self.draw_name(renderer, column, place, lit);
                        let held = matches!(state.over, Some(Part::Edge(at)) if at == column)
                            || matches!(
                                state.drag,
                                Some(Drag { what: Dragged::Width { column: at, .. }, .. })
                                    if at == column
                            );
                        let edge = x + width - 1.0;
                        match held {
                            true => fill(
                                renderer,
                                strip(edge - 0.5, viewport.y, 2.0, height),
                                theme::accent(),
                            ),
                            false => fill(
                                renderer,
                                strip(edge, viewport.y, 1.0, height),
                                theme::hairline(),
                            ),
                        }
                    }
                },
            );
            fill(
                renderer,
                strip(body.x - 1.0, viewport.y, 1.0, height),
                theme::hairline(),
            );
            fill(
                renderer,
                strip(viewport.x, viewport.y + height - 1.0, viewport.width, 1.0),
                theme::border(),
            );
        });
    }

    /// A column's name, its type after it where the file says it, and the
    /// mark of the order the rows are in, on the side away from its text's.
    fn draw_name(&self, renderer: &mut iced::Renderer, column: usize, place: Rectangle, lit: bool) {
        use iced::advanced::svg::Renderer as _;
        let sheet = self.sheet;
        let sorted = sheet.sorted.filter(|sort| sort.column == column);
        let right = sheet.is_numeric(column);
        let mut room = place.width - 2.0 * CELL_PAD;
        if let Some(sort) = sorted {
            let glyph = match sort.down {
                false => Glyph::ChevronUp,
                true => Glyph::ChevronDown,
            };
            let x = match right {
                true => place.x + CELL_PAD - 4.0,
                false => place.x + place.width - CELL_PAD + 4.0 - SORT_MARK,
            };
            let mark = Rectangle {
                x,
                y: (place.y + (place.height - SORT_MARK) / 2.0).round(),
                width: SORT_MARK,
                height: SORT_MARK,
            };
            renderer.draw_svg(
                svg::Svg::new(glyph::handle(glyph, theme::fg())),
                mark,
                place,
            );
            room -= SORT_MARK - 2.0;
        }
        let name = sheet.name(column);
        let most = self.cols(room).max(1);
        let name = data::one_line(&name, most);
        let of = sheet.kind_name(column);
        let name_w = data::cols(&name) as f32 * self.char_w;
        // Only whole: half a type is none.
        let of_size = self.size * NUMBER_SCALE;
        let of_w = of.chars().count() as f32 * self.char_w * NUMBER_SCALE;
        let of = if name_w + self.char_w + of_w <= room + 0.5 {
            of
        } else {
            ""
        };
        let total = match of {
            "" => name_w,
            _ => name_w + self.char_w + of_w,
        };
        let x = match right {
            true => place.x + place.width - CELL_PAD - total,
            false => place.x + CELL_PAD,
        };
        let run = |text: &str, x: f32, size: f32, font: Font, ink: Color| {
            (text.to_string(), x, size, font, ink)
        };
        // Columns with no names are lettered as their rows are numbered.
        let unnamed = !sheet.table.header && sheet.table.columns.is_empty();
        let (font, ink) = match (unnamed, lit) {
            (true, false) => (crate::fonts::CODE, theme::dim()),
            (true, true) => (crate::fonts::CODE, theme::fg()),
            (false, false) => (crate::fonts::CODE_SEMIBOLD, theme::fg()),
            (false, true) => (crate::fonts::CODE_SEMIBOLD, theme::fg_bright()),
        };
        for (text, x, size, font, ink) in [
            run(&name, x, self.size, font, ink),
            run(
                of,
                x + name_w + self.char_w,
                of_size,
                crate::fonts::CODE,
                theme::dim(),
            ),
        ] {
            draw_run(
                renderer,
                Run {
                    text: &text,
                    x,
                    y: place.y,
                    row_h: place.height,
                    size,
                    font,
                    ink,
                    right: false,
                },
                place,
            );
        }
    }

    fn is_cut(&self, spot: Spot) -> bool {
        let (text, _) = self.sheet.seen(spot.0, spot.1);
        let width = self.edges[spot.1 + 1] - self.edges[spot.1];
        let room = self.cols(width - 2.0 * CELL_PAD);
        data::cols_upto(&text, room + 1) > room || text.contains('\n')
    }

    /// The cell picked, whole, where its place has no room for it: raised
    /// over its neighbours.
    fn draw_whole(
        &self,
        renderer: &mut iced::Renderer,
        spot: Spot,
        origin: Point,
        body: Rectangle,
    ) {
        /// How wide it is made, and how far down the view, at most.
        const WIDEST: usize = 72;
        const DEEPEST: f32 = 0.6;
        let (said, kind) = self.sheet.seen(spot.0, spot.1);
        let place = self.cell_box(spot, origin);
        let here = self.cols(place.width - 2.0 * CELL_PAD);
        let most_cols = self
            .cols(body.width - 2.0 * CELL_PAD - 16.0)
            .clamp(here.clamp(8, WIDEST), WIDEST.max(here));
        let most_rows = ((body.height * DEEPEST) / self.row_h).floor().max(1.0) as usize;
        // No more of it is looked at than can be shown.
        let mut cut = (most_cols * most_rows * 4).min(said.len());
        while !said.is_char_boundary(cut) {
            cut -= 1;
        }
        let text = &said[..cut];
        let lines = data::wrapped(text, most_cols);
        let widest = lines
            .iter()
            .take(most_rows)
            .map(|line| data::cols(&text[line.clone()]))
            .max()
            .unwrap_or(0)
            .max(here);
        let cut_short = lines.len() > most_rows || cut < said.len();
        let shown = lines.len().min(most_rows);
        let width = (widest as f32 * self.char_w + 2.0 * CELL_PAD).max(place.width);
        let height = shown as f32 * self.row_h;
        let right = body.x + body.width;
        let foot = body.y + body.height;
        let card = Rectangle {
            x: place.x.min(right - width).max(body.x),
            y: place.y.min(foot - height).max(body.y),
            width,
            height,
        };
        renderer.with_layer(
            Rectangle {
                x: body.x - 1.0,
                y: body.y - 1.0,
                width: body.width + 1.0,
                height: body.height + 1.0,
            },
            |renderer| {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle {
                            x: card.x - 1.0,
                            y: card.y - 1.0,
                            width: card.width + 1.0,
                            height: card.height + 1.0,
                        },
                        border: iced::Border {
                            color: self.edge_ink(),
                            width: 1.5,
                            radius: 4.0.into(),
                        },
                        shadow: theme::pill_shadow(),
                        ..renderer::Quad::default()
                    },
                    theme::bg_panel(),
                );
            },
        );
        renderer.with_layer(body, |renderer| {
            for (i, line) in lines.iter().take(shown).enumerate() {
                let mut said = data::one_line(&text[line.clone()], usize::MAX);
                if cut_short && i + 1 == shown {
                    said = data::one_line(&format!("{said}……"), most_cols.max(2));
                }
                draw_run(
                    renderer,
                    Run {
                        text: &said,
                        x: card.x + CELL_PAD,
                        y: card.y + i as f32 * self.row_h,
                        row_h: self.row_h,
                        size: self.size,
                        font: crate::fonts::CODE,
                        ink: ink(kind),
                        right: false,
                    },
                    card,
                );
            }
        });
    }
}

pub(super) fn strip(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
    Rectangle {
        x,
        y,
        width,
        height,
    }
}

impl<'a> From<DataTable<'a>> for Element<'a, Message> {
    fn from(table: DataTable<'a>) -> Self {
        Element::new(table)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::data::Data;

    /// A column made as wide as its longest cell shows it whole, at every
    /// size the code is read at.
    #[test]
    fn a_column_fits_what_it_was_made_for() {
        crate::fonts::load();
        let text = std::sync::Arc::new("city,n\nWhite Sulphur Springs,1\nRome,2\n".to_string());
        let data = Data::of_text(std::path::Path::new("a.csv"), &text).unwrap();
        let sheet = data.table().unwrap();
        for tenths in 110..=240 {
            let size = tenths as f32 / 10.0;
            let mut table = DataTable::new(sheet, 0, size, size + 11.0);
            table.char_w = crate::codeview::char_width(size);
            table.edges = sheet.edges(table.char_w);
            let room = table.edges[1] - table.edges[0] - 2.0 * CELL_PAD;
            assert!(table.cols(room) >= 21, "{size}: {room} of {}", table.char_w);
        }
    }
}
