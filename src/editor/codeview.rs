//! `CodeView` — a custom iced widget that renders the read-only code buffer.
//!
//! Why a custom widget rather than a column of `rich_text` rows: only a real
//! widget gets the `Layout` and cursor together, which is what character-level
//! hit testing (click → (line, column)) requires. It also virtualizes properly
//! (drawing only the visible lines inside its own `draw`) and gives precise
//! control over the gutter, per-line backgrounds and bookmark markers.
//!
//! The widget sizes itself to the full content (`lines * line_height` tall) and
//! lives inside a `scrollable`, so scrolling, scrollbars and `scroll_to` are
//! handled by iced. `draw` only paints the lines intersecting the viewport.
//!
//! Rendered line paragraphs are cached in the widget's tree `State`. This is
//! required, not an optimization: the renderer keeps only a weak reference to a
//! paragraph, so it must outlive the whole frame — a paragraph built as a local
//! in `draw` would be dropped before wgpu's render phase and never appear.
//!
//! Three index spaces meet in this widget, and mixing them was the source of
//! every "click lands on the wrong character" bug on non-ASCII lines:
//!   * **display columns** — chars of the tab-expanded line (`Hit`, `Hl`, the
//!     selection, the caret): what the rest of the app speaks;
//!   * **bytes** — what the shaper's hit test returns (cosmic-text's
//!     `Cursor::index`, surfaced as `Hit::CharOffset` despite the name);
//!   * **graphemes** — the units a caret moves by and a click lands on.
//!
//! [`ColMap`] converts between them once per shaped line (cached with the
//! paragraph), and [`Edges`] says where each grapheme is drawn, measured from
//! the shaper's glyphs — not counted along them, which a grapheme drawn as
//! several glyphs, or right-to-left text, defeats. Nothing else in the widget
//! indexes a paragraph directly.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};

use iced::advanced::text::paragraph::Plain;
use iced::advanced::text::{self, Paragraph as _, Span, Text};
use iced::advanced::widget::{Widget, tree};
use iced::advanced::{Clipboard, Layout, Shell, layout, mouse, renderer};
use iced::{Color, Element, Event, Font, Length, Point, Rectangle, Size, Vector};
use unicode_segmentation::UnicodeSegmentation;

use crate::analyze::{MAX_WORD_CHARS, ident_range, line_window, word_range_at};
use crate::highlight::{HlLine, style_color, style_font};
use crate::theme;
use crate::ui::ts;
use crate::viewer::{InlayHints, display_cols};

/// Room between the line numbers and the code at 13 px, as the design has
/// it (48 px of number, then 20); it scales with the code's size.
const CODE_GAP: f32 = 20.0;

/// So far from where a thing begins, a peek of it is no longer by the
/// pointer: half the width of the widest one.
pub(crate) const FAR: f32 = 280.0;

/// Width of the gutter: the line number right-aligned in the first
/// [`NUMBER_COLS`], then room before the code that holds the fold arrow.
fn gutter_width(char_width: f32, font_size: f32) -> f32 {
    number_width(char_width, font_size) + CODE_GAP * font_size / 13.0
}

/// How much of a view `width` wide its code has: what is right of the gutter,
/// and left of the minimap where it has one.
pub(crate) fn code_room(width: f32, char_width: f32, font_size: f32, minimap: bool) -> f32 {
    let map = match minimap {
        true => MINIMAP_GAP + MINIMAP_WIDTH + MINIMAP_LANE,
        false => 0.0,
    };
    width - gutter_width(char_width, font_size) - map
}

/// Width of the column the line number is right-aligned in: the design's
/// 48 at 13 px code, and never too narrow for [`NUMBER_COLS`] digits of the
/// code's own.
fn number_width(char_width: f32, font_size: f32) -> f32 {
    (NUMBER_W * font_size / 13.0).max(NUMBER_COLS as f32 * char_width)
}

/// The design's line-number column, at 13 px code.
const NUMBER_W: f32 = 48.0;

/// Columns the line number is right-aligned in.
const NUMBER_COLS: usize = 6;
/// Column (within the gutter) where the fold arrow is drawn; the columns
/// after the number double as its click target.
const FOLD_ARROW_COL: usize = 7;
/// The line numbers' size, as a share of the code's: 11.5 px to 13.
const NUMBER_SCALE: f32 = 11.5 / 13.0;
/// How much of its colour code the build leaves out keeps.
const INACTIVE_ALPHA: f32 = 0.38;
const OVERSCAN: usize = 8;
/// Minimap band width, and the smallest file (in rows) worth showing one for.
const MINIMAP_WIDTH: f32 = 56.0;
/// Room kept right of the minimap for the code's vertical scrollbar (6
/// wide) and a gap: it floats at the viewport's edge, and was drawn over
/// the band.
const MINIMAP_LANE: f32 = 8.0;
/// The gap between the code and the minimap band.
const MINIMAP_GAP: f32 = 6.0;
pub(crate) const MINIMAP_MIN_ROWS: usize = 40;
/// Display columns a full-width minimap bar represents.
const MINIMAP_FULL_COLS: f32 = 100.0;
/// Finite layout width for a single unwrapped line. Large enough for any line,
/// but not infinite — the text shaper does not lay out with an infinite width.
const LINE_LAYOUT_WIDTH: f32 = 1.0e6;
/// Longest prefix of a line (in display columns) that is shaped, drawn and
/// hit-tested. Shaping is linear in the line's length and runs on the UI
/// thread — for every newly revealed row, and for hit tests on rows outside
/// the paragraph cache — so one minified bundle line of a few megabytes used to
/// stall scrolling and every mouse move over it. Nobody reads past 4096
/// columns; the rest of such a line is elided (a dim `…` marks the cut) and
/// stays reachable through search, copy and the language server.
pub(crate) const MAX_SHAPED_COLS: usize = 4096;
/// Width of the elision marker's box past a cut line's shaped prefix, in
/// monospace advances: a half-advance gap, then the two-advance `…`.
const ELISION_MARKER_COLS: f32 = 2.5;
/// Columns the collapsed-fold cue takes past a header's end: one gap, then
/// the two-column `⋯` box.
const COLLAPSED_CUE_COLS: usize = 3;

/// A click resolved to a 0-based line and 0-based display column.
type Hit = (usize, usize);

/// An in-file find match: (line, start col, end col) in display columns —
/// the shape [`crate::find::Match`] has.
type FindMatch = (usize, usize, usize);

/// How a pointer x-position becomes a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rounding {
    /// The grapheme UNDER the pointer: its left and right edges bracket the
    /// pointer. What a click (the block caret sits on a character), a hover,
    /// the context menu and the go-to-definition underline need — rounding to
    /// the nearest boundary instead made the right half of a word's last
    /// character resolve to the column after the word, so hovering or
    /// Cmd-clicking there found no identifier at all.
    Under,
    /// The nearest grapheme BOUNDARY. What extending a selection by dragging
    /// needs: selection ends are gaps between characters, and a drag must be
    /// able to take in a line's last character without leaving the text.
    Nearest,
}

/// LEFT-TO-RIGHT MARK: a strong left-to-right letter that draws as nothing,
/// put ahead of a line that holds right-to-left text so the line reads left
/// to right ([`CodeView::shape`]).
const LTR_MARK: char = '\u{200E}';
const LTR_MARK_STR: &str = "\u{200E}";

/// Whether `c` is a letter of a right-to-left script (Hebrew, Arabic, Syriac,
/// Thaana, N'Ko and the scripts after them, their presentation forms, and
/// the historic ones of the supplementary planes): what makes the shaper
/// read a paragraph right to left when it comes first.
fn is_right_to_left(c: char) -> bool {
    matches!(
        c,
        '\u{0590}'..='\u{08FF}'
            | '\u{FB1D}'..='\u{FDFF}'
            | '\u{FE70}'..='\u{FEFF}'
            | '\u{10800}'..='\u{10FFF}'
            | '\u{1E800}'..='\u{1EFFF}'
    )
}

/// Column geometry of one shaped line. The paragraph's text is the display
/// text with inlay chips spliced in (capped at [`MAX_SHAPED_COLS`]); this maps
/// its chars to the byte offsets the shaper reports and to the grapheme
/// indexes `grapheme_position` expects.
///
/// Graphemes are the LEGACY clusters, as `grapheme_position` counts them;
/// cosmic-text's hit test reports extended-cluster boundaries, which are
/// always legacy boundaries too, so its offsets land on entries of this map.
#[derive(Debug, Default)]
struct ColMap {
    /// Chars in the shaped text.
    chars: usize,
    /// `None` for pure-ASCII text, where bytes, chars and graphemes coincide —
    /// the overwhelmingly common line pays for no table at all.
    table: Option<ColTable>,
}

#[derive(Debug)]
struct ColTable {
    /// Byte offset of each char, plus the text's byte length (`chars + 1`).
    char_byte: Vec<u32>,
    /// Index of the grapheme each char belongs to, plus the grapheme count
    /// (`chars + 1` entries).
    char_grapheme: Vec<u32>,
    /// First char of each grapheme, plus `chars` (`graphemes + 1` entries).
    grapheme_char: Vec<u32>,
}

/// One glyph of a shaped line, as the shaper laid it out: the byte range of
/// the text it draws, its advance box `[x, x + w)` from the text origin, and
/// whether it runs right to left.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Glyph {
    start: usize,
    end: usize,
    x: f32,
    w: f32,
    rtl: bool,
}

/// A paragraph whose glyphs can be read: the one the app's renderer shapes
/// with. Where each grapheme is drawn is measured from them
/// ([`Edges::of`]) rather than counted: `grapheme_position` counts graphemes
/// along the glyphs, so a grapheme drawn as several glyphs — a ZWJ emoji
/// sequence no font joins — counted as several, and every column after it
/// was drawn and hit-tested off its glyph; and it counts in visual order, so a
/// column inside right-to-left text named the mirrored glyph.
pub(crate) trait Glyphs {
    /// The first line's glyphs, in visual order; `None` when they cannot be
    /// read, which leaves the view to `grapheme_position`.
    fn glyphs(&self) -> Option<Vec<Glyph>>;
}

impl Glyphs for iced::advanced::graphics::text::Paragraph {
    fn glyphs(&self) -> Option<Vec<Glyph>> {
        let run = self.buffer().layout_runs().next()?;
        Some(
            run.glyphs
                .iter()
                .map(|g| Glyph {
                    start: g.start,
                    end: g.end,
                    x: g.x,
                    w: g.w,
                    rtl: g.level.is_rtl(),
                })
                .collect(),
        )
    }
}

/// Where each grapheme of a shaped line is drawn: its `[left, right)` from the
/// text origin, and whether it runs right to left — measured from the glyphs.
#[derive(Debug, Default)]
struct Edges {
    spans: Vec<(f32, f32)>,
    rtl: Vec<bool>,
}

impl Edges {
    /// The graphemes' edges, from `glyphs`: a grapheme drawn as several glyphs
    /// spans them all; a glyph drawing several graphemes (a ligature) is
    /// shared out between them evenly, in its direction; a grapheme no glyph
    /// draws sits, empty, where the one before it ends. `None` when a face
    /// put a glyph off the axis.
    fn of(glyphs: &[Glyph], map: &ColMap) -> Option<Edges> {
        let n = map.graphemes();
        let mut spans = vec![(f32::INFINITY, f32::NEG_INFINITY); n];
        let mut rtl = vec![false; n];
        for glyph in glyphs {
            if !glyph.x.is_finite() || !glyph.w.is_finite() {
                return None;
            }
            let first = map.grapheme_of_byte(glyph.start);
            let last = map.grapheme_of_byte(glyph.end.max(glyph.start + 1) - 1);
            let count = (last.min(n.saturating_sub(1)) + 1)
                .saturating_sub(first)
                .max(1);
            for k in 0..count {
                let g = first + k;
                if g >= n {
                    break;
                }
                let part = if glyph.rtl { count - 1 - k } else { k };
                let left = glyph.x + glyph.w * part as f32 / count as f32;
                let right = glyph.x + glyph.w * (part + 1) as f32 / count as f32;
                let span = &mut spans[g];
                *span = (span.0.min(left), span.1.max(right));
                rtl[g] = glyph.rtl;
            }
        }
        let mut end = 0.0f32;
        for span in &mut spans {
            if !span.0.is_finite() {
                *span = (end, end);
            }
            end = end.max(span.1);
        }
        Some(Edges { spans, rtl })
    }
}

/// The inline blame's text size: a point under the code's, never below the
/// smallest text the UI draws anywhere ([`crate::theme::MIN_TEXT_SIZE`]).
pub(crate) fn annotation_size(code_size: f32) -> f32 {
    (code_size - 1.0).max(crate::theme::MIN_TEXT_SIZE)
}

/// How the inline blame (`author, when · summary`) is shaped: `Advanced`,
/// with font fallback. It is free text from git — a CJK or accented author
/// name, an emoji in a summary — and `Basic` shaping draws whatever the
/// monospace face lacks as missing-glyph boxes. One line per frame (the
/// caret's), so the slower path costs nothing measurable.
pub(crate) const ANNOTATION_SHAPING: text::Shaping = text::Shaping::Advanced;

impl ColMap {
    fn new(text: &str) -> Self {
        if text.is_ascii() {
            return ColMap {
                chars: text.len(),
                table: None,
            };
        }
        let mut char_byte: Vec<u32> = Vec::with_capacity(text.len() + 1);
        let mut char_grapheme: Vec<u32> = Vec::with_capacity(text.len() + 1);
        let mut grapheme_char: Vec<u32> = Vec::new();
        for (g, grapheme) in text.graphemes(false).enumerate() {
            // Offsets are bounded by the shaping cap, far below u32::MAX.
            grapheme_char.push(char_byte.len() as u32);
            let base = grapheme.as_ptr() as usize - text.as_ptr() as usize;
            for (b, _) in grapheme.char_indices() {
                char_byte.push((base + b) as u32);
                char_grapheme.push(g as u32);
            }
        }
        let chars = char_byte.len();
        char_byte.push(text.len() as u32);
        char_grapheme.push(grapheme_char.len() as u32);
        grapheme_char.push(chars as u32);
        ColMap {
            chars,
            table: Some(ColTable {
                char_byte,
                char_grapheme,
                grapheme_char,
            }),
        }
    }

    /// The grapheme holding byte `byte` (past the end → the grapheme count).
    fn grapheme_of_byte(&self, byte: usize) -> usize {
        self.grapheme_of_char(self.char_of_byte(byte))
    }

    /// Number of graphemes in the text.
    fn graphemes(&self) -> usize {
        match &self.table {
            None => self.chars,
            Some(t) => t.grapheme_char.len() - 1,
        }
    }

    /// Char index of byte offset `byte` (rounded down to a char boundary;
    /// past the end → the char count).
    fn char_of_byte(&self, byte: usize) -> usize {
        match &self.table {
            None => byte.min(self.chars),
            Some(t) => t
                .char_byte
                .partition_point(|&b| b as usize <= byte)
                .saturating_sub(1)
                .min(self.chars),
        }
    }

    /// Grapheme containing char `c` (`c >= chars` → the grapheme count).
    fn grapheme_of_char(&self, c: usize) -> usize {
        match &self.table {
            None => c.min(self.chars),
            Some(t) => t.char_grapheme[c.min(self.chars)] as usize,
        }
    }

    /// First char of grapheme `g` (`g >= graphemes` → the char count).
    fn grapheme_start(&self, g: usize) -> usize {
        match &self.table {
            None => g.min(self.chars),
            Some(t) => t.grapheme_char[g.min(t.grapheme_char.len() - 1)] as usize,
        }
    }

    /// Whether char `c` starts a grapheme (or is the end of the text).
    fn is_boundary(&self, c: usize) -> bool {
        c >= self.chars || self.grapheme_start(self.grapheme_of_char(c)) == c
    }
}

/// A shaped line and its column map — what the paragraph cache holds.
struct Shaped<P> {
    paragraph: P,
    map: ColMap,
    /// The paragraph's text starts with [`LTR_MARK`], ahead of the line's
    /// own (see [`CodeView::shape`]): one grapheme, and its bytes, before
    /// what `map` describes.
    marked: bool,
    /// The line runs past [`MAX_SHAPED_COLS`]; only its prefix was shaped.
    elided: bool,
    /// Where each grapheme is drawn, measured from the glyphs once, when
    /// shaped ([`Edges::of`]); `None` for a paragraph whose glyphs cannot be
    /// read, which `grapheme_position` then answers for.
    edges: Option<Edges>,
}

impl<P: text::Paragraph> Shaped<P> {
    /// x of the grapheme boundary at-or-around spliced char `c`, relative to the
    /// text origin. A column inside a multi-char grapheme (a combining mark, a
    /// ZWJ sequence) cannot be addressed on its own: `round_up` picks the
    /// cluster's right edge (for the exclusive end of a span), else its left.
    /// Columns past the text continue at one monospace advance each, so a
    /// caret or selection end beyond the last glyph stays visible.
    ///
    /// On a line cut at [`MAX_SHAPED_COLS`], every column past the cut maps
    /// onto the elision marker — its left edge, or its right edge for
    /// `round_up` — so a caret, a selection end or a match beyond the cut is
    /// drawn ON the `…`, never past it where no text is shown.
    fn boundary_x(&self, c: usize, round_up: bool, char_width: f32) -> f32 {
        // A face with broken metrics can put glyphs at NaN or infinity (see
        // `ensure_usable_fonts`); fall back to monospace columns rather than
        // paint or hit-test there.
        if c >= self.map.chars {
            let end = Some(self.paragraph.min_bounds().width)
                .filter(|w| w.is_finite())
                .unwrap_or(self.map.chars as f32 * char_width);
            if self.elided {
                // A span reaching past the cut ends at the marker's far edge.
                let past_cut = c > self.map.chars && round_up;
                let marker = if past_cut { ELISION_MARKER_COLS } else { 0.0 };
                return end + marker * char_width;
            }
            return end + (c - self.map.chars) as f32 * char_width;
        }
        let mut g = self.map.grapheme_of_char(c);
        if round_up && !self.map.is_boundary(c) {
            g += 1;
        }
        if let Some(edges) = &self.edges {
            return match edges.spans.get(g) {
                Some(&(left, _)) => left,
                None => edges.spans.last().map_or(0.0, |&(_, right)| right),
            };
        }
        self.paragraph
            .grapheme_position(0, g + usize::from(self.marked))
            .map(|p| p.x)
            .filter(|x| x.is_finite())
            .unwrap_or(g as f32 * char_width)
    }

    /// The x-interval `[left, right)` grapheme `g` is drawn in, when the
    /// glyphs were measured.
    fn drawn_at(&self, g: usize) -> Option<(f32, f32)> {
        self.edges.as_ref()?.spans.get(g).copied()
    }

    /// x of the boundary before spliced char `c`: where a caret there is
    /// drawn — the left edge of the grapheme after it, or its right edge when
    /// that grapheme is drawn right to left.
    fn edge_x(&self, c: usize, char_width: f32) -> f32 {
        if c < self.map.chars
            && let Some(edges) = &self.edges
        {
            let g = self.map.grapheme_of_char(c);
            if let Some(&(left, right)) = edges.spans.get(g) {
                return if edges.rtl[g] { right } else { left };
            }
        }
        self.boundary_x(c, false, char_width)
    }

    /// The horizontal extent `(x0, x1)` of spliced chars `[c0, c1)`, relative
    /// to the text origin: what a highlight, a selection or the block caret
    /// covers: that of the glyphs they are drawn as. With right-to-left text
    /// the chars of one logical range need not be drawn side by side, nor left
    /// to right. Unmeasured, it runs from the boundary at `c0` to the one at
    /// `c1` ([`Shaped::boundary_x`]).
    fn span_x(&self, c0: usize, c1: usize, char_width: f32) -> (f32, f32) {
        let plain = (
            self.boundary_x(c0, false, char_width),
            self.boundary_x(c1, true, char_width),
        );
        if self.edges.is_none() || c0 >= self.map.chars {
            return plain;
        }
        let g0 = self.map.grapheme_of_char(c0);
        let mut g1 = self.map.grapheme_of_char(c1.min(self.map.chars));
        if c1 < self.map.chars && !self.map.is_boundary(c1) {
            g1 += 1;
        }
        if g1 <= g0 {
            let x = self.edge_x(c0, char_width);
            return (x, x);
        }
        let (mut x0, mut x1) = (f32::INFINITY, f32::NEG_INFINITY);
        for g in g0..g1 {
            if let Some((left, right)) = self.drawn_at(g) {
                x0 = x0.min(left);
                x1 = x1.max(right);
            }
        }
        // Columns past the text continue at monospace advances.
        if c1 > self.map.chars {
            x1 = x1.max(self.boundary_x(c1, true, char_width));
        }
        if x0.is_finite() && x1.is_finite() {
            (x0, x1)
        } else {
            plain
        }
    }

    /// Spliced char column for a pointer `x` (relative to the text origin).
    fn column_at(&self, x: f32, line_height: f32, rounding: Rounding) -> usize {
        if let Some(edges) = &self.edges {
            return self.measured_column_at(edges, x, rounding);
        }
        let Some(hit) = self.paragraph.hit_test(Point::new(x, line_height * 0.5)) else {
            return 0;
        };
        // `Hit::cursor()` is cosmic-text's `Cursor::index`: a BYTE offset into
        // the paragraph text, already snapped to the nearest boundary.
        let lead = if self.marked { LTR_MARK.len_utf8() } else { 0 };
        let c = self.map.char_of_byte(hit.cursor().saturating_sub(lead));
        if rounding == Rounding::Nearest {
            return c;
        }
        // The grapheme under the pointer is the one whose left and right edges
        // bracket it: the boundary the shaper chose is either its left edge
        // (pointer in its left half) or its right edge (right half).
        let g = self.map.grapheme_of_char(c);
        let edge = match self
            .paragraph
            .grapheme_position(0, g + usize::from(self.marked))
        {
            Some(p) if p.x.is_finite() => p.x,
            _ => return c,
        };
        let under = if x < edge && g > 0 { g - 1 } else { g };
        if under >= self.map.graphemes() {
            self.map.chars // past the last glyph: the end of the line
        } else {
            self.map.grapheme_start(under)
        }
    }

    /// [`Shaped::column_at`] on measured glyphs: the grapheme drawn under `x`
    /// — the start of it, or for [`Rounding::Nearest`] whichever of its two
    /// boundaries is nearer, its start being its right edge when it runs
    /// right to left. Left of the text is its first column drawn there, right
    /// of it the end of the line.
    fn measured_column_at(&self, edges: &Edges, x: f32, rounding: Rounding) -> usize {
        let line_end = edges.spans.iter().fold(0.0f32, |end, &(_, r)| end.max(r));
        if edges.spans.is_empty() || x >= line_end {
            return self.map.chars;
        }
        let under = edges
            .spans
            .iter()
            .position(|&(left, right)| left <= x && x < right)
            .or_else(|| {
                // In no glyph's box (left of the text, or in a gap between
                // runs): the grapheme drawn nearest.
                let distance = |&(left, right): &(f32, f32)| {
                    if x < left { left - x } else { x - right }
                };
                (0..edges.spans.len()).min_by(|&a, &b| {
                    distance(&edges.spans[a]).total_cmp(&distance(&edges.spans[b]))
                })
            })
            .unwrap_or(0);
        let start = self.map.grapheme_start(under);
        if rounding == Rounding::Under {
            return start;
        }
        let (left, right) = edges.spans[under];
        let in_first_half = (x - left) < (right - x);
        let before = in_first_half != edges.rtl[under];
        if before {
            start
        } else {
            self.map.grapheme_start(under + 1)
        }
    }
}

/// What a document's annotations add to its lines — inlay chips spliced in,
/// `cfg`-inactive lines dimmed, collapsed-fold cues drawn past headers —
/// summarized for the paragraph caches and the scroll extent. Derived where
/// those inputs change ([`crate::viewer::Viewer::annotations`]) and handed to
/// the view with [`CodeView::annotations`]: computed per view build instead,
/// it hashed every chip label and walked every annotated line on each
/// rebuild, and a mouse move is one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Annotations {
    /// Order-independent content signature of the inlay chips and inactive
    /// lines: part of the paragraph caches' key, since both can land after
    /// the first render with the lines buffer unchanged.
    pub signature: u64,
    /// Widest inlay-hinted line as drawn — its text (counted no further than
    /// the shaping cap) plus its chips — in display columns.
    pub hinted_cols: usize,
    /// Widest collapsed fold header as drawn, its "⋯" cue included.
    pub collapsed_cols: usize,
}

/// The [`Annotations`] of `lines` with these inlay hints, inactive lines and
/// collapsed fold headers. O(annotations); cheap enough per change, too much
/// per frame.
pub fn annotations_of(
    lines: &[HlLine],
    inlay: Option<&InlayHints>,
    inactive: Option<&HashSet<usize>>,
    collapsed: Option<&HashSet<usize>>,
) -> Annotations {
    let widest = |headers: &mut dyn Iterator<Item = usize>, extra: usize| {
        headers
            .map(|line| visual_line_cols(lines, inlay, line) + extra)
            .max()
            .unwrap_or(0)
    };
    Annotations {
        signature: annotation_signature(inlay, inactive),
        hinted_cols: widest(&mut inlay.into_iter().flat_map(HashMap::keys).copied(), 0),
        collapsed_cols: widest(
            &mut collapsed.into_iter().flatten().copied(),
            COLLAPSED_CUE_COLS,
        ),
    }
}

/// Display columns of 0-based `line` *as drawn*: its text plus the inlay chips
/// spliced into it. Everything that draws past a line's end is positioned from
/// the spliced paragraph's width (`paragraph.min_bounds()`), so every extent
/// term has to start from this, not from the text alone — otherwise the tail
/// of an annotation on a hinted line is drawn outside the content width and
/// can never be scrolled into view. A line past the shaping cap draws only its
/// first [`MAX_SHAPED_COLS`] columns plus the elision marker, so the text is
/// counted no further.
fn visual_line_cols(lines: &[HlLine], inlay: Option<&InlayHints>, line: usize) -> usize {
    let chips: usize = inlay
        .and_then(|h| h.get(&line))
        .map_or(0, |h| h.iter().map(|(_, l)| l.chars().count()).sum());
    lines
        .get(line)
        .map_or(0, |l| display_cols(l, MAX_SHAPED_COLS + 2))
        + chips
}

