//! A plugin's tiles (`clew_plugin::runtime::Tiles`): things by how large they
//! are, each a tile as large beside the others as it is, coloured by how far
//! one number of it is from nothing. A market at a glance: its industries,
//! what each is worth, and which moved.
//!
//! Each tile's words are in the window's own text colour, on tones that let
//! it read: white on one tile and black on the next was a chequerboard.

use iced::advanced::mouse::{self, Cursor};
use iced::widget::canvas::{self, Action, Frame, Geometry, Path, Stroke, Text};
use iced::{Color, Element, Point, Rectangle, Size};

use clew_plugin::runtime::Tiles;

use super::layered::Layered;
use super::plot::{number_words, signed, words_in};
use super::plugins::ink_mark;
use super::steady::{cut, width_of};
use super::*;

/// What is between two tiles, and between two groups of them.
const GAP: f32 = 1.5;
const GROUPS_APART: f32 = 5.0;
/// A group's name, over its tiles, where it has room for one.
const NAME: f32 = 17.0;
/// The scale of the colours, at the head.
const HEAD: f32 = 20.0;
const USUAL: f32 = 320.0;
/// The largest a tile's name is set, and the least.
const LARGEST: f32 = 15.0;
const SMALLEST: f32 = 10.0;

/// `tiles`; `open` is what a press of tile `n` sends, for those that do
/// anything.
pub(super) fn tiles<'a>(
    tiles: &'a Tiles,
    open: impl Fn(usize) -> Message + 'a,
) -> Element<'a, Message> {
    let presses = tiles.tiles.iter().filter(|t| t.action.is_some()).count();
    if super::heard::gathering() {
        for (n, tile) in tiles
            .tiles
            .iter()
            .enumerate()
            .filter(|(_, t)| t.action.is_some())
        {
            super::heard::row(|| tile.title.clone(), open(n));
        }
    }
    let map = Layered::new(Map {
        tiles,
        open: Box::new(open),
    })
    .usual(usual(tiles));
    super::jump::spots(map, presses)
}

/// How tall `tiles` are where nothing says.
pub(super) fn usual(tiles: &Tiles) -> f32 {
    match tiles.tall {
        0 => USUAL,
        tall => tall as f32,
    }
}

struct Map<'a> {
    tiles: &'a Tiles,
    open: Box<dyn Fn(usize) -> Message + 'a>,
}

/// `sizes`, the largest first, as tiles that fill `room`: each as near to a
/// square as laying them out in rows along the shorter side makes them.
fn squarified(sizes: &[f64], room: Rectangle) -> Vec<Rectangle> {
    let total: f64 = sizes.iter().sum();
    let mut out = Vec::with_capacity(sizes.len());
    if total <= 0.0 || room.width <= 0.0 || room.height <= 0.0 {
        return vec![Rectangle::new(room.position(), Size::ZERO); sizes.len()];
    }
    let scale = f64::from(room.width) * f64::from(room.height) / total;
    let areas: Vec<f64> = sizes.iter().map(|s| s * scale).collect();
    let mut left = room;
    let mut from = 0;
    // How far from square the worst of a row is, `side` long.
    let worst = |row: &[f64], side: f64| {
        let sum: f64 = row.iter().sum();
        let (least, most) = row
            .iter()
            .fold((f64::MAX, 0.0f64), |(l, m), a| (l.min(*a), m.max(*a)));
        let square = side * side;
        (square * most / (sum * sum)).max(sum * sum / (square * least.max(1e-9)))
    };
    while from < areas.len() {
        let side = f64::from(left.width.min(left.height)).max(1e-3);
        let mut to = from + 1;
        while to < areas.len() && worst(&areas[from..=to], side) <= worst(&areas[from..to], side) {
            to += 1;
        }
        let sum: f64 = areas[from..to].iter().sum();
        let thick = (sum / side) as f32;
        let down = left.width >= left.height;
        let mut along = 0.0f32;
        for area in &areas[from..to] {
            let long = (area / sum * side) as f32;
            out.push(match down {
                true => Rectangle::new(Point::new(left.x, left.y + along), Size::new(thick, long)),
                false => Rectangle::new(Point::new(left.x + along, left.y), Size::new(long, thick)),
            });
            along += long;
        }
        match down {
            true => {
                left.x += thick;
                left.width = (left.width - thick).max(0.0);
            }
            false => {
                left.y += thick;
                left.height = (left.height - thick).max(0.0);
            }
        }
        from = to;
    }
    out
}

