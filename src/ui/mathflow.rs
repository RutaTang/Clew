//! A formula set as a paragraph: its pieces (`app::leanmath`) one after
//! another on a shared baseline, broken between pieces where the row
//! ends, the lines after the first set in under what leads the row —
//! a hypothesis's names, the turnstile — as a hanging indent.

use iced::advanced::layout::{self, Layout};
use iced::advanced::mouse;
use iced::advanced::renderer;
use iced::advanced::svg::{Renderer as _, Svg};
use iced::advanced::widget::{Tree, Widget};
use iced::{Color, Element, Length, Radians, Rectangle, Size};

use crate::ai::render::PIECE_PAD_EM;
use crate::app::leanmath::Drawn;

/// How far above and below the baseline a line reaches at the least, in
/// ems: lines of small letters are spaced as lines of tall ones.
const STRUT: (f32, f32) = (0.74, 0.24);
/// The space between two lines, in ems.
const LINE_GAP: f32 = 0.14;
/// The space after what leads the row, in ems.
const LEAD_GAP: f32 = 0.34;
/// How far the lines after the first are set in at the most, in ems: a
/// long list of names does not push the whole formula to the right.
const HANG: f32 = 1.6;
/// A piece wider than the row is drawn smaller to fit, down to this; past
/// it, it runs out of the row and is cut there.
const MIN_SCALE: f32 = 0.6;

/// One row of mathematics.
pub(crate) struct MathFlow {
    /// The mark before the row (a hypothesis brought, or changed).
    mark: Option<Drawn>,
    /// The room kept for marks, in ems: rows with none line up with
    /// those that have one.
    mark_slot: f32,
    lead: Option<Drawn>,
    pieces: Vec<Drawn>,
    /// One em, in pixels.
    em: f32,
    color: Color,
}

/// Where one piece goes: its left edge, its baseline, and how much
/// smaller than drawn.
struct Placed<'a> {
    piece: &'a Drawn,
    x: f32,
    baseline: f32,
    scale: f32,
}

impl MathFlow {
    pub(crate) fn new(lead: Option<Drawn>, pieces: Vec<Drawn>, em: f32, color: Color) -> Self {
        Self {
            mark: None,
            mark_slot: 0.0,
            lead,
            pieces,
            em,
            color,
        }
    }

    /// Room for a mark before the row, and the mark in it, if any.
    pub(crate) fn marked(mut self, mark: Option<Drawn>, slot_ems: f32) -> Self {
        self.mark = mark;
        self.mark_slot = slot_ems;
        self
    }

    /// Which of `self.pieces[from..to]` begin a line, the first of them
    /// set at `x` in a row `width` wide whose later lines begin at
    /// `hang`. Returns where the last of them ends.
    ///
    /// What fits is left on one line. What does not is parted where its
    /// breaks lie furthest out (`a = b ∧ c = d` at the `∧`, not at an
    /// `=`), the parts filling lines one after another; a part too wide
    /// for a line of its own is parted the same way in turn.
    fn lines(
        &self,
        (from, to): (usize, usize),
        x: f32,
        (hang, width): (f32, f32),
        starts: &mut [bool],
    ) -> f32 {
        let wide = |a: usize, b: usize| -> f32 {
            self.pieces[a..b].iter().map(|p| p.width * self.em).sum()
        };
        let fits = |x: f32, w: f32| x + w <= width + 0.5;
        if to - from <= 1 || fits(x, wide(from, to)) {
            return x + wide(from, to);
        }
        let rank = self.pieces[from + 1..to]
            .iter()
            .map(|p| p.rank)
            .min()
            .unwrap_or(0);
        let mut x = x;
        let mut part = from;
        for k in from + 1..=to {
            if k < to && self.pieces[k].rank != rank {
                continue;
            }
            let w = wide(part, k);
            // On to the next line, unless it is the row's first part:
            // that stands beside what leads the row.
            if part > 0 && !fits(x, w) && x > hang + 0.5 {
                starts[part] = true;
                x = hang;
            }
            x = match fits(x, w) {
                true => x + w,
                false => self.lines((part, k), x, (hang, width), starts),
            };
            part = k;
        }
        x
    }

