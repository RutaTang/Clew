//! Panels side by side, as a plugin's board has them (see [`Board`]), how
//! what is laid out inside a scroll learns how large what it is seen in is
//! (see [`Told`]), and what is under one another in a panel (see [`Stack`]).

use std::cell::Cell;
use std::rc::Rc;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::{Element, Event, Length, Point, Rectangle, Size, Vector};

use clew_plugin::runtime::{Block, Panel, PanelRow};

/// What is between two panels, across and down.
pub(crate) const GAP: f32 = 12.0;

/// How far a board's rows of a said height go past it to fill the page where
/// a chart in them is drawn the larger for it, and how far they give way to
/// end at its foot.
const STRETCH: f32 = 1.5;
const SHRINK: f32 = 0.93;
/// The least a panel is laid out at.
const LEAST: f32 = 44.0;
/// The least one is cut to where those of its column do not all fit, its
/// head and a few rows under it; and the least one given a part of what is
/// left has before its row is drawn taller for it.
const READ: f32 = 120.0;
const TIGHT: f32 = 72.0;
/// The least of a drawing or a table that has the height left in its panel.
const FILLED: f32 = 104.0;

/// How large the room something is seen in is, told as it is laid out.
pub(crate) type Seen = Rc<Cell<Size>>;

/// `content`, which says how large the room it is given is before what is in
/// it is laid out: nothing inside a scroll knows how large the scroll is.
pub(crate) struct Told<'a, Message> {
    content: Element<'a, Message>,
    seen: Seen,
}