/// A tile where it is drawn, and a group's name.
struct Laid {
    tiles: Vec<(usize, Rectangle)>,
    names: Vec<(usize, Rectangle)>,
}

fn shrunk(r: Rectangle, by: f32) -> Rectangle {
    Rectangle::new(
        Point::new(r.x + by, r.y + by),
        Size::new(
            (r.width - 2.0 * by).max(0.0),
            (r.height - 2.0 * by).max(0.0),
        ),
    )
}

impl Map<'_> {
    fn laid(&self, size: Size) -> Laid {
        let room = Rectangle::new(
            Point::new(-GAP / 2.0, HEAD),
            Size::new(size.width + GAP, size.height - HEAD + GAP / 2.0),
        );
        let sized = |n: usize| self.tiles.tiles[n].size;
        // Each group's tiles, the largest first, and the groups by what
        // theirs come to.
        let mut groups: Vec<(usize, Vec<usize>, f64)> = Vec::new();
        let count = self.tiles.groups.len().max(1);
        for group in 0..count {
            let of = self.tiles.tiles.iter().enumerate();
            let mut of: Vec<usize> = of
                .filter(|(_, t)| (t.group as usize).min(count - 1) == group && t.size > 0.0)
                .map(|(n, _)| n)
                .collect();
            of.sort_by(|a, b| sized(*b).total_cmp(&sized(*a)));
            let total = of.iter().map(|n| sized(*n)).sum::<f64>();
            if total > 0.0 {
                groups.push((group, of, total));
            }
        }
        groups.sort_by(|a, b| b.2.total_cmp(&a.2));
        let mut laid = Laid {
            tiles: Vec::new(),
            names: Vec::new(),
        };
        let one = groups.len() < 2;
        let totals: Vec<f64> = groups.iter().map(|g| g.2).collect();
        for ((group, of, _), place) in groups.iter().zip(squarified(&totals, room)) {
            let mut place = match one {
                true => place,
                false => shrunk(place, GROUPS_APART / 2.0 - GAP / 2.0),
            };
            if !one && place.width > 46.0 && place.height > 46.0 {
                let name = Rectangle::new(place.position(), Size::new(place.width, NAME));
                laid.names.push((*group, name));
                place.y += NAME;
                place.height -= NAME;
            }
            let sizes: Vec<f64> = of.iter().map(|n| sized(*n)).collect();
            for (n, at) in of.iter().zip(squarified(&sizes, place)) {
                laid.tiles.push((*n, shrunk(at, GAP / 2.0)));
            }
        }
        laid
    }

    /// The tone of a tile of `value`: from the ground's grey to its colour,
    /// soft enough for the window's text to read on.
    fn tone(&self, value: f64) -> Color {
        let still = theme::mix(theme::bg(), theme::fg(), 0.09);
        if !value.is_finite() {
            return still;
        }
        let full = self.tiles.full.abs().max(1e-9);
        let part = (value.abs() / full).clamp(0.0, 1.0) as f32;
        let ink = match value < 0.0 {
            true => self.tiles.below,
            false => self.tiles.above,
        };
        let strong = theme::mix(theme::bg(), ink_mark(ink), 0.64);
        theme::mix(still, strong, part.powf(0.8))
    }

    fn under(&self, laid: &Laid, at: Point) -> Option<usize> {
        let found = laid.tiles.iter().find(|(_, r)| r.contains(at));
        found.map(|(n, _)| *n)
    }

    /// What the colours say: the two ends of the scale, and between them
    /// the tones from one to the other.
    fn draw_scale(&self, frame: &mut Frame, width: f32) {
        let full = self.tiles.full.abs();
        let places = if full.fract() == 0.0 { 0 } else { 1 };
        let most = signed(full, places, &self.tiles.unit);
        let least = number_words(-full, places, &self.tiles.unit);
        let long = width_of(&most, ts::CAPTION, crate::fonts::UI);
        let middle = HEAD / 2.0 - 2.0;
        const STEP: f32 = 15.0;
        let left = width - long - 6.0 - 7.0 * STEP;
        let words = |content: String, x: f32, right: bool| Text {
            content,
            position: Point::new(x, middle),
            align_x: match right {
                true => iced::alignment::Horizontal::Right.into(),
                false => iced::alignment::Horizontal::Left.into(),
            },
            align_y: iced::alignment::Vertical::Center,
            ..words_in(theme::dim(), ts::CAPTION)
        };
        frame.fill_text(words(least, left - 6.0, true));
        frame.fill_text(words(most, width, true));
        for n in 0..7 {
            let value = full * (f64::from(n) - 3.0) / 3.0;
            let corners = match n {
                0 => iced::border::left(2.0),
                6 => iced::border::right(2.0),
                _ => iced::border::Radius::from(0.0),
            };
            let at = Point::new(left + n as f32 * STEP, middle - 3.5);
            let body = Path::rounded_rectangle(at, Size::new(STEP, 7.0), corners);
            frame.fill(&body, self.tone(value));
        }
    }

    /// Draw tile `n`; whether all it says is there to read.
    fn draw_tile(&self, frame: &mut Frame, n: usize, at: Rectangle, lit: bool) -> bool {
        let tile = &self.tiles.tiles[n];
        if at.width < 0.5 || at.height < 0.5 {
            return false;
        }
        let radius = 3.0f32.min(at.width / 4.0).min(at.height / 4.0);
        let body = Path::rounded_rectangle(at.position(), at.size(), radius.into());
        let tone = self.tone(tile.value);
        let tone = if lit {
            theme::mix(tone, theme::fg(), 0.10)
        } else {
            tone
        };
        frame.fill(&body, tone);
        let font = crate::fonts::UI_MEDIUM;
        // As large as the tile lets it be, and its number under it where
        // there is height for both.
        let Some((name, size)) = named(&tile.title, at.size(), font) else {
            return false;
        };
        let whole = !name.iter().any(|line| line.ends_with('…'));
        let line = size * 1.32;
        let tall = line * name.len() as f32;
        let under = (size * 0.86).max(SMALLEST);
        let both = !tile.text.is_empty()
            && at.height >= tall + under * 1.32 + 4.0
            && width_of(&tile.text, under, crate::fonts::UI) <= at.width - 4.0;
        let middle = at.center();
        let words = |content: String, y: f32, size: f32, font: iced::Font, strength: f32| Text {
            content,
            position: Point::new(middle.x, y),
            font,
            align_x: iced::alignment::Horizontal::Center.into(),
            align_y: iced::alignment::Vertical::Center,
            ..words_in(theme::with_alpha(theme::fg(), strength), size)
        };
        let all = tall + if both { under * 1.32 } else { 0.0 };
        let mut y = middle.y - all / 2.0;
        for words_of_it in name {
            frame.fill_text(words(words_of_it, y + line / 2.0, size, font, 1.0));
            y += line;
        }
        if both {
            let text = tile.text.clone();
            let y = y + under * 0.66;
            frame.fill_text(words(text, y, under, crate::fonts::UI, 0.86));
        }
        whole && (both || tile.text.is_empty())
    }
}

