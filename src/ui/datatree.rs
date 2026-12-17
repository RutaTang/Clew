//! A tree of JSON, drawn: a value a row, what it holds under it when it is
//! open, and a line of what that is when it is not.
//!
//! As tall as all its rows, inside a scrollable, it draws those in view
//! ([`super::datatable`]).

use iced::advanced::svg::Renderer as _;
use iced::advanced::widget::{Widget, tree};
use iced::advanced::{Clipboard, Layout, Renderer as _, Shell, layout, mouse, renderer, svg};
use iced::{Color, Event, Length, Rectangle, Size, keyboard};

use super::datatable::{Run, draw_run, fill, in_window, strip};
use super::*;
use crate::app::data::{DataMsg, MenuOf};
use crate::editor::data::{self, CELL_PAD, TREE_MARK, TREE_PAD, TREE_STEP, TREE_TOP, Tree};
use crate::find::FindState;
use clew_core::conftree::Syntax;
use clew_core::jsontree::{Id, Kind, Piece, ROOT};

/// The side of the mark that opens a row.
const MARK: f32 = 11.0;
const NUMBER_SCALE: f32 = 11.5 / 13.0;
/// How much of its colour what a closed row holds is drawn in: it is not
/// yet read.
const PREVIEW: f32 = 0.62;
/// The room on either side of a row's light, and how round it is.
const ROW_INSET: f32 = 6.0;
const ROW_ROUND: f32 = 6.0;

pub(super) struct DataTree<'a> {
    tree: &'a Tree,
    pane: usize,
    size: f32,
    row_h: f32,
    active: bool,
    finding: Option<&'a FindState>,
    foot: f32,
    frame: f32,
    guides: bool,
    char_w: f32,
}

#[derive(Default)]
struct State {
    over: Option<usize>,
    modifiers: keyboard::Modifiers,
}

impl<'a> DataTree<'a> {
    pub(super) fn new(tree: &'a Tree, pane: usize, size: f32, row_h: f32) -> Self {
        DataTree {
            tree,
            pane,
            size,
            row_h,
            active: false,
            finding: None,
            foot: 0.0,
            frame: 0.0,
            guides: false,
            char_w: 8.0,
        }
    }

    pub(super) fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub(super) fn finding(mut self, finding: Option<&'a FindState>) -> Self {
        self.finding = finding;
        self
    }

    pub(super) fn foot(mut self, foot: f32) -> Self {
        self.foot = foot;
        self
    }

    pub(super) fn frame(mut self, frame: f32) -> Self {
        self.frame = frame;
        self
    }

    /// A line down from each open value, past what it holds.
    pub(super) fn guides(mut self, guides: bool) -> Self {
        self.guides = guides;
        self
    }

    /// The row the pointer is on, all of its width.
    fn row_at(&self, cursor: mouse::Cursor, bounds: Rectangle) -> Option<usize> {
        let at = cursor.position_in(bounds)?;
        let row = ((at.y - TREE_TOP) / self.row_h).floor();
        (row >= 0.0 && (row as usize) < self.tree.rows.len()).then_some(row as usize)
    }

    /// The value a press on `row` is of.
    fn value_at(&self, row: usize) -> Id {
        self.tree.rows[row].id
    }

    fn act(&self, msg: DataMsg) -> Message {
        Message::Editor(EditorMsg::Data(self.pane, msg))
    }
}

fn token(color: u32) -> Color {
    theme::rgb(color)
}

/// What a value of `kind` is drawn in: as the code's own colours have it.
fn kind_ink(kind: Kind) -> Color {
    let tokens = theme::tokens();
    match kind {
        Kind::Text => token(tokens.string),
        Kind::Number => token(tokens.number),
        Kind::Bool | Kind::Null => token(tokens.keyword),
        Kind::Comment => token(tokens.comment),
        Kind::Broken => theme::danger(),
        Kind::List | Kind::Record => theme::dim(),
    }
}