/// An order-independent signature of the inlay hints and inactive lines, so
/// the paragraph cache invalidates when either changes.
fn annotation_signature(inlay: Option<&InlayHints>, inactive: Option<&HashSet<usize>>) -> u64 {
    // splitmix64's finalizer. Each element must pass through a NONLINEAR
    // mix before the order-independent sum: summing anything linear in
    // the line number collides on trivially rearranged sets ({0,3} vs
    // {1,2} — same sum, different lines highlighted).
    fn mix(mut h: u64) -> u64 {
        h = (h ^ (h >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        h = (h ^ (h >> 27)).wrapping_mul(0x94d049bb133111eb);
        h ^ (h >> 31)
    }
    // Each annotation kind mixes under its own domain tag: without one,
    // a chipless inlay entry on line N and an inactive line near N feed
    // the shared sum the same value, so one appearing while the other
    // disappears could leave the signature unchanged — and the stale
    // paragraph cached.
    const INLAY_DOMAIN: u64 = 0x1;
    const INACTIVE_DOMAIN: u64 = 0x2;
    let inlay = inlay
        .into_iter()
        .flatten()
        .map(|(line, chips)| {
            let mut h = (*line as u64).wrapping_mul(1000003) ^ INLAY_DOMAIN;
            for (col, text) in chips {
                h = h.wrapping_mul(31).wrapping_add(*col as u64);
                // Hash the label's CONTENT, not just its length: a
                // re-resolved hint often keeps its width while changing
                // (`: i32` → `: u32`), and the paragraph bakes the text.
                for b in text.as_bytes() {
                    h = h.wrapping_mul(131).wrapping_add(*b as u64);
                }
            }
            h
        })
        .fold(0u64, |acc, h| acc.wrapping_add(mix(h))); // summed: order-free
    let inactive = inactive.into_iter().flatten().fold(0u64, |acc, &l| {
        acc.wrapping_add(mix((l as u64).wrapping_mul(1000003) ^ INACTIVE_DOMAIN))
    });
    inlay.wrapping_add(inactive)
}

/// A highlighted span within one line, for find matches / occurrences /
/// brackets. Columns are 0-based display columns, `[col0, col1)`.
#[derive(Debug, Clone, Copy)]
pub struct Hl {
    pub line: usize,
    pub col0: usize,
    pub col1: usize,
    pub kind: HlKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HlKind {
    /// A search match (in-file find).
    FindMatch,
    /// The current/active search match.
    FindCurrent,
    /// Another occurrence of the identifier under the cursor.
    Occurrence,
    /// A matched bracket pair.
    Bracket,
    /// The word that is read in what stands beside the code: its PDF.
    Beside,
    /// Diagnostic underline (drawn as an underline, not a fill).
    DiagError,
    DiagWarn,
    DiagHint,
}

impl HlKind {
    fn is_underline(self) -> bool {
        matches!(
            self,
            HlKind::DiagError | HlKind::DiagWarn | HlKind::DiagHint
        )
    }
}

/// What the gutter line the pointer rests on is reported as (see
/// [`CodeView::on_gutter`]).
type OnGutter<'a, Message> = Box<dyn Fn(Option<usize>, Point) -> Message + 'a>;

/// A jump label over the code ([`CodeView::jump_labels`]): the letters to
/// type, drawn over the cells from display column `col` of 0-based `line`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpLabel {
    pub line: usize,
    pub col: usize,
    pub code: String,
}

pub struct CodeView<'a, Message> {
    lines: &'a [HlLine],
    max_cols: usize,
    font_size: f32,
    line_height: f32,
    default_color: Color,
    /// Ordered char selection: ((start line, start col), (end line, end col)).
    selection: Option<((usize, usize), (usize, usize))>,
    /// The jump labels up over the code, if any ([`JumpLabel`]).
    jump_labels: Vec<JumpLabel>,
    /// Block cursor position (0-based line, col) — drawn only when `Some`.
    cursor: Option<(usize, usize)>,
    /// The line read: washed with the accent, its number bright, whether or
    /// not the code has the keyboard (the block [`Self::cursor`] shows only
    /// while it does).
    reading_line: Option<usize>,
    /// Extra span highlights (occurrences / brackets / diagnostics), sorted by
    /// line so each drawn row finds its own with a binary search instead of a
    /// scan of the whole list.
    highlights: Vec<Hl>,
    /// In-file find matches `(line, col0, col1)` in document order, and the
    /// index of the current one. Borrowed from the find state, where they are
    /// computed once per query/document change: rebuilding a highlight per
    /// match on every view cost O(matches) per frame for a one-letter query.
    find: Option<(&'a [FindMatch], usize)>,
    /// Enclosing header lines pinned at the top (sticky scroll).
    sticky: Vec<usize>,
    bookmarks: HashSet<usize>,        // 1-based bookmarked lines
    breakpoints: HashSet<usize>,      // 1-based lines with a debug breakpoint
    cond_breakpoints: HashSet<usize>, // subset that are conditional (drawn amber)
    /// The subset the adapter explicitly REFUSED to bind (drawn as an outline,
    /// not a filled dot). Only lines the adapter answered "no" for belong here:
    /// a breakpoint it has not answered about yet is still drawn solid, because
    /// hollowing it would claim knowledge we do not have.
    unverified_breakpoints: HashSet<usize>,
    debug_current: Option<usize>, // 1-based current stopped line (debug)
    /// `debug_current` is a fake debug session's line (lit in the accent).
    debug_simulated: bool,
    /// 0-based display line → inlay chips `(display column, label)` spliced into
    /// the line at render time (inferred types, parameter names). Borrowed:
    /// the viewer owns them, and cloning both maps on every view was a
    /// whole-document copy per frame.
    inlay_hints: Option<&'a InlayHints>,
    /// Colour for inlay-hint text (dim, so it reads as annotation not code).
    inlay_color: Color,
    /// 0-based lines gated off by an inactive `#[cfg]`, drawn dimmed.
    inactive: Option<&'a HashSet<usize>>,
    /// Of those, the lines that say why (their `cfg` predicate), drawn
    /// undimmed, and what tells the reason in words for the chip beside them.
    inactive_heads: Option<InactiveHeads<'a>>,
    /// The [`Annotations`] summary: handed in precomputed
    /// ([`CodeView::annotations`]), else computed at most once per view build
    /// — `draw` needs it for both paragraph caches on every frame.
    annotations: OnceCell<Annotations>,
    /// Row → source-line projection when folds are collapsed; `None` is the
    /// identity mapping (row == line).
    visible: Option<&'a [usize]>,
    /// Lines that head a foldable region (for drawing the gutter arrow).
    fold_headers: Option<&'a HashSet<usize>>,
    /// Collapsed fold headers (arrow points right, body hidden).
    collapsed: Option<&'a HashSet<usize>>,
    on_press: Box<dyn Fn(Hit) -> Message + 'a>,
    on_drag: Box<dyn Fn(Hit) -> Message + 'a>,
    /// A selection dragged past the view's edge: how far the view is to
    /// scroll after it now, in pixels.
    on_drag_scroll: Option<Box<dyn Fn(Vector) -> Message + 'a>>,
    /// Right-click: (line, col) hit + window point to place a context menu.
    on_context: Box<dyn Fn(Hit, Point) -> Message + 'a>,
    /// Hover over a new token: (line, col) hit + the token's top left corner,
    /// which the peek hangs from ([`CodeView::word_corner`]).
    on_hover: Option<Box<dyn Fn(Hit, Point) -> Message + 'a>>,
    /// The cursor left the code area — clear any open peek.
    on_hover_end: Option<Box<dyn Fn() -> Message + 'a>>,
    /// The gutter line the pointer rests on (0-based), or `None` as it
    /// leaves the gutter, with its row's top left corner: what a breakpoint
    /// or a bookmark there says is shown under it.
    on_gutter: Option<OnGutter<'a, Message>>,
    /// Gutter fold-arrow click on a header line.
    on_fold: Option<Box<dyn Fn(usize) -> Message + 'a>>,
    /// Click in the line-number gutter margin: toggle a breakpoint on that
    /// 1-based line (the conventional editor gesture).
    on_breakpoint: Option<Box<dyn Fn(usize) -> Message + 'a>>,
    /// 1-based lines something runs from — a test, a test group, a
    /// program's start — marked ▶ where a breakpoint's dot goes.
    run_marks: HashSet<usize>,
    /// A click on a line's ▶ (one with no breakpoint, which is drawn and
    /// clicked instead): its 1-based line and the window point, where Run
    /// and Debug are offered.
    on_run_mark: Option<Box<dyn Fn(usize, Point) -> Message + 'a>>,
    /// Draw vertical indentation guides.
    indent_guides: bool,
    /// Minimap click/drag: the fraction `[0,1]` of the content to scroll to.
    on_minimap: Option<Box<dyn Fn(f32) -> Message + 'a>>,
    /// Per-line git change status for the gutter bar.
    git_status: Option<&'a [Option<crate::git::ChangeKind>]>,
    /// Lines below which git shows deleted content (gutter marker).
    git_deleted: Option<&'a HashSet<usize>>,
    /// Inline blame for the caret line: (line, formatted annotation).
    blame: Option<(usize, String)>,
    /// The content's identity from its owner ([`CodeView::generation`]); 0
    /// when none was handed in.
    generation: u64,
    /// The lines' identity alone ([`CodeView::lines_generation`]).
    lines_generation: u64,
}

impl<'a, Message> CodeView<'a, Message> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        lines: &'a [HlLine],
        max_cols: usize,
        font_size: f32,
        line_height: f32,
        default_color: Color,
        on_press: impl Fn(Hit) -> Message + 'a,
        on_drag: impl Fn(Hit) -> Message + 'a,
        on_context: impl Fn(Hit, Point) -> Message + 'a,
    ) -> Self {
        Self {
            lines,
            max_cols,
            font_size,
            line_height,
            default_color,
            selection: None,
            cursor: None,
            reading_line: None,
            highlights: Vec::new(),
            find: None,
            sticky: Vec::new(),
            bookmarks: HashSet::new(),
            breakpoints: HashSet::new(),
            cond_breakpoints: HashSet::new(),
            unverified_breakpoints: HashSet::new(),
            debug_current: None,
            debug_simulated: false,
            jump_labels: Vec::new(),
            inlay_hints: None,
            inlay_color: default_color,
            inactive: None,
            inactive_heads: None,
            annotations: OnceCell::new(),
            visible: None,
            fold_headers: None,
            collapsed: None,
            on_press: Box::new(on_press),
            on_drag: Box::new(on_drag),
            on_drag_scroll: None,
            on_context: Box::new(on_context),
            on_hover: None,
            on_hover_end: None,
            on_gutter: None,
            on_fold: None,
            on_breakpoint: None,
            run_marks: HashSet::new(),
            on_run_mark: None,
            indent_guides: false,
            on_minimap: None,
            git_status: None,
            git_deleted: None,
            blame: None,
            generation: 0,
            lines_generation: 0,
        }
    }

    /// The identity of the lines and fold projection being drawn, which moves
    /// on whenever either changes (`Viewer::generation`). The paragraph caches
    /// are keyed by it as well as by the buffers' addresses: an address alone
    /// is reused by the allocator, and a new buffer of as many lines at the
    /// old one's address was drawn from the old one's shaped text.
    pub fn generation(mut self, generation: u64) -> Self {
        self.generation = generation;
        self
    }

    /// The identity of the lines alone, which a fold leaves be
    /// (`Viewer::lines_generation`): what the measured extent is keyed by.
    pub fn lines_generation(mut self, generation: u64) -> Self {
        self.lines_generation = generation;
        self
    }

    /// Git gutter inputs: per-line change status and deleted-below markers.
    pub fn git_gutter(mut self, git: Option<&'a crate::git::GitInfo>) -> Self {
        if let Some(g) = git {
            self.git_status = Some(&g.status);
            self.git_deleted = Some(&g.deleted_at);
        }
        self
    }

    /// Inline blame annotation for the caret line.
    pub fn blame(mut self, blame: Option<(usize, String)>) -> Self {
        self.blame = blame;
        self
    }

    pub fn on_hover_end(mut self, f: impl Fn() -> Message + 'a) -> Self {
        self.on_hover_end = Some(Box::new(f));
        self
    }

    pub fn on_hover(mut self, f: impl Fn(Hit, Point) -> Message + 'a) -> Self {
        self.on_hover = Some(Box::new(f));
        self
    }

    /// See [`CodeView::on_gutter`]'s field.
    pub fn on_gutter(mut self, f: impl Fn(Option<usize>, Point) -> Message + 'a) -> Self {
        self.on_gutter = Some(Box::new(f));
        self
    }

    pub fn indent_guides(mut self, on: bool) -> Self {
        self.indent_guides = on;
        self
    }

    /// The view scrolls after a selection dragged past its edge, by what `f`
    /// is told each frame the pointer stays there.
    pub fn on_drag_scroll(mut self, f: impl Fn(Vector) -> Message + 'a) -> Self {
        self.on_drag_scroll = Some(Box::new(f));
        self
    }

    pub fn on_minimap(mut self, f: impl Fn(f32) -> Message + 'a) -> Self {
        self.on_minimap = Some(Box::new(f));
        self
    }

    pub fn on_fold(mut self, f: impl Fn(usize) -> Message + 'a) -> Self {
        self.on_fold = Some(Box::new(f));
        self
    }

    /// What a click in the margin sets a breakpoint by: `None` where no
    /// debugger runs what is written here, and the click is the text's.
    pub fn on_breakpoint(mut self, f: Option<impl Fn(usize) -> Message + 'a>) -> Self {
        self.on_breakpoint = f.map(|f| Box::new(f) as Box<dyn Fn(usize) -> Message + 'a>);
        self
    }

    /// The lines with something to run from (1-based), each marked ▶, and
    /// what a click on one does ([`CodeView::on_run_mark`]'s field).
    pub fn run_marks(
        mut self,
        lines: HashSet<usize>,
        f: impl Fn(usize, Point) -> Message + 'a,
    ) -> Self {
        self.run_marks = lines;
        self.on_run_mark = Some(Box::new(f));
        self
    }

    /// Whether 1-based `line` shows its ▶: it has one, and no breakpoint
    /// is drawn (and clicked) there instead.
    fn shows_run_mark(&self, line: usize) -> bool {
        self.on_run_mark.is_some()
            && self.run_marks.contains(&line)
            && !self.breakpoints.contains(&line)
    }

    /// Whether a click left of the fold arrow does something of the line's:
    /// sets a breakpoint, or runs from it.
    fn margin_takes_clicks(&self) -> bool {
        self.on_breakpoint.is_some() || self.on_run_mark.is_some()
    }

    /// Folding inputs: the row→line projection (`None` when nothing is folded),
    /// the set of foldable header lines, and which of them are collapsed.
    pub fn folds(
        mut self,
        visible: Option<&'a [usize]>,
        headers: &'a HashSet<usize>,
        collapsed: &'a HashSet<usize>,
    ) -> Self {
        self.visible = visible;
        self.fold_headers = Some(headers);
        self.collapsed = Some(collapsed);
        self
    }

    pub fn selection(mut self, sel: Option<((usize, usize), (usize, usize))>) -> Self {
        self.selection = sel;
        self
    }

    /// Labels to draw over the code, each over the start of a word: typed,
    /// the caret goes there (`App::start_code_jump`).
    pub fn jump_labels(mut self, labels: Vec<JumpLabel>) -> Self {
        self.jump_labels = labels;
        self
    }

    pub fn cursor(mut self, cursor: Option<(usize, usize)>) -> Self {
        self.cursor = cursor;
        self
    }

    /// The line read (0-based), marked whether or not the code is focused.
    pub fn reading_line(mut self, line: Option<usize>) -> Self {
        self.reading_line = line;
        self
    }

    /// The line marked as read: the one given, else the block cursor's.
    fn read_line(&self) -> Option<usize> {
        self.reading_line.or(self.cursor.map(|(line, _)| line))
    }

    pub fn highlights(mut self, mut highlights: Vec<Hl>) -> Self {
        // Stable: spans on one line keep the caller's paint order.
        highlights.sort_by_key(|h| h.line);
        self.highlights = highlights;
        self
    }

    /// In-file find matches (document order, as
    /// [`crate::find::FindState::recompute`] finds them) and the index of the current one, painted like
    /// highlights without being copied into the highlight list.
    pub fn find_matches(mut self, matches: &'a [FindMatch], current: usize) -> Self {
        self.find = Some((matches, current));
        self
    }

    /// The bottom of the sticky band pinned at the top of `viewport`, or
    /// `None` without one: the headers, and the row scrolled part-way under
    /// them, which is hidden too. What is drawn and what takes a press are
    /// the same band: a press on its lower strip went to the hidden row.
    fn sticky_band_bottom(&self, bounds: Rectangle, viewport: Rectangle) -> Option<f32> {
        if self.sticky.is_empty() {
            return None;
        }
        let lh = self.line_height;
        let sticky_h = self.sticky.len() as f32 * lh;
        let first_shown_row = ((viewport.y + sticky_h - bounds.y) / lh).ceil().max(0.0);
        Some((bounds.y + first_shown_row * lh).max(viewport.y + sticky_h))
    }

    pub fn sticky(mut self, sticky: Vec<usize>) -> Self {
        self.sticky = sticky;
        self
    }

    pub fn bookmarks(mut self, bookmarks: HashSet<usize>) -> Self {
        self.bookmarks = bookmarks;
        self
    }

    /// Debug breakpoints on this file (1-based lines) — drawn as gutter dots.
    pub fn breakpoints(mut self, breakpoints: HashSet<usize>) -> Self {
        self.breakpoints = breakpoints;
        self
    }

    /// The subset of breakpoints that are conditional (drawn amber, not red).
    pub fn cond_breakpoints(mut self, cond: HashSet<usize>) -> Self {
        self.cond_breakpoints = cond;
        self
    }

    /// The subset the debug adapter refused to bind — drawn as an outline, so
    /// a breakpoint that will never fire does not look like one that will.
    pub fn unverified_breakpoints(mut self, unverified: HashSet<usize>) -> Self {
        self.unverified_breakpoints = unverified;
        self
    }

    /// The current stopped line (1-based) while debugging — full-row highlight.
    /// The current line is a fake debug session's, not a program's.
    pub fn debug_simulated(mut self, simulated: bool) -> Self {
        self.debug_simulated = simulated;
        self
    }

    pub fn debug_current(mut self, line: Option<usize>) -> Self {
        self.debug_current = line;
        self
    }

    /// Inlay hints (0-based display line → `(display column, label)`, sorted by
    /// column), spliced into each line at render time in `color`.
    pub fn inlay_hints(mut self, hints: &'a InlayHints, color: Color) -> Self {
        self.inlay_hints = Some(hints);
        self.inlay_color = color;
        self
    }

    /// The document's [`Annotations`] summary, kept current where its inputs
    /// change ([`crate::viewer::Viewer::annotations`]) — it must describe the
    /// very inlay hints, inactive lines and collapsed folds given to this
    /// view. Without it the view derives the summary itself on every build,
    /// hashing every chip label.
    pub fn annotations(self, annotations: Annotations) -> Self {
        Self {
            annotations: OnceCell::from(annotations),
            ..self
        }
    }

    /// 0-based lines gated off by an inactive `#[cfg]`, drawn dimmed.
    pub fn inactive(mut self, inactive: &'a HashSet<usize>) -> Self {
        self.inactive = Some(inactive);
        self
    }

    /// Of the inactive lines, the ones that say why — line → its `cfg`
    /// predicate — drawn undimmed, with `note` (the predicate → the reason
    /// in words, "not built for Windows") in a chip past the line's end.
    pub fn inactive_heads(
        mut self,
        heads: &'a std::collections::BTreeMap<usize, String>,
        note: impl Fn(&str) -> Option<String> + 'a,
    ) -> Self {
        self.inactive_heads = Some(InactiveHeads {
            heads,
            note: Box::new(note),
        });
        self
    }

    /// The reason the inactive `line` gives, when it heads a dimmed run.
    fn inactive_note(&self, line: usize) -> Option<String> {
        let heads = self.inactive_heads.as_ref()?;
        (heads.note)(heads.heads.get(&line)?)
    }

    /// Every span highlight on 0-based `line`: the caller's highlights, then
    /// the find matches. Both lists are ordered by line, so a binary search
    /// finds the row's run — a frame costs O(rows · log n), not O(rows · n).
    fn highlights_on(&self, line: usize) -> impl Iterator<Item = Hl> + '_ {
        let from = self.highlights.partition_point(|h| h.line < line);
        let own = self.highlights[from..]
            .iter()
            .take_while(move |h| h.line == line)
            .copied();
        let found = self.find.into_iter().flat_map(move |(matches, current)| {
            let from = matches.partition_point(|m| m.0 < line);
            matches[from..]
                .iter()
                .enumerate()
                .take_while(move |(_, m)| m.0 == line)
                .map(move |(k, &(line, col0, col1))| Hl {
                    line,
                    col0,
                    col1,
                    kind: if from + k == current {
                        HlKind::FindCurrent
                    } else {
                        HlKind::FindMatch
                    },
                })
        });
        own.chain(found)
    }

    /// The (non-empty) inlay chips on 0-based `line`, if any.
    fn hints(&self, line: usize) -> Option<&'a [(usize, String)]> {
        self.inlay_hints
            .and_then(|h| h.get(&line))
            .map(Vec::as_slice)
            .filter(|h| !h.is_empty())
    }

    fn is_inactive(&self, line: usize) -> bool {
        self.inactive.is_some_and(|s| s.contains(&line))
    }

    /// Whether `line` is dimmed: inactive, and not the one that says why.
    fn is_dimmed(&self, line: usize) -> bool {
        self.is_inactive(line)
            && !self
                .inactive_heads
                .as_ref()
                .is_some_and(|h| h.heads.contains_key(&line))
    }

    /// Number of displayed rows (folded-away lines excluded).
    fn row_count(&self) -> usize {
        match self.visible {
            Some(v) => v.len(),
            None => self.lines.len(),
        }
    }

    /// Source line shown at display `row`, if any.
    fn line_at_row(&self, row: usize) -> Option<usize> {
        match self.visible {
            Some(v) => v.get(row).copied(),
            None => (row < self.lines.len()).then_some(row),
        }
    }

    fn is_fold_header(&self, line: usize) -> bool {
        self.fold_headers.is_some_and(|h| h.contains(&line))
    }

    /// Display columns of a 0-based line, counted no further than `limit`.
    /// The minimap only ever needs a line's first ~100 columns, and counting a
    /// minified multi-megabyte line in full on every frame is what made the
    /// band stutter.
    fn line_cols_upto(&self, line: usize, limit: usize) -> usize {
        self.lines.get(line).map_or(0, |l| display_cols(l, limit))
    }

    /// The dominant syntax color of a line for the minimap: the color of the
    /// longest colored span, or the default foreground when the line is plain.
    fn line_minimap_color(&self, line: usize) -> Color {
        const SAMPLE_COLS: usize = 512;
        let Some(l) = self.lines.get(line) else {
            return self.default_color;
        };
        let mut best: Option<(usize, Color)> = None;
        let mut seen = 0usize;
        for (frag, style) in &l.spans {
            if seen >= SAMPLE_COLS {
                break;
            }
            let len = frag.chars().take(SAMPLE_COLS - seen).count();
            seen += len;
            if let Some(color) = style.and_then(style_color)
                && best.is_none_or(|(n, _)| len > n)
            {
                best = Some((len, color));
            }
        }
        best.map(|(_, c)| c).unwrap_or(self.default_color)
    }

    /// Leading-space indentation (columns) of a source line.
    fn line_indent(&self, line: usize) -> usize {
        let Some(l) = self.lines.get(line) else {
            return 0;
        };
        let mut n = 0;
        for (frag, _) in &l.spans {
            for c in frag.chars() {
                if c == ' ' {
                    n += 1;
                } else {
                    return n;
                }
            }
        }
        n
    }

    /// The leading spaces of `line`, or `None` when it is blank (nothing
    /// but spaces) or out of range.
    fn indent_of(&self, line: usize) -> Option<usize> {
        let l = self.lines.get(line)?;
        let mut n = 0;
        for (frag, _) in &l.spans {
            for c in frag.chars() {
                if c == ' ' {
                    n += 1;
                } else if c.is_whitespace() {
                    continue;
                } else {
                    return Some(n);
                }
            }
        }
        None
    }

    /// The minimap band rectangle pinned to the right of the viewport, or `None`
    /// when there is no minimap callback, the file is too short to warrant
    /// one, or all of it is in view: a map of what is all on screen showed
    /// nothing more, and a press on it moved nothing.
    fn minimap_band(&self, viewport: &Rectangle) -> Option<Rectangle> {
        if self.on_minimap.is_none()
            || self.row_count() < MINIMAP_MIN_ROWS
            || self.row_count() as f32 * self.line_height <= viewport.height
        {
            return None;
        }
        let w = MINIMAP_WIDTH.min(viewport.width * 0.4);
        Some(Rectangle {
            x: viewport.x + viewport.width - MINIMAP_LANE - w,
            y: viewport.y,
            width: w,
            height: viewport.height,
        })
    }

    fn is_collapsed(&self, line: usize) -> bool {
        self.collapsed.is_some_and(|c| c.contains(&line))
    }

    fn total_height(&self) -> f32 {
        self.row_count() as f32 * self.line_height
    }

    /// The [`Annotations`] summary this view draws with: the one handed in,
    /// else derived once per build.
    fn annotation_summary(&self) -> Annotations {
        *self.annotations.get_or_init(|| {
            annotations_of(self.lines, self.inlay_hints, self.inactive, self.collapsed)
        })
    }

    /// Widest rendered line in display columns, as an ESTIMATE: one monospace
    /// advance per column. Inlay chips are spliced into the line and the
    /// collapsed cue / blame annotation draw past its end, so the scroll
    /// extent must be based on what is drawn, not just the source text —
    /// otherwise those annotations can never be scrolled into view. Every arm
    /// measures from [`visual_line_cols`]: a line can carry chips *and* an
    /// annotation, and the two widths add up rather than competing. The
    /// whole-document arms come precomputed in the [`Annotations`] summary;
    /// only the one blame line is measured here.
    ///
    /// Wide glyphs (CJK, emoji) are wider than one advance, so this undercounts
    /// such lines; `layout` takes the max with the MEASURED right edge of every
    /// line drawn so far (see `State::measured`), which is exact for what the
    /// reader can actually scroll to.
    /// Columns between a line's end and its inline blame: a gap of two, past
    /// the `⋯` of a folded line — drawn two columns out, the blame ran into
    /// the cue ("None: ⋯Tester, 4 hours ago").
    fn blame_lead_cols(&self, line: usize) -> usize {
        if self.is_collapsed(line) {
            COLLAPSED_CUE_COLS + 2
        } else {
            2
        }
    }

    fn visual_max_cols(&self, char_width: f32) -> usize {
        let summary = self.annotation_summary();
        let mut cols = self
            .max_cols
            .min(MAX_SHAPED_COLS + 2)
            .max(summary.hinted_cols)
            .max(summary.collapsed_cols);
        if let Some((line, annotation)) = &self.blame {
            let anno = self.blame_lead_cols(*line) + annotation.chars().count();
            cols = cols.max(visual_line_cols(self.lines, self.inlay_hints, *line) + anno);
        }
        // Every line's end can be scrolled out from under the minimap band:
        // the blame's could, the code's own stayed under it.
        cols + (self.band_room() / char_width.max(1.0)).ceil() as usize
    }

    /// Room past the widest line for the minimap band, when one is drawn:
    /// the band, the gap before it and the scrollbar's lane after it.
    fn band_room(&self) -> f32 {
        if self.on_minimap.is_some() && self.row_count() >= MINIMAP_MIN_ROWS {
            MINIMAP_GAP + MINIMAP_WIDTH + MINIMAP_LANE
        } else {
            0.0
        }
    }

    /// Colored spans for one line — the text a paragraph is shaped from — and
    /// whether the line was cut at [`MAX_SHAPED_COLS`]. Inlay chips are spliced
    /// in at their display columns; a cut line keeps only the chips inside the
    /// shaped prefix.
    fn line_spans(&self, i: usize) -> (Vec<Span<'_, (), Font>>, bool) {
        let src = &self.lines[i].spans;
        let dim_line = self.is_dimmed(i);
        let color_of = |style: &Option<u8>| {
            let c = style.and_then(style_color).unwrap_or(self.default_color);
            // Fade inactive-`cfg` code toward the background so live code stands out.
            if dim_line {
                Color {
                    a: c.a * INACTIVE_ALPHA,
                    ..c
                }
            } else {
                c
            }
        };
        let hints = self.hints(i).unwrap_or(&[]);
        // Splice each chip into the styled spans at its display column. Tabs are
        // already expanded to spaces, so one char == one display column.
        let mut out: Vec<Span<'_, (), Font>> = Vec::new();
        let mut col = 0usize; // display column at the start of the current fragment
        let mut hi = 0usize; // next chip to place
        let mut elided = false;
        for (fragment, style) in src {
            let color = color_of(style);
            let font = style.and_then(style_font);
            let mut flen = fragment.chars().count();
            let mut fragment = fragment.as_str();
            if col + flen > MAX_SHAPED_COLS {
                // Past the shaping cap: keep the part that fits, drop the rest
                // of the line (and every chip anchored in it).
                flen = MAX_SHAPED_COLS - col;
                let end = fragment
                    .char_indices()
                    .nth(flen)
                    .map_or(fragment.len(), |(b, _)| b);
                fragment = &fragment[..end];
                elided = true;
            }
            let mut cut = 0usize; // chars of this fragment already emitted
            while hi < hints.len() {
                let (hcol, label) = &hints[hi];
                if *hcol < col + cut {
                    hi += 1; // stale / overlapping; skip
                    continue;
                }
                if *hcol >= col + flen {
                    break; // chip falls beyond this fragment
                }
                let within = *hcol - col;
                if within > cut {
                    let sub: String = fragment.chars().skip(cut).take(within - cut).collect();
                    out.push(Span::new(sub).color(color).font_maybe(font));
                }
                out.push(Span::new(label.as_str()).color(self.inlay_color));
                cut = within;
                hi += 1;
            }
            if cut == 0 {
                out.push(Span::new(fragment).color(color).font_maybe(font));
            } else if cut < flen {
                let sub: String = fragment.chars().skip(cut).collect();
                out.push(Span::new(sub).color(color).font_maybe(font));
            }
            col += flen;
            if elided {
                return (out, true);
            }
        }
        // Chips past the end of the line's text render at the end.
        for (_, label) in &hints[hi..] {
            out.push(Span::new(label.as_str()).color(self.inlay_color));
        }
        (out, false)
    }

    /// Shape display line `line` into a paragraph plus its column map. The
    /// expensive step: callers go through the paragraph cache when they can.
    ///
    /// A line is laid out left to right, as code reads, whatever letter it
    /// starts with: the shaper takes a paragraph's direction from its first
    /// strong letter, so a line opening on a Hebrew or Arabic string
    /// (`"שלום": "hello",`) was drawn right to left — reversed, its
    /// indentation at the far end. A line holding right-to-left text is
    /// shaped with [`LTR_MARK`] ahead of it, which the shaper reads first and
    /// draws as nothing; what is measured is mapped back past it.
    fn shape<P: text::Paragraph<Font = Font> + Glyphs>(&self, line: usize) -> Shaped<P> {
        ensure_usable_fonts();
        let (spans, elided) = self.line_spans(line);
        let text: String = spans.iter().map(|s| s.text.as_ref()).collect();
        let marked = text.chars().any(is_right_to_left);
        let paragraph = if marked {
            let mut with_mark = Vec::with_capacity(spans.len() + 1);
            with_mark.push(Span::new(LTR_MARK_STR));
            with_mark.extend(spans.iter().cloned());
            P::with_spans(self.line_text(&with_mark))
        } else {
            P::with_spans(self.line_text(&spans))
        };
        let map = ColMap::new(&text);
        let lead = if marked { LTR_MARK.len_utf8() } else { 0 };
        let edges = paragraph.glyphs().and_then(|glyphs| {
            let glyphs: Vec<Glyph> = glyphs
                .into_iter()
                .filter(|g| g.start >= lead)
                .map(|g| Glyph {
                    start: g.start - lead,
                    end: g.end.saturating_sub(lead),
                    ..g
                })
                .collect();
            Edges::of(&glyphs, &map)
        });
        Shaped {
            paragraph,
            map,
            marked,
            elided,
            edges,
        }
    }

    /// Column (char index) in the inlay-spliced paragraph for source display
    /// column `col` on `line`. Inlay-hint labels are spliced into the line, so a
    /// source column sits `label-length` columns further right for each hint
    /// before it — without this, span highlights (find/occurrence/bracket)
    /// drawn from source columns land left of the text on inlay lines.
    /// `inclusive` counts a hint sitting exactly at `col` (use it for a span's
    /// left edge, exclude it for the right edge so the highlight doesn't
    /// swallow a trailing chip).
    fn spliced_col(&self, line: usize, col: usize, inclusive: bool) -> usize {
        let shift: usize = self.hints(line).map_or(0, |hints| {
            hints
                .iter()
                .filter(|(hcol, _)| if inclusive { *hcol <= col } else { *hcol < col })
                .map(|(_, label)| label.chars().count())
                .sum()
        });
        col + shift
    }

    /// Inverse of [`Self::spliced_col`]: source display column for char index
    /// `spliced` in the inlay-spliced paragraph. Hit-testing measures against
    /// the rendered paragraph — which has the chips spliced in — but every
    /// consumer of a `Hit` (caret, selection, ⌘-click, context menu, hover)
    /// works in source columns; without this inverse, any click to the right
    /// of a hint landed `label-length` columns too far. A hit *inside* a chip
    /// snaps to the source column the chip is attached to.
    fn unspliced_col(&self, line: usize, spliced: usize) -> usize {
        let Some(hints) = self.hints(line) else {
            return spliced;
        };
        let mut shift = 0usize;
        for (hcol, label) in hints {
            let start = hcol + shift; // chip start in spliced space
            if spliced <= start {
                break; // hit is before this chip
            }
            let len = label.chars().count();
            if spliced < start + len {
                return *hcol; // hit is inside the chip: snap to its anchor
            }
            shift += len;
        }
        spliced - shift
    }

    /// The annotations' content signature (see [`Annotations::signature`]).
    fn annotation_signature(&self) -> u64 {
        self.annotation_summary().signature
    }

    /// The paragraph-cache key for the current content (see [`CacheKey`]).
    fn cache_key(&self) -> CacheKey {
        (
            self.lines.as_ptr() as usize,
            self.lines.len(),
            self.font_size.to_bits(),
            self.visible.map(|v| v.as_ptr() as usize).unwrap_or(0),
            self.annotation_signature(),
            theme::active_theme() as *const _ as usize,
            self.generation,
        )
    }

    /// Identity of what the measured extent describes: the document, the font
    /// size and the annotations spliced into / drawn past its lines. Not the
    /// folds: hiding lines does not change how wide they were measured.
    fn extent_key(&self) -> ExtentKey {
        (
            self.lines.as_ptr() as usize,
            self.lines.len(),
            self.font_size.to_bits(),
            self.annotation_signature(),
            self.lines_generation,
        )
    }

    /// The token under `(line, col)` for hover debouncing: an identifier run,
    /// a run of whitespace, or a single other character (so `?` and `::` still
    /// get their own hover). Returns the token's first column. Reads a window
    /// of [`MAX_WORD_CHARS`] columns before `col`, not the whole line: a run
    /// longer than that starts, for debouncing, at the window's edge.
    fn hover_token(&self, line: usize, col: usize) -> usize {
        let from = col.saturating_sub(MAX_WORD_CHARS);
        let chars = self
            .lines
            .get(line)
            .map(|l| line_window(l, from, col + 1))
            .unwrap_or_default();
        let at = col - from;
        let Some(&c) = chars.get(at) else {
            // Past the end of the line: one token.
            return from + chars.len();
        };
        if let Some((start, _)) = ident_range(&chars, at) {
            return from + start;
        }
        if c.is_whitespace() {
            let mut start = at;
            while start > 0 && chars[start - 1].is_whitespace() {
                start -= 1;
            }
            return from + start;
        }
        col
    }

    fn line_text<'s>(
        &self,
        spans: &'s [Span<'s, (), Font>],
    ) -> Text<&'s [Span<'s, (), Font>], Font> {
        Text {
            content: spans,
            bounds: Size::new(LINE_LAYOUT_WIDTH, self.line_height),
            size: self.font_size.into(),
            // Laid out so its baseline lands on a whole pixel, and drawn
            // where the design sets it (`ts::baseline_top`).
            line_height: text::LineHeight::Absolute(ts::MONO.normal(self.font_size).into()),
            font: crate::fonts::CODE,
            align_x: text::Alignment::Left,
            align_y: iced::alignment::Vertical::Top,
            shaping: text::Shaping::Advanced,
            wrapping: text::Wrapping::None,
        }
    }
}