/// `title` as a tile of `size` says it: its lines and how large they are.
/// On one line as large as there is room for, else on two, else cut; and
/// nothing where too little of it would be left to know it by.
fn named(title: &str, size: Size, font: iced::Font) -> Option<(Vec<String>, f32)> {
    let room = size.width - if size.width > 64.0 { 10.0 } else { 3.0 };
    let large = ((size.width * size.height).sqrt() / 7.5).clamp(SMALLEST, LARGEST);
    let fits = |words: &str, at: f32| width_of(words, at, font) <= room;
    let whole = match fits(title, large) {
        true => large,
        false => (large * room / width_of(title, large, font).max(1.0)).max(SMALLEST),
    };
    if size.height < whole + 5.0 {
        return None;
    }
    if fits(title, whole + 0.01) {
        return Some((vec![title.to_string()], whole));
    }
    if size.height >= 2.0 * SMALLEST * 1.32 + 2.0
        && let Some([first, second]) = halves(title)
        && fits(&first, SMALLEST)
        && fits(&second, SMALLEST)
    {
        return Some((vec![first, second], SMALLEST));
    }
    let name = cut(title, room, SMALLEST, font);
    says_enough(&name, title).then(|| (vec![name], SMALLEST))
}

/// Whether `cut`, what `title` was cut to, still tells what it is: half of
/// it, and of a name in letters, four at the least.
fn says_enough(cut: &str, title: &str) -> bool {
    let kept = cut.trim_end_matches('…').chars().count();
    let half = kept * 2 >= title.chars().count();
    match title.is_ascii() {
        true => kept >= 6 || (kept >= 4 && half),
        false => kept >= 2 && half,
    }
}