    /// Every piece's place in a row `width` wide, and the height of all.
    fn place(&self, width: f32) -> (Vec<Placed<'_>>, f32) {
        let em = self.em;
        let mut placed = Vec::with_capacity(self.pieces.len() + 2);
        // The line being filled: where it started in `placed`, its reach
        // above and below its baseline, and the top it hangs from.
        let (mut from, mut top) = (0usize, 0.0f32);
        let (mut ascent, mut descent) = (STRUT.0 * em, STRUT.1 * em);
        let mut x = self.mark_slot * em;
        if let Some(mark) = &self.mark {
            ascent = ascent.max(mark.height * em);
            descent = descent.max(mark.depth * em);
            placed.push(Placed {
                piece: mark,
                x: 0.0,
                baseline: 0.0,
                scale: 1.0,
            });
        }
        if let Some(lead) = &self.lead {
            ascent = ascent.max(lead.height * em);
            descent = descent.max(lead.depth * em);
            placed.push(Placed {
                piece: lead,
                x,
                baseline: 0.0,
                scale: 1.0,
            });
            x += (lead.width + LEAD_GAP) * em;
        }
        let hang = x.min((self.mark_slot + HANG) * em);
        let mut starts = vec![false; self.pieces.len()];
        self.lines((0, self.pieces.len()), x, (hang, width), &mut starts);
        // Set the line's pieces on its baseline, and start the next.
        let close = |placed: &mut Vec<Placed<'_>>, from: usize, top: f32, ascent: f32| {
            for p in &mut placed[from..] {
                p.baseline = top + ascent;
            }
        };
        for (piece, starts) in self.pieces.iter().zip(starts) {
            let wide = piece.width * em;
            if starts {
                close(&mut placed, from, top, ascent);
                top += ascent + descent + LINE_GAP * em;
                from = placed.len();
                (ascent, descent) = (STRUT.0 * em, STRUT.1 * em);
                x = hang;
            }
            // Alone on its line and still too wide: smaller, to fit.
            let room = (width - x).max(1.0);
            let scale = if wide > room + 0.5 {
                (room / wide).max(MIN_SCALE)
            } else {
                1.0
            };
            ascent = ascent.max(piece.height * em * scale);
            descent = descent.max(piece.depth * em * scale);
            placed.push(Placed {
                piece,
                x,
                baseline: 0.0,
                scale,
            });
            x += wide * scale;
        }
        close(&mut placed, from, top, ascent);
        (placed, top + ascent + descent)
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for MathFlow {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let width = limits.max().width;
        let (_, height) = self.place(width);
        layout::Node::new(limits.resolve(Length::Fill, Length::Shrink, Size::new(width, height)))
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &iced::Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let pad = PIECE_PAD_EM * self.em;
        // What a glyph draws past its box is the row's too.
        let reach = Rectangle {
            x: bounds.x - pad,
            y: bounds.y - pad,
            width: bounds.width + 2.0 * pad,
            height: bounds.height + 2.0 * pad,
        };
        let Some(clip) = reach.intersection(viewport) else {
            return;
        };
        let (placed, _) = self.place(bounds.width);
        // Whole device pixels on a doubled screen: a picture set between
        // two is drawn soft.
        let snap = |v: f32| (v * 2.0).round() / 2.0;
        for p in placed {
            let em = self.em * p.scale;
            let piece = p.piece;
            let at = Rectangle {
                x: snap(bounds.x + p.x - PIECE_PAD_EM * em),
                y: snap(bounds.y + p.baseline - (piece.height + PIECE_PAD_EM) * em),
                width: (piece.width + 2.0 * PIECE_PAD_EM) * em,
                height: (piece.height + piece.depth + 2.0 * PIECE_PAD_EM) * em,
            };
            if at.intersection(&clip).is_none() {
                continue;
            }
            renderer.draw_svg(
                Svg {
                    handle: piece.handle.clone(),
                    color: Some(self.color),
                    rotation: Radians(0.0),
                    opacity: 1.0,
                },
                at,
                clip,
            );
        }
    }
}