/// Content identity for the paragraph cache: reallocation of the lines buffer,
/// a different line count, a font-size change, a change to the fold projection
/// (different `visible` allocation), or a theme switch all invalidate it —
/// shaped paragraphs bake span colors, so without the theme component a switch
/// left stale-colored lines (and scrolling mixed old and new palettes).
// (lines ptr, line count, font-size bits, fold-projection ptr, inlay
// signature, active-theme identity, content generation — see
// `CodeView::generation`).
type CacheKey = (usize, usize, u32, usize, u64, usize, u64);

/// (lines ptr, line count, font-size bits, annotation signature, lines
/// generation — see `CodeView::lines_generation`).
type ExtentKey = (usize, usize, u32, u64, u64);

/// Cached shaped paragraphs for the currently visible line range.
struct LineCache<P> {
    key: CacheKey,
    first: usize,
    paragraphs: Vec<Shaped<P>>,
}

impl<P> Default for LineCache<P> {
    fn default() -> Self {
        Self {
            key: (0, 0, 0, 0, 0, 0, 0),
            first: 0,
            paragraphs: Vec::new(),
        }
    }
}

impl<P> LineCache<P> {
    /// The cached shaped line at display `row`, when the cache describes the
    /// content identified by `key` and covers that row.
    fn get(&self, key: CacheKey, row: usize) -> Option<&Shaped<P>> {
        if self.key != key {
            return None;
        }
        row.checked_sub(self.first)
            .and_then(|idx| self.paragraphs.get(idx))
    }
}

/// Cached shaped paragraphs for the pinned sticky-header lines. Rebuilt only
/// when the pinned set (or the underlying content / font / theme) changes, so
/// scrolling with a header pinned never re-shapes it per frame — the source of
/// the jank.
struct StickyCache<P> {
    /// (lines ptr, line count, font-size bits, theme identity, annotation
    /// signature, content generation). The annotations matter here too: a
    /// pinned header line can carry inlay chips, and its paragraph bakes them.
    key: (usize, usize, u32, usize, u64, u64),
    lines: Vec<usize>,
    paragraphs: Vec<Shaped<P>>,
}

impl<P> Default for StickyCache<P> {
    fn default() -> Self {
        Self {
            key: (0, 0, 0, 0, 0, 0),
            lines: Vec::new(),
            paragraphs: Vec::new(),
        }
    }
}

/// The left button held since a press on the code.
#[derive(Clone, Copy)]
struct Drag {
    /// The pointer, from the view's top left corner: not from the code's,
    /// which moves under it as the view scrolls. Kept, as the pointer out of
    /// the window is told of only while it moves.
    at: Vector,
    /// The view when the selection was last told to reach the pointer.
    seen: Point,
    /// The pointer moved or the wheel turned: a press that did neither
    /// places the caret, however the view then moves.
    moved: bool,
    /// The last frame the view was scrolled in, the pointer past its edge.
    scrolled: Option<std::time::Instant>,
}

/// How fast the view scrolls after a drag past its edge: as many pixels a
/// second for each pixel past it, between the two numbers of lines.
const DRAG_SCROLL_GAIN: f32 = 12.0;
const DRAG_SCROLL_LINES: (f32, f32) = (6.0, 150.0);

/// Per-widget state: measured monospace advance, drag, paragraph cache.
struct State<P> {
    char_width: f32,
    drag: Option<Drag>,
    /// True while Cmd/Ctrl is held — enables the go-to-definition affordance.
    cmd_held: bool,
    /// The token (line, first column) a hover was last reported for. Hover is
    /// published when the TOKEN under the pointer changes, not the column: each
    /// report rebuilds the whole view, and moving across one identifier used to
    /// pay that once per character.
    last_hover: Option<(usize, usize)>,
    /// Row the mouse currently hovers, to reveal the fold arrow on that line.
    hover_row: Option<usize>,
    /// The margin row the pointer is over, where a click sets a breakpoint
    /// or runs: redrawn as it moves, for the dot shown there before it is
    /// set and the ▶ lit under it.
    margin_row: Option<usize>,
    /// The gutter line last reported to `on_gutter` (0-based).
    gutter_line: Option<usize>,
    /// True while dragging the minimap to scroll.
    minimap_drag: bool,
    cache: RefCell<LineCache<P>>,
    sticky_cache: RefCell<StickyCache<P>>,
    /// The words of the chips past lines' ends, by what they say, shaped
    /// once. Kept here: a renderer may hold a paragraph only weakly until it
    /// draws, so one shaped inside `draw` and dropped there was never drawn.
    chips: RefCell<HashMap<String, P>>,
    /// Right edge (px, from the text origin) of the widest line DRAWN so far —
    /// the shaped paragraph's real width plus anything painted past its end —
    /// for the content described by `measured_key`. The column estimate in
    /// `layout` counts one monospace advance per character, which is short for
    /// CJK and emoji; `draw` records the truth for every line it paints and the
    /// next event relayouts when it outgrew the estimate. Lazily exact: the
    /// lines a reader can scroll along are exactly the lines on screen.
    measured: Cell<f32>,
    measured_key: Cell<ExtentKey>,
    /// The text width (px) the last `layout` reserved.
    laid_out: Cell<f32>,
}

impl<P> Default for State<P> {
    fn default() -> Self {
        Self {
            char_width: 0.0,
            drag: None,
            cmd_held: false,
            last_hover: None,
            hover_row: None,
            margin_row: None,
            gutter_line: None,
            minimap_drag: false,
            cache: RefCell::new(LineCache::default()),
            sticky_cache: RefCell::new(StickyCache::default()),
            chips: RefCell::new(HashMap::new()),
            measured: Cell::new(0.0),
            measured_key: Cell::new((0, 0, 0, 0, 0)),
            laid_out: Cell::new(0.0),
        }
    }
}

impl<P> State<P> {
    /// Record a drawn line's right edge for the content `key` describes.
    fn record_extent(&self, key: ExtentKey, right: f32) {
        if self.measured_key.get() != key {
            self.measured_key.set(key);
            self.measured.set(0.0);
        }
        // A non-finite width (a face with broken metrics) must never become
        // the layout width: the scrollable would lose its extent altogether.
        if right.is_finite() && right > self.measured.get() {
            self.measured.set(right);
        }
    }