/// `title` in two, at the space nearest its middle. One with no spaces is
/// broken beside a letter of a script that is broken anywhere, so never
/// within the `300ETF` of `沪深300ETF`.
fn halves(title: &str) -> Option<[String; 2]> {
    let letters: Vec<char> = title.chars().collect();
    let wide = |c: char| super::archview::wide(c);
    // How wide the first `n` letters are, others half as wide as those.
    let until = |n: usize| {
        letters[..n]
            .iter()
            .map(|c| 1 + i32::from(wide(*c)))
            .sum::<i32>()
    };
    let all = until(letters.len());
    let nearest = |places: Vec<usize>| {
        let from_middle = |n: &usize| ((2 * until(*n) - all).abs(), std::cmp::Reverse(*n));
        places.into_iter().min_by_key(from_middle)
    };
    let of = |part: &[char]| part.iter().collect::<String>();
    let spaces = (1..letters.len()).filter(|n| letters[*n] == ' ').collect();
    if let Some(n) = nearest(spaces) {
        return Some([of(&letters[..n]), of(&letters[n + 1..])]);
    }
    let apart = |n: &usize| wide(letters[*n - 1]) || wide(letters[*n]);
    let n = nearest((1..letters.len()).filter(apart).collect())?;
    (letters.len() > 2).then(|| [of(&letters[..n]), of(&letters[n..])])
}

/// What is under the pointer, and what was pressed.
#[derive(Default)]
pub(super) struct State {
    over: Option<usize>,
    pressed: Option<usize>,
}