impl Widget<Message, iced::Theme, iced::Renderer> for DataTree<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(
        &mut self,
        _tree: &mut tree::Tree,
        _renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.char_w = crate::codeview::char_width(self.size);
        let height = TREE_TOP + self.tree.rows.len() as f32 * self.row_h + 14.0 + self.foot;
        layout::Node::new(Size::new(limits.max().width, height))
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
        let seen =
            |cursor: mouse::Cursor| cursor.position().is_some_and(|at| viewport.contains(at));
        match event {
            Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                state.modifiers = *modifiers;
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if seen(cursor) => {
                shell.publish(match self.row_at(cursor, bounds) {
                    Some(row) => self.act(DataMsg::Node {
                        id: self.value_at(row),
                        deep: state.modifiers.alt(),
                    }),
                    None => Message::Editor(EditorMsg::PaneFocused(self.pane)),
                });
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) if seen(cursor) => {
                let (Some(row), Some(at)) = (self.row_at(cursor, bounds), cursor.position()) else {
                    return;
                };
                let at = in_window(at, bounds, viewport);
                shell.publish(self.act(DataMsg::Menu {
                    of: MenuOf::Node(self.value_at(row)),
                    x: at.x - self.frame,
                    y: at.y - self.frame,
                }));
                shell.capture_event();
            }
            Event::Mouse(
                mouse::Event::CursorMoved { .. }
                | mouse::Event::WheelScrolled { .. }
                | mouse::Event::CursorLeft,
            )
            | Event::Window(iced::window::Event::RedrawRequested(_)) => {
                let over = self.row_at(cursor, bounds).filter(|_| seen(cursor));
                if state.over != over {
                    state.over = over;
                    shell.request_redraw();
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        _tree: &tree::Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        _renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        if !cursor.position().is_some_and(|at| viewport.contains(at)) {
            return mouse::Interaction::None;
        }
        match self.row_at(cursor, layout.bounds()) {
            Some(_) => mouse::Interaction::Pointer,
            None => mouse::Interaction::Idle,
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
        let top = bounds.y + TREE_TOP;
        let rows = &self.tree.rows;
        let first = (((viewport.y - top) / self.row_h).floor().max(0.0)) as usize;
        let last = (((viewport.y + viewport.height - top) / self.row_h)
            .ceil()
            .max(0.0) as usize)
            .min(rows.len());
        let picked = self.tree.pick;
        for at in first..last {
            let y = top + at as f32 * self.row_h;
            // A value's own row and the lines of its text light as one.
            let id = rows[at].id;
            let on = picked == Some(id);
            let over = state
                .over
                .is_some_and(|row| rows.get(row).is_some_and(|r| r.id == id));
            let wash = match (on, over) {
                (true, _) => Some(theme::selected()),
                (false, true) => Some(theme::bg_hover()),
                _ => None,
            };
            if let Some(wash) = wash {
                let same = |at: Option<usize>| {
                    at.and_then(|at| rows.get(at))
                        .is_some_and(|row| row.id == id)
                };
                let (above, below) = (same(at.checked_sub(1)), same(Some(at + 1)));
                let round = |joined: bool| if joined { 0.0 } else { ROW_ROUND };
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: strip(
                            bounds.x + ROW_INSET,
                            y,
                            bounds.width - 2.0 * ROW_INSET,
                            self.row_h,
                        ),
                        border: iced::Border {
                            radius: iced::border::Radius {
                                top_left: round(above),
                                top_right: round(above),
                                bottom_right: round(below),
                                bottom_left: round(below),
                            },
                            ..iced::Border::default()
                        },
                        ..renderer::Quad::default()
                    },
                    wash,
                );
            }
            self.draw_row(renderer, at, y, bounds);
        }
    }
}

impl DataTree<'_> {
    fn draw_row(&self, renderer: &mut iced::Renderer, at: usize, y: f32, bounds: Rectangle) {
        let row = self.tree.rows[at];
        let json = &self.tree.json;
        let id = row.id;
        let numbers = self.tree.numbers_w(self.char_w);
        let room = bounds.width - numbers;
        let clip = strip(bounds.x, y, bounds.width, self.row_h);
        // A line of the file each: numbered as it numbers them.
        if numbers > 0.0 && row.depth == 0 && row.part == 0 {
            draw_run(
                renderer,
                Run {
                    text: &(json.line(id) + 1).to_string(),
                    x: bounds.x + numbers - CELL_PAD,
                    y,
                    row_h: self.row_h,
                    size: self.size * NUMBER_SCALE,
                    font: crate::fonts::CODE,
                    ink: match self.tree.pick == Some(id) {
                        true => theme::fg(),
                        false => theme::dim(),
                    },
                    right: true,
                },
                clip,
            );
        }
        let left = bounds.x + numbers + ROW_INSET;
        if self.guides {
            for depth in 0..row.depth {
                let x = left + data::tree_indent(depth, room) + TREE_MARK / 2.0 - 1.0;
                if data::tree_indent(depth, room) < data::tree_indent(depth + 1, room) {
                    fill(
                        renderer,
                        strip(x.round(), y, 1.0, self.row_h),
                        theme::hairline(),
                    );
                }
            }
        }
        let x = left + data::tree_indent(row.depth, room);
        let end = bounds.x + bounds.width - TREE_PAD;
        let mut pen = Pen {
            tree: self,
            x: x + TREE_MARK,
            y,
            end,
            clip,
        };
        // A line of a long text, under its own row.
        if row.part > 0 {
            if let Some(long) = self.tree.long(id)
                && let Some(line) = long.lines.get(row.part as usize - 1)
            {
                pen.x += TREE_STEP;
                let said = data::one_line(&long.text[line.clone()], usize::MAX);
                let tint = self.find_tint(id, 1);
                pen.write(renderer, &said, kind_ink(json.kind(id)), tint);
            }
            return;
        }
        let open = self.tree.is_open(id);
        if self.tree.opens(id, row.depth) {
            let glyph = match open {
                true => Glyph::ChevronDown,
                false => Glyph::ChevronRight,
            };
            let mark = strip(
                x + (TREE_MARK - MARK) / 2.0 - 1.0,
                (y + (self.row_h - MARK) / 2.0).round(),
                MARK,
                MARK,
            );
            renderer.draw_svg(
                svg::Svg::new(glyph::handle(glyph, theme::fg_muted())),
                mark,
                mark,
            );
        }
        let kind = json.kind(id);
        let mark = theme::dim();
        if json.syntax() == Some(Syntax::Files) {
            let name = data::one_line(&json.key(id).unwrap_or_default(), 200);
            let tint = self.find_tint(id, 0);
            pen.write(renderer, &name, theme::code_fg(), tint);
            match kind.holds() {
                true => pen.write(renderer, "/", mark, None),
                false => {
                    pen.x += 2.0 * self.char_w;
                    pen.write(renderer, json.written(id), mark, self.find_tint(id, 1));
                }
            }
            return;
        }
        // Its name — or, in a list, its place there.
        if let Some(key) = json.key(id) {
            let tint = self.find_tint(id, 0);
            let name = data::one_line(&key, 60);
            pen.write(renderer, &name, token(theme::tokens().property), tint);
            pen.write(renderer, ": ", mark, None);
        } else if json
            .parent(id)
            .is_some_and(|parent| parent != ROOT || !json.is_lines())
            && kind != Kind::Comment
        {
            pen.write(renderer, &json.place(id).to_string(), mark, None);
            pen.write(renderer, ": ", mark, None);
        }
        if !kind.holds() {
            // Open, it is under its name, whole.
            if !open {
                let tint = self.find_tint(id, 1);
                pen.write(renderer, json.written(id), kind_ink(kind), tint);
            }
            return;
        }
        // How much it holds, in the marks it is written between.
        let count = json.count(id);
        let held = match kind {
            Kind::List => format!("[{count}]"),
            _ => format!("{{{count}}}"),
        };
        pen.write(renderer, &held, mark, None);
        if !open && count > 0 {
            // What is in it — without its own marks again.
            pen.x += self.char_w;
            let mut pieces = json.preview_inside(id, pen.cols()).into_iter().peekable();
            while let Some((piece, mut text)) = pieces.next() {
                let ink = match piece {
                    Piece::Key => token(theme::tokens().property),
                    Piece::Mark => mark,
                    Piece::Value(kind) => kind_ink(kind),
                };
                let ink = theme::with_alpha(ink, ink.a * PREVIEW);
                // Wide letters take two places each: cut here, with an "…"
                // however much of it fits.
                let room = pen.cols();
                let needs = data::cols_upto(&text, room + 1) + usize::from(pieces.peek().is_some());
                if needs > room {
                    text.push(' ');
                    pen.write(renderer, &text, ink, None);
                    break;
                }
                pen.write(renderer, &text, ink, None);
            }
        }
    }

    /// The light under a name (`part` 0) or a value the find bar found.
    fn find_tint(&self, id: Id, part: usize) -> Option<Color> {
        let finding = self.finding?;
        let found = (id as usize, part, 0);
        let at = finding.matches.binary_search(&found).ok()?;
        let alpha = if finding.current == at { 0.55 } else { 0.28 };
        Some(theme::with_alpha(theme::find(), alpha))
    }
}