    /// The measured extent for `key`, or 0 when it describes other content.
    fn measured_for(&self, key: ExtentKey) -> f32 {
        if self.measured_key.get() == key {
            self.measured.get()
        } else {
            0.0
        }
    }
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer> for CodeView<'_, Message>
where
    Renderer: text::Renderer<Font = Font> + iced::advanced::svg::Renderer,
    Renderer::Paragraph: Glyphs,
    Renderer::Paragraph: 'static,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State<Renderer::Paragraph>>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::<Renderer::Paragraph>::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut tree::Tree,
        _renderer: &Renderer,
        _limits: &layout::Limits,
    ) -> layout::Node {
        // Measure one monospace glyph once and cache it in state.
        let state = tree.state.downcast_mut::<State<Renderer::Paragraph>>();
        state.char_width = measure_char_width::<Renderer>(self.font_size);
        let cw = state.char_width;

        // The column estimate, widened to the measured right edge of every
        // line drawn so far (wide glyphs make a line wider than its columns).
        let estimate = self.visual_max_cols(cw) as f32 * cw;
        let text_width = estimate.max(state.measured_for(self.extent_key()));
        state.laid_out.set(text_width);
        let width = gutter_width(cw, self.font_size) + text_width + cw;
        layout::Node::new(Size::new(width, self.total_height().max(self.line_height)))
    }

    fn update(
        &mut self,
        tree: &mut tree::Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State<Renderer::Paragraph>>();
        let bounds = layout.bounds();

        // `draw` found a line wider than the last layout reserved (wide glyphs
        // outgrow the column estimate): relayout so the scrollable's extent
        // reaches its end. Checked on every event — the next one after the
        // frame that measured it is a redraw request at the latest.
        if state.measured_for(self.extent_key()) > state.laid_out.get() + 0.5 {
            shell.invalidate_layout();
        }

        // A click on the pinned sticky region is swallowed (it covers, but does
        // not belong to, the scrolled line underneath) — all of it, as drawn.
        let over_sticky = self
            .sticky_band_bottom(bounds, *viewport)
            .is_some_and(|bottom| {
                cursor.position().is_some_and(|abs| {
                    abs.y >= viewport.y
                        && abs.y < bottom
                        && abs.x >= viewport.x
                        && abs.x < viewport.x + viewport.width
                        // The minimap is drawn over the pinned lines, and a
                        // press on its top is the minimap's: swallowed
                        // here, the top of the file could not be pressed.
                        && !self
                            .minimap_band(viewport)
                            .is_some_and(|band| band.contains(abs))
                })
            });
        if let Event::Mouse(mouse::Event::ButtonPressed(_)) = event
            && over_sticky
        {
            shell.capture_event();
            return;
        }

        // A drag the band went away under (the minimap turned off, the file
        // now shorter than it is drawn for) ends there: its release, unseen,
        // left it on, and every move once the band came back scrolled the
        // file to it, no button held.
        if state.minimap_drag
            && (self.on_minimap.is_none() || self.minimap_band(viewport).is_none())
        {
            state.minimap_drag = false;
        }
        // Minimap drag-to-scroll: a press or drag inside the band scrolls the
        // content to the corresponding fraction of the file.
        if let Some(on_minimap) = &self.on_minimap
            && let Some(band) = self.minimap_band(viewport)
        {
            let abs = cursor.position();
            let in_band = abs.is_some_and(|p| band.contains(p));
            let fraction = |p: Point| ((p.y - band.y) / band.height).clamp(0.0, 1.0);
            match event {
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if in_band => {
                    state.minimap_drag = true;
                    shell.publish(on_minimap(fraction(abs.unwrap())));
                    shell.capture_event();
                    return;
                }
                Event::Mouse(mouse::Event::CursorMoved { .. }) if state.minimap_drag => {
                    if let Some(p) = abs {
                        shell.publish(on_minimap(fraction(p)));
                    }
                    shell.capture_event();
                    return;
                }
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                    if state.minimap_drag =>
                {
                    state.minimap_drag = false;
                    shell.capture_event();
                    return;
                }
                _ => {}
            }
        }

        match event {
            // Track Cmd/Ctrl so draw can underline the hovered symbol.
            Event::Keyboard(iced::keyboard::Event::ModifiersChanged(m))
                if state.cmd_held != m.command() =>
            {
                state.cmd_held = m.command();
                if !state.cmd_held {
                    state.last_hover = None;
                }
                shell.request_redraw();
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let Some(point) = text_point(cursor, bounds, viewport) else {
                    return;
                };
                let arrow_x0 = FOLD_ARROW_COL as f32 * state.char_width;
                let gutter_px = gutter_width(state.char_width, self.font_size);
                // On a line's ▶, the margin offers running what starts
                // there: Run, Debug, and the breakpoint it stands in for.
                if let Some(on_run) = &self.on_run_mark
                    && point.x < arrow_x0
                    && let Some(line) = self.line_at_row((point.y / self.line_height) as usize)
                    && self.shows_run_mark(line + 1)
                {
                    let at = cursor.position().unwrap_or(Point::new(bounds.x, bounds.y));
                    shell.publish(on_run(line + 1, at));
                    shell.capture_event();
                    return;
                }
                // A click in the line-number gutter margin (left of the fold
                // arrow) toggles a breakpoint on that line — the conventional
                // editor gesture, so users don't have to reach the context menu.
                if let Some(on_breakpoint) = &self.on_breakpoint
                    && point.x < arrow_x0
                {
                    let row = (point.y / self.line_height) as usize;
                    if let Some(line) = self.line_at_row(row) {
                        shell.publish(on_breakpoint(line + 1)); // 1-based
                        shell.capture_event();
                        return;
                    }
                }
                // A click on a fold arrow toggles the fold instead of moving
                // the cursor. The arrow lives in the trailing gutter columns.
                if let Some(on_fold) = &self.on_fold
                    && point.x >= arrow_x0
                    && point.x < gutter_px
                {
                    let row = (point.y / self.line_height) as usize;
                    if let Some(line) = self.line_at_row(row)
                        && self.is_fold_header(line)
                    {
                        shell.publish(on_fold(line));
                        shell.capture_event();
                        return;
                    }
                }
                state.drag = cursor.position().map(|at| Drag {
                    at: at - viewport.position(),
                    seen: viewport.position(),
                    moved: false,
                    scrolled: None,
                });
                let hit = self.hit(state, point, Rounding::Under);
                shell.publish((self.on_press)(hit));
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let margin_row = self
                    .margin_takes_clicks()
                    .then(|| {
                        let p = cursor.position_in(bounds)?;
                        (p.x < FOLD_ARROW_COL as f32 * state.char_width)
                            .then(|| (p.y / self.line_height) as usize)
                    })
                    .flatten();
                if state.margin_row != margin_row {
                    state.margin_row = margin_row;
                    shell.request_redraw();
                }
                // Track the hovered row so the fold arrow can appear on it.
                if self.fold_headers.is_some()
                    && let Some(p) = cursor.position_in(bounds)
                {
                    let row = Some((p.y / self.line_height) as usize);
                    if state.hover_row != row {
                        state.hover_row = row;
                        shell.request_redraw();
                    }
                }
                if let Some(mut drag) = state.drag {
                    // Wherever it is: a scrollable gives the pointer that
                    // left it as one over something else, with no position
                    // of its own, and a drag past the edge did nothing.
                    if let Some(at) = cursor.land().position() {
                        drag.at = at - viewport.position();
                        drag.seen = viewport.position();
                        drag.moved = true;
                        state.drag = Some(drag);
                        let hit = self.drag_hit(state, drag, bounds, viewport);
                        shell.publish((self.on_drag)(hit));
                        if self.drag_pull(state, drag, bounds, viewport) != Vector::ZERO {
                            shell.request_redraw();
                        }
                    }
                } else {
                    // Cmd keeps the go-to-definition underline following the cursor.
                    if state.cmd_held {
                        shell.request_redraw();
                    }
                    // Ask for a peek when the token under the cursor changes — on
                    // plain hover, not only Cmd-hover (the app applies a dwell
                    // before it actually shows). Clear it when the cursor leaves
                    // — or rests on the pinned sticky band, which is not the
                    // hidden row a hit test there would name.
                    // In the gutter: its line, reported as it changes —
                    // not a word of the code to peek at (the hit there is
                    // the line's first column).
                    let gutter = cursor
                        .position_in(bounds)
                        .filter(|p| !over_sticky && p.x < FOLD_ARROW_COL as f32 * state.char_width)
                        .and_then(|p| self.line_at_row((p.y / self.line_height) as usize));
                    if let Some(on_gutter) = &self.on_gutter
                        && state.gutter_line != gutter
                    {
                        state.gutter_line = gutter;
                        let row = cursor
                            .position_in(bounds)
                            .map_or(0.0, |p| (p.y / self.line_height).floor());
                        let at =
                            Point::new(bounds.x.max(viewport.x), bounds.y + row * self.line_height);
                        shell.publish(on_gutter(gutter, at));
                    }
                    let in_gutter = gutter.is_some() && self.on_gutter.is_some();
                    // Over the minimap is over no word: the code under it
                    // was asked about, and a card opened beside the map.
                    let over_map = self.minimap_band(viewport).is_some_and(|band| {
                        cursor.position().is_some_and(|abs| band.contains(abs))
                    });
                    match cursor
                        .position_in(bounds)
                        .filter(|_| !over_sticky && !in_gutter && !over_map)
                    {
                        Some(point) => {
                            if let Some(on_hover) = &self.on_hover {
                                let hit = self.hit(state, point, Rounding::Under);
                                let token = (hit.0, self.hover_token(hit.0, hit.1));
                                if state.last_hover != Some(token) {
                                    state.last_hover = Some(token);
                                    let corner = self.word_corner(state, point, token);
                                    let at = Point::new(
                                        (bounds.x + corner.x).max(viewport.x),
                                        bounds.y + corner.y,
                                    );
                                    shell.publish(on_hover(hit, at));
                                }
                            }
                        }
                        None => {
                            if state.last_hover.take().is_some()
                                && let Some(end) = &self.on_hover_end
                            {
                                shell.publish(end());
                            }
                        }
                    }
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                state.drag = None;
            }
            // The wheel turned with the button held: what scrolls in under
            // the pointer is selected (the next frame, below).
            Event::Mouse(mouse::Event::WheelScrolled { .. }) => {
                if let Some(drag) = &mut state.drag {
                    drag.moved = true;
                }
            }
            Event::Window(iced::window::Event::RedrawRequested(now)) => {
                let Some(mut drag) = state.drag.filter(|drag| drag.moved) else {
                    return;
                };
                // The view moved since: the pointer, still, is over other
                // code.
                if drag.seen != viewport.position() {
                    drag.seen = viewport.position();
                    let hit = self.drag_hit(state, drag, bounds, viewport);
                    shell.publish((self.on_drag)(hit));
                }
                let pull = self.drag_pull(state, drag, bounds, viewport);
                if let Some(on_drag_scroll) = &self.on_drag_scroll
                    && pull != Vector::ZERO
                {
                    // By the time since the last frame, so as fast on every
                    // screen; a frame long in coming is no leap.
                    let since = drag
                        .scrolled
                        .map_or(1.0 / 60.0, |at| (*now - at).as_secs_f32().min(0.05));
                    let room = |by: f32, back: f32, on: f32| by.clamp(-back.max(0.0), on.max(0.0));
                    let (right, _) = self.drag_edges(bounds, viewport);
                    let by = Vector::new(
                        room(
                            pull.x * since,
                            viewport.x - bounds.x,
                            bounds.x + self.drag_line_end(state, drag, bounds, viewport) - right,
                        ),
                        room(
                            pull.y * since,
                            viewport.y - bounds.y,
                            bounds.y + bounds.height - (viewport.y + viewport.height),
                        ),
                    );
                    drag.scrolled = Some(*now);
                    if by != Vector::ZERO {
                        shell.publish(on_drag_scroll(by));
                    }
                    shell.request_redraw();
                } else {
                    drag.scrolled = None;
                }
                state.drag = Some(drag);
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                let Some(local) = text_point(cursor, bounds, viewport) else {
                    return;
                };
                let hit = self.hit(state, local, Rounding::Under);
                // Window point for placing the menu.
                let at = cursor.position().unwrap_or(Point::new(bounds.x, bounds.y));
                shell.publish((self.on_context)(hit, at));
                shell.capture_event();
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
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<State<Renderer::Paragraph>>();
        let Some(p) = text_point(cursor, layout.bounds(), viewport) else {
            return mouse::Interaction::None;
        };
        let gutter_px = gutter_width(state.char_width, self.font_size);
        if p.x >= gutter_px {
            // Cmd/Ctrl over the code text is "click to go to definition".
            return if state.cmd_held {
                mouse::Interaction::Pointer
            } else {
                mouse::Interaction::Text
            };
        }
        // The gutter: what a click there does is a pointer's — a breakpoint
        // set left of the fold arrow, a fold opened or closed on it — and
        // the rest of it takes no text, so no text cursor.
        let row = (p.y / self.line_height) as usize;
        let Some(line) = self.line_at_row(row) else {
            return mouse::Interaction::Idle;
        };
        let arrow_x0 = FOLD_ARROW_COL as f32 * state.char_width;
        let clicks = if p.x < arrow_x0 {
            self.on_breakpoint.is_some() || self.shows_run_mark(line + 1)
        } else {
            self.on_fold.is_some() && self.is_fold_header(line)
        };
        if clicks {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::Idle
        }
    }

    fn draw(
        &self,
        tree: &tree::Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State<Renderer::Paragraph>>();
        let bounds = layout.bounds();
        let lh = self.line_height;
        let gutter_px = gutter_width(state.char_width, self.font_size);
        // The line numbers' column, right-aligned to its edge.
        let number_w = number_width(state.char_width, self.font_size);
        // The room left of the file's widest number, where its marks sit.
        let mark_room = number_w
            - self.lines.len().max(1).to_string().len() as f32 * state.char_width * NUMBER_SCALE;

        // Visible row range relative to the content top (rows, not source
        // lines — collapsed folds compress the vertical space).
        let top = (viewport.y - bounds.y).max(0.0);
        let first = ((top / lh) as usize).saturating_sub(OVERSCAN);
        let visible = (viewport.height / lh).ceil() as usize + OVERSCAN * 2;
        let last = (first + visible).min(self.row_count());

        // Refresh the paragraph cache for the visible range if needed. Held in
        // tree state so the renderer's weak references stay valid this frame.
        // `first` is a row index; the projection token invalidates on fold.
        let key = self.cache_key();
        let extent_key = self.extent_key();
        {
            // Shape one row's line into a paragraph (the expensive step).
            let shape =
                |row: usize| self.shape::<Renderer::Paragraph>(self.line_at_row(row).unwrap_or(0));
            let want_len = last - first;
            let mut cache = state.cache.borrow_mut();
            let old_first = cache.first;
            let old_end = old_first + cache.paragraphs.len();
            if cache.key != key
                || cache.paragraphs.is_empty()
                || first >= old_end
                || last <= old_first
            {
                // Content changed, or the new window doesn't overlap the cached
                // one (a jump) — shape the whole visible range.
                cache.key = key;
                cache.first = first;
                cache.paragraphs = (first..last).map(&shape).collect();
            } else if cache.first != first || cache.paragraphs.len() != want_len {
                // A scroll shift: slide the window, MOVING the paragraphs that are
                // still on screen and shaping only the newly-revealed rows. A
                // one-line scroll then shapes ~1 line instead of the whole screen
                // — the re-shape-everything-per-frame cost was the scroll jank.
                let ov_start = first.max(old_first);
                let ov_end = last.min(old_end);
                let old = std::mem::take(&mut cache.paragraphs);
                let mut next = Vec::with_capacity(want_len);
                for row in first..ov_start {
                    next.push(shape(row));
                }
                for p in old
                    .into_iter()
                    .skip(ov_start - old_first)
                    .take(ov_end - ov_start)
                {
                    next.push(p);
                }
                for row in ov_end..last {
                    next.push(shape(row));
                }
                cache.key = key;
                cache.first = first;
                cache.paragraphs = next;
            }
        }

        let cache = state.cache.borrow();
        let text_x0 = bounds.x + gutter_px;
        // Rows hidden behind the sticky band are not drawn at all, so their
        // text never bleeds through the pinned headers (the header text renders
        // above the panel fill regardless of draw order).
        let sticky_h = self.sticky.len() as f32 * lh;
        let first_shown_row = if self.sticky.is_empty() {
            first
        } else {
            (((viewport.y + sticky_h - bounds.y) / lh).ceil() as usize).max(first)
        };
        // The file's indent width, read once a draw from its first lines.
        let indent_step = self.indent_guides.then(|| {
            indent_step((0..self.lines.len().min(INDENT_SAMPLE_LINES)).map(|l| self.indent_of(l)))
        });
        // The row of the gutter the pointer is over, where a click sets a
        // breakpoint: shown there, faintly, before it is set — with nothing
        // to see, click-to-set was found only by chance.
        let hover_gutter_row = self
            .margin_takes_clicks()
            .then(|| {
                let point = cursor.position_in(bounds)?;
                (point.x < FOLD_ARROW_COL as f32 * state.char_width)
                    .then(|| (point.y / lh) as usize)
            })
            .flatten();
        // The jump labels, by line. Where each goes is worked out with its
        // row; they are drawn after the rows, in a layer over the code
        // (within one, quads draw before text: a label's ground lay under
        // the word it stands on).
        let mut labels_by_line: HashMap<usize, Vec<&JumpLabel>> = HashMap::new();
        for label in &self.jump_labels {
            labels_by_line.entry(label.line).or_default().push(label);
        }
        let mut label_marks: Vec<(f32, f32, f32, &str)> = Vec::new();
        for row in first..last {
            if row < first_shown_row {
                continue;
            }
            let Some(i) = self.line_at_row(row) else {
                continue;
            };
            let y = bounds.y + row as f32 * lh;
            // Where the line's code and its number are set, so each sits
            // on the design's baseline (`ts::baseline_top`).
            let code_y = ts::baseline_top(y, lh, ts::MONO, self.font_size);
            let number_y = ts::baseline_top(y, lh, ts::MONO, self.font_size * NUMBER_SCALE);
            let shaped = cache.paragraphs.get(row - cache.first);
            let cw = state.char_width;
            let cols_x = |c0: usize, c1: Option<usize>| self.cols_x(i, shaped, cw, c0, c1);
            for label in labels_by_line.get(&i).into_iter().flatten() {
                let (x0, _) = cols_x(label.col, Some(label.col + 1));
                label_marks.push((text_x0 + x0, y, code_y, label.code.as_str()));
            }

            // Debug: highlight the current stopped line across the FULL editor
            // width. The widget lays out to content width (longest line), so we
            // extend to the visible viewport's right edge (clipped there).
            if self.debug_current == Some(i + 1) {
                let width = (viewport.x + viewport.width - bounds.x).max(bounds.width);
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle {
                            x: bounds.x,
                            y,
                            width,
                            height: lh,
                        },
                        ..renderer::Quad::default()
                    },
                    theme::with_alpha(
                        if self.debug_simulated {
                            theme::accent()
                        } else {
                            theme::warning()
                        },
                        0.16,
                    ),
                );
            } else if self.read_line() == Some(i) {
                // Current line: a faint full-width wash of the accent — the
                // accent marks only where the reader is.
                let width = (viewport.x + viewport.width - bounds.x).max(bounds.width);
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle {
                            x: bounds.x,
                            y,
                            width,
                            height: lh,
                        },
                        ..renderer::Quad::default()
                    },
                    theme::read_line(),
                );
            }
            // Its marks at the gutter's left: a bookmark's ribbon, then a
            // breakpoint — each a shape, not a colour alone (`gutter_marks`).
            for mark in line_marks(
                self.bookmarks.contains(&(i + 1)),
                self.breakpoints.contains(&(i + 1)).then(|| BreakpointMark {
                    conditional: self.cond_breakpoints.contains(&(i + 1)),
                    refused: self.unverified_breakpoints.contains(&(i + 1)),
                }),
                self.shows_run_mark(i + 1),
                hover_gutter_row == Some(row)
                    && (self.on_breakpoint.is_some() || self.shows_run_mark(i + 1)),
                bounds.x,
                y,
                lh,
                mark_room,
            ) {
                if mark.ribbon || mark.play {
                    let handle = match mark.play {
                        true => play_handle(mark.color),
                        false => ribbon_handle(mark.color),
                    };
                    renderer.draw_svg(
                        iced::advanced::svg::Svg::new(handle),
                        mark.bounds,
                        mark.bounds,
                    );
                    continue;
                }
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: mark.bounds,
                        border: iced::Border {
                            radius: mark.radius.into(),
                            width: if mark.filled { 0.0 } else { 1.5 },
                            color: mark.color,
                        },
                        ..renderer::Quad::default()
                    },
                    if mark.filled {
                        mark.color
                    } else {
                        Color::TRANSPARENT
                    },
                );
            }

            // Character-level selection background for this line.
            if let Some((x0, x1)) = self.selection_span(i, shaped, cw, &cols_x) {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle {
                            x: text_x0 + x0,
                            y,
                            width: (x1 - x0).max(1.0),
                            height: lh,
                        },
                        ..renderer::Quad::default()
                    },
                    theme::selection(),
                );
            }

            // Indentation guides: a faint vertical line at each enclosing
            // indent level — columns 0, step, 2·step, … strictly inside this
            // line's indent (`guide_levels`), a blank line inside a block
            // carrying its block's.
            if let Some(step) = indent_step {
                let ind = guide_indent(|l| self.indent_of(l), i, self.lines.len());
                for level in (0..ind).step_by(step) {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: Rectangle {
                                x: text_x0 + level as f32 * state.char_width,
                                y,
                                width: 1.0,
                                height: lh,
                            },
                            ..renderer::Quad::default()
                        },
                        theme::with_alpha(theme::dim(), 0.45),
                    );
                }
            }

            // Extra span highlights on this line (find / occurrences / bracket).
            for hl in self.highlights_on(i) {
                // The columns are source display columns; `col_x` maps them
                // through the spliced chips and the grapheme geometry.
                let (x0, x1) = cols_x(hl.col0, Some(hl.col1));
                let color = match hl.kind {
                    HlKind::FindCurrent => theme::with_alpha(theme::find(), 0.55),
                    HlKind::FindMatch => theme::with_alpha(theme::find(), 0.28),
                    HlKind::Occurrence => theme::with_alpha(theme::fg(), 0.16),
                    HlKind::Bracket => theme::with_alpha(theme::accent(), 0.35),
                    HlKind::Beside => theme::with_alpha(theme::accent(), 0.28),
                    HlKind::DiagError => theme::danger(),
                    HlKind::DiagWarn => theme::warning(),
                    HlKind::DiagHint => theme::info(),
                };
                // Diagnostics underline; everything else fills the cell.
                let bounds = if hl.kind.is_underline() {
                    Rectangle {
                        x: text_x0 + x0,
                        y: y + lh - 2.0,
                        width: (x1 - x0).max(2.0),
                        height: 2.0,
                    }
                } else {
                    Rectangle {
                        x: text_x0 + x0,
                        y,
                        width: (x1 - x0).max(2.0),
                        height: lh,
                    }
                };
                renderer.fill_quad(
                    renderer::Quad {
                        bounds,
                        ..renderer::Quad::default()
                    },
                    color,
                );
            }

            // Block cursor (Vim normal-mode style): a translucent cell so the
            // character under it still shows. The paragraph is inlay-spliced,
            // so source columns map through spliced_col (left edge counts a
            // chip anchored at the cell, the right edge excludes one anchored
            // just past it — same convention as the span highlights).
            if let Some((_, cc)) = self.cursor.filter(|(cl, _)| *cl == i) {
                // The cell spans the whole grapheme at the caret (a CJK glyph,
                // an emoji sequence), not one monospace advance.
                let (x0, x1) = cols_x(cc, Some(cc + 1));
                let width = (x1 - x0).max(cw.max(2.0));
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle {
                            x: text_x0 + x0,
                            y,
                            width,
                            height: lh,
                        },
                        ..renderer::Quad::default()
                    },
                    theme::with_alpha(theme::accent(), 0.4),
                );
            }

            // Git change bar at the very left of the gutter.
            if let Some(status) = self.git_status
                && let Some(Some(kind)) = status.get(i)
            {
                // Modified in the info colour, as editors mark it — the
                // accent is the reader's own: their bookmarks, their line.
                let color = match kind {
                    crate::git::ChangeKind::Added => theme::success(),
                    crate::git::ChangeKind::Modified => theme::info(),
                };
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle {
                            x: bounds.x,
                            y,
                            width: GIT_BAR_W,
                            height: lh,
                        },
                        ..renderer::Quad::default()
                    },
                    color,
                );
            }
            // Deleted-below marker: a short red bar at the line's bottom edge.
            if self.git_deleted.is_some_and(|d| d.contains(&i)) {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle {
                            x: bounds.x,
                            y: y + lh - 2.0,
                            width: 6.0,
                            height: 3.0,
                        },
                        ..renderer::Quad::default()
                    },
                    theme::danger(),
                );
            }

            // Gutter line number (owned text; rendered directly). The caret's
            // line number is brightened so you can find your place at a glance.
            let gutter_color = if self.breakpoints.contains(&(i + 1)) {
                theme::danger()
            } else if self.bookmarks.contains(&(i + 1)) {
                theme::accent()
            } else if self.read_line() == Some(i) {
                theme::fg()
            } else {
                theme::dim()
            };
            // A line the build leaves out fades whole, its number with it.
            let gutter_color = if self.is_dimmed(i) {
                Color {
                    a: gutter_color.a * INACTIVE_ALPHA,
                    ..gutter_color
                }
            } else {
                gutter_color
            };
            renderer.fill_text(
                text::Text {
                    content: (i + 1).to_string(),
                    bounds: Size::new(number_w, lh),
                    size: (self.font_size * NUMBER_SCALE).into(),
                    line_height: text::LineHeight::Absolute(
                        ts::MONO.normal(self.font_size * NUMBER_SCALE).into(),
                    ),
                    font: crate::fonts::CODE,
                    align_x: text::Alignment::Right,
                    align_y: iced::alignment::Vertical::Top,
                    shaping: text::Shaping::Basic,
                    wrapping: text::Wrapping::None,
                },
                Point::new(bounds.x + number_w, number_y),
                gutter_color,
                text_box(bounds.x, y, number_w, lh),
            );

            // Fold arrow: collapsed headers always show ▸; expanded headers
            // show ▾ only under the mouse, to keep the gutter quiet.
            if self.is_fold_header(i) {
                let collapsed = self.is_collapsed(i);
                if collapsed || state.hover_row == Some(row) {
                    renderer.fill_text(
                        text::Text {
                            content: if collapsed { "▸" } else { "▾" }.to_string(),
                            bounds: Size::new(2.0 * state.char_width, lh),
                            size: self.font_size.into(),
                            line_height: text::LineHeight::Absolute(
                                ts::MONO.normal(self.font_size).into(),
                            ),
                            font: crate::fonts::CODE,
                            align_x: text::Alignment::Left,
                            align_y: iced::alignment::Vertical::Top,
                            shaping: text::Shaping::Advanced,
                            wrapping: text::Wrapping::None,
                        },
                        Point::new(bounds.x + FOLD_ARROW_COL as f32 * state.char_width, code_y),
                        if collapsed {
                            theme::accent()
                        } else {
                            theme::dim()
                        },
                        text_box(
                            bounds.x + FOLD_ARROW_COL as f32 * state.char_width,
                            y,
                            2.0 * state.char_width,
                            lh,
                        ),
                    );
                }
            }

            // Code text: a cached, shaped paragraph of colored spans.
            if let Some(shaped) = shaped {
                let paragraph = &shaped.paragraph;
                let text_w = paragraph.min_bounds().width;
                renderer.fill_paragraph(
                    paragraph,
                    Point::new(text_x0, code_y),
                    style.text_color,
                    *viewport,
                );
                // Right edge of everything painted for this line, for the
                // measured scroll extent (see `State::measured`).
                let mut right = text_w;
                // A line cut at the shaping cap ends in a dim ellipsis.
                if shaped.elided {
                    renderer.fill_text(
                        text::Text {
                            content: "…".to_string(),
                            bounds: Size::new(2.0 * cw, lh),
                            size: self.font_size.into(),
                            line_height: text::LineHeight::Absolute(
                                ts::MONO.normal(self.font_size).into(),
                            ),
                            font: crate::fonts::CODE,
                            align_x: text::Alignment::Left,
                            align_y: iced::alignment::Vertical::Top,
                            shaping: text::Shaping::Basic,
                            wrapping: text::Wrapping::None,
                        },
                        Point::new(text_x0 + text_w + 0.5 * cw, code_y),
                        theme::dim(),
                        text_box(text_x0 + text_w + 0.5 * cw, y, 2.0 * cw, lh),
                    );
                    right = right.max(text_w + ELISION_MARKER_COLS * cw);
                }
                // Why the build leaves the lines under it out, in a chip
                // past the line's end ("not built for Windows").
                if let Some(note) = self.inactive_note(i) {
                    // 11 px words, 12 px past the line's end, at 13 px code.
                    let scale = self.font_size / 13.0;
                    let size = (11.0 * scale).max(crate::theme::MIN_TEXT_SIZE);
                    let mut chips = state.chips.borrow_mut();
                    // Shaped for this size and line height; a zoom shapes
                    // them anew.
                    let key = format!("{size}/{lh}/{note}");
                    // A few reasons at a few sizes; zooming on and on would
                    // keep every size it passed through.
                    if chips.len() >= MAX_CHIPS && !chips.contains_key(&key) {
                        chips.clear();
                    }
                    let label = chips.entry(key).or_insert_with(|| {
                        Renderer::Paragraph::with_text(Text {
                            content: note.as_str(),
                            bounds: Size::new(CHIP_MAX_W, lh),
                            size: size.into(),
                            line_height: text::LineHeight::Absolute(ts::INTER.normal(size).into()),
                            font: crate::fonts::UI_MEDIUM,
                            align_x: text::Alignment::Left,
                            align_y: iced::alignment::Vertical::Top,
                            // Its note is in the reader's language: a
                            // script the UI font lacks falls back.
                            shaping: text::Shaping::Auto,
                            wrapping: text::Wrapping::None,
                        })
                    });
                    let x = text_x0 + text_w + 12.0 * scale;
                    let width = label.min_bounds().width + 2.0 * CHIP_PAD_X;
                    // The design's chip: its words' `normal` line and a
                    // pixel above and below.
                    let height = (ts::INTER.normal(size) + 2.0).min(lh);
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: Rectangle {
                                x,
                                y: y + (lh - height) / 2.0,
                                width,
                                height,
                            },
                            border: iced::border::rounded(5.0),
                            ..renderer::Quad::default()
                        },
                        theme::selected(),
                    );
                    renderer.fill_paragraph(
                        label,
                        Point::new(x + CHIP_PAD_X, ts::baseline_top(y, lh, ts::INTER, size)),
                        theme::fg_muted(),
                        text_box(x, y, width, lh),
                    );
                    right = right.max(x - text_x0 + width);
                }
                // Collapsed cue: a dim ⋯ after the header line's end.
                if self.is_collapsed(i) {
                    let end_x = text_x0 + text_w + cw;
                    right = right.max(text_w + COLLAPSED_CUE_COLS as f32 * cw);
                    renderer.fill_text(
                        text::Text {
                            content: "⋯".to_string(),
                            bounds: Size::new(2.0 * state.char_width, lh),
                            size: self.font_size.into(),
                            line_height: text::LineHeight::Absolute(
                                ts::MONO.normal(self.font_size).into(),
                            ),
                            font: crate::fonts::CODE,
                            align_x: text::Alignment::Left,
                            align_y: iced::alignment::Vertical::Top,
                            shaping: text::Shaping::Advanced,
                            wrapping: text::Wrapping::None,
                        },
                        Point::new(end_x, code_y),
                        theme::dim(),
                        text_box(end_x, y, 2.0 * state.char_width, lh),
                    );
                }
                // The end-of-line blame annotation must stop before the
                // minimap band rather than sliding under it, so clip it to the
                // code area left of the band with a small gap.
                let band = self.minimap_band(viewport);
                let anno_clip = match band {
                    Some(band) => Rectangle {
                        width: (band.x - MINIMAP_GAP - viewport.x).max(0.0),
                        ..*viewport
                    },
                    None => *viewport,
                };
                // Inline git blame for the caret line, past the line's end.
                if let Some((bl, annotation)) = &self.blame
                    && *bl == i
                {
                    let lead = self.blame_lead_cols(i);
                    let end_x = text_x0 + text_w + lead as f32 * cw;
                    right = right.max(text_w + (lead + estimated_cols(annotation)) as f32 * cw);
                    renderer.fill_text(
                        text::Text {
                            content: annotation.clone(),
                            bounds: Size::new(f32::MAX, lh),
                            size: annotation_size(self.font_size).into(),
                            line_height: text::LineHeight::Absolute(
                                ts::MONO.normal(annotation_size(self.font_size)).into(),
                            ),
                            font: crate::fonts::CODE,
                            align_x: text::Alignment::Left,
                            align_y: iced::alignment::Vertical::Top,
                            shaping: ANNOTATION_SHAPING,
                            wrapping: text::Wrapping::None,
                        },
                        Point::new(
                            end_x,
                            ts::baseline_top(y, lh, ts::MONO, annotation_size(self.font_size)),
                        ),
                        theme::with_alpha(theme::dim(), 0.9),
                        // Its row, as far across as the code area goes.
                        Rectangle {
                            y,
                            height: lh,
                            ..anno_clip
                        },
                    );
                }
                // Past it, the band's room: a line's end is scrolled out
                // from under the minimap (`band_room`).
                state.record_extent(extent_key, right + self.band_room());
            }
        }

        // Go-to-definition affordance: underline the symbol under the cursor
        // while Cmd/Ctrl is held.
        if state.cmd_held
            && let Some(p) = cursor.position_in(bounds)
            && p.x > gutter_px
        {
            let row = (p.y / lh) as usize;
            if let Some(line) = self.line_at_row(row)
                && let Some(shaped) = cache.get(key, row)
            {
                // The paragraph is inlay-spliced: map the visual hit back to a
                // source column for word lookup, and source word bounds back to
                // visual columns to measure the underline against the paragraph.
                let spliced = shaped.column_at(p.x - gutter_px, lh, Rounding::Under);
                let col = self.unspliced_col(line, spliced);
                if let Some((s, e)) = self.word_at(line, col) {
                    let y = bounds.y + row as f32 * lh;
                    let (x0, x1) = shaped.span_x(
                        self.spliced_col(line, s, true),
                        self.spliced_col(line, e, false),
                        state.char_width,
                    );
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: Rectangle {
                                x: text_x0 + x0,
                                y: y + lh - 2.0,
                                width: (x1 - x0).max(1.0),
                                height: 1.0,
                            },
                            ..renderer::Quad::default()
                        },
                        theme::accent(),
                    );
                }
            }
        }

        // The jump labels: the code fades under them, and each stands over
        // the first cells of its word in the code's own face, on its
        // baseline — letters to type, read apart from the code they are
        // in. A filled badge on each, as a control's code has, was a wall
        // of them over a screen of code: two hundred words in view.
        if !label_marks.is_empty() {
            let cw = state.char_width;
            let right = self
                .minimap_band(viewport)
                .map_or(viewport.x + viewport.width, |band| band.x);
            let over = Rectangle {
                x: viewport.x,
                y: viewport.y + sticky_h,
                width: (right - viewport.x).max(0.0),
                height: (viewport.height - sticky_h).max(0.0),
            };
            let bg = theme::bg();
            renderer.with_layer(over, |renderer| {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle {
                            x: text_x0.max(over.x),
                            width: (over.x + over.width - text_x0.max(over.x)).max(0.0),
                            ..over
                        },
                        ..renderer::Quad::default()
                    },
                    theme::with_alpha(bg, JUMP_FADE),
                );
                for &(x, y, code_y, code) in &label_marks {
                    // The letters it stands over, covered.
                    let ground = Rectangle {
                        x,
                        y,
                        width: code.chars().count() as f32 * cw,
                        height: lh,
                    };
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: ground,
                            ..renderer::Quad::default()
                        },
                        bg,
                    );
                    renderer.fill_text(
                        text::Text {
                            content: code.to_string(),
                            bounds: Size::new(ground.width, lh),
                            size: self.font_size.into(),
                            line_height: text::LineHeight::Absolute(
                                ts::MONO.normal(self.font_size).into(),
                            ),
                            font: crate::fonts::CODE_BOLD,
                            align_x: text::Alignment::Left,
                            align_y: iced::alignment::Vertical::Top,
                            shaping: text::Shaping::Basic,
                            wrapping: text::Wrapping::None,
                        },
                        Point::new(x, code_y),
                        theme::accent(),
                        ground,
                    );
                }
            });
        }

        // Sticky scroll: pin the enclosing headers at the very top. The rows
        // beneath were skipped above, so the panel fill covers clean editor
        // background; it extends to the first shown row so no sliver peeks at
        // fractional scroll offsets.
        if let Some(band_bottom) = self.sticky_band_bottom(bounds, *viewport) {
            let band_h = band_bottom - viewport.y;
            // Across the viewport, wherever the lines are scrolled to: from
            // the lines' left, scrolled right it stopped short, the rows it
            // covers left blank.
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: viewport.x,
                        y: viewport.y,
                        width: viewport.width,
                        height: band_h,
                    },
                    ..renderer::Quad::default()
                },
                theme::bg_panel(),
            );
            // Shape the pinned lines once and cache them, so a per-frame scroll
            // with a header stuck to the top doesn't re-shape every colored span.
            {
                let sticky_key = (
                    self.lines.as_ptr() as usize,
                    self.lines.len(),
                    self.font_size.to_bits(),
                    theme::active_theme() as *const _ as usize,
                    self.annotation_signature(),
                    self.generation,
                );
                let mut sc = state.sticky_cache.borrow_mut();
                if sc.key != sticky_key || sc.lines != self.sticky {
                    sc.key = sticky_key;
                    sc.lines = self.sticky.clone();
                    sc.paragraphs = self
                        .sticky
                        .iter()
                        .map(|&line| self.shape::<Renderer::Paragraph>(line))
                        .collect();
                }
            }
            let sc = state.sticky_cache.borrow();
            for (k, &line) in self.sticky.iter().enumerate() {
                let y = viewport.y + k as f32 * lh;
                let number_y = ts::baseline_top(y, lh, ts::MONO, self.font_size * NUMBER_SCALE);
                renderer.fill_text(
                    text::Text {
                        content: (line + 1).to_string(),
                        bounds: Size::new(number_w, lh),
                        size: (self.font_size * NUMBER_SCALE).into(),
                        line_height: text::LineHeight::Absolute(
                            ts::MONO.normal(self.font_size * NUMBER_SCALE).into(),
                        ),
                        font: crate::fonts::CODE,
                        align_x: text::Alignment::Right,
                        align_y: iced::alignment::Vertical::Top,
                        shaping: text::Shaping::Basic,
                        wrapping: text::Wrapping::None,
                    },
                    Point::new(bounds.x + number_w, number_y),
                    theme::dim(),
                    text_box(bounds.x, y, number_w, lh),
                );
                if let Some(shaped) = sc.paragraphs.get(k) {
                    renderer.fill_paragraph(
                        &shaped.paragraph,
                        Point::new(text_x0, ts::baseline_top(y, lh, ts::MONO, self.font_size)),
                        self.default_color,
                        *viewport,
                    );
                }
            }
            // Separator line under the sticky region.
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: viewport.x,
                        y: band_bottom - 1.0,
                        width: viewport.width,
                        height: 1.0,
                    },
                    ..renderer::Quad::default()
                },
                theme::border(),
            );
        }

        // A line that runs past the view's right edge fades out there, not
        // cut off mid-word: it says the line goes on, to scroll to. Over the
        // text, in a layer of its own (within one, quads draw before text);
        // left of the minimap, when one is drawn.
        let right = self
            .minimap_band(viewport)
            .map_or(viewport.x + viewport.width, |band| band.x);
        let text_right = bounds.x + gutter_px + state.measured_for(self.extent_key());
        if text_right > right + 0.5 && right - viewport.x > 2.0 * RUNS_ON_FADE {
            let fade = Rectangle {
                x: right - RUNS_ON_FADE,
                y: viewport.y,
                width: RUNS_ON_FADE,
                height: viewport.height,
            };
            let bg = theme::bg();
            let gradient = iced::gradient::Linear::new(iced::Radians(std::f32::consts::FRAC_PI_2))
                .add_stop(0.0, Color { a: 0.0, ..bg })
                .add_stop(1.0, bg);
            renderer.with_layer(fade, |renderer| {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: fade,
                        ..renderer::Quad::default()
                    },
                    iced::Background::Gradient(iced::Gradient::Linear(gradient)),
                );
            });
        }

        // Minimap: a compressed overview pinned to the right of the viewport,
        // one sampled bar per few pixel rows, shaped by indentation and line
        // length, with a soft rounded box marking the visible range. It is
        // drawn on the code's own background, light, so it reads as a quiet
        // map of the file rather than a grey block beside it.
        // A layer of its own, over the code: within one, iced draws every
        // quad before any text, so a long line ran across the minimap.
        if let Some(band) = self.minimap_band(viewport) {
            // Its ground under the scrollbar's lane too: the caret line's
            // wash, and a selection's, ran on under the lane — a lit stub
            // at the right of the map.
            let ground = Rectangle {
                width: band.width + MINIMAP_LANE,
                ..band
            };
            renderer.with_layer(ground, |renderer| {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: ground,
                        ..renderer::Quad::default()
                    },
                    theme::bg(),
                );
                self.draw_minimap(renderer, band, bounds, viewport, lh)
            });
        }
    }
}

/// How wide the fade is where a line runs past the view's right edge.
const RUNS_ON_FADE: f32 = 28.0;

/// How far the code fades under the jump labels: enough that the labels
/// are what is read, not so far that the word to go to cannot be found.
const JUMP_FADE: f32 = 0.6;

/// The room either side of the words in a chip past a line's end, and the
/// widest its words are laid out.
const CHIP_PAD_X: f32 = 7.0;
const CHIP_MAX_W: f32 = 600.0;
/// Most chip words kept shaped at once.
const MAX_CHIPS: usize = 32;

/// What tells an inactive line's reason in words, from its `cfg` predicate.
type NoteOf<'a> = Box<dyn Fn(&str) -> Option<String> + 'a>;

/// The inactive lines that say why ([`CodeView::inactive_heads`]).
struct InactiveHeads<'a> {
    heads: &'a std::collections::BTreeMap<usize, String>,
    note: NoteOf<'a>,
}

/// A breakpoint, as its mark shows it.
#[derive(Debug, Clone, Copy)]
struct BreakpointMark {
    /// Stops only when its condition holds.
    conditional: bool,
    /// The adapter would not set it: it will not fire.
    refused: bool,
}

/// A mark in the gutter: where, how round, its colour, and whether filled
/// or only outlined — or, `ribbon`, a bookmark's notched ribbon.
#[derive(Debug, Clone, Copy, PartialEq)]
struct GutterMark {
    bounds: Rectangle,
    radius: f32,
    color: Color,
    filled: bool,
    ribbon: bool,
    /// A ▶: something runs from the line.
    play: bool,
}