impl canvas::Program<Message> for Map<'_> {
    type State = State;

    fn update(
        &self,
        state: &mut State,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Option<Action<Message>> {
        let over = cursor
            .position_in(bounds)
            .and_then(|at| self.under(&self.laid(bounds.size()), at));
        let opens = |n: &usize| self.tiles.tiles[*n].action.is_some();
        match event {
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                state.pressed = over.filter(opens);
                if state.pressed.is_some() {
                    return Some(Action::capture());
                }
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if let Some(n) = state.pressed.take().filter(|n| over == Some(*n)) {
                    return Some(Action::publish((self.open)(n)).and_capture());
                }
            }
            _ => {}
        }
        (std::mem::replace(&mut state.over, over) != over).then(Action::request_redraw)
    }

    fn draw(
        &self,
        state: &State,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: Cursor,
    ) -> Vec<Geometry> {
        let size = bounds.size();
        let laid = self.laid(size);
        let mut frame = Frame::new(renderer, size);
        self.draw_scale(&mut frame, size.width);
        for (group, at) in &laid.names {
            let name = &self.tiles.groups[*group];
            frame.fill_text(Text {
                content: cut(name, at.width - 4.0, ts::CAPTION, crate::fonts::UI_MEDIUM),
                position: Point::new(at.x + 1.0, at.center_y() - 0.5),
                font: crate::fonts::UI_MEDIUM,
                align_y: iced::alignment::Vertical::Center,
                ..words_in(theme::fg_muted(), ts::CAPTION)
            });
        }
        let mut unsaid = None;
        for (n, at) in &laid.tiles {
            let over = state.over == Some(*n);
            if !self.draw_tile(&mut frame, *n, *at, over) && over {
                unsaid = Some(*n);
            }
        }
        if super::jump::spotting() {
            for (n, at) in &laid.tiles {
                let place = *at + iced::Vector::new(bounds.x, bounds.y);
                if self.tiles.tiles[*n].action.is_some() && at.width >= 8.0 && at.height >= 8.0 {
                    super::jump::spot(place, bounds, (self.open)(*n));
                }
            }
        }
        let mut layers = vec![frame.into_geometry()];
        let over = state.over.and_then(|n| {
            let found = laid.tiles.iter().find(|(m, _)| *m == n);
            found.map(|(_, at)| (n, *at))
        });
        if let Some((n, at)) = over {
            let tile = &self.tiles.tiles[n];
            let mut over = Frame::new(renderer, size);
            let ring = Path::rounded_rectangle(at.position(), at.size(), 3.0.into());
            let pen = Stroke::default().with_width(1.2);
            over.stroke(&ring, pen.with_color(theme::with_alpha(theme::fg(), 0.55)));
            // What it had no room for.
            if unsaid == Some(n) {
                let words = match tile.text.is_empty() {
                    true => tile.title.clone(),
                    false => format!("{}  {}", tile.title, tile.text),
                };
                super::diagram::draw_tip(&mut over, size, at, words);
            }
            layers.push(over.into_geometry());
        }
        layers
    }

    fn mouse_interaction(
        &self,
        state: &State,
        _bounds: Rectangle,
        _cursor: Cursor,
    ) -> mouse::Interaction {
        // The tile it was over last may be of a page gone since.
        let over = state.over.and_then(|n| self.tiles.tiles.get(n));
        match over.is_some_and(|tile| tile.action.is_some()) {
            true => mouse::Interaction::Pointer,
            false => mouse::Interaction::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tiles fill their room, none over another, each as large beside
    /// the others as it is.
    #[test]
    fn tiles_fill_their_room_by_their_sizes() {
        let sizes = [60.0, 30.0, 20.0, 12.0, 8.0, 5.0, 2.0, 1.0];
        let room = Rectangle::new(Point::new(10.0, 20.0), Size::new(640.0, 300.0));
        let laid = squarified(&sizes, room);
        let total: f64 = sizes.iter().sum();
        let all = f64::from(room.width * room.height);
        for (size, at) in sizes.iter().zip(&laid) {
            let area = f64::from(at.width * at.height);
            assert!((area / all - size / total).abs() < 1e-3, "{size}: {at:?}");
            assert!(at.x >= room.x - 0.1 && at.y >= room.y - 0.1);
            assert!(at.x + at.width <= room.x + room.width + 0.1);
            assert!(at.y + at.height <= room.y + room.height + 0.1);
        }
        for (n, a) in laid.iter().enumerate() {
            for b in &laid[n + 1..] {
                let over = a.intersection(b).map_or(0.0, |r| r.width * r.height);
                assert!(over < 1.0, "{a:?} over {b:?}");
            }
        }
    }

    #[test]
    fn a_name_cut_to_nearly_nothing_is_left_out() {
        for (cut, title) in [
            ("Pharmac…", "Pharmaceuticals"),
            ("Alumi…", "Aluminium"),
            ("供气…", "供气供热"),
            ("Steel", "Steel"),
        ] {
            assert!(says_enough(cut, title), "{cut}");
        }
        for (cut, title) in [
            ("Dep…", "Department Stores"),
            ("St…", "Steel Products"),
            ("Chine…", "Chinese Medicine"),
            ("供…", "供气供热"),
            ("…", "银行"),
        ] {
            assert!(!says_enough(cut, title), "{cut}");
        }
    }

    #[test]
    fn a_name_is_broken_where_it_can_be() {
        let broken = |title: &str| halves(title).map(|[a, b]| format!("{a}|{b}"));
        for (title, to) in [
            ("Home Goods", "Home|Goods"),
            ("Department Stores and More", "Department|Stores and More"),
            ("贵州茅台", "贵州|茅台"),
            ("今世缘", "今世|缘"),
            // Never within a word or a number of another script.
            ("沪深300ETF东湖", "沪深300ETF|东湖"),
            ("中证A500ETF金桥", "中证A500ETF|金桥"),
            ("沪深300 华泰柏瑞", "沪深300|华泰柏瑞"),
            ("TCL科技", "TCL|科技"),
            ("上证50ETF华夏基金", "上证50ETF|华夏基金"),
        ] {
            assert_eq!(broken(title).as_deref(), Some(to));
        }
        for whole in ["Énergie", "Semiconductors", "Энергия", "银行", "A", ""] {
            assert_eq!(broken(whole), None, "{whole}");
        }
    }

    #[test]
    fn nothing_to_lay_out_is_laid_out() {
        let room = Rectangle::new(Point::ORIGIN, Size::new(100.0, 50.0));
        assert!(squarified(&[], room).is_empty());
        assert_eq!(squarified(&[0.0, 0.0], room).len(), 2);
        let none = Rectangle::new(Point::ORIGIN, Size::ZERO);
        assert_eq!(squarified(&[3.0, 1.0], none).len(), 2);
    }
}