impl<'a, Message> Told<'a, Message> {
    pub(crate) fn new(content: impl Into<Element<'a, Message>>, seen: Seen) -> Self {
        Told {
            content: content.into(),
            seen,
        }
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Told<'_, Message> {
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.seen.set(limits.max());
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Told<'a, Message>> for Element<'a, Message> {
    fn from(told: Told<'a, Message>) -> Self {
        Element::new(told)
    }
}

/// What is in a panel under one another, what there is of it as tall as is
/// left having no less than it is read at: in a scroll, where all of it takes
/// more than the panel has, the rest is scrolled to. It filled the panel
/// before, and nothing said there was more.
pub(crate) struct Stack<'a, Message> {
    parts: Vec<Element<'a, Message>>,
    /// What is between two of them, over the first and under the last.
    gap: f32,
    ends: [f32; 2],
    /// The panel's room.
    seen: Seen,
}

impl<'a, Message> Stack<'a, Message> {
    pub(crate) fn new(
        parts: Vec<Element<'a, Message>>,
        gap: f32,
        ends: [f32; 2],
        seen: Seen,
    ) -> Self {
        Stack {
            parts,
            gap,
            ends,
            seen,
        }
    }
}

/// Limits `width` wide for something as tall as what is in it: every height
/// in it that fills is its content's.
fn whole(width: f32) -> layout::Limits {
    layout::Limits::with_compression(
        Size::new(width, 0.0),
        Size::new(width, f32::INFINITY),
        Size::new(false, true),
    )
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Stack<'_, Message> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.parts);
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let width = limits.max().width;
        // Not known while its panel is asked how tall it would be.
        let room = Some(self.seen.get().height).filter(|tall| tall.is_finite());
        let fills = |part: &Element<'_, Message>| part.as_widget().size().height.is_fill();
        let mut nodes = vec![layout::Node::default(); self.parts.len()];
        let mut held = self.ends[0] + self.ends[1];
        held += self.gap * self.parts.len().saturating_sub(1) as f32;
        let parts = self.parts.iter_mut().zip(&mut tree.children);
        for ((part, state), node) in parts.zip(&mut nodes) {
            if room.is_none() || !fills(part) {
                *node = part.as_widget_mut().layout(state, renderer, &whole(width));
                held += node.size().height;
            }
        }
        if let Some(room) = room {
            let filling = self.parts.iter().filter(|part| fills(part)).count();
            let tall = ((room - held) / filling.max(1) as f32).max(FILLED);
            let size = Size::new(width, tall);
            let parts = self.parts.iter_mut().zip(&mut tree.children);
            for ((part, state), node) in parts.zip(&mut nodes) {
                if fills(part) {
                    let limits = layout::Limits::new(size, size);
                    *node = part.as_widget_mut().layout(state, renderer, &limits);
                }
            }
        }
        let mut y = self.ends[0];
        for node in &mut nodes {
            node.move_to_mut(Point::new(0.0, y));
            y += node.size().height + self.gap;
        }
        let tall = y - self.gap + self.ends[1];
        layout::Node::with_children(Size::new(width, tall), nodes)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        operate_all(&mut self.parts, tree, layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let children = self.parts.iter_mut().zip(&mut tree.children);
        for ((part, state), layout) in children.zip(layout.children()) {
            part.as_widget_mut().update(
                state, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        shape_over(&self.parts, tree, layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        draw_seen(
            &self.parts,
            tree,
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        overlay::from_children(
            &mut self.parts,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Stack<'a, Message>> for Element<'a, Message> {
    fn from(stack: Stack<'a, Message>) -> Self {
        Element::new(stack)
    }
}

/// `operation` on every one of `parts`, what `tree` and `layout` are of.
fn operate_all<Message>(
    parts: &mut [Element<'_, Message>],
    tree: &mut Tree,
    layout: Layout<'_>,
    renderer: &iced::Renderer,
    operation: &mut dyn Operation,
) {
    operation.container(None, layout.bounds());
    operation.traverse(&mut |operation| {
        let children = parts.iter_mut().zip(&mut tree.children);
        for ((part, state), layout) in children.zip(layout.children()) {
            part.as_widget_mut()
                .operate(state, layout, renderer, operation);
        }
    });
}

/// The pointer's shape over `parts`, what `tree` and `layout` are of.
fn shape_over<Message>(
    parts: &[Element<'_, Message>],
    tree: &Tree,
    layout: Layout<'_>,
    cursor: mouse::Cursor,
    viewport: &Rectangle,
    renderer: &iced::Renderer,
) -> mouse::Interaction {
    let children = parts.iter().zip(&tree.children);
    let shapes = children
        .zip(layout.children())
        .map(|((part, state), layout)| {
            part.as_widget()
                .mouse_interaction(state, layout, cursor, viewport, renderer)
        });
    shapes.max().unwrap_or_default()
}

/// Those of `parts` that are seen, drawn.
#[allow(clippy::too_many_arguments)]
fn draw_seen<Message>(
    parts: &[Element<'_, Message>],
    tree: &Tree,
    renderer: &mut iced::Renderer,
    theme: &iced::Theme,
    style: &renderer::Style,
    layout: Layout<'_>,
    cursor: mouse::Cursor,
    viewport: &Rectangle,
) {
    let Some(seen) = layout.bounds().intersection(viewport) else {
        return;
    };
    let children = parts.iter().zip(&tree.children);
    for ((part, state), layout) in children.zip(layout.children()) {
        if layout.bounds().intersects(&seen) {
            part.as_widget()
                .draw(state, renderer, theme, style, layout, cursor, &seen);
        }
    }
}

/// `room` given out by shares, each part's and the least it takes: one held
/// at its least leaves the others less, which may hold one more of them.
fn parts(room: f32, of: &[(f32, f32)]) -> Vec<f32> {
    let mut held: Vec<Option<f32>> = vec![None; of.len()];
    loop {
        let left = (room - held.iter().flatten().sum::<f32>()).max(0.0);
        let free = || of.iter().enumerate().filter(|(n, _)| held[*n].is_none());
        let shares: f32 = free().map(|(_, (share, _))| share).sum();
        let given = |share: f32| left * share / shares.max(1e-3);
        let short = free()
            .find(|(_, (share, least))| given(*share) + 0.5 < *least)
            .map(|(n, (_, least))| (n, *least));
        match short.filter(|_| free().count() > 1) {
            Some((n, least)) => held[n] = Some(least.min(left)),
            None => {
                let all = of.iter().zip(&held);
                return all
                    .map(|((share, _), held)| held.unwrap_or_else(|| given(*share)))
                    .collect();
            }
        }
    }
}

/// A row of a board.
#[derive(Debug, Clone, PartialEq)]
struct Row {
    /// How tall it is said to be; 0 for as tall as what is in it.
    tall: f32,
    columns: Vec<Column>,
}

/// A column of it: its part of the row's width beside the others', the
/// least it is read at, its panels, and how tall it is with every row of
/// their tables and lists.
#[derive(Debug, Clone, PartialEq)]
struct Column {
    share: f32,
    least: f32,
    panels: Vec<Held>,
    listed: f32,
}

/// A panel of a column: its part of the column's height, and whether
/// anything in it is drawn as tall as there is room for.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Held {
    share: f32,
    drawn: bool,
}

impl Column {
    fn is_drawn(&self) -> bool {
        self.panels.iter().any(|panel| panel.drawn)
    }
}

fn held(panel: &Panel) -> Held {
    Held {
        share: panel.share as f32,
        drawn: panel.blocks.iter().any(super::pluginboard::is_drawn),
    }
}

/// How tall `panel` is with every row of its tables and lists; 0 where it
/// has none.
fn listed(panel: &Panel) -> f32 {
    let rows = panel.blocks.iter().map(|block| match block {
        Block::Table(table) => table.rows.len(),
        Block::Items(items) => items.len(),
        _ => 0,
    });
    match rows.sum::<usize>() {
        0 => 0.0,
        rows => super::pluginboard::HEAD + super::grid::HEAD + super::grid::ROW * rows as f32,
    }
}

/// How tall each of `rows` is where they have `room`: how tall it is said to
/// be and the most it goes to, stretched alike until one is at its most, and
/// the others on from there.
fn filled(rows: &[(f32, f32)], room: f32) -> Vec<f32> {
    let mut tall: Vec<Option<f32>> = vec![None; rows.len()];
    loop {
        let held: f32 = tall.iter().flatten().sum();
        let free = || {
            rows.iter()
                .zip(&tall)
                .enumerate()
                .filter(|(_, (_, t))| t.is_none())
        };
        let said: f32 = free().map(|(_, ((said, _), _))| said).sum();
        let by = ((room - held) / said.max(1.0)).max(1.0);
        let over = free()
            .find(|(_, ((said, most), _))| said * by > *most)
            .map(|(n, _)| n);
        match over {
            Some(n) => tall[n] = Some(rows[n].1.max(rows[n].0)),
            None => {
                let all = rows.iter().zip(tall);
                return all
                    .map(|((said, _), t)| t.unwrap_or(said * by).floor())
                    .collect();
            }
        }
    }
}

/// Some of a row's columns side by side, where the page has no room for all
/// of them: each by its place in the row, where it begins and how wide it
/// is.
type Line = Vec<(usize, f32, f32)>;

impl Row {
    /// This row's columns in as many lines as it takes for each to be as
    /// wide as it is read at: as many on each as on the others, for three
    /// and one under them read as one left over.
    fn lines(&self, width: f32) -> Vec<Line> {
        let count = self.columns.len();
        for lines in 1..=count {
            let across = count.div_ceil(lines);
            let chunks: Vec<std::ops::Range<usize>> = (0..count)
                .step_by(across.max(1))
                .map(|from| from..(from + across).min(count))
                .collect();
            let fits = |of: &std::ops::Range<usize>| {
                let least: f32 = self.columns[of.clone()].iter().map(|c| c.least).sum();
                least + GAP * (of.len() - 1) as f32 <= width + 0.5
            };
            if chunks.iter().all(fits) || across == 1 {
                return chunks
                    .into_iter()
                    .map(|of| self.across(of, width))
                    .collect();
            }
        }
        Vec::new()
    }

    /// Columns `of` side by side in `width`: by their shares, none under
    /// the least it is read at.
    fn across(&self, of: std::ops::Range<usize>, width: f32) -> Line {
        let columns = self.columns[of.clone()].iter();
        let columns: Vec<(f32, f32)> = columns.map(|c| (c.share, c.least)).collect();
        let room = (width - GAP * (columns.len() - 1) as f32).max(1.0);
        let mut x = 0.0;
        of.zip(parts(room, &columns))
            .map(|(n, w)| {
                let w = w.max(1.0);
                let at = (n, x, w);
                x += w + GAP;
                at
            })
            .collect()
    }
}

/// Rows of columns of panels: a row's columns are as tall as each other,
/// and go on under one another where the page is too narrow for them side by
/// side. A row of a said height is stretched to fill a page that would be
/// empty under it.
pub(crate) struct Board<'a, Message> {
    rows: Vec<Row>,
    panels: Vec<Element<'a, Message>>,
    /// The page it is seen in, where it is all there is on it.
    seen: Option<Seen>,
}

impl<'a, Message> Board<'a, Message> {
    /// `panels` laid out as `rows` say: the panels in order, row by row and
    /// column by column.
    pub(crate) fn new(rows: &[PanelRow], panels: Vec<Element<'a, Message>>) -> Self {
        let rows = rows.iter().map(|row| Row {
            tall: row.tall as f32,
            columns: row
                .columns
                .iter()
                .map(|column| Column {
                    share: column.share.max(1) as f32,
                    least: column.least as f32,
                    panels: column.panels.iter().map(held).collect(),
                    listed: column.panels.iter().map(listed).sum(),
                })
                .collect(),
        });
        Board {
            rows: rows.collect(),
            panels,
            seen: None,
        }
    }

    /// Filling `seen`, the page it is all there is on.
    pub(crate) fn filling(mut self, seen: Seen) -> Self {
        self.seen = Some(seen);
        self
    }
}

/// One of a line's columns: where it is, the first of its panels among them
/// all, and of each its share and how tall it is by itself (0 where it is
/// given a part of a said height, and not asked).
#[derive(Debug, Clone, Default)]
struct Stood {
    x: f32,
    wide: f32,
    first: usize,
    shares: Vec<f32>,
    natural: Vec<f32>,
}

impl Stood {
    /// What is between its panels, together.
    fn gaps(&self) -> f32 {
        GAP * self.shares.len().saturating_sub(1) as f32
    }

    /// What its panels have of `tall`.
    fn room(&self, tall: f32) -> f32 {
        (tall - self.gaps()).max(0.0)
    }

    /// What the panel of `share` would have of `room` by its share, and no
    /// more than `most`.
    fn part(&self, share: f32, room: f32, most: f32) -> f32 {
        let shares: f32 = self.shares.iter().sum();
        (room * share / shares.max(1e-3)).clamp(LEAST, most)
    }

    /// The least its row is where it is said to be `tall`: in less, panels
    /// with a height of their own left the others none, and these lay over
    /// the row under them.
    fn least(&self, tall: f32) -> f32 {
        let room = self.room(tall);
        let panels = self.shares.iter().zip(&self.natural);
        let least = panels.map(|(share, natural)| match *share > 0.0 {
            true => self.part(*share, room, TIGHT),
            false => natural.min(READ),
        });
        least.sum::<f32>() + self.gaps()
    }

    /// How tall it is in a line the window has broken off its row, which is
    /// said to be `tall`: beside the others a panel in which nothing is drawn
    /// was as tall as they were, and alone it is no taller than it is by
    /// itself (`own`, none for one that is drawn as tall as it may be).
    fn settle(&mut self, tall: f32, own: &[Option<f32>]) -> f32 {
        let tall = self.least(tall).max(tall);
        let mut over = 0.0;
        for (n, given) in self.heights(tall, true).into_iter().enumerate() {
            if let Some(own) = own[n].filter(|own| *own < given) {
                self.shares[n] = 0.0;
                self.natural[n] = own;
                over += given - own;
            }
        }
        tall - over
    }

    /// How tall each of its panels is in a row `tall`, which is `said` to be
    /// so or is as tall as what is in it: one with no share as tall as it is
    /// by itself, cut where that leaves the others too little, and the rest
    /// parts of what is left. With no share at all the last one takes it.
    fn heights(&self, tall: f32, said: bool) -> Vec<f32> {
        let room = self.room(tall);
        let shares: f32 = self.shares.iter().sum();
        let least = self.shares.iter().map(|share| match said && *share > 0.0 {
            true => self.part(*share, room, READ),
            false => 0.0,
        });
        let mut least: Vec<f32> = least.collect();
        let kept: f32 = least.iter().sum();
        let mut out = cut_to(room - kept, &self.natural);
        let left = (room - out.iter().sum::<f32>()).max(0.0);
        if !said || shares <= 0.0 {
            // What is over, by the shares there are.
            let last = out.len().saturating_sub(1);
            for (n, (out, share)) in out.iter_mut().zip(&self.shares).enumerate() {
                *out += match shares > 0.0 {
                    true => left * share / shares,
                    false if n == last => left,
                    false => 0.0,
                };
            }
            return out;
        }
        // By their shares alone, but where others were cut for what these
        // are read at.
        if out == self.natural || left + 0.5 < kept {
            least.iter_mut().for_each(|least| *least = least.min(LEAST));
        }
        let shares = self.shares.iter().copied();
        let of: Vec<(f32, f32)> = shares.zip(least).collect();
        for (out, part) in out.iter_mut().zip(parts(left, &of)) {
            *out += part;
        }
        out
    }
}

/// Each of `tall` cut for all of them to fit `room`, the tallest first and
/// none under [`READ`].
fn cut_to(room: f32, tall: &[f32]) -> Vec<f32> {
    let mut by_height = tall.to_vec();
    by_height.sort_by(f32::total_cmp);
    let mut left = room;
    let mut most = f32::INFINITY;
    for (n, one) in by_height.iter().enumerate() {
        let each = left / (by_height.len() - n) as f32;
        if *one > each {
            most = each.max(READ);
            break;
        }
        left -= one;
    }
    tall.iter().map(|one| one.min(most)).collect()
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Board<'_, Message> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn children(&self) -> Vec<Tree> {
        self.panels.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.panels);
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let width = limits.max().width;
        let mut nodes = vec![layout::Node::default(); self.panels.len()];
        // A line of a row: how tall it is said to be, or is.
        struct Placed {
            tall: f32,
            most: f32,
            said: bool,
            columns: Vec<Stood>,
        }
        let mut lines: Vec<Placed> = Vec::new();
        let mut first = 0;
        for row in &self.rows {
            // Where each column's panels begin among them all.
            let mut begin = Vec::with_capacity(row.columns.len());
            for column in &row.columns {
                begin.push(first);
                first += column.panels.len();
            }
            let broken = row.lines(width);
            let alone = broken.len() > 1;
            for line in broken {
                let said = row.tall > 0.0;
                let columns = || line.iter().map(|(n, ..)| &row.columns[*n]);
                let drawn = columns().any(Column::is_drawn);
                let listed = columns().map(|column| column.listed).fold(0.0, f32::max);
                let mut tall = 0.0;
                let mut stood = Vec::with_capacity(line.len());
                for (n, x, wide) in line {
                    let panels = &row.columns[n].panels;
                    let mut natural = vec![0.0; panels.len()];
                    let mut own = vec![None; panels.len()];
                    for (k, panel) in panels.iter().enumerate() {
                        // One given a part of a said height is not measured,
                        // but where it may take less of it.
                        let given = said && panel.share > 0.0;
                        let less = said && alone && !panel.drawn;
                        if given && !less {
                            continue;
                        }
                        let at = begin[n] + k;
                        let node = self.panels[at].as_widget_mut().layout(
                            &mut tree.children[at],
                            renderer,
                            &whole(wide),
                        );
                        let by_itself = node.size().height.ceil();
                        if !given {
                            natural[k] = by_itself;
                        }
                        own[k] = less.then_some(by_itself);
                    }
                    let mut column = Stood {
                        x,
                        wide,
                        first: begin[n],
                        shares: panels.iter().map(|panel| panel.share).collect(),
                        natural,
                    };
                    let takes = match (said, alone) {
                        (true, true) => column.settle(row.tall, &own),
                        (true, false) => row.tall,
                        (false, _) => column.natural.iter().sum::<f32>() + column.gaps(),
                    };
                    tall = f32::max(tall, takes);
                    stood.push(column);
                }
                let stretched = if drawn { tall * STRETCH } else { tall };
                lines.push(Placed {
                    tall,
                    most: listed.max(stretched),
                    said,
                    columns: stood,
                });
            }
        }
        // Filling the page it is alone on, or ending at its foot where it
        // is all but there.
        let between = GAP * lines.len().saturating_sub(1) as f32;
        if let Some(seen) = &self.seen {
            let room = seen.get().height;
            let said: f32 = lines.iter().filter(|l| l.said).map(|l| l.tall).sum();
            let held: f32 = lines.iter().filter(|l| !l.said).map(|l| l.tall).sum();
            if room.is_finite() && said > 0.0 {
                let left = room - held - between;
                let rows: Vec<(f32, f32)> = lines
                    .iter()
                    .filter(|l| l.said)
                    .map(|l| (l.tall, l.most))
                    .collect();
                let tall = match left / said {
                    by if by >= 1.0 => filled(&rows, left),
                    by if by >= SHRINK => {
                        rows.iter().map(|(said, _)| (said * by).floor()).collect()
                    }
                    _ => rows.iter().map(|(said, _)| *said).collect(),
                };
                for (line, tall) in lines.iter_mut().filter(|l| l.said).zip(tall) {
                    line.tall = tall;
                }
            }
        }
        let mut y = 0.0;
        for line in &lines {
            let least = line.columns.iter().map(|c| c.least(line.tall));
            let line_tall = match line.said {
                true => least.fold(line.tall, f32::max).ceil(),
                false => line.tall,
            };
            for column in &line.columns {
                // Each on a whole point, and the last to the row's foot.
                let mut top = y;
                for (k, tall) in column.heights(line_tall, line.said).iter().enumerate() {
                    let at = column.first + k;
                    let foot = (top + tall).round();
                    let begins = top.round();
                    let size = Size::new(column.wide, (foot - begins).max(0.0));
                    let node = self.panels[at].as_widget_mut().layout(
                        &mut tree.children[at],
                        renderer,
                        &layout::Limits::new(size, size),
                    );
                    nodes[at] = node.move_to(Point::new(column.x, begins));
                    top += tall + GAP;
                }
            }
            y += line_tall + GAP;
        }
        let tall = (y - GAP).max(0.0);
        layout::Node::with_children(Size::new(width, tall), nodes)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        operate_all(&mut self.panels, tree, layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let children = self.panels.iter_mut().zip(&mut tree.children);
        for ((panel, state), layout) in children.zip(layout.children()) {
            panel.as_widget_mut().update(
                state, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        shape_over(&self.panels, tree, layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        draw_seen(
            &self.panels,
            tree,
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        overlay::from_children(
            &mut self.panels,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Board<'a, Message>> for Element<'a, Message> {
    fn from(board: Board<'a, Message>) -> Self {
        Element::new(board)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(tall: f32, columns: &[(f32, f32)]) -> Row {
        let panel = Held {
            share: 1.0,
            drawn: true,
        };
        let column = |(share, least): &(f32, f32)| Column {
            share: *share,
            least: *least,
            panels: vec![panel],
            listed: 0.0,
        };
        Row {
            tall,
            columns: columns.iter().map(column).collect(),
        }
    }

    /// Side by side by their shares, ending at the page's edge.
    #[test]
    fn columns_are_as_wide_as_their_shares() {
        let lines = row(300.0, &[(3.0, 240.0), (1.0, 200.0)]).lines(1012.0);
        assert_eq!(lines, [vec![(0, 0.0, 750.0), (1, 762.0, 250.0)]]);
    }

    /// One whose share is less than it is read at has that, and the others
    /// what is left by theirs.
    #[test]
    fn no_column_is_under_its_least() {
        let lines = row(300.0, &[(6.0, 200.0), (1.0, 260.0), (1.0, 100.0)]).lines(1024.0);
        let [line] = &lines[..] else {
            panic!("{lines:?}");
        };
        assert_eq!(line[1].2, 260.0);
        let all: f32 = line.iter().map(|(_, _, w)| w).sum::<f32>() + 2.0 * GAP;
        assert!((all - 1024.0).abs() < 0.5, "{line:?}");
        assert!((line[0].2 / line[2].2 - 6.0).abs() < 0.01, "{line:?}");
    }

    /// Where they do not fit side by side they go on under one another, as
    /// many on each line: six are three and three, then two and two and two.
    #[test]
    fn columns_wrap_into_even_lines() {
        let six = row(90.0, &[(1.0, 200.0); 6]);
        let across = |width: f32| -> Vec<usize> { six.lines(width).iter().map(Vec::len).collect() };
        assert_eq!(across(1300.0), [6]);
        assert_eq!(across(1000.0), [3, 3]);
        assert_eq!(across(500.0), [2, 2, 2]);
        assert_eq!(across(250.0), [1; 6]);
        // Narrower than one of them is read at: still there.
        assert_eq!(across(120.0), [1; 6]);
        assert_eq!(six.lines(120.0)[0][0].2, 120.0);
    }

    /// A page with room left is filled: charts go half as far again, and a
    /// table on to its last row.
    #[test]
    fn rows_fill_the_page() {
        // Room for both to go a little past what they are said to be.
        assert_eq!(
            filled(&[(400.0, 600.0), (200.0, 3000.0)], 720.0),
            [480.0, 240.0]
        );
        // The chart is at its most, so the table takes the rest.
        assert_eq!(
            filled(&[(400.0, 600.0), (200.0, 3000.0)], 1600.0),
            [600.0, 1000.0]
        );
        // Nothing has more to show.
        assert_eq!(
            filled(&[(400.0, 600.0), (200.0, 300.0)], 1600.0),
            [600.0, 300.0]
        );
        // One that says more than its rows need keeps what it says.
        assert_eq!(filled(&[(400.0, 380.0)], 900.0), [400.0]);
    }

    fn column(shares: &[f32], natural: &[f32]) -> Stood {
        Stood {
            shares: shares.to_vec(),
            natural: natural.to_vec(),
            ..Stood::default()
        }
    }

    /// The panels of a column: one with no share as tall as it is, the rest
    /// parts of what is left, to the foot of the row.
    #[test]
    fn a_columns_panels_end_at_its_foot() {
        let at = column(&[0.0, 2.0, 1.0], &[80.0, 0.0, 0.0]).heights(404.0, true);
        assert_eq!(at, [80.0, 200.0, 100.0]);
        // None with a share: the last takes what is left.
        let none = column(&[0.0, 0.0], &[50.0, 70.0]);
        assert_eq!(none.heights(212.0, true), [50.0, 150.0]);
        assert_eq!(column(&[1.0], &[0.0]).heights(300.0, true), [300.0]);
        // In a row as tall as what is in it nothing is cut: what is over is
        // what is given out.
        let natural = column(&[1.0, 1.0], &[100.0, 300.0]);
        assert_eq!(natural.heights(412.0, false), [100.0, 300.0]);
        assert_eq!(natural.heights(452.0, false), [120.0, 320.0]);
        let one = column(&[0.0, 1.0], &[100.0, 300.0]);
        assert_eq!(one.heights(452.0, false), [100.0, 340.0]);
    }

    /// In a line of their own panels are no taller than what is in them: a
    /// card of two facts was as tall as the chart it had stood beside.
    #[test]
    fn a_panel_alone_is_no_taller_than_what_is_in_it() {
        // Two cards that had shared the height of the chart beside them.
        let mut facts = column(&[1.0, 1.0], &[0.0, 0.0]);
        assert_eq!(facts.settle(412.0, &[Some(90.0), Some(130.0)]), 232.0);
        assert_eq!(facts.heights(232.0, true), [90.0, 130.0]);
        // Beside a taller one its last still ends at the foot.
        assert_eq!(facts.heights(300.0, true), [90.0, 198.0]);
        // What is drawn keeps the height it had.
        let mut chart = column(&[1.0, 1.0], &[0.0, 0.0]);
        assert_eq!(chart.settle(412.0, &[Some(90.0), None]), 302.0);
        assert_eq!(chart.heights(302.0, true), [90.0, 200.0]);
        // One that says no share has what is left of the row as the last of
        // its column, and is alone in its line as any other.
        let mut last = column(&[0.0], &[176.0]);
        assert_eq!(last.heights(290.0, true), [290.0]);
        assert_eq!(last.settle(290.0, &[Some(176.0)]), 176.0);
        assert_eq!(last.heights(176.0, true), [176.0]);
        // A table of more rows than it has room for is scrolled as before.
        let mut table = column(&[1.0], &[0.0]);
        assert_eq!(table.settle(300.0, &[Some(2800.0)]), 300.0);
        assert_eq!(table.heights(300.0, true), [300.0]);
        // One with a height of its own over a list of two.
        let mut list = column(&[0.0, 1.0], &[80.0, 0.0]);
        assert_eq!(list.settle(400.0, &[Some(80.0), Some(100.0)]), 192.0);
        assert_eq!(list.heights(192.0, true), [80.0, 100.0]);
    }

    /// Whatever is in a column, no panel lies over another or over the row
    /// under it, and none is cut to nothing.
    #[test]
    fn no_panel_lies_over_another() {
        // A list of forty over what came before it: cut, for both to be
        // read.
        let events = column(&[0.0, 1.0], &[1150.0, 0.0]);
        assert_eq!(events.least(560.0), 204.0);
        assert_eq!(events.heights(560.0, true), [428.0, 120.0]);
        // The tallest is cut first.
        let three = column(&[0.0, 0.0, 1.0], &[90.0, 700.0, 0.0]);
        assert_eq!(three.heights(424.0, true), [90.0, 190.0, 120.0]);
        // In a row too short for all of them the row is taller.
        let short = column(&[0.0, 1.0], &[90.0, 0.0]);
        assert_eq!(short.least(150.0), 174.0);
        assert_eq!(short.heights(174.0, true), [90.0, 72.0]);
        let natural: [f32; 5] = [0.0, 30.0, 90.0, 400.0, 5000.0];
        for tall in [20.0, 44.0, 150.0, 333.0, 600.0, 1200.0] {
            for (a, b) in natural.iter().flat_map(|a| natural.map(|b| (*a, b))) {
                for shares in [
                    [0.0, 0.0, 1.0],
                    [0.0, 3.0, 1.0],
                    [2.0, 1.0, 1.0],
                    [0.0, 0.0, 0.0],
                ] {
                    let own = |n: usize, tall: f32| if shares[n] > 0.0 { 0.0 } else { tall };
                    let one = column(&shares, &[own(0, a), own(1, b), own(2, 60.0)]);
                    let tall = one.least(tall).max(tall);
                    let heights = one.heights(tall, true);
                    let all = heights.iter().sum::<f32>() + 2.0 * GAP;
                    let said = format!("{shares:?} of {a}, {b} in {tall}: {heights:?}");
                    assert!((all - tall).abs() < 0.1, "{said}");
                    for (n, at) in heights.iter().enumerate() {
                        let least = match shares[n] > 0.0 {
                            true => LEAST,
                            false => one.natural[n].min(READ),
                        };
                        assert!(*at >= least - 0.1, "{said}");
                    }
                }
            }
        }
    }
}