impl<'a, Message: 'a> From<MathFlow> for Element<'a, Message> {
    fn from(flow: MathFlow) -> Self {
        Element::new(flow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::widget::svg;

    fn piece(width: f32, height: f32, depth: f32) -> Drawn {
        Drawn {
            handle: svg::Handle::from_memory(&b"<svg xmlns='http://www.w3.org/2000/svg'/>"[..]),
            width,
            height,
            depth,
            rank: 0,
        }
    }

    /// A piece `width` wide after a break of `rank`.
    fn ranked(width: f32, rank: u8) -> Drawn {
        Drawn {
            rank,
            ..piece(width, 0.7, 0.2)
        }
    }

    /// The pieces each line of `flow` begins with, in a row `width` wide.
    fn line_starts(flow: &MathFlow, width: f32) -> Vec<usize> {
        let (placed, _) = flow.place(width);
        let mut starts = Vec::new();
        let mut last = f32::MIN;
        for (i, p) in placed.iter().enumerate() {
            if p.baseline > last {
                starts.push(i);
                last = p.baseline;
            }
        }
        starts
    }

    #[test]
    fn a_line_breaks_where_the_formula_parts_furthest_out() {
        // `a = b ∧ c = d`: the `∧` lies further out than either `=`.
        let flow = MathFlow::new(
            None,
            vec![
                ranked(4.0, 0),
                ranked(3.0, 1),
                ranked(4.0, 0),
                ranked(3.0, 1),
            ],
            10.0,
            Color::BLACK,
        );
        // Three pieces would fit the first line: it ends at the `∧` all
        // the same, each equation whole on its own.
        assert_eq!(line_starts(&flow, 120.0), vec![0, 2]);
        // Room for all: one line.
        assert_eq!(line_starts(&flow, 140.0), vec![0]);
        // Too narrow for an equation: each parts at its `=`.
        assert_eq!(line_starts(&flow, 50.0), vec![0, 1, 2, 3]);
    }

    #[test]
    fn parts_of_one_rank_fill_their_lines() {
        // `∀ x, ∃ y, ∀ z, p`: as many to a line as it holds.
        let flow = MathFlow::new(
            None,
            vec![
                ranked(4.0, 0),
                ranked(4.0, 0),
                ranked(4.0, 0),
                ranked(4.0, 0),
            ],
            10.0,
            Color::BLACK,
        );
        assert_eq!(line_starts(&flow, 90.0), vec![0, 2]);
        assert_eq!(line_starts(&flow, 130.0), vec![0, 3]);
    }

    #[test]
    fn the_first_part_stays_beside_what_leads_the_row() {
        // Wider than the room after the lead: drawn smaller there, not
        // dropped to a line under a lead left alone.
        let flow = MathFlow::new(
            Some(piece(2.0, 0.7, 0.0)),
            vec![ranked(12.0, 0), ranked(3.0, 0)],
            10.0,
            Color::BLACK,
        );
        let (placed, _) = flow.place(100.0);
        assert_eq!(placed[1].baseline, placed[0].baseline);
        assert!(placed[1].scale < 1.0);
        assert!(placed[2].baseline > placed[1].baseline);
    }

    #[test]
    fn pieces_share_a_baseline_and_break_at_the_rows_end() {
        let flow = MathFlow::new(
            Some(piece(1.0, 0.7, 0.0)),
            vec![
                piece(4.0, 0.7, 0.2),
                piece(4.0, 1.4, 0.6),
                piece(4.0, 0.7, 0.2),
            ],
            10.0,
            Color::BLACK,
        );
        // Room for the lead and two pieces: the third goes under.
        let (placed, height) = flow.place(100.0);
        assert_eq!(placed.len(), 4);
        let first = placed[0].baseline;
        assert!(placed[..3].iter().all(|p| p.baseline == first));
        assert_eq!(first, 14.0, "the tall piece sets the line's height");
        assert!(placed[3].baseline > first + 6.0);
        // The line after is set in under the lead, no further than the hang.
        assert_eq!(placed[3].x, (1.0 + LEAD_GAP) * 10.0);
        assert!(height > placed[3].baseline);
        // Wide enough, it is one line.
        let (placed, _) = flow.place(400.0);
        assert!(placed.iter().all(|p| p.baseline == placed[0].baseline));
    }

    #[test]
    fn a_piece_wider_than_the_row_is_drawn_smaller() {
        let flow = MathFlow::new(None, vec![piece(20.0, 0.7, 0.2)], 10.0, Color::BLACK);
        let (placed, _) = flow.place(150.0);
        assert_eq!(placed[0].scale, 0.75);
        let (placed, _) = flow.place(50.0);
        assert_eq!(placed[0].scale, MIN_SCALE, "no smaller than can be read");
    }

    #[test]
    fn rows_with_and_without_a_mark_line_up() {
        let with = MathFlow::new(Some(piece(1.0, 0.7, 0.0)), Vec::new(), 10.0, Color::BLACK)
            .marked(Some(piece(0.8, 0.6, 0.1)), 1.2);
        let without = MathFlow::new(Some(piece(1.0, 0.7, 0.0)), Vec::new(), 10.0, Color::BLACK)
            .marked(None, 1.2);
        let lead_x = |flow: &MathFlow| flow.place(200.0).0.last().map(|p| p.x);
        assert_eq!(lead_x(&with), Some(12.0));
        assert_eq!(lead_x(&with), lead_x(&without));
    }
}