/// The width of a bookmark's ribbon at the gutter's left edge: a
/// bookmark's shape, notched at its foot — a bar of 2.5 px read as the
/// caret's line, or a change's.
const BOOKMARK_RIBBON_W: f32 = 4.0;

/// The width of the git change bar at the gutter's very left.
const GIT_BAR_W: f32 = 3.0;

/// Where a bookmark's ribbon starts: right of the git change bar, never on
/// it — a modified line's bar and a bookmark's ribbon were one purple bar
/// in one place, and a reader's own mark read as someone's change.
const BOOKMARK_X: f32 = GIT_BAR_W + 0.5;

/// The marks a line's gutter shows at its left, from the gutter's `x`, the
/// row at `y` `lh` tall, `room` wide before the file's widest line number
/// starts: a bookmark's ribbon down its edge — the line number tinted was
/// its only sign, a colour alone — then a breakpoint: a dot, a rounded
/// square when conditional (it was only amber), a ring when the adapter
/// refused it, centred in that room — one column for the whole file, so it
/// doesn't shift as the numbers grow a digit — and never over the ribbon.
fn gutter_marks(
    bookmark: bool,
    breakpoint: Option<BreakpointMark>,
    x: f32,
    y: f32,
    lh: f32,
    room: f32,
) -> Vec<GutterMark> {
    let mut marks = Vec::new();
    if bookmark {
        let height = (lh * 0.7).clamp(1.0, lh);
        marks.push(GutterMark {
            bounds: Rectangle {
                x: x + BOOKMARK_X,
                y: y + (lh - height) / 2.0,
                width: BOOKMARK_RIBBON_W,
                height,
            },
            radius: 0.0,
            color: theme::accent(),
            filled: true,
            ribbon: true,
            play: false,
        });
    }
    if let Some(bp) = breakpoint {
        // Right of the ribbon, and short of the numbers, in one column for
        // the whole file: smaller where a file's numbers are long (five
        // digits left 13 px). Past what even that leaves, a line with no
        // ribbon has its dot where the ribbon would be, off the digits.
        let lead = BOOKMARK_X + BOOKMARK_RIBBON_W + 1.0;
        let full = (lh * 0.55).min(9.0);
        let fits = room - lead - 0.5;
        let d = if fits < full && fits >= 4.0 {
            fits
        } else {
            full
        };
        let column = ((room - d) / 2.0).max(lead);
        let at = if column + d <= room || bookmark {
            column
        } else {
            ((room - d) / 2.0).max(GIT_BAR_W + 0.5)
        };
        marks.push(GutterMark {
            bounds: Rectangle {
                x: x + at,
                y: y + (lh - d) / 2.0,
                width: d,
                height: d,
            },
            radius: if bp.conditional { 2.0 } else { d / 2.0 },
            color: if bp.conditional {
                theme::warning()
            } else {
                theme::danger()
            },
            filled: !bp.refused,
            ribbon: false,
            play: false,
        });
    }
    marks
}

/// A bookmark's ribbon in `color`, notched at its foot, stretched to the
/// box it is drawn in.
fn ribbon_handle(color: Color) -> iced::advanced::svg::Handle {
    let u = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    let fill = format!("#{:02x}{:02x}{:02x}", u(color.r), u(color.g), u(color.b));
    let doc = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 4 10' preserveAspectRatio='none'>\
         <path d='M0 0H4V10L2 7.6L0 10Z' fill='{fill}' fill-opacity='{}'/></svg>",
        color.a
    );
    iced::advanced::svg::Handle::from_memory(doc.into_bytes())
}

/// A line's gutter marks ([`gutter_marks`]), and where the pointer is over
/// its gutter (`hovered`) with no breakpoint set there, the one a click
/// would set: its dot, faint. With nothing shown before it was set,
/// click-to-set was found only by chance. A line something runs from
/// (`run`, no breakpoint there) has its ▶ in the dot's place instead, lit
/// fully under the pointer.
#[allow(clippy::too_many_arguments)]
fn line_marks(
    bookmark: bool,
    breakpoint: Option<BreakpointMark>,
    run: bool,
    hovered: bool,
    x: f32,
    y: f32,
    lh: f32,
    room: f32,
) -> Vec<GutterMark> {
    let ghost = hovered && breakpoint.is_none() && !run;
    let shown = breakpoint.or((ghost || run).then_some(BreakpointMark {
        conditional: false,
        refused: false,
    }));
    let mut marks = gutter_marks(bookmark, shown, x, y, lh, room);
    if let Some(dot) = marks.last_mut().filter(|m| !m.ribbon) {
        if run && breakpoint.is_none() {
            // A triangle a little taller than the dot, on its centre line.
            let h = (dot.bounds.height * 1.2).min(lh);
            dot.bounds = Rectangle {
                y: dot.bounds.y - (h - dot.bounds.height) / 2.0,
                height: h,
                ..dot.bounds
            };
            dot.play = true;
            dot.color = theme::with_alpha(theme::success(), if hovered { 1.0 } else { 0.75 });
        } else if ghost {
            dot.color = theme::with_alpha(dot.color, 0.35);
        }
    }
    marks
}

/// A ▶ in `color`, stretched to the box it is drawn in.
fn play_handle(color: Color) -> iced::advanced::svg::Handle {
    let u = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    let fill = format!("#{:02x}{:02x}{:02x}", u(color.r), u(color.g), u(color.b));
    let doc = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 10 12' preserveAspectRatio='none'>\
         <path d='M1 0.6L9.4 6L1 11.4Z' fill='{fill}' fill-opacity='{}' stroke='{fill}' \
         stroke-opacity='{}' stroke-width='1.2' stroke-linejoin='round'/></svg>",
        color.a, color.a
    );
    iced::advanced::svg::Handle::from_memory(doc.into_bytes())
}

/// The box a text the code view draws is clipped to: its own, `width`
/// across and a row `lh` tall from `(x, y)`. Never the whole viewport: the
/// software renderer masks a text to its layer only when the box it is
/// given leaves the layer, so the numbers of rows above the viewport, each
/// given the viewport, were drawn over the header above the code.
fn text_box(x: f32, y: f32, width: f32, lh: f32) -> Rectangle {
    Rectangle {
        x,
        y,
        width,
        height: lh,
    }
}

impl<Message> CodeView<'_, Message> {
    /// The minimap over `band`: the code view laid out over `bounds`, seen
    /// through `viewport`, rows `lh` tall.
    fn draw_minimap<R: renderer::Renderer>(
        &self,
        renderer: &mut R,
        band: Rectangle,
        bounds: Rectangle,
        viewport: &Rectangle,
        lh: f32,
    ) {
        {
            let total = self.row_count().max(1);
            renderer.fill_quad(
                renderer::Quad {
                    bounds: band,
                    ..renderer::Quad::default()
                },
                theme::bg(),
            );

            let max_bar = band.width - 6.0;
            let row_px = band.height / total as f32;
            let layout = minimap_rows(row_px);
            let mut row = 0;
            while row < total {
                let line = self.line_at_row(row).unwrap_or(0);
                // Bars saturate at the band's width, so a line is only counted
                // as far as the widest bar could show.
                let len = self.line_cols_upto(line, 4 * MINIMAP_FULL_COLS as usize);
                if len > 0 {
                    let indent = self.line_indent(line).min(len);
                    let y = band.y + row as f32 / total as f32 * band.height;
                    let x = band.x + 3.0 + (indent as f32 / MINIMAP_FULL_COLS) * max_bar;
                    let content = (len - indent) as f32 / MINIMAP_FULL_COLS * max_bar;
                    let right = band.x + 3.0 + max_bar;
                    let w = content.clamp(1.0, (right - x).max(1.0));
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: Rectangle {
                                x,
                                y,
                                width: w,
                                height: layout.bar_h,
                            },
                            ..renderer::Quad::default()
                        },
                        theme::with_alpha(self.line_minimap_color(line), 0.4),
                    );
                }
                row += layout.step;
            }

            // Visible-range indicator: the rows of the file in view, and
            // no more. Scrolled on past the last line the view holds fewer
            // of them; drawn a view tall all the same, the box ran out under
            // the band's foot, a sliver of it left.
            let rows = total as f32;
            let first_row = ((viewport.y - bounds.y) / lh).clamp(0.0, rows);
            let last_row = (first_row + viewport.height / lh).min(rows);
            let ih = (((last_row - first_row) / rows) * band.height)
                .max(6.0)
                .min(band.height);
            let iy = (band.y + (first_row / rows) * band.height).min(band.y + band.height - ih);
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: band.x + 1.0,
                        y: iy,
                        width: band.width - 2.0,
                        height: ih,
                    },
                    border: iced::Border {
                        radius: 3.0.into(),
                        ..iced::Border::default()
                    },
                    ..renderer::Quad::default()
                },
                theme::with_alpha(theme::fg(), 0.07),
            );
        }
    }
}

/// How the minimap samples a file whose rows are `row_px` pixels tall in it:
/// every `step`-th row, each bar `bar_h` tall. Bars sit at least 2px apart
/// with a gap between them, so a long file reads as lines rather than a
/// solid block.
#[derive(Debug, Clone, Copy, PartialEq)]
struct MinimapRows {
    step: usize,
    bar_h: f32,
}

fn minimap_rows(row_px: f32) -> MinimapRows {
    let step = (2.0 / row_px.max(f32::MIN_POSITIVE)).ceil().max(1.0) as usize;
    let pitch = row_px * step as f32;
    MinimapRows {
        step,
        bar_h: (pitch * 0.6).max(1.0),
    }
}

impl<Message> CodeView<'_, Message> {
    /// Display-column range `[start, end)` of the identifier under `col` on
    /// `line`, or `None` when `col` is not on an identifier character.
    fn word_at(&self, line: usize, col: usize) -> Option<(usize, usize)> {
        word_range_at(self.lines, line, col)
    }

    /// The extent, from the text origin, of source columns `[c0, c1)` of line
    /// `i` — to the end of the line's text when `c1` is `None`: mapped
    /// through the spliced chips, then through the column map to the
    /// graphemes the paragraph measures by, glyph by glyph where the line is
    /// drawn in bidi order (`Shaped::span_x`).
    fn cols_x<P: text::Paragraph>(
        &self,
        i: usize,
        shaped: Option<&Shaped<P>>,
        cw: f32,
        c0: usize,
        c1: Option<usize>,
    ) -> (f32, f32) {
        let s0 = self.spliced_col(i, c0, true);
        match shaped {
            Some(s) => {
                let s1 = c1.map_or(s.map.chars.max(s0), |c| self.spliced_col(i, c, false));
                s.span_x(s0, s1, cw)
            }
            None => {
                let x0 = s0 as f32 * cw;
                let x1 = c1.map_or(x0, |c| self.spliced_col(i, c, false) as f32 * cw);
                (x0, x1)
            }
        }
    }

    /// Horizontal span `(x0, x1)` (relative to the text origin) of the selection
    /// on line `i`, or `None` when the line is outside the selection.
    /// `cols_x` maps source columns `[c0, c1)` — to the line's end for `None` —
    /// to their glyph-accurate extent ([`Self::cols_x`]).
    fn selection_span<P: text::Paragraph>(
        &self,
        i: usize,
        shaped: Option<&Shaped<P>>,
        char_width: f32,
        cols_x: &impl Fn(usize, Option<usize>) -> (f32, f32),
    ) -> Option<(f32, f32)> {
        let ((sl, sc), (el, ec)) = self.selection?;
        if i < sl || i > el {
            return None;
        }
        let line_end = shaped.map_or(0.0, |s| s.paragraph.min_bounds().width);
        // Continuation lines extend to the text end, with a small sliver so
        // selected empty lines are still visible.
        let to_end = line_end.max(char_width * 0.5);
        let (x0, x1) = match (i == sl, i == el) {
            (true, true) => cols_x(sc, Some(ec)),
            (true, false) => (cols_x(sc, None).0, to_end),
            // Ending at the line's start selects none of it: not even a
            // chip anchored there, which the range's left edge counts in.
            (false, true) if ec == 0 => (0.0, 0.0),
            (false, true) => (0.0, cols_x(0, Some(ec)).1),
            (false, false) => (0.0, to_end),
        };
        Some((x0, x1.max(x0)))
    }

    /// Resolve a widget-local point to a (line, display column), glyph-accurate:
    /// measured against the line's shaped paragraph — the cached one when the
    /// row is on screen (it always is for a click), else shaped on the spot —
    /// with the shaper's byte offset converted to a column and `rounding`
    /// deciding between the grapheme under the pointer and the nearest gap.
    fn hit<P: text::Paragraph<Font = Font> + Glyphs>(
        &self,
        state: &State<P>,
        point: Point,
        rounding: Rounding,
    ) -> Hit {
        let row = (point.y / self.line_height) as usize;
        // Past the last row (a drag released below the content): the last
        // row SHOWN, not the file's last line, which a collapsed fold at the
        // end hides — the caret then sat on a line nothing draws.
        let line = self
            .line_at_row(row)
            .or_else(|| self.line_at_row(self.row_count().saturating_sub(1)))
            .unwrap_or(self.lines.len().saturating_sub(1));
        let gutter_px = gutter_width(state.char_width, self.font_size);
        let text_x = point.x - gutter_px;
        if text_x <= 0.0 || self.lines.get(line).is_none() {
            return (line, 0);
        }
        let cache = state.cache.borrow();
        let spliced = match self
            .line_at_row(row)
            .and_then(|_| cache.get(self.cache_key(), row))
        {
            Some(shaped) => shaped.column_at(text_x, self.line_height, rounding),
            None => self
                .shape::<P>(line)
                .column_at(text_x, self.line_height, rounding),
        };
        // The paragraph has inlay chips spliced in; map the visual column back
        // to the source column every Hit consumer expects.
        (line, self.unspliced_col(line, spliced))
    }

    /// The top left corner, in the view, of the word the pointer is on at
    /// `point`: the one that starts at `word`, its line and column. Of a word
    /// so long that its start is far from the pointer, the pointer's own place
    /// along the line.
    fn word_corner<P: text::Paragraph<Font = Font> + Glyphs>(
        &self,
        state: &State<P>,
        point: Point,
        word: Hit,
    ) -> Point {
        let (line, from) = word;
        let row = (point.y / self.line_height) as usize;
        let (from, to) = self.word_at(line, from).unwrap_or((from, from + 1));
        let (from, to) = (
            self.spliced_col(line, from, true),
            self.spliced_col(line, to, false),
        );
        let cache = state.cache.borrow();
        let shown = self.line_at_row(row).filter(|&shown| shown == line);
        let left = match shown.and_then(|_| cache.get(self.cache_key(), row)) {
            Some(shaped) => shaped.span_x(from, to, state.char_width).0,
            None => self.shape::<P>(line).span_x(from, to, state.char_width).0,
        };
        let x = gutter_width(state.char_width, self.font_size) + left;
        let x = if point.x - x > FAR { point.x } else { x };
        Point::new(x, row as f32 * self.line_height)
    }
}

impl<Message> CodeView<'_, Message> {
    /// Where the code a drag can reach ends, right and top: left of the
    /// minimap, and under the lines pinned over the code.
    fn drag_edges(&self, bounds: Rectangle, viewport: &Rectangle) -> (f32, f32) {
        let right = self
            .minimap_band(viewport)
            .map_or(viewport.x + viewport.width, |band| band.x);
        let top = self
            .sticky_band_bottom(bounds, *viewport)
            .unwrap_or(viewport.y);
        (right, top)
    }

    /// The line at display `row`, or the last one shown.
    fn line_at_or_last(&self, row: usize) -> usize {
        self.line_at_row(row)
            .or_else(|| self.line_at_row(self.row_count().saturating_sub(1)))
            .unwrap_or(self.lines.len().saturating_sub(1))
    }

    /// Where a selection dragged to `drag` ends: at the character nearest
    /// the pointer. Above the code in view it takes the first line there
    /// whole, and below it the last one — the file's own last too, the
    /// pointer in the blank after it.
    fn drag_hit<P: text::Paragraph<Font = Font> + Glyphs>(
        &self,
        state: &State<P>,
        drag: Drag,
        bounds: Rectangle,
        viewport: &Rectangle,
    ) -> Hit {
        let at = viewport.position() + drag.at;
        let (right, top) = self.drag_edges(bounds, viewport);
        let row = |y: f32| ((y - bounds.y).max(0.0) / self.line_height) as usize;
        if at.y < top {
            return (self.line_at_or_last(row(top)), 0);
        }
        // The last row with any of it in view.
        let foot = viewport.y + viewport.height;
        if at.y >= foot || at.y >= bounds.y + bounds.height {
            let line = self.line_at_or_last(row(foot - 1.0));
            let end = self
                .lines
                .get(line)
                .map_or(0, |l| display_cols(l, usize::MAX));
            return (line, end);
        }
        let x = at.x.clamp(viewport.x, right.max(viewport.x));
        let point = Point::new((x - bounds.x).max(0.0), at.y - bounds.y);
        self.hit(state, point, Rounding::Nearest)
    }

    /// Where the line a drag is on ends, from the code's left edge.
    fn drag_line_end<P: text::Paragraph<Font = Font> + Glyphs>(
        &self,
        state: &State<P>,
        drag: Drag,
        bounds: Rectangle,
        viewport: &Rectangle,
    ) -> f32 {
        let at = viewport.position() + drag.at;
        let row = ((at.y - bounds.y).max(0.0) / self.line_height) as usize;
        let Some(line) = self.line_at_row(row) else {
            return 0.0;
        };
        let end = |shaped: &Shaped<P>| {
            let chars = shaped.map.chars;
            shaped.boundary_x(chars, true, state.char_width)
        };
        let cache = state.cache.borrow();
        let width = match cache.get(self.cache_key(), row) {
            Some(shaped) => end(shaped),
            None => end(&self.shape::<P>(line)),
        };
        // And the caret's room after it.
        gutter_width(state.char_width, self.font_size) + width + state.char_width
    }

    /// How fast the view goes after a drag past its edge, in pixels a
    /// second: not at all with the pointer inside, or nothing more that way.
    fn drag_pull<P: text::Paragraph<Font = Font> + Glyphs>(
        &self,
        state: &State<P>,
        drag: Drag,
        bounds: Rectangle,
        viewport: &Rectangle,
    ) -> Vector {
        let at = viewport.position() + drag.at;
        let (right, top) = self.drag_edges(bounds, viewport);
        let foot = viewport.y + viewport.height;
        let speed = |past: f32| {
            let (least, most) = DRAG_SCROLL_LINES;
            let pace = past.abs() * DRAG_SCROLL_GAIN;
            past.signum() * pace.clamp(least * self.line_height, most * self.line_height)
        };
        if at.y < top && viewport.y > bounds.y {
            return Vector::new(0.0, speed(at.y - top));
        }
        if at.y >= foot && bounds.y + bounds.height > foot {
            return Vector::new(0.0, speed(at.y - foot));
        }
        // Along the line it is on, while there is more of it.
        if at.y >= top && at.y < foot {
            if at.x < viewport.x && viewport.x > bounds.x {
                return Vector::new(speed(at.x - viewport.x), 0.0);
            }
            if at.x > right && bounds.x + self.drag_line_end(state, drag, bounds, viewport) > right
            {
                return Vector::new(speed(at.x - right), 0.0);
            }
        }
        Vector::ZERO
    }
}

/// Where the pointer is, relative to the code view at `bounds`, for a
/// press: over the view, or in the blank the view's `viewport` holds right
/// of it or below it. The view is as wide as its longest line and as tall
/// as its lines, so in a file of short lines a click right of them, or
/// below the last, fell outside it and did nothing; every editor puts the
/// caret at that line's end (or on the last line) instead, which is where
/// [`CodeView::hit`] puts it.
fn text_point(cursor: mouse::Cursor, bounds: Rectangle, viewport: &Rectangle) -> Option<Point> {
    let p = cursor.position()?;
    let past = viewport.contains(p) && p.x >= bounds.x && p.y >= bounds.y;
    (bounds.contains(p) || past).then(|| Point::new(p.x - bounds.x, p.y - bounds.y))
}

/// Columns a string of annotation text occupies at one monospace advance per
/// column, counting non-ASCII characters double (CJK and emoji are about two
/// advances wide) — an estimate that errs on the reachable side.
fn estimated_cols(s: &str) -> usize {
    s.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum()
}

/// Drop font faces that shape to non-finite advances from the global font
/// database, once, before the code view first shapes anything.
///
/// cosmic-text's monospace fallback prefers any face flagged monospaced that
/// covers a script, and on macOS the system's "GB18030 Bitmap" is such a face
/// for Han: it has no usable metrics, so every CJK glyph in the code view got
/// an INFINITE advance — the rest of the line was drawn at infinity, the
/// paragraph's width was `inf`, and every hit test on it answered column 0.
/// With the face gone the fallback reaches the platform CJK font (PingFang,
/// Hiragino). The probe is generic — any face that yields a non-finite advance
/// for a sample of scripts is removed ([`broken_faces`]) — and cheap: one
/// shaping pass, once.
///
/// Candidates are enumerated from the database on every fallback query
/// (`db_mut` clears the match cache), so removal holds even for a face that
/// was already loaded. The code view calls this before its first measurement
/// and shaping ([`measure_char_width`], `shape`).
///
/// Coupled to the text stack's internals: iced's global `font_system()` wraps
/// a cosmic-text (0.15) `FontSystem`, whose `raw()` database is edited in
/// place. Re-check on an iced or cosmic-text upgrade;
/// `the_probe_keeps_the_primary_monospace_face` exercises the whole path on
/// the machine's real fonts.
pub fn ensure_usable_fonts() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        use iced::advanced::graphics::text::font_system;
        let mut guard = match font_system().write() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        remove_broken_faces(guard.raw());
    });
}

/// The probe behind [`ensure_usable_fonts`], on any font system.
fn remove_broken_faces(raw: &mut iced::advanced::graphics::text::cosmic_text::FontSystem) {
    use iced::advanced::graphics::text::cosmic_text as ct;
    const SAMPLE: &str = "日本語 ひらがな カタカナ 한국어 Русский Ελληνικά עברית \
                          العربية हिन्दी ไทย → ─ ✓ …";
    // Each round removes the faces that failed; the next round shapes
    // again to see what the fallback picks instead. Bounded, because a
    // system could in principle ship several broken faces per script.
    for _ in 0..8 {
        let mut buffer = ct::Buffer::new(raw, ct::Metrics::new(13.0, 20.0));
        // One unwrapped line, like a code line: every glyph of the sample is
        // shaped in each round. Wrapped, an infinite advance pushed the rest
        // of the sample onto lines past the buffer's height, unexamined.
        buffer.set_wrap(raw, ct::Wrap::None);
        buffer.set_size(raw, Some(LINE_LAYOUT_WIDTH), Some(40.0));
        let attrs = ct::Attrs::new().family(ct::Family::Monospace);
        buffer.set_text(raw, SAMPLE, &attrs, ct::Shaping::Advanced, None);
        buffer.shape_until_scroll(raw, false);
        let broken = broken_faces(
            buffer
                .layout_runs()
                .flat_map(|run| run.glyphs.iter())
                .map(|g| (g.font_id, g.w)),
        );
        if broken.is_empty() {
            break;
        }
        let db = raw.db_mut();
        for id in broken {
            db.remove_face(id);
        }
    }
}

/// The faces, among `(face, advance)` per shaped glyph, that gave a glyph a
/// non-finite ADVANCE. Only the advance indicts a face: a glyph's x is where
/// the glyphs before it ended, so after one broken glyph every later glyph's
/// x is infinite too — the primary monospace face's own spaces between the
/// sample's words included, and judging by x removed that face along with
/// the broken one, leaving the whole code view in a fallback font.
fn broken_faces<Id: Ord + Copy>(glyphs: impl IntoIterator<Item = (Id, f32)>) -> Vec<Id> {
    let mut broken: Vec<Id> = glyphs
        .into_iter()
        .filter(|(_, advance)| !advance.is_finite())
        .map(|(face, _)| face)
        .collect();
    broken.sort();
    broken.dedup();
    broken
}

/// How wide a character of the code's face is at `font_size`: for what is
/// set out by its columns outside this view.
pub(crate) fn char_width(font_size: f32) -> f32 {
    thread_local! {
        static LAST: Cell<(f32, f32)> = const { Cell::new((0.0, 0.0)) };
    }
    LAST.with(|last| {
        if last.get().0 != font_size {
            last.set((font_size, measure_char_width::<iced::Renderer>(font_size)));
        }
        last.get().1
    })
}

/// Measure the advance width of one monospace glyph at `font_size`.
/// Paragraph shaping is done by the associated type, so no renderer instance
/// is needed — the type parameter only selects the paragraph implementation.
fn measure_char_width<Renderer>(font_size: f32) -> f32
where
    Renderer: text::Renderer<Font = Font>,
{
    ensure_usable_fonts();
    let sample = Plain::<Renderer::Paragraph>::new(Text {
        content: "0".to_string(),
        bounds: Size::INFINITE,
        size: font_size.into(),
        line_height: text::LineHeight::Absolute(font_size.into()),
        font: crate::fonts::CODE,
        align_x: text::Alignment::Left,
        align_y: iced::alignment::Vertical::Top,
        shaping: text::Shaping::Basic,
        wrapping: text::Wrapping::None,
    });
    let w = sample.min_bounds().width;
    if w > 0.0 { w } else { font_size * 0.6 }
}

impl<'a, Message: 'a> From<CodeView<'a, Message>> for Element<'a, Message> {
    fn from(view: CodeView<'a, Message>) -> Self {
        Self::new(view)
    }
}

/// How many of a file's first lines [`indent_step`] reads.
const INDENT_SAMPLE_LINES: usize = 2000;
/// How far a blank line looks for code above and below it
/// ([`guide_indent`]).
const GUIDE_BLANK_REACH: usize = 64;

/// The columns one level of indentation takes in a file, from the indents
/// of its lines (`None` for a blank one): the step its indent most often
/// grows by from one line of code to the next — 2 in a file indented by
/// two, where guides every 4 columns marked every other level. 4 when
/// nothing is indented.
pub(crate) fn indent_step(indents: impl Iterator<Item = Option<usize>>) -> usize {
    let mut grew_by = [0usize; 9];
    let mut prev: Option<usize> = None;
    for ind in indents.flatten() {
        if let Some(p) = prev
            && ind > p
            && ind - p < grew_by.len()
        {
            grew_by[ind - p] += 1;
        }
        prev = Some(ind);
    }
    // A step of one is alignment (a continued argument), not a level.
    (2..grew_by.len())
        .filter(|&s| grew_by[s] > 0)
        .max_by_key(|&s| (grew_by[s], std::cmp::Reverse(s)))
        .unwrap_or(4)
}