/// Writes a row, a run after a run.
struct Pen<'a> {
    tree: &'a DataTree<'a>,
    x: f32,
    y: f32,
    end: f32,
    clip: Rectangle,
}

impl Pen<'_> {
    fn cols(&self) -> usize {
        ((self.end - self.x) / self.tree.char_w).max(0.0) as usize
    }

    fn write(
        &mut self,
        renderer: &mut iced::Renderer,
        text: &str,
        ink: Color,
        tint: Option<Color>,
    ) {
        let room = self.cols();
        if room == 0 {
            return;
        }
        let said = data::one_line(text, room);
        let width = data::cols(&said) as f32 * self.tree.char_w;
        if let Some(tint) = tint {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: strip(
                        self.x - 1.0,
                        self.y + 2.0,
                        width + 2.0,
                        self.tree.row_h - 4.0,
                    ),
                    border: iced::border::rounded(2),
                    ..renderer::Quad::default()
                },
                tint,
            );
        }
        draw_run(
            renderer,
            Run {
                text: &said,
                x: self.x,
                y: self.y,
                row_h: self.tree.row_h,
                size: self.tree.size,
                font: crate::fonts::CODE,
                ink,
                right: false,
            },
            self.clip,
        );
        self.x += width;
    }
}

impl<'a> From<DataTree<'a>> for Element<'a, Message> {
    fn from(tree: DataTree<'a>) -> Self {
        Element::new(tree)
    }
}