/// The indent line `i`'s guides stop at: its own, or for a blank line the
/// block it sits in — the lesser of the code above and below it — so the
/// guides run through a blank line in a function rather than break at it.
pub(crate) fn guide_indent(
    indent_of: impl Fn(usize) -> Option<usize>,
    i: usize,
    len: usize,
) -> usize {
    if let Some(ind) = indent_of(i) {
        return ind;
    }
    let above = (i.saturating_sub(GUIDE_BLANK_REACH)..i)
        .rev()
        .find_map(&indent_of);
    let below = (i + 1..len.min(i + 1 + GUIDE_BLANK_REACH)).find_map(&indent_of);
    match (above, below) {
        (Some(a), Some(b)) => a.min(b),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {

    /// A file indented by two has a guide at every level; one indented
    /// by four, every four columns; alignment by one is not a level.
    #[test]
    fn the_indent_step_is_the_files_own() {
        let step = |lines: &[Option<usize>]| super::indent_step(lines.iter().copied());
        assert_eq!(step(&[Some(0), Some(2), Some(4), Some(2), Some(0)]), 2);
        assert_eq!(step(&[Some(0), Some(4), None, Some(8), Some(4)]), 4);
        assert_eq!(step(&[Some(0), Some(4), Some(5), Some(4), Some(8)]), 4);
        assert_eq!(step(&[Some(0), Some(0)]), 4, "nothing indented");
        assert_eq!(step(&[]), 4);
    }

    /// A blank line in a block keeps the block's guides; one between two
    /// top-level definitions has none; code keeps its own indent.
    #[test]
    fn a_blank_line_carries_its_blocks_guides() {
        // def f():      0
        //     a = 1     4
        //               blank, in f
        //     return a  4
        //               blank, between f and g
        // def g():      0
        let lines = [Some(0), Some(4), None, Some(4), None, Some(0)];
        let at = |i| super::guide_indent(|l| lines.get(l).copied().flatten(), i, lines.len());
        assert_eq!(at(1), 4);
        assert_eq!(at(2), 4);
        assert_eq!(at(4), 0);
        assert_eq!(at(5), 0);
        // Its guides: one, at column 0 — the first level is drawn too.
        assert_eq!((0..at(2)).step_by(4).collect::<Vec<_>>(), [0]);
    }

    /// The gutter shows, faintly, the breakpoint a click there would set —
    /// only where none is set, and not over a bookmark's ribbon.
    #[test]
    fn a_hovered_gutter_shows_the_breakpoint_a_click_would_set() {
        use super::{BreakpointMark, line_marks};
        let set = BreakpointMark {
            conditional: false,
            refused: false,
        };
        assert!(line_marks(false, None, false, false, 0.0, 0.0, 20.0, 0.0).is_empty());
        let ghost = line_marks(false, None, false, true, 0.0, 0.0, 20.0, 0.0);
        assert_eq!(ghost.len(), 1, "the dot a click would set");
        assert!(ghost[0].color.a < 0.5 && ghost[0].filled, "{ghost:?}");
        let real = line_marks(false, Some(set), false, true, 0.0, 0.0, 20.0, 0.0);
        assert_eq!(real.len(), 1);
        assert_eq!(
            real[0].color.a, 1.0,
            "a set breakpoint is not faint: {real:?}"
        );
        assert_eq!(real[0].bounds, ghost[0].bounds, "where it would be set");
        // With a bookmark: its ribbon as it is, the faint dot beside it.
        let both = line_marks(true, None, false, true, 0.0, 0.0, 20.0, 0.0);
        assert_eq!(both.len(), 2);
        assert_eq!(both[0].color.a, 1.0, "the ribbon is not faint");
        assert!(both[1].color.a < 0.5);
    }

    /// A line something runs from has its ▶ where the breakpoint's dot
    /// goes — always, brighter under the pointer, and no faint dot over it:
    /// a click there offers Run and Debug. A breakpoint set there is drawn
    /// instead, as it is anywhere.
    #[test]
    fn a_runnable_line_has_its_play_mark_where_the_dot_goes() {
        use super::{BreakpointMark, line_marks};
        let dot = line_marks(false, None, false, true, 0.0, 0.0, 20.0, 0.0);
        let rest = line_marks(false, None, true, false, 0.0, 0.0, 20.0, 0.0);
        assert_eq!(rest.len(), 1);
        assert!(rest[0].play && !rest[0].ribbon, "{rest:?}");
        assert!(rest[0].color.a < 1.0, "quiet at rest");
        let lit = line_marks(false, None, true, true, 0.0, 0.0, 20.0, 0.0);
        assert!(
            lit[0].play && lit[0].color.a == 1.0,
            "lit under the pointer"
        );
        assert_eq!(lit[0].bounds.x, dot[0].bounds.x, "in the dot's column");
        let centre = |b: iced::Rectangle| b.y + b.height / 2.0;
        assert_eq!(centre(lit[0].bounds), centre(dot[0].bounds), "on its line");
        let set = BreakpointMark {
            conditional: false,
            refused: false,
        };
        let stopped = line_marks(false, Some(set), true, true, 0.0, 0.0, 20.0, 0.0);
        assert!(!stopped[0].play, "the breakpoint is drawn, not the ▶");
    }

    /// A bookmark and a conditional breakpoint each say so by a shape, not
    /// by a colour alone: the bookmark a notched ribbon at the gutter's edge
    /// (its line number tinted was all it had), the conditional breakpoint
    /// a rounded square beside the plain one's dot, a refused one a ring.
    /// And both on one line, side by side.
    #[test]
    fn gutter_marks_are_shapes_not_only_colours() {
        use super::{BreakpointMark, gutter_marks};
        let plain = BreakpointMark {
            conditional: false,
            refused: false,
        };
        assert!(gutter_marks(false, None, 0.0, 0.0, 20.0, 0.0).is_empty());
        let ribbon = gutter_marks(true, None, 0.0, 0.0, 20.0, 0.0);
        assert_eq!(ribbon.len(), 1, "a bookmark has a mark of its own");
        assert!(
            ribbon[0].bounds.height > ribbon[0].bounds.width * 3.0,
            "a ribbon"
        );
        assert!(
            ribbon[0].bounds.x >= super::GIT_BAR_W,
            "beside the git change bar, not on it"
        );
        // A bookmark's notched shape, wide enough to read as one: a bar of
        // 2.5 px was taken for the caret's line or a change's bar.
        assert!(ribbon[0].ribbon, "notched, as a bookmark is");
        assert!(ribbon[0].bounds.width >= 4.0, "{:?}", ribbon[0]);
        // A file of five-digit line numbers leaves 13.5 px left of them:
        // the dot keeps to it, clear of the ribbon.
        let tight = gutter_marks(
            true,
            Some(BreakpointMark {
                conditional: false,
                refused: false,
            }),
            0.0,
            0.0,
            20.0,
            13.5,
        );
        let (ribbon, dot) = (tight[0].bounds, tight[1].bounds);
        assert!(dot.x + dot.width <= 13.5, "over the numbers: {dot:?}");
        assert!(dot.x >= ribbon.x + ribbon.width, "over the ribbon: {dot:?}");
        let dot = gutter_marks(false, Some(plain), 0.0, 0.0, 20.0, 0.0)[0];
        let square = gutter_marks(
            false,
            Some(BreakpointMark {
                conditional: true,
                ..plain
            }),
            0.0,
            0.0,
            20.0,
            0.0,
        )[0];
        assert!(dot.radius >= dot.bounds.width / 2.0 - 0.01, "round");
        assert!(square.radius < square.bounds.width / 3.0, "squared off");
        let ring = gutter_marks(
            false,
            Some(BreakpointMark {
                refused: true,
                ..plain
            }),
            0.0,
            0.0,
            20.0,
            0.0,
        )[0];
        assert!(dot.filled && !ring.filled);
        assert!(!dot.ribbon && !square.ribbon && !ring.ribbon);
        let both = gutter_marks(true, Some(plain), 0.0, 0.0, 20.0, 0.0);
        assert_eq!(both.len(), 2);
        assert!(
            both[1].bounds.x >= both[0].bounds.x + both[0].bounds.width,
            "side by side: {both:?}"
        );
        // With room before the numbers, the dot sits in its middle; with
        // little, it still keeps off the ribbon.
        let centred = gutter_marks(true, Some(plain), 10.0, 0.0, 20.0, 30.0)[1];
        let mid = centred.bounds.x + centred.bounds.width / 2.0;
        assert!((mid - 25.0).abs() < 0.01, "{centred:?}");
        let tight = gutter_marks(true, Some(plain), 0.0, 0.0, 20.0, 6.0);
        assert!(
            tight[1].bounds.x >= tight[0].bounds.x + tight[0].bounds.width,
            "{tight:?}"
        );
    }

    /// The minimap draws bars at least 2px apart with a gap between them —
    /// a long file used to fill the band solid — and a short file's rows
    /// each get their own bar.
    #[test]
    fn minimap_bars_keep_a_gap_between_them() {
        // A long file: half a pixel a row; every fourth row, 1.2px bars.
        let dense = super::minimap_rows(0.5);
        assert_eq!(dense.step, 4);
        assert!((dense.bar_h - 1.2).abs() < 1e-4, "{dense:?}");
        // 1.75px a row (400 lines in 700px): every other row.
        let medium = super::minimap_rows(1.75);
        assert_eq!(medium.step, 2);
        assert!(medium.bar_h < 1.75 * 2.0 - 1.0, "a gap: {medium:?}");
        // A short file: each row its own bar, with a gap below it.
        let sparse = super::minimap_rows(6.0);
        assert_eq!(sparse.step, 1);
        assert!(sparse.bar_h < 6.0, "{sparse:?}");
        // Never thinner than a pixel.
        assert!(super::minimap_rows(0.01).bar_h >= 1.0);
    }
    use super::{ColMap, ident_range};

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    #[test]
    fn word_bounds_finds_identifier() {
        // "    let origin = 1;" — 'o' of origin is at column 8.
        let c = chars("    let origin = 1;");
        assert_eq!(ident_range(&c, 8), Some((8, 14))); // "origin"
        assert_eq!(ident_range(&c, 11), Some((8, 14))); // mid-word
        assert_eq!(ident_range(&c, 4), Some((4, 7))); // "let"
    }

    #[test]
    fn word_bounds_none_on_whitespace_or_punct() {
        let c = chars("a + b");
        assert_eq!(ident_range(&c, 1), None); // space
        assert_eq!(ident_range(&c, 2), None); // '+'
        assert_eq!(ident_range(&c, 99), None); // past end
    }

    #[test]
    fn word_bounds_includes_underscore_and_digits() {
        let c = chars("foo_bar2");
        assert_eq!(ident_range(&c, 0), Some((0, 8)));
    }

    /// Each row finds exactly its own highlights (given in any order) and its
    /// find matches, with the current match marked, without scanning the
    /// whole list — and the find matches are borrowed, not copied per view.
    #[test]
    fn highlights_are_looked_up_per_line() {
        use super::{CodeView, Hl, HlKind};
        let lines = crate::highlight::plain_lines("a\nb\nc\nd\n");
        let hl = |line, kind| Hl {
            line,
            col0: 0,
            col1: 1,
            kind,
        };
        let matches = [(0, 0, 1), (1, 0, 2), (1, 4, 6), (3, 0, 1)];
        let cv: CodeView<'_, ()> = CodeView::new(
            &lines,
            1,
            13.0,
            20.0,
            iced::Color::WHITE,
            |_| (),
            |_| (),
            |_, _| (),
        )
        .highlights(vec![
            hl(3, HlKind::Occurrence),
            hl(1, HlKind::Bracket),
            hl(3, HlKind::DiagError),
        ])
        .find_matches(&matches, 2);
        let kinds = |line| {
            cv.highlights_on(line)
                .map(|h| (h.line, h.col0, h.kind))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            kinds(1),
            [
                (1, 0, HlKind::Bracket),
                (1, 0, HlKind::FindMatch),
                (1, 4, HlKind::FindCurrent)
            ]
        );
        // Caller order within a line is kept (stable sort).
        assert_eq!(
            kinds(3),
            [
                (3, 0, HlKind::Occurrence),
                (3, 0, HlKind::DiagError),
                (3, 0, HlKind::FindMatch)
            ]
        );
        assert_eq!(kinds(2), []);
    }

    /// The column map is the one place bytes, chars and graphemes meet:
    /// every conversion must agree with a direct count over the text.
    #[test]
    fn col_map_converts_bytes_chars_and_graphemes() {
        // a · 日 · — · e+U+0301 · 👨‍👩‍👧 (5 chars, one grapheme) · b
        let text = "a日—e\u{301}\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}b";
        let map = ColMap::new(text);
        let chars: Vec<(usize, char)> = text.char_indices().collect();
        assert_eq!(map.chars, chars.len());
        // Byte → char: every char's own byte offset, and the end.
        for (c, &(b, _)) in chars.iter().enumerate() {
            assert_eq!(map.char_of_byte(b), c, "byte {b}");
        }
        assert_eq!(map.char_of_byte(text.len()), chars.len());
        // Graphemes: a, 日, —, é (2 chars), the family (5 chars), b.
        assert_eq!(map.graphemes(), 6);
        let starts: Vec<usize> = (0..=6).map(|g| map.grapheme_start(g)).collect();
        assert_eq!(starts, [0, 1, 2, 3, 5, 10, 11]);
        // A char inside a cluster belongs to the cluster; it is no boundary.
        assert_eq!(map.grapheme_of_char(4), 3); // the combining acute
        assert_eq!(map.grapheme_of_char(7), 4); // inside the family
        assert!(!map.is_boundary(4) && !map.is_boundary(7));
        assert!(map.is_boundary(5) && map.is_boundary(10) && map.is_boundary(11));
        assert_eq!(map.grapheme_of_char(10), 5); // 'b'
        assert_eq!(map.grapheme_of_char(11), 6); // end
        // ASCII needs no table and is the identity.
        let ascii = ColMap::new("let x = 1;");
        assert!(ascii.table.is_none());
        assert_eq!(ascii.char_of_byte(4), 4);
        assert_eq!(ascii.grapheme_of_char(4), 4);
        assert_eq!(ascii.grapheme_start(4), 4);
    }
}

#[cfg(test)]
mod splice_tests {
    use super::CodeView;
    use crate::highlight::plain_lines;
    use std::collections::HashMap;

    #[derive(Debug, Clone)]
    enum Msg {}

    type Hints = HashMap<usize, Vec<(usize, String)>>;

    fn with_hints<'a>(
        lines: &'a [crate::highlight::HlLine],
        hints: &'a Hints,
    ) -> CodeView<'a, Msg> {
        CodeView::new(
            lines,
            80,
            13.0,
            20.0,
            iced::Color::WHITE,
            |_| unreachable!(),
            |_| unreachable!(),
            |_, _| unreachable!(),
        )
        .inlay_hints(hints, iced::Color::WHITE)
    }

    /// The visual↔source column mappings are inverses of each other: a click
    /// after an inlay chip must resolve to the source column the character
    /// actually has, and a hit inside a chip snaps to the chip's anchor.
    #[test]
    fn spliced_and_unspliced_are_inverses() {
        // "let point = origin();" with ": Point" chip after `point` (col 9)
        // and a "x:" chip before the call's argument position (col 19).
        let lines = plain_lines("let point = origin();");
        let hints: Hints = HashMap::from([(0, vec![(9, ": Point".into()), (19, "x:".into())])]);
        let cv = with_hints(&lines, &hints);

        for src_col in 0..25 {
            let visual = cv.spliced_col(0, src_col, true);
            assert_eq!(
                cv.unspliced_col(0, visual),
                src_col,
                "round-trip at source col {src_col}"
            );
        }
        // Columns before the first chip are identity.
        assert_eq!(cv.unspliced_col(0, 5), 5);
        // A hit inside the first chip (visual 9..16) snaps to its anchor.
        for inside in 10..16 {
            assert_eq!(cv.unspliced_col(0, inside), 9);
        }
        // Just past the first chip: visual 16 is source 9 (the char pushed
        // right by the 7-char label).
        assert_eq!(cv.unspliced_col(0, 16), 9);
        assert_eq!(cv.unspliced_col(0, 17), 10);

        // No hints on the line: identity both ways.
        let none: Hints = HashMap::from([(0, vec![])]);
        let plain = with_hints(&lines, &none);
        assert_eq!(plain.unspliced_col(0, 12), 12);
        assert_eq!(plain.spliced_col(0, 12, true), 12);
    }
}

#[cfg(test)]
mod scroll_tests {
    use super::CodeView;
    use crate::highlight::plain_lines;
    use iced::widget::scrollable::{self, Direction, Scrollbar};
    use iced::{Event, Fill, Point, mouse};

    #[derive(Debug, Clone)]
    enum Msg {
        Hit,
        Scrolled(scrollable::Viewport),
    }

    /// The minimap band keeps clear of the code's vertical scrollbar, which
    /// floats at the viewport's right edge and was drawn over it; and every
    /// line's end can be scrolled out from under the band, not only the
    /// caret line's blame.
    #[test]
    fn the_minimap_has_a_lane_of_its_own() {
        let src = (0..60)
            .map(|i| format!("let v{i} = {}", "x".repeat(300)))
            .collect::<Vec<_>>()
            .join("\n");
        let lines = plain_lines(&src);
        let max_cols = 320;
        let code = |minimap: bool| {
            let code = CodeView::new(
                &lines,
                max_cols,
                13.0,
                20.0,
                iced::Color::WHITE,
                |_| Msg::Hit,
                |_| Msg::Hit,
                |_, _| Msg::Hit,
            );
            if minimap {
                code.on_minimap(|_| Msg::Hit)
            } else {
                code
            }
        };
        let viewport = iced::Rectangle {
            x: 100.0,
            y: 50.0,
            width: 800.0,
            height: 600.0,
        };
        let band = code(true).minimap_band(&viewport).expect("a band");
        let scrollbar_left = viewport.x + viewport.width - 6.0;
        assert!(
            band.x + band.width <= scrollbar_left,
            "{band:?} under the scrollbar from {scrollbar_left}"
        );
        let width = |minimap: bool| {
            let elem: iced::Element<'_, Msg> = scrollable::Scrollable::new(code(minimap))
                .on_scroll(Msg::Scrolled)
                .direction(Direction::Both {
                    vertical: Scrollbar::new().width(6.0).scroller_width(6.0),
                    horizontal: Scrollbar::new().width(6.0).scroller_width(6.0),
                })
                .width(Fill)
                .height(Fill)
                .into();
            let mut sim = iced_test::simulator(elem);
            sim.point_at(Point::new(400.0, 300.0));
            let _ = sim.simulate([Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Pixels {
                    x: -10_000.0,
                    y: 0.0,
                },
            })]);
            sim.into_messages()
                .filter_map(|m| match m {
                    Msg::Scrolled(v) => Some(v.content_bounds().width),
                    _ => None,
                })
                .last()
                .unwrap_or(0.0)
        };
        let (plain, mapped) = (width(false), width(true));
        assert!(
            mapped >= plain + super::MINIMAP_WIDTH + super::MINIMAP_LANE,
            "a line's end stays under the band: {plain} vs {mapped}"
        );
    }

    /// Regression test for horizontal scrolling in the code view: a wheel
    /// event with an x delta over the scrollable must move the horizontal
    /// offset (the content is wider than the viewport).
    #[test]
    fn wheel_scrolls_horizontally() {
        let src = (0..200)
            .map(|i| format!("line{i} {}", "x".repeat(400)))
            .collect::<Vec<_>>()
            .join("\n");
        let lines = plain_lines(&src);
        let code = CodeView::new(
            &lines,
            410,
            13.0,
            20.0,
            iced::Color::WHITE,
            |_| Msg::Hit,
            |_| Msg::Hit,
            |_, _| Msg::Hit,
        );
        let elem: iced::Element<'_, Msg> = scrollable::Scrollable::new(code)
            .on_scroll(Msg::Scrolled)
            .direction(Direction::Both {
                vertical: Scrollbar::new().width(6.0).scroller_width(6.0),
                horizontal: Scrollbar::new().width(6.0).scroller_width(6.0),
            })
            .width(Fill)
            .height(Fill)
            .into();
        let mut sim = iced_test::simulator(elem);
        sim.point_at(Point::new(400.0, 300.0));
        let _ = sim.simulate([Event::Mouse(mouse::Event::WheelScrolled {
            delta: mouse::ScrollDelta::Pixels { x: -120.0, y: 0.0 },
        })]);
        let offsets: Vec<f32> = sim
            .into_messages()
            .filter_map(|m| match m {
                Msg::Scrolled(v) => Some(v.absolute_offset().x),
                _ => None,
            })
            .collect();
        assert!(
            offsets.last().copied().unwrap_or(0.0) > 0.0,
            "horizontal wheel did not scroll: {offsets:?}"
        );
    }

    /// The sticky band takes the presses on all of what it draws: down to
    /// the first row not hidden behind it. A press on its lower strip — the
    /// row scrolled part-way under the headers, hidden — went to that row.
    #[test]
    fn a_press_on_the_sticky_bands_lower_strip_is_its_own() {
        let src = (0..200)
            .map(|i| format!("line{i} {}", "x".repeat(60)))
            .collect::<Vec<_>>()
            .join("\n");
        let lines = plain_lines(&src);
        let presses = |y: f32| {
            let code = CodeView::new(
                &lines,
                70,
                13.0,
                20.0,
                iced::Color::WHITE,
                |_| Msg::Hit,
                |_| Msg::Hit,
                |_, _| Msg::Hit,
            )
            .sticky(vec![0]);
            let elem: iced::Element<'_, Msg> = scrollable::Scrollable::new(code)
                .on_scroll(Msg::Scrolled)
                .width(Fill)
                .height(Fill)
                .into();
            let mut sim = iced_test::simulator(elem);
            sim.point_at(Point::new(200.0, 200.0));
            // Ten and a half rows down: row 10 is half under the header.
            let _ = sim.simulate([Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Pixels { x: 0.0, y: -210.0 },
            })]);
            sim.point_at(Point::new(200.0, y));
            let _ = sim.simulate([
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            ]);
            sim.into_messages()
                .filter(|m| matches!(m, Msg::Hit))
                .count()
        };
        // The header, the hidden strip under it, and the first row shown.
        assert_eq!(presses(10.0), 0);
        assert_eq!(presses(25.0), 0, "the strip under the header is the band's");
        assert!(presses(45.0) > 0, "a shown row takes its press");
    }

    /// R4-19, the same defect one layer in: the blame annotation is drawn from
    /// the *inlay-spliced* paragraph's width, so a caret line carrying both a
    /// chip and the annotation needs room for both. The extent used to take the
    /// max of (line + chips) and (line + annotation), never their sum, so the
    /// last `chip` columns of the annotation were drawn outside the content
    /// width and could not be scrolled to.
    #[test]
    fn content_width_covers_blame_past_an_inlay_chip() {
        use std::collections::HashMap;
        let src = (0..50)
            .map(|i| format!("let v{i} = f()"))
            .collect::<Vec<_>>()
            .join("\n");
        let lines = plain_lines(&src);
        let max_cols = lines
            .iter()
            .map(|l| {
                l.spans
                    .iter()
                    .map(|(t, _)| t.chars().count())
                    .sum::<usize>()
            })
            .max()
            .unwrap_or(0);
        // Long enough that the content overflows the simulator viewport with and
        // without the chip, so both measurements are real content widths.
        let annotation = "rework the retry budget so a cold \
                          cache cannot stall the first request"
            .to_string();
        let chip = ": HashMap<String, Vec<u8>>".to_string();
        let width_of = |hints: &HashMap<usize, Vec<(usize, String)>>| -> f32 {
            let code = CodeView::new(
                &lines,
                max_cols,
                13.0,
                20.0,
                iced::Color::WHITE,
                |_| Msg::Hit,
                |_| Msg::Hit,
                |_, _| Msg::Hit,
            )
            .inlay_hints(hints, iced::Color::WHITE)
            .blame(Some((1, annotation.clone())));
            let elem: iced::Element<'_, Msg> = scrollable::Scrollable::new(code)
                .on_scroll(Msg::Scrolled)
                .direction(Direction::Both {
                    vertical: Scrollbar::new().width(6.0).scroller_width(6.0),
                    horizontal: Scrollbar::new().width(6.0).scroller_width(6.0),
                })
                .width(Fill)
                .height(Fill)
                .into();
            let mut sim = iced_test::simulator(elem);
            sim.point_at(Point::new(400.0, 300.0));
            let _ = sim.simulate([Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Pixels {
                    x: -10_000.0,
                    y: 0.0,
                },
            })]);
            sim.into_messages()
                .filter_map(|m| match m {
                    Msg::Scrolled(v) => Some(v.content_bounds().width),
                    _ => None,
                })
                .last()
                .unwrap_or(0.0)
        };

        let blame_only = width_of(&HashMap::new());
        let with_chip = width_of(&HashMap::from([(1, vec![(6usize, chip.clone())])]));
        // ~7.8px/char at this size; the chip is 26 chars, so the extent has to
        // grow by roughly 200px on top of the annotation's own width.
        assert!(
            with_chip > blame_only + chip.chars().count() as f32 * 5.0,
            "inlay chip did not widen the blame line's extent: \
             blame_only={blame_only}, with_chip={with_chip}"
        );
    }

    /// The other thing drawn past a line's end: a collapsed fold header shows a
    /// dim "⋯" one column out, in a two-column box. On the file's widest line
    /// that cue used to fall outside the content width entirely — it was never
    /// part of the extent at all, unlike the summary and blame arms.
    #[test]
    fn content_width_covers_the_collapsed_cue() {
        use std::collections::HashSet;
        let src = (0..50)
            .map(|i| format!("fn f{i}() {}", "x".repeat(200)))
            .collect::<Vec<_>>()
            .join("\n");
        let lines = plain_lines(&src);
        let max_cols = lines
            .iter()
            .map(|l| {
                l.spans
                    .iter()
                    .map(|(t, _)| t.chars().count())
                    .sum::<usize>()
            })
            .max()
            .unwrap_or(0);
        let headers: HashSet<usize> = HashSet::from([1]);
        let none: HashSet<usize> = HashSet::new();
        let one: HashSet<usize> = HashSet::from([1]);
        let width_of = |collapsed: &HashSet<usize>| -> f32 {
            let code = CodeView::new(
                &lines,
                max_cols,
                13.0,
                20.0,
                iced::Color::WHITE,
                |_| Msg::Hit,
                |_| Msg::Hit,
                |_, _| Msg::Hit,
            )
            .folds(None, &headers, collapsed);
            let elem: iced::Element<'_, Msg> = scrollable::Scrollable::new(code)
                .on_scroll(Msg::Scrolled)
                .direction(Direction::Both {
                    vertical: Scrollbar::new().width(6.0).scroller_width(6.0),
                    horizontal: Scrollbar::new().width(6.0).scroller_width(6.0),
                })
                .width(Fill)
                .height(Fill)
                .into();
            let mut sim = iced_test::simulator(elem);
            sim.point_at(Point::new(400.0, 300.0));
            let _ = sim.simulate([Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Pixels {
                    x: -10_000.0,
                    y: 0.0,
                },
            })]);
            sim.into_messages()
                .filter_map(|m| match m {
                    Msg::Scrolled(v) => Some(v.content_bounds().width),
                    _ => None,
                })
                .last()
                .unwrap_or(0.0)
        };

        let expanded = width_of(&none);
        let collapsed = width_of(&one);
        // The cue needs three columns (one gap plus its two-column box) past
        // its line; that line is one column shorter than the longest, so the
        // extent grows by two of them — whatever a column measures where
        // the test runs (the code face is tracked a little tighter than its
        // own spacing, and a runner's fallback face may be narrower).
        let column = super::measure_char_width::<iced::Renderer>(13.0);
        assert!(
            collapsed >= expanded + 2.0 * column - 0.5,
            "collapsed cue did not widen the scroll extent by two columns of \
             {column}: expanded={expanded}, collapsed={collapsed}"
        );
    }
}

/// Hit-testing on lines where display columns, bytes and graphemes diverge.
/// Every click is aimed at a glyph's real on-screen geometry — read off the
/// very paragraph the widget draws — and the reported column must be that
/// glyph's display column (not its byte offset, not the next column).
#[cfg(test)]
mod hit_tests {
    use super::{CodeView, Rounding, gutter_width, measure_char_width};
    use crate::highlight::plain_lines;
    use iced::advanced::text::Paragraph as _;
    use iced::{Event, Point, mouse};
    use unicode_segmentation::UnicodeSegmentation;

    type P = <iced::Renderer as iced::advanced::text::Renderer>::Paragraph;

    const FONT: f32 = 13.0;
    const LH: f32 = 20.0;

    #[derive(Debug, Clone, PartialEq)]
    enum Msg {
        Press(usize, usize),
        Drag(usize, usize),
        Context(usize, usize),
        Hover(usize, usize),
        Gutter(Option<usize>),
        HoverEnd,
    }

    fn view(lines: &[crate::highlight::HlLine]) -> CodeView<'_, Msg> {
        // (Loaded by another test half way through one of these, the code's
        // own faces moved every glyph from where it had been measured.)
        crate::fonts::load();
        // A generous width: before the first frame the extent is only the
        // column estimate, and these lines are wider than their columns.
        CodeView::new(
            lines,
            200,
            FONT,
            LH,
            iced::Color::WHITE,
            |(l, c)| Msg::Press(l, c),
            |(l, c)| Msg::Drag(l, c),
            |(l, c), _| Msg::Context(l, c),
        )
        .on_hover(|(l, c), _| Msg::Hover(l, c))
    }

    fn gutter() -> f32 {
        crate::fonts::load();
        gutter_width(measure_char_width::<iced::Renderer>(FONT), FONT)
    }

    /// A line holding a paragraph separator other than CR/LF, with text of
    /// the other direction after it, is shaped — not a panic in the shaper
    /// (the vendored cosmic-text's patch): a file name, a line of code or a
    /// peer's text could carry one, and the panic closed every window.
    #[test]
    fn a_line_with_a_paragraph_separator_is_shaped() {
        for sep in ['\u{1c}', '\u{1d}', '\u{1e}', '\u{85}', '\u{2029}'] {
            let src = format!("let a = 1;{sep}// \u{5d0}\u{5d1}\n\u{5d0}{sep}x\n");
            let lines = plain_lines(&src);
            let cv = view(&lines);
            for i in 0..lines.len() {
                let _ = cv.shape::<P>(i);
            }
            let label = format!("x{sep}\u{5d0}.md");
            let _ = P::with_text(iced::advanced::Text {
                content: label.as_str(),
                bounds: iced::Size::new(400.0, 40.0),
                size: iced::Pixels(FONT),
                line_height: iced::advanced::text::LineHeight::default(),
                font: crate::fonts::CODE,
                align_x: iced::advanced::text::Alignment::Default,
                align_y: iced::alignment::Vertical::Top,
                shaping: iced::advanced::text::Shaping::Advanced,
                wrapping: iced::advanced::text::Wrapping::None,
            });
        }
    }

    /// Per grapheme of a line: its first display column and its left/right x
    /// on screen (relative to the text origin).
    type Graphemes = Vec<(usize, f32, f32)>;

    /// Display text of each line and its grapheme geometry: where the shaper
    /// drew each grapheme, from its glyphs' advance boxes — not from
    /// `grapheme_position`, which counts a grapheme drawn as several glyphs (a
    /// ZWJ sequence the font does not join) as several.
    fn geometry(src: &str) -> Vec<(String, Graphemes)> {
        use super::Glyphs as _;
        let lines = plain_lines(src);
        let cv = view(&lines);
        (0..lines.len())
            .map(|i| {
                let text: String = lines[i].spans.iter().map(|(t, _)| t.as_str()).collect();
                let shaped = cv.shape::<P>(i);
                let glyphs = shaped.paragraph.glyphs().expect("the glyphs are readable");
                let mut col = 0;
                let mut out = Vec::new();
                for (at, grapheme) in text.grapheme_indices(false) {
                    let inside = at..at + grapheme.len();
                    let (x0, x1) = glyphs
                        .iter()
                        .filter(|g| inside.contains(&g.start))
                        .fold((f32::INFINITY, f32::NEG_INFINITY), |(l, r), g| {
                            (l.min(g.x), r.max(g.x + g.w))
                        });
                    out.push((col, x0, x1));
                    col += grapheme.chars().count();
                }
                (text, out)
            })
            .collect()
    }

    /// A click in the blank right of a short line puts the caret at that
    /// line's end, and one below the last line on the last line, as in
    /// every editor. The view is only as wide as its longest line and as
    /// tall as its lines, and a press outside it did nothing: in a file of
    /// short lines a click a little right of the text was lost, and the
    /// breakpoint key then toggled the line the caret was still on.
    #[test]
    fn a_click_right_of_the_lines_or_below_them_places_the_caret() {
        let src = "-module(cart).\n\n    Sum.";
        let lines = plain_lines(src);
        let code = CodeView::new(
            &lines,
            14,
            FONT,
            LH,
            iced::Color::WHITE,
            |(l, c)| Msg::Press(l, c),
            |(l, c)| Msg::Drag(l, c),
            |(l, c), _| Msg::Context(l, c),
        );
        let elem: iced::Element<'_, Msg> = iced::widget::scrollable(code)
            .direction(iced::widget::scrollable::Direction::Both {
                vertical: Default::default(),
                horizontal: Default::default(),
            })
            .width(iced::Fill)
            .height(iced::Fill)
            .into();
        let mut sim = iced_test::simulator(elem);
        let x = gutter() + 600.0;
        for (at, button) in [
            (Point::new(x, 2.0 * LH + LH * 0.5), mouse::Button::Left),
            (Point::new(x, 9.0 * LH), mouse::Button::Left),
            (Point::new(x, 0.5 * LH), mouse::Button::Right),
        ] {
            sim.point_at(at);
            let _ = sim.simulate([
                Event::Mouse(mouse::Event::ButtonPressed(button)),
                Event::Mouse(mouse::Event::ButtonReleased(button)),
            ]);
        }
        let got: Vec<Msg> = sim
            .into_messages()
            .filter(|m| matches!(m, Msg::Press(..) | Msg::Context(..)))
            .collect();
        assert_eq!(
            got,
            [Msg::Press(2, 8), Msg::Press(2, 8), Msg::Context(0, 14)],
            "the end of the line clicked beside, the last line below them"
        );
    }

    /// Press (and release) the left button at `(x, row)` for each probe;
    /// returns the messages in order.
    fn click_all(src: &str, probes: &[(f32, usize)]) -> Vec<Msg> {
        let lines = plain_lines(src);
        let mut sim = iced_test::simulator(view(&lines));
        for &(x, row) in probes {
            sim.point_at(Point::new(gutter() + x, row as f32 * LH + LH * 0.5));
            let _ = sim.simulate([
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            ]);
        }
        sim.into_messages().collect()
    }

    /// Clicking anywhere on a glyph — its middle or its right quarter —
    /// reports that glyph's display column, on lines mixing CJK, an em dash,
    /// a ZWJ emoji sequence, a combining mark and tabs. The old code reported
    /// the shaper's BYTE offset (every CJK char left of the pointer added
    /// two), rounded to the nearest gap (the right half of a glyph answered
    /// the next column), and ignored tab expansion nowhere but by luck.
    #[test]
    fn clicks_resolve_to_the_display_column_of_the_glyph_under_the_pointer() {
        let src = "日本語のx = 1;\n\
                   a — b\n\
                   a\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}b = 2\n\
                   \tfoo\t日本\n\
                   e\u{301}x";
        let geo = geometry(src);
        let mut probes = Vec::new();
        let mut expected = Vec::new();
        for (row, (_, graphemes)) in geo.iter().enumerate() {
            for &(col, x0, x1) in graphemes {
                for frac in [0.5, 0.8] {
                    probes.push((x0 + (x1 - x0) * frac, row));
                    expected.push(Msg::Press(row, col));
                }
            }
        }
        let got: Vec<Msg> = click_all(src, &probes)
            .into_iter()
            .filter(|m| matches!(m, Msg::Press(..)))
            .collect();
        assert_eq!(got, expected);
        // Spot checks of what that means on the lines that motivated it.
        assert_eq!(
            geo[0].1[4].0, 4,
            "`x` after four CJK chars is column 4, not byte 12"
        );
        assert_eq!(
            geo[2].1[2].0, 6,
            "`b` after a 5-char emoji cluster is column 6"
        );
        assert_eq!(geo[3].1[4].0, 4, "`f` after a tab is display column 4");
    }

    /// The LEFT half of a glyph is that glyph too: the shaper snaps a
    /// pointer there to the glyph's left boundary, which is its own column —
    /// on wide glyphs, clusters and after tabs alike.
    #[test]
    fn clicks_in_the_left_half_of_a_glyph_resolve_to_that_glyph() {
        let src = "日本語のx = 1;\n\
                   a — b\n\
                   a\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}b = 2\n\
                   \tfoo\t日本\n\
                   e\u{301}x";
        let geo = geometry(src);
        let mut probes = Vec::new();
        let mut expected = Vec::new();
        for (row, (_, graphemes)) in geo.iter().enumerate() {
            for &(col, x0, x1) in graphemes {
                for frac in [0.05, 0.3] {
                    probes.push((x0 + (x1 - x0) * frac, row));
                    expected.push(Msg::Press(row, col));
                }
            }
        }
        let got: Vec<Msg> = click_all(src, &probes)
            .into_iter()
            .filter(|m| matches!(m, Msg::Press(..)))
            .collect();
        assert_eq!(got, expected);
    }

    /// Past the last glyph a click lands at the end of the line (the caret
    /// can sit after the last character), and the gutter reports column 0.
    #[test]
    fn clicks_past_the_end_and_in_the_gutter() {
        let src = "日本";
        let geo = geometry(src);
        let end_x = geo[0].1.last().unwrap().2;
        let msgs = click_all(src, &[(end_x + 30.0, 0), (-gutter() * 0.5, 0)]);
        assert_eq!(msgs, vec![Msg::Press(0, 2), Msg::Press(0, 0)]);
    }

    /// A drag extends the selection to the NEAREST gap, so it can take in a
    /// glyph by crossing its middle — and the last glyph of a line without
    /// leaving the text.
    #[test]
    fn drags_round_to_the_nearest_gap() {
        let src = "日本x";
        let geo = geometry(src);
        let lines = plain_lines(src);
        let mut sim = iced_test::simulator(view(&lines));
        let at = |x: f32| Point::new(gutter() + x, LH * 0.5);
        sim.point_at(at(1.0));
        let _ = sim.simulate([Event::Mouse(mouse::Event::ButtonPressed(
            mouse::Button::Left,
        ))]);
        let mut expected = vec![Msg::Press(0, 0)];
        for (g, &(_, x0, x1)) in geo[0].1.iter().enumerate() {
            for (frac, col) in [(0.3, g), (0.7, g + 1)] {
                let p = at(x0 + (x1 - x0) * frac);
                sim.point_at(p);
                let _ = sim.simulate([Event::Mouse(mouse::Event::CursorMoved { position: p })]);
                expected.push(Msg::Drag(0, col));
            }
        }
        let got: Vec<Msg> = sim
            .into_messages()
            .filter(|m| matches!(m, Msg::Press(..) | Msg::Drag(..)))
            .collect();
        assert_eq!(got, expected);
    }

    /// A drag below the last row lands on the last row SHOWN: with the end of
    /// the file folded away, the file's last line is one nothing draws, and
    /// the caret put there could not be moved off it.
    #[test]
    fn a_drag_below_the_content_stops_at_the_last_shown_row() {
        let src = "a\nfn f() {\n    b\n}";
        let lines = plain_lines(src);
        let visible = [0usize, 1];
        let headers = std::collections::HashSet::from([1usize]);
        let collapsed = headers.clone();
        let mut sim =
            iced_test::simulator(view(&lines).folds(Some(&visible), &headers, &collapsed));
        sim.point_at(Point::new(gutter() + 1.0, LH * 0.5));
        let _ = sim.simulate([Event::Mouse(mouse::Event::ButtonPressed(
            mouse::Button::Left,
        ))]);
        let below = Point::new(gutter() + 1.0, LH * 40.0);
        sim.point_at(below);
        let _ = sim.simulate([Event::Mouse(mouse::Event::CursorMoved { position: below })]);
        let drags: Vec<Msg> = sim
            .into_messages()
            .filter(|m| matches!(m, Msg::Drag(..)))
            .collect();
        assert!(
            drags.iter().all(|m| matches!(m, Msg::Drag(1, _))),
            "a drag landed on a folded-away line: {drags:?}"
        );
        assert!(!drags.is_empty());
    }

    /// Hovering reports once per TOKEN: moving across one identifier (and
    /// across the right half of its last character, which used to resolve to
    /// the column after it) does not rebuild the view per column; stepping
    /// onto the next token does.
    #[test]
    fn hover_reports_once_per_token() {
        let src = "let count = 1;";
        let geo = geometry(src);
        let lines = plain_lines(src);
        let mut sim = iced_test::simulator(view(&lines));
        let centre = |g: usize, frac: f32| {
            let (_, x0, x1) = geo[0].1[g];
            Point::new(gutter() + x0 + (x1 - x0) * frac, LH * 0.5)
        };
        // `count` spans columns 4..9; then the space (9), `=` (10), space (11).
        for p in [
            centre(4, 0.5),
            centre(5, 0.5),
            centre(8, 0.9), // right half of `t`: still `count`
            centre(9, 0.5),
            centre(10, 0.5),
            centre(11, 0.5),
        ] {
            sim.point_at(p);
            let _ = sim.simulate([Event::Mouse(mouse::Event::CursorMoved { position: p })]);
        }
        let hovers: Vec<Msg> = sim
            .into_messages()
            .filter(|m| matches!(m, Msg::Hover(..)))
            .collect();
        assert_eq!(
            hovers,
            vec![
                Msg::Hover(0, 4),
                Msg::Hover(0, 9),
                Msg::Hover(0, 10),
                Msg::Hover(0, 11)
            ]
        );
    }

    /// A word is said to be where it begins, wherever on it the pointer came
    /// in, from whichever side: what is shown of it hangs from the word. And
    /// a word so long that its start is far from the pointer, where the
    /// pointer is.
    #[test]
    fn a_hovered_word_is_where_it_begins() {
        use std::cell::RefCell;
        crate::fonts::load();
        let long = "x".repeat(90);
        let src = format!("let total = 1;\n  total + {long}\n");
        let lines = plain_lines(&src);
        let corners: RefCell<Vec<Point>> = RefCell::default();
        let cw = measure_char_width::<iced::Renderer>(FONT);
        let over = |column: f32, y: f32| {
            let view = view(&lines).on_hover(|(l, c), at| {
                corners.borrow_mut().push(at);
                Msg::Hover(l, c)
            });
            let mut sim = iced_test::simulator(view);
            let p = Point::new(gutter() + column * cw, y);
            sim.point_at(p);
            let _ = sim.simulate([Event::Mouse(mouse::Event::CursorMoved { position: p })]);
            drop(sim);
            corners.borrow_mut().pop().expect("a word")
        };
        // `total`, from its first letter and its last, from over and under.
        let first = over(4.1, 1.0);
        assert!((first.x - (gutter() + 4.0 * cw)).abs() < 0.5, "{first:?}");
        assert_eq!(first.y, 0.0);
        assert_eq!(over(8.9, LH - 1.0), first);
        let second = over(6.5, LH * 1.5);
        assert!((second.x - (gutter() + 2.0 * cw)).abs() < 0.5, "{second:?}");
        assert_eq!(second.y, LH);
        // Into the long one a little, and far along it.
        let near = over(15.0, LH * 1.5);
        assert!((near.x - (gutter() + 10.0 * cw)).abs() < 0.5, "{near:?}");
        let far = over(80.5, LH * 1.5);
        assert!((far.x - (gutter() + 80.5 * cw)).abs() < 0.5, "{far:?}");
    }

    /// M4/M5: the gutter line the pointer rests on is reported once, as it
    /// changes — and not as a word of the code to peek at — so what a
    /// breakpoint or a bookmark there says can be shown; leaving the
    /// gutter says so, and the code is peeked at again.
    #[test]
    fn the_gutter_line_under_the_pointer_is_reported_as_it_changes() {
        let src = "let a = 1;\nlet b = 2;\nlet c = 3;\n";
        let lines = plain_lines(src);
        let view = view(&lines)
            .on_gutter(|line, _| Msg::Gutter(line))
            .on_hover_end(|| Msg::HoverEnd);
        let mut sim = iced_test::simulator(view);
        for p in [
            Point::new(4.0, LH * 1.5),
            Point::new(10.0, LH * 1.6),
            Point::new(4.0, LH * 2.5),
            Point::new(gutter() + 2.0, LH * 2.5),
        ] {
            sim.point_at(p);
            let _ = sim.simulate([Event::Mouse(mouse::Event::CursorMoved { position: p })]);
        }
        let said: Vec<Msg> = sim
            .into_messages()
            .filter(|m| matches!(m, Msg::Gutter(..) | Msg::Hover(..)))
            .collect();
        assert_eq!(
            said,
            vec![
                Msg::Gutter(Some(1)),
                Msg::Gutter(Some(2)),
                Msg::Gutter(None),
                Msg::Hover(2, 0),
            ],
            "once per line, no peek in the gutter"
        );
    }

    /// The right-click menu resolves the word under the pointer the same way.
    #[test]
    fn context_menu_uses_the_glyph_under_the_pointer() {
        let src = "日本 name";
        let geo = geometry(src);
        let lines = plain_lines(src);
        let mut sim = iced_test::simulator(view(&lines));
        let (col, x0, x1) = geo[0].1[6]; // the `e` of `name`
        sim.point_at(Point::new(gutter() + x0 + (x1 - x0) * 0.9, LH * 0.5));
        let _ = sim.simulate([Event::Mouse(mouse::Event::ButtonPressed(
            mouse::Button::Right,
        ))]);
        let msgs: Vec<Msg> = sim.into_messages().collect();
        assert_eq!(msgs, vec![Msg::Context(0, col)]);
        assert_eq!(col, 6);
    }

    /// A character that would end the shaper's paragraph mid-line reaches the
    /// code view as a replacement (`highlight::clean`): the whole line is laid
    /// out, every column after it measured, in order. Split there, the rest
    /// of the line was never drawn.
    #[test]
    fn a_paragraph_separator_does_not_hide_the_rest_of_the_line() {
        let geo = geometry("ok();\u{2029}evil();\u{1C}x");
        let (text, cols) = &geo[0];
        assert_eq!(text.chars().count(), 15);
        assert_eq!(cols.len(), 15);
        assert!(
            cols.iter().all(|(_, x0, x1)| x0.is_finite() && x1 > x0),
            "{cols:?}"
        );
        assert!(cols.windows(2).all(|w| w[1].1 >= w[0].2 - 0.5), "{cols:?}");
    }

    /// A selection that ends at a line's start selects none of that line —
    /// not a chip anchored there either, which the range's left edge counts
    /// in.
    #[test]
    fn a_selection_ending_at_a_chip_lines_start_covers_none_of_it() {
        let lines = plain_lines("let a = 1;\nf(b);\n");
        let hints = std::collections::HashMap::from([(1usize, vec![(0usize, "x: ".to_string())])]);
        let cv = view(&lines)
            .inlay_hints(&hints, iced::Color::WHITE)
            .selection(Some(((0, 4), (1, 0))));
        let shaped = cv.shape::<P>(1);
        let cols_x = |c0, c1| cv.cols_x(1, Some(&shaped), 7.8, c0, c1);
        let (x0, x1) = cv
            .selection_span(1, Some(&shaped), 7.8, &cols_x)
            .expect("the line is in the selection");
        assert_eq!((x0, x1), (0.0, 0.0));
        // One column in, it covers the chip and that column.
        let cv = cv.selection(Some(((0, 4), (1, 1))));
        let cols_x = |c0, c1| cv.cols_x(1, Some(&shaped), 7.8, c0, c1);
        let (_, x1) = cv.selection_span(1, Some(&shaped), 7.8, &cols_x).unwrap();
        assert!(x1 >= shaped.boundary_x(4, false, 7.8) - 0.5, "{x1}");
    }

    /// Inlay chips spliced into the paragraph shift the glyphs after them; a
    /// click on a real character past a chip on a CJK line still reports
    /// that character's SOURCE column, and a click inside the chip snaps to
    /// its anchor.
    #[test]
    fn clicks_past_an_inlay_chip_on_a_wide_line() {
        let src = "let 名前 = f();";
        let lines = plain_lines(src);
        // A ": 文字列" chip after `名前` (source column 6).
        let hints =
            std::collections::HashMap::from([(0usize, vec![(6usize, ": 文字列".to_string())])]);
        let cv = view(&lines).inlay_hints(&hints, iced::Color::WHITE);
        let shaped = cv.shape::<P>(0);
        // Spliced text: "let 名前: 文字列 = f();" — `=` is at spliced column 13
        // (source column 7); the chip covers spliced columns 6..11.
        let x = |c: usize| shaped.boundary_x(c, false, 7.8);
        let mid = |c: usize| (x(c) + x(c + 1)) / 2.0;
        assert_eq!(shaped.column_at(mid(13), LH, Rounding::Under), 13);
        let mut sim = iced_test::simulator(cv);
        for c in [13, 8] {
            sim.point_at(Point::new(gutter() + mid(c), LH * 0.5));
            let _ = sim.simulate([
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            ]);
        }
        let msgs: Vec<Msg> = sim.into_messages().collect();
        assert_eq!(msgs, vec![Msg::Press(0, 8), Msg::Press(0, 6)]);
    }
}

/// Scroll extent and shaping cost on lines whose width is not their column
/// count: wide glyphs (E1-3) and pathologically long lines (E1-5).
#[cfg(test)]
mod extent_tests {
    use super::{CodeView, MAX_SHAPED_COLS, Rounding, gutter_width, measure_char_width};
    use crate::highlight::plain_lines;
    use iced::advanced::text::Paragraph as _;
    use iced::widget::scrollable::{self, Direction, Scrollbar};
    use iced::{Event, Fill, Point, mouse};

    type P = <iced::Renderer as iced::advanced::text::Renderer>::Paragraph;

    #[derive(Debug, Clone)]
    enum Msg {
        Hit,
        Scrolled(scrollable::Viewport),
    }

    fn view(lines: &[crate::highlight::HlLine], max_cols: usize) -> CodeView<'_, Msg> {
        CodeView::new(
            lines,
            max_cols,
            13.0,
            20.0,
            iced::Color::WHITE,
            |_| Msg::Hit,
            |_| Msg::Hit,
            |_, _| Msg::Hit,
        )
    }

    /// The monospace fallback must give CJK glyphs a real, finite advance —
    /// about two columns — not the infinite one the system's bitmap GB18030
    /// face produced.
    #[test]
    fn cjk_glyphs_have_finite_advances() {
        let lines = plain_lines("漢字漢字");
        let shaped = view(&lines, 4).shape::<P>(0);
        let width = shaped.paragraph.min_bounds().width;
        let cw = measure_char_width::<iced::Renderer>(13.0);
        assert!(width.is_finite(), "CJK line shaped to width {width}");
        assert!(
            width > 4.0 * cw * 1.2,
            "CJK glyphs narrower than wide: {width} for 4 glyphs at {cw}"
        );
    }

    /// A line of wide glyphs is wider than its column count says. Once it has
    /// been drawn, the scrollable's content must reach its end — the column
    /// estimate alone (150 ASCII columns here) left the last third of the
    /// 120-glyph CJK line unreachable.
    #[test]
    fn content_width_covers_a_line_of_wide_glyphs() {
        let cjk = "漢".repeat(120);
        let src = format!("{}\n{cjk}\n", "x".repeat(150));
        let lines = plain_lines(&src);
        let cjk_width = view(&lines, 150).shape::<P>(1).paragraph.min_bounds().width;
        let cw = measure_char_width::<iced::Renderer>(13.0);
        assert!(
            cjk_width > 150.0 * cw,
            "precondition: the CJK line is the widest"
        );

        let elem: iced::Element<'_, Msg> = scrollable::Scrollable::new(view(&lines, 150))
            .on_scroll(Msg::Scrolled)
            .direction(Direction::Both {
                vertical: Scrollbar::new().width(6.0).scroller_width(6.0),
                horizontal: Scrollbar::new().width(6.0).scroller_width(6.0),
            })
            .width(Fill)
            .height(Fill)
            .into();
        let mut sim = iced_test::simulator(elem);
        // Two frames: the first draws (and measures) the lines, the second's
        // redraw request relayouts with the measured width.
        let _ = sim.snapshot(&iced::Theme::Dark);
        let _ = sim.snapshot(&iced::Theme::Dark);
        sim.point_at(Point::new(400.0, 300.0));
        let _ = sim.simulate([Event::Mouse(mouse::Event::WheelScrolled {
            delta: mouse::ScrollDelta::Pixels {
                x: -100_000.0,
                y: 0.0,
            },
        })]);
        let content = sim
            .into_messages()
            .filter_map(|m| match m {
                Msg::Scrolled(v) => Some(v.content_bounds().width),
                Msg::Hit => None,
            })
            .last()
            .unwrap_or(0.0);
        let needed = gutter_width(cw, 13.0) + cjk_width;
        assert!(
            content >= needed,
            "content width {content} does not reach the end of the CJK line ({needed})"
        );
    }

    /// A multi-megabyte minified line is shaped only up to the cap: hit tests
    /// on it (a click, a hover on a row outside the paragraph cache) stay
    /// cheap, and a click past the cap lands at the end of what is shown.
    #[test]
    fn a_huge_line_is_shaped_only_up_to_the_cap() {
        let src = "ab".repeat(1_000_000); // 2M columns
        let lines = plain_lines(&src);
        let cv = view(&lines, src.len());
        let started = std::time::Instant::now();
        let shaped = cv.shape::<P>(0);
        assert!(shaped.elided, "the line is marked as cut");
        assert_eq!(shaped.map.chars, MAX_SHAPED_COLS);
        let end = shaped.paragraph.min_bounds().width;
        assert_eq!(
            shaped.column_at(end + 100.0, 20.0, Rounding::Under),
            MAX_SHAPED_COLS
        );
        let took = started.elapsed();
        assert!(
            took < std::time::Duration::from_secs(2),
            "shaping a capped line took {took:?}"
        );
        // The extent estimate is capped too, so the view is not 2M columns wide.
        assert!(cv.visual_max_cols(7.8) <= MAX_SHAPED_COLS + 2);
    }

    /// Past the cut nothing is shown, so nothing may be drawn there: a caret,
    /// a selection end or a find match beyond column 4096 lands ON the `…`
    /// marker — never out past it. An uncut line still continues at one
    /// advance per column, so a caret after its last glyph stays visible.
    #[test]
    fn columns_past_the_cut_collapse_onto_the_elision_marker() {
        let src = format!("{}\nshort\n", "ab".repeat(4000)); // 8000 columns
        let lines = plain_lines(&src);
        let cv = view(&lines, 8000);
        let cw = 7.8;
        let cut = cv.shape::<P>(0);
        assert!(cut.elided);
        let end = cut.paragraph.min_bounds().width;
        let marker = super::ELISION_MARKER_COLS * cw;
        for c in [MAX_SHAPED_COLS + 1, MAX_SHAPED_COLS + 700, 7999, 1_000_000] {
            assert_eq!(cut.boundary_x(c, false, cw), end, "left edge of col {c}");
            assert_eq!(
                cut.boundary_x(c, true, cw),
                end + marker,
                "right edge of col {c}"
            );
        }
        // The cut itself is the end of the shown text.
        assert_eq!(cut.boundary_x(MAX_SHAPED_COLS, true, cw), end);
        // Inside the shown prefix, nothing changes.
        assert!(cut.boundary_x(10, false, cw) < end);
        let uncut = cv.shape::<P>(1);
        let short_end = uncut.paragraph.min_bounds().width;
        assert_eq!(uncut.boundary_x(7, false, cw), short_end + 2.0 * cw);
    }

    /// A summary handed in (the viewer's, kept current where its inputs
    /// change) is what the view uses — it is not derived again per build —
    /// and without one the view derives the very same summary itself.
    #[test]
    fn a_precomputed_annotation_summary_is_used_as_given() {
        use super::{Annotations, annotations_of};
        use std::collections::{HashMap, HashSet};
        let lines = plain_lines("fn a() {\n    x();\n}\n");
        let hints = HashMap::from([(1usize, vec![(5usize, ": Unit".to_string())])]);
        let inactive = HashSet::from([2usize]);
        let derived = annotations_of(&lines, Some(&hints), Some(&inactive), None);
        let plain = view(&lines, 8)
            .inlay_hints(&hints, iced::Color::WHITE)
            .inactive(&inactive);
        assert_eq!(plain.annotation_summary(), derived);
        let given = Annotations {
            signature: 42,
            hinted_cols: 900,
            collapsed_cols: 0,
        };
        let fed = view(&lines, 8)
            .inlay_hints(&hints, iced::Color::WHITE)
            .inactive(&inactive)
            .annotations(given);
        assert_eq!(fed.annotation_signature(), 42);
        assert_eq!(fed.visual_max_cols(7.8), 900);
        assert_eq!(fed.cache_key().4, 42, "the paragraph cache keys on it");
    }

    /// Every cache knows the content by its owner's generation too, not by
    /// the buffer's address alone, which the allocator reuses.
    #[test]
    fn the_caches_key_on_the_content_generation() {
        let lines = plain_lines("fn a() {\n    x();\n}\n");
        let first = view(&lines, 8).generation(7).lines_generation(3);
        let next = view(&lines, 8).generation(8).lines_generation(3);
        assert_eq!(first.cache_key().6, 7);
        assert_ne!(first.cache_key(), next.cache_key());
        // A fold moves the generation, not the lines': the measured width
        // still holds.
        assert_eq!(first.extent_key(), next.extent_key());
        let reloaded = view(&lines, 8).generation(9).lines_generation(4);
        assert_ne!(first.extent_key(), reloaded.extent_key());
    }
}

/// The font probe (`ensure_usable_fonts`): what indicts a face, and that the
/// face the code view actually reads in survives it.
#[cfg(test)]
mod font_tests {
    use super::{broken_faces, remove_broken_faces};
    use iced::advanced::graphics::text::cosmic_text as ct;

    /// A renderer that draws nothing and records every `fill_text`: its
    /// content and shaping. Paragraphs are iced's real ones (CPU-side), so a
    /// widget lays out and measures as it does on screen.
    #[derive(Default)]
    struct Recorder {
        texts: Vec<(String, iced::advanced::text::Shaping)>,
        /// Each text's content, where it is drawn, and the box it is clipped to.
        boxes: Vec<(String, iced::Point, iced::Rectangle)>,
        /// Each quad's box and colour.
        quads: Vec<(iced::Rectangle, iced::Color)>,
    }

    impl iced::advanced::Renderer for Recorder {
        fn start_layer(&mut self, _: iced::Rectangle) {}
        fn end_layer(&mut self) {}
        fn start_transformation(&mut self, _: iced::Transformation) {}
        fn end_transformation(&mut self) {}
        fn fill_quad(
            &mut self,
            quad: iced::advanced::renderer::Quad,
            background: impl Into<iced::Background>,
        ) {
            if let iced::Background::Color(color) = background.into() {
                self.quads.push((quad.bounds, color));
            }
        }
        fn reset(&mut self, _: iced::Rectangle) {}
        fn allocate_image(
            &mut self,
            _: &iced::advanced::image::Handle,
            _: impl FnOnce(Result<iced::advanced::image::Allocation, iced::advanced::image::Error>)
            + Send
            + 'static,
        ) {
        }
    }

    impl iced::advanced::svg::Renderer for Recorder {
        fn measure_svg(&self, _: &iced::advanced::svg::Handle) -> iced::Size<u32> {
            iced::Size::new(1, 1)
        }
        fn draw_svg(
            &mut self,
            _: iced::advanced::svg::Svg,
            _: iced::Rectangle,
            _: iced::Rectangle,
        ) {
        }
    }

    impl iced::advanced::text::Renderer for Recorder {
        type Font = iced::Font;
        type Paragraph = iced::advanced::graphics::text::Paragraph;
        type Editor = iced::advanced::graphics::text::Editor;
        const ICON_FONT: iced::Font = iced::Font::DEFAULT;
        const CHECKMARK_ICON: char = 'x';
        const ARROW_DOWN_ICON: char = 'v';
        const SCROLL_UP_ICON: char = '^';
        const SCROLL_DOWN_ICON: char = 'v';
        const SCROLL_LEFT_ICON: char = '<';
        const SCROLL_RIGHT_ICON: char = '>';
        const ICED_LOGO: char = 'i';
        fn default_font(&self) -> iced::Font {
            iced::Font::DEFAULT
        }
        fn default_size(&self) -> iced::Pixels {
            iced::Pixels(16.0)
        }
        fn fill_paragraph(
            &mut self,
            _: &Self::Paragraph,
            _: iced::Point,
            _: iced::Color,
            _: iced::Rectangle,
        ) {
        }
        fn fill_editor(
            &mut self,
            _: &Self::Editor,
            _: iced::Point,
            _: iced::Color,
            _: iced::Rectangle,
        ) {
        }
        fn fill_text(
            &mut self,
            text: iced::advanced::text::Text<String, Self::Font>,
            at: iced::Point,
            _: iced::Color,
            clip: iced::Rectangle,
        ) {
            self.boxes.push((text.content.clone(), at, clip));
            self.texts.push((text.content, text.shaping));
        }
    }

    /// Every text the code view draws itself (a line's number, a fold
    /// arrow, the blame) is clipped to its own row. The software renderer
    /// masks a text to its layer only when the box it is given leaves the
    /// layer: given the whole viewport, the numbers of the rows drawn above
    /// it showed over the header above the code.
    #[test]
    fn each_text_is_clipped_to_its_own_row() {
        use iced::advanced::Widget;
        use iced::advanced::widget::Tree;
        let source: String = (1..=300).map(|n| format!("let x{n} = {n};\n")).collect();
        let lines = crate::highlight::plain_lines(&source);
        let lh = 20.0;
        let mut view = crate::codeview::CodeView::new(
            &lines,
            300,
            13.0,
            lh,
            iced::Color::WHITE,
            |_| (),
            |_| (),
            |_, _| (),
        )
        .blame(Some((125, "someone, 3 days ago".to_string())));
        let widget: &mut dyn Widget<(), iced::Theme, Recorder> = &mut view;
        let mut tree = Tree::new(&*widget);
        let mut renderer = Recorder::default();
        let node = widget.layout(
            &mut tree,
            &renderer,
            &iced::advanced::layout::Limits::new(
                iced::Size::ZERO,
                iced::Size::new(800.0, f32::INFINITY),
            ),
        );
        // Scrolled a hundred and twenty rows down, a part-row in.
        let viewport = iced::Rectangle::new(
            iced::Point::new(0.0, 120.0 * lh + 7.0),
            iced::Size::new(800.0, 400.0),
        );
        widget.draw(
            &tree,
            &mut renderer,
            &iced::Theme::Dark,
            &iced::advanced::renderer::Style::default(),
            iced::advanced::Layout::new(&node),
            iced::mouse::Cursor::Unavailable,
            &viewport,
        );
        assert!(
            renderer.boxes.iter().any(|(text, ..)| text.trim() == "121"),
            "the part-shown row's number is drawn"
        );
        assert!(
            renderer
                .boxes
                .iter()
                .any(|(text, ..)| text.contains("someone"))
        );
        // Each drawn within its row (set where its baseline falls in it,
        // `ui::ts::baseline_top`), and clipped to that row.
        for (text, at, clip) in &renderer.boxes {
            assert!(
                clip.height == lh && (0.0..lh).contains(&(at.y - clip.y)),
                "{text:?} at {at:?} is clipped to {clip:?}, not its row"
            );
        }
    }

    /// The pointer over the gutter's row shows, faintly, the breakpoint a
    /// click there would set — at that row, and only while the pointer is
    /// there: the marks alone were tested, and the draw could have left it
    /// out.
    #[test]
    fn the_pointer_over_the_gutter_shows_the_dot_a_click_would_set() {
        use iced::advanced::Widget;
        use iced::advanced::widget::Tree;
        let source: String = (1..=20).map(|n| format!("let x{n} = {n};\n")).collect();
        let lines = crate::highlight::plain_lines(&source);
        let lh = 20.0;
        let mut view = crate::codeview::CodeView::new(
            &lines,
            20,
            13.0,
            lh,
            iced::Color::WHITE,
            |_| (),
            |_| (),
            |_, _| (),
        )
        .on_breakpoint(Some(|_| ()));
        let widget: &mut dyn Widget<(), iced::Theme, Recorder> = &mut view;
        let mut tree = Tree::new(&*widget);
        let mut renderer = Recorder::default();
        let node = widget.layout(
            &mut tree,
            &renderer,
            &iced::advanced::layout::Limits::new(
                iced::Size::ZERO,
                iced::Size::new(800.0, f32::INFINITY),
            ),
        );
        let viewport = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(800.0, 400.0));
        let mut faint_rows = |cursor: iced::mouse::Cursor| {
            renderer.quads.clear();
            widget.draw(
                &tree,
                &mut renderer,
                &iced::Theme::Dark,
                &iced::advanced::renderer::Style::default(),
                iced::advanced::Layout::new(&node),
                cursor,
                &viewport,
            );
            // A dot's size, drawn faint, in the gutter.
            renderer
                .quads
                .iter()
                .filter(|(b, c)| c.a < 0.5 && c.a > 0.05 && b.width < 12.0 && b.width == b.height)
                .map(|(b, _)| (b.center_y() / lh) as usize)
                .collect::<Vec<_>>()
        };
        let over_row_6 = iced::mouse::Cursor::Available(iced::Point::new(4.0, 6.0 * lh + 5.0));
        assert_eq!(faint_rows(over_row_6), [6], "the dot a click would set");
        assert!(faint_rows(iced::mouse::Cursor::Unavailable).is_empty());
        let over_code = iced::mouse::Cursor::Available(iced::Point::new(400.0, 6.0 * lh + 5.0));
        assert!(faint_rows(over_code).is_empty(), "not over the code");
    }

    /// Where no debugger runs what is written, the margin shows no dot and
    /// takes no click but on a ▶: the rest of it is the text's, and a click
    /// there puts the caret on the line.
    #[test]
    fn a_margin_with_no_debugger_shows_no_dot() {
        use iced::advanced::Widget;
        use iced::advanced::widget::Tree;
        use iced::mouse::{Cursor, Interaction};
        let source: String = (1..=20).map(|n| format!("Line {n}.\n")).collect();
        let lines = crate::highlight::plain_lines(&source);
        let lh = 20.0;
        let mut view = crate::codeview::CodeView::new(
            &lines,
            20,
            13.0,
            lh,
            iced::Color::WHITE,
            |_| "press",
            |_| "drag",
            |_, _| "menu",
        )
        .on_breakpoint(None::<fn(usize) -> &'static str>)
        .run_marks([3].into(), |_, _| "run");
        let widget: &mut dyn Widget<&'static str, iced::Theme, Recorder> = &mut view;
        let mut tree = Tree::new(&*widget);
        let mut renderer = Recorder::default();
        let node = widget.layout(
            &mut tree,
            &renderer,
            &iced::advanced::layout::Limits::new(
                iced::Size::ZERO,
                iced::Size::new(800.0, f32::INFINITY),
            ),
        );
        let viewport = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(800.0, 400.0));
        let at = |row: f32| Cursor::Available(iced::Point::new(4.0, row * lh + 5.0));
        widget.draw(
            &tree,
            &mut renderer,
            &iced::Theme::Dark,
            &iced::advanced::renderer::Style::default(),
            iced::advanced::Layout::new(&node),
            at(6.0),
            &viewport,
        );
        let dots = renderer.quads.iter();
        let dots = dots.filter(|(b, c)| c.a > 0.05 && b.width < 12.0 && b.width == b.height);
        assert_eq!(dots.count(), 0, "a dot where none can be set");
        let mut pressed = |row: f32| {
            let hand = widget.mouse_interaction(
                &tree,
                iced::advanced::Layout::new(&node),
                at(row),
                &viewport,
                &renderer,
            );
            let mut said = Vec::new();
            let mut shell = iced::advanced::Shell::new(&mut said);
            widget.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                iced::advanced::Layout::new(&node),
                at(row),
                &renderer,
                &mut iced::advanced::clipboard::Null,
                &mut shell,
                &viewport,
            );
            (hand, said)
        };
        assert_eq!(pressed(6.0), (Interaction::Idle, vec!["press"]));
        assert_eq!(pressed(2.0), (Interaction::Pointer, vec!["run"]));
    }

    /// What a click in the gutter does shows in the pointer: a hand over a
    /// fold arrow and over the margin a click sets a breakpoint in, an arrow
    /// over the gutter that takes no click (a line that folds nothing), the
    /// text cursor over the code. Over the whole gutter
    /// it was the text cursor, and a fold arrow did not look clickable.
    #[test]
    fn the_pointer_says_what_a_gutter_click_does() {
        use iced::advanced::Widget;
        use iced::advanced::widget::Tree;
        use iced::mouse::{Cursor, Interaction};
        let lines = crate::highlight::plain_lines("mod tests {\n    fn a() {}\n}\n");
        let lh = 20.0;
        let headers: std::collections::HashSet<usize> = [0].into();
        let collapsed = std::collections::HashSet::new();
        let mut view = crate::codeview::CodeView::new(
            &lines,
            20,
            13.0,
            lh,
            iced::Color::WHITE,
            |_| (),
            |_| (),
            |_, _| (),
        )
        .folds(None, &headers, &collapsed)
        .on_fold(|_| ())
        .on_breakpoint(Some(|_| ()));
        let widget: &mut dyn Widget<(), iced::Theme, Recorder> = &mut view;
        let mut tree = Tree::new(&*widget);
        let renderer = Recorder::default();
        let node = widget.layout(
            &mut tree,
            &renderer,
            &iced::advanced::layout::Limits::new(
                iced::Size::ZERO,
                iced::Size::new(800.0, f32::INFINITY),
            ),
        );
        let viewport = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(800.0, 400.0));
        let state = tree
            .state
            .downcast_ref::<super::State<<Recorder as iced::advanced::text::Renderer>::Paragraph>>(
            );
        let arrow_x = (super::FOLD_ARROW_COL as f32 + 0.5) * state.char_width;
        let at = |x: f32, row: f32| {
            widget.mouse_interaction(
                &tree,
                iced::advanced::Layout::new(&node),
                Cursor::Available(iced::Point::new(x, row * lh + lh / 2.0)),
                &viewport,
                &renderer,
            )
        };
        assert_eq!(at(arrow_x, 0.0), Interaction::Pointer, "the fold arrow");
        assert_eq!(at(arrow_x, 1.0), Interaction::Idle, "no fold on this line");
        assert_eq!(at(4.0, 1.0), Interaction::Pointer, "a breakpoint's margin");
        let code_x = super::gutter_width(state.char_width, 13.0) + state.char_width;
        assert_eq!(at(code_x, 1.0), Interaction::Text, "the code");
    }

    /// A folded line's blame starts past its `⋯`, with the gap a line that
    /// is not folded has: drawn two columns past the line's end, it ran into
    /// the cue ("None: ⋯Tester, 4 hours ago").
    #[test]
    fn a_folded_lines_blame_clears_the_fold_cue() {
        use iced::advanced::Widget;
        use iced::advanced::widget::Tree;
        // The code face the app draws with, whatever this machine has: in
        // another face two lines of one length may not measure alike.
        crate::fonts::load();
        let source = "def add():\n    return 1\n\ndef sub():\n    return 2\n";
        let lines = crate::highlight::plain_lines(source);
        let headers: std::collections::HashSet<usize> = [0, 3].into();
        let collapsed: std::collections::HashSet<usize> = [0].into();
        let visible = [0usize, 2, 3, 4];
        let draw = |line: usize| {
            let mut view = crate::codeview::CodeView::new(
                &lines,
                5,
                13.0,
                20.0,
                iced::Color::WHITE,
                |_| (),
                |_| (),
                |_, _| (),
            )
            .folds(Some(&visible), &headers, &collapsed)
            .blame(Some((line, "someone, 3 days ago".to_string())));
            let widget: &mut dyn Widget<(), iced::Theme, Recorder> = &mut view;
            let mut tree = Tree::new(&*widget);
            let mut renderer = Recorder::default();
            let node = widget.layout(
                &mut tree,
                &renderer,
                &iced::advanced::layout::Limits::new(
                    iced::Size::ZERO,
                    iced::Size::new(800.0, f32::INFINITY),
                ),
            );
            widget.draw(
                &tree,
                &mut renderer,
                &iced::Theme::Dark,
                &iced::advanced::renderer::Style::default(),
                iced::advanced::Layout::new(&node),
                iced::mouse::Cursor::Unavailable,
                &iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(800.0, 400.0)),
            );
            renderer.boxes
        };
        let x_of = |boxes: &[(String, iced::Point, iced::Rectangle)], what: &str| {
            boxes
                .iter()
                .find(|(text, ..)| text == what)
                .map(|(_, at, clip)| (at.x, clip.x + clip.width))
                .unwrap_or_else(|| panic!("{what:?} is not drawn"))
        };
        // `def add():` folded, `def sub():` not: the same length of line.
        let folded = draw(0);
        let (cue_x, cue_end) = x_of(&folded, "⋯");
        // The cue's box is two columns wide.
        let column = (cue_end - cue_x) / 2.0;
        let (folded_blame, _) = x_of(&folded, "someone, 3 days ago");
        assert!(
            folded_blame - cue_end >= column - 0.5,
            "the blame at {folded_blame} runs into the cue ending at {cue_end}"
        );
        // Not folded, it keeps its place: two columns past the line's end,
        // where the cue would have begun one column out.
        let (open_blame, _) = x_of(&draw(3), "someone, 3 days ago");
        assert!((open_blame - (cue_x + column)).abs() < 0.5, "{open_blame}");
    }

    /// A15: the inline blame names people and quotes commit summaries, which
    /// are not ASCII everywhere. The code view draws it shaped with font
    /// fallback — checked on the draw itself — so a CJK author's name is
    /// drawn, with this machine's fonts a real glyph for every character,
    /// rather than the monospace face's missing-glyph boxes.
    #[test]
    fn a_non_ascii_blame_annotation_is_shaped_with_fallback() {
        use iced::advanced::Widget;
        use iced::advanced::text::Shaping;
        use iced::advanced::widget::Tree;
        let blame = "修复 bug (张三, 3 days ago)";
        let lines = crate::highlight::plain_lines("fn main() {}\n");
        let view = crate::codeview::CodeView::new(
            &lines,
            12,
            13.0,
            20.0,
            iced::Color::WHITE,
            |_| (),
            |_| (),
            |_, _| (),
        )
        .blame(Some((0, blame.to_string())));
        let mut view = view;
        let widget: &mut dyn Widget<(), iced::Theme, Recorder> = &mut view;
        let mut tree = Tree::new(&*widget);
        let mut renderer = Recorder::default();
        let viewport = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(800.0, 400.0));
        let node = widget.layout(
            &mut tree,
            &renderer,
            &iced::advanced::layout::Limits::new(iced::Size::ZERO, viewport.size()),
        );
        widget.draw(
            &tree,
            &mut renderer,
            &iced::Theme::Dark,
            &iced::advanced::renderer::Style::default(),
            iced::advanced::Layout::new(&node),
            iced::mouse::Cursor::Unavailable,
            &viewport,
        );
        let shaping = renderer
            .texts
            .iter()
            .find(|(content, _)| content == blame)
            .map(|(_, shaping)| *shaping)
            .expect("the blame annotation was not drawn");
        assert!(matches!(shaping, Shaping::Advanced), "drawn {shaping:?}");
        let glyph_ids = |shaping: ct::Shaping| {
            let mut fs = ct::FontSystem::new();
            let mut buffer = ct::Buffer::new(&mut fs, ct::Metrics::new(13.0, 20.0));
            buffer.set_size(&mut fs, Some(1.0e6), Some(40.0));
            let attrs = ct::Attrs::new().family(ct::Family::Monospace);
            buffer.set_text(&mut fs, blame, &attrs, shaping, None);
            buffer.shape_until_scroll(&mut fs, false);
            buffer
                .layout_runs()
                .flat_map(|run| run.glyphs.iter().map(|g| g.glyph_id))
                .collect::<Vec<u16>>()
        };
        let drawn = glyph_ids(ct::Shaping::Advanced);
        assert!(!drawn.is_empty());
        assert!(
            drawn.iter().all(|&id| id != 0),
            "characters drawn as missing-glyph boxes: {drawn:?}"
        );
        // What `Basic` — the shaping this used to get — draws instead.
        assert!(glyph_ids(ct::Shaping::Basic).contains(&0));
    }

    /// Only a non-finite ADVANCE indicts a face. After one broken glyph every
    /// later glyph's x is infinite too, so judging by x also indicted the
    /// faces shaping everything after it — the primary monospace face (the
    /// spaces between the sample's words) first among them.
    #[test]
    fn only_a_non_finite_advance_indicts_a_face() {
        let (bitmap, mono, cjk) = (7u32, 1u32, 3u32);
        let glyphs = [
            (bitmap, f32::INFINITY), // 日: broken metrics
            (mono, 7.8),             // the space after it: x = inf, advance fine
            (cjk, 13.0),
            (bitmap, f32::NAN),
            (mono, 7.8),
        ];
        assert_eq!(broken_faces(glyphs), [bitmap]);
        assert!(broken_faces([(mono, 7.8)]).is_empty());
    }

    /// The face that shapes ASCII in the monospace family is the code view's
    /// face; on this machine's real fonts (a fresh font system, so the
    /// process-wide one is untouched), the probe must leave it in place and
    /// still resolving — whatever broken faces it removes for other scripts.
    #[test]
    fn the_probe_keeps_the_primary_monospace_face() {
        fn ascii_face(fs: &mut ct::FontSystem) -> Option<ct::fontdb::ID> {
            let mut buffer = ct::Buffer::new(fs, ct::Metrics::new(13.0, 20.0));
            buffer.set_size(fs, Some(1.0e6), Some(40.0));
            let attrs = ct::Attrs::new().family(ct::Family::Monospace);
            buffer.set_text(fs, "let x = 1;", &attrs, ct::Shaping::Advanced, None);
            buffer.shape_until_scroll(fs, false);
            let run = buffer.layout_runs().next()?;
            run.glyphs.first().map(|g| g.font_id)
        }
        let mut fs = ct::FontSystem::new();
        // The app is built for macOS, which always has a monospace face:
        // finding none is a failure, not a reason to skip the check.
        let primary = ascii_face(&mut fs).expect("a monospace face shapes ASCII");
        let faces = fs.db().len();
        remove_broken_faces(&mut fs);
        assert!(
            fs.db().face(primary).is_some(),
            "the probe removed the primary monospace face"
        );
        assert_eq!(ascii_face(&mut fs), Some(primary));
        assert!(fs.db().len() <= faces);
    }
}

/// Where each logical column is drawn, measured from the glyphs: right-to-left
/// text, and a grapheme drawn as several glyphs.
#[cfg(test)]
mod bidi_tests {
    use super::{CodeView, Edges, Rounding};
    use crate::highlight::plain_lines;

    type P = <iced::Renderer as iced::advanced::text::Renderer>::Paragraph;

    fn view(lines: &[crate::highlight::HlLine]) -> CodeView<'_, ()> {
        CodeView::new(
            lines,
            40,
            13.0,
            20.0,
            iced::Color::WHITE,
            |_| (),
            |_| (),
            |_, _| (),
        )
    }

    /// The shaper lays a right-to-left run out reversed, whatever the font
    /// draws it with: the word's first letter is drawn right of its last, and
    /// a column is found — and drawn — where its glyph is.
    #[test]
    fn a_right_to_left_run_is_measured_where_the_shaper_put_it() {
        let lines = plain_lines("x = 'שלום';");
        let shaped = view(&lines).shape::<P>(0);
        let cw = 7.8;
        let (first, last) = (shaped.span_x(5, 6, cw), shaped.span_x(8, 9, cw));
        assert!(
            first.0 > last.0,
            "ש is drawn right of ם: {first:?} {last:?}"
        );
        let word = shaped.span_x(5, 9, cw);
        assert!(word.0 <= last.0 && word.1 >= first.1, "{word:?}");
        // A caret before right-to-left text sits at its right edge.
        assert_eq!(shaped.edge_x(5, cw), first.1);
        let mid = (first.0 + first.1) / 2.0;
        assert_eq!(shaped.column_at(mid, 20.0, Rounding::Under), 5);
        // The text around it is where it always was.
        assert!(shaped.span_x(0, 1, cw).0 < word.0);
        assert!(shaped.span_x(9, 10, cw).0 >= word.1);
    }

    /// A line is laid out left to right whatever letter it starts with: one
    /// opening on a Hebrew string was drawn right to left, reversed, its
    /// indentation at the far end. Its columns are still found where drawn.
    #[test]
    fn a_line_opening_on_right_to_left_text_reads_left_to_right() {
        let lines = plain_lines("    \"שלום\": \"hello\",");
        let shaped = view(&lines).shape::<P>(0);
        assert!(shaped.marked);
        let cw = 7.8;
        let quote = shaped.span_x(4, 5, cw);
        let word = shaped.span_x(5, 9, cw);
        let hello = shaped.span_x(13, 18, cw);
        assert!(quote.0 > 0.0, "the indentation is on the left: {quote:?}");
        assert!(quote.1 <= word.0 + 0.5, "{quote:?} {word:?}");
        assert!(hello.0 >= word.1 - 0.5, "{word:?} {hello:?}");
        // The Hebrew word itself still runs right to left.
        assert!(shaped.span_x(5, 6, cw).0 > shaped.span_x(8, 9, cw).0);
        let h = shaped.span_x(13, 14, cw);
        assert_eq!(
            shaped.column_at((h.0 + h.1) / 2.0, 20.0, Rounding::Under),
            13
        );
        // A line without right-to-left text is shaped as it is.
        let plain = plain_lines("let x = 1;");
        assert!(!view(&plain).shape::<P>(0).marked);
    }

    /// The same, against edges made round: what each query answers.
    #[test]
    fn a_right_to_left_column_is_found_where_it_is_drawn() {
        let lines = plain_lines("x = 'שלום';");
        let mut shaped = view(&lines).shape::<P>(0);
        // Graphemes 5..9 (the word) drawn reversed in slots 8, 7, 6, 5; slot
        // k is [10k, 10k + 10).
        let slot_of = [0, 1, 2, 3, 4, 8, 7, 6, 5, 9, 10];
        shaped.edges = Some(Edges {
            spans: slot_of
                .iter()
                .map(|&k| (k as f32 * 10.0, k as f32 * 10.0 + 10.0))
                .collect(),
            rtl: (0..11).map(|g| (5..9).contains(&g)).collect(),
        });
        let cw = 7.8;
        assert_eq!(shaped.span_x(5, 6, cw), (80.0, 90.0));
        assert_eq!(shaped.span_x(5, 9, cw), (50.0, 90.0));
        assert_eq!(shaped.span_x(0, 1, cw), (0.0, 10.0));
        assert_eq!(shaped.span_x(9, 11, cw), (90.0, 110.0));
        assert_eq!(shaped.edge_x(5, cw), 90.0);
        assert_eq!(shaped.edge_x(1, cw), 10.0);
        assert_eq!(shaped.column_at(85.0, 20.0, Rounding::Under), 5);
        assert_eq!(shaped.column_at(55.0, 20.0, Rounding::Under), 8);
        assert_eq!(shaped.column_at(5.0, 20.0, Rounding::Under), 0);
        assert_eq!(shaped.column_at(500.0, 20.0, Rounding::Under), 11);
        // The nearest gap in a right-to-left glyph: its right half is before
        // it, its left half after it.
        assert_eq!(shaped.column_at(88.0, 20.0, Rounding::Nearest), 5);
        assert_eq!(shaped.column_at(82.0, 20.0, Rounding::Nearest), 6);
        assert_eq!(shaped.column_at(2.0, 20.0, Rounding::Nearest), 0);
        assert_eq!(shaped.column_at(8.0, 20.0, Rounding::Nearest), 1);
    }

    /// A ZWJ sequence no font joins is drawn as several glyphs and is one
    /// grapheme: it spans them all, and the columns after it are where their
    /// own glyphs are. Counted along the glyphs, it was several graphemes,
    /// and every column after it landed on the wrong glyph.
    #[test]
    fn a_grapheme_drawn_as_several_glyphs_is_one() {
        let glyph = |start: usize, end: usize, x: f32| super::Glyph {
            start,
            end,
            x,
            w: 10.0,
            rtl: false,
        };
        // "a👨‍👩‍👧b": `a` at 0..1, the family at bytes 1..19 as three glyphs,
        // `b` at 19..20.
        let text = "a\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}b";
        let map = super::ColMap::new(text);
        let glyphs = [
            glyph(0, 1, 0.0),
            glyph(1, 5, 10.0),
            glyph(8, 12, 20.0),
            glyph(15, 19, 30.0),
            glyph(19, 20, 40.0),
        ];
        let edges = Edges::of(&glyphs, &map).unwrap();
        assert_eq!(edges.spans, vec![(0.0, 10.0), (10.0, 40.0), (40.0, 50.0)]);
        // A ligature drawing two graphemes shares its advance between them.
        let map = super::ColMap::new("->");
        let edges = Edges::of(
            &[super::Glyph {
                start: 0,
                end: 2,
                x: 0.0,
                w: 20.0,
                rtl: false,
            }],
            &map,
        )
        .unwrap();
        assert_eq!(edges.spans, vec![(0.0, 10.0), (10.0, 20.0)]);
    }
}
