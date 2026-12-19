//! The roadmap page (see `app::roadpage`): a level of the project drawn
//! as stops to read — a card each, in rows from where reading starts
//! down — and the roads between them, on the architecture page's canvas
//! and beside its panel. A card shows how much of its stop is ticked; the
//! stops whose way is open stand out from those further on, the roads
//! walked are in the accent, and the stop to read next wears its mark.
//! Where the model planned a route across the level, the map is drawn
//! along it: a stage of the route after another, each under its name, the
//! stops it turns on and those a glance is enough for labelled so. A text's
//! map runs as the text does, line after line from left to right: a card
//! for each of its files under its part's name, and inside a file a line
//! for each section, its statements after it.
//! Clicked, a stop is picked: lit with its roads, and said in the panel
//! beside. Clicked again — a double click is both — it is gone into, its
//! own level drawn the same way, or its code opened.

use std::cell::RefCell;
use std::rc::Rc;

use iced::widget::{column, row};

use super::*;
use crate::RoadMsg;
use crate::roadmap::{Drawn, Kind, Map, Reading, Stage, State, Stop, Weight};

/// A stop's card.
const CARD_W: f32 = 224.0;
/// A card with its count under what it is for; a symbol's, which has none.
const CARD_H: f32 = 88.0;
const SYMBOL_H: f32 = 62.0;
/// Between two cards in a row: room for a road past them.
const CARD_GAP: f32 = 34.0;
/// Between two rows: room for the roads.
const CARD_ROW_GAP: f32 = 56.0;
/// Between two lines of one section of a text.
const SECTION_LINE_GAP: f32 = 30.0;
/// The least room between a road and the map's side.
const ROAD_EDGE: f32 = 10.0;
/// From this many roads a level is drawn by its main roads — one into
/// each stop — and the rest as a stop of theirs is lit: every road of a
/// file of forty symbols, drawn at once, was a board of wires.
const MAIN_ROADS_FROM: usize = 30;
/// How thick a card's bar is: the Progress view's.
const BAR_GIRTH: f32 = 4.0;
/// The mark of the stop to read next, at its card's corner.
const NEXT_R: f32 = 10.0;
/// Where a card's name begins, past its mark.
const TITLE_X: f32 = 16.0;
/// A card's mark: a ring, with the outline's tick in it once it is read.
const MARK_R: f32 = 4.5;
/// From one line of what a card says to the next.
const LINE_PITCH: f32 = 18.0;
/// The most of what a stop is for its card says, in characters: its
/// first sentence, cut to the card's two lines.
const SAID_MAX: usize = 160;
/// How far short of the card it comes into a road stops: its head points
/// at the card, and is not lost in the card's border.
const ROAD_END_GAP: f32 = 3.0;

/// A layout, by what it was laid out for: the map's revision and the
/// frame's size.
type RoadLaidFor = (u64, (u32, u32), Rc<Laid>);

thread_local! {
    /// The last layout: the view is built at every frame, and a layout
    /// measures every word it fits.
    static ROAD_LAID: RefCell<Option<RoadLaidFor>> = const { RefCell::new(None) };
    /// The zoom the map was last drawn at.
    static ROAD_ZOOM: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
}

/// The zoom the roadmap was last drawn at: what a zoom from a map fitted
/// to its frame steps from.
pub(crate) fn road_shown_zoom() -> f32 {
    ROAD_ZOOM.with(std::cell::Cell::get)
}

/// What a stop's weight on the route is called, where the route gave it
/// one: on its card, and on its row.
fn weight_said(stop: &Stop) -> Option<&'static str> {
    match stop.weight {
        Weight::Key => Some(tr!("Key")),
        Weight::Skim => Some(tr!("Optional")),
        Weight::Normal => None,
    }
}

/// A label on a card — a stop's weight, a box's kind: its words' size, the
/// room round them, and what stands between it and the name before it.
const CHIP: f32 = ts::CAPTION;
const CHIP_PAD: f32 = 6.0;
const CHIP_H: f32 = 17.0;
pub(super) const CHIP_GAP: f32 = 6.0;

/// How wide a weight's label saying `words` is on a card.
pub(super) fn chip_width(words: &str) -> f32 {
    super::super::steady::width_of(words, CHIP, crate::fonts::UI) + 2.0 * CHIP_PAD
}

/// How wide the label of `stop`'s weight is on its card, the gap before
/// it with it: none, where the route gave it none.
fn chip_room(stop: &Stop) -> f32 {
    weight_said(stop).map_or(0.0, |words| chip_width(words) + CHIP_GAP)
}

/// How a label is drawn: its words' ink, what it is filled with, and the
/// line round it.
#[derive(Clone, Copy)]
pub(super) struct Label {
    ink: Color,
    wash: Option<Color>,
    line: Option<Color>,
}

impl Label {
    /// A fact's: grey on a quiet wash, as every fact's label is.
    pub(super) fn fact() -> Self {
        Label {
            ink: theme::fg_muted(),
            wash: Some(theme::with_alpha(theme::fg(), 0.06)),
            line: None,
        }
    }

    /// A weight's. What the level turns on is in the accent on a wash of
    /// it: the one label in a colour, for the one thing on the map that
    /// asks to be noticed. What a glance is enough for is an outline with
    /// nothing in it, lighter than a fact's. Grey on grey, the two read as
    /// one more fact each, and the second as a label switched off.
    pub(super) fn weight(weight: Weight) -> Self {
        match weight {
            Weight::Key => Label {
                ink: theme::accent(),
                wash: Some(theme::with_alpha(theme::accent(), 0.14)),
                line: None,
            },
            _ => Label {
                ink: theme::fg_muted(),
                wash: None,
                line: Some(theme::border()),
            },
        }
    }
}

/// A weight's label drawn on a card, its right end at `right` and its
/// middle at `y`, faded as the card is by `a`: the roadmap's cards', and
/// the architecture's boxes' for what the level turns on.
pub(super) fn draw_chip(
    frame: &mut Frame,
    words: &str,
    weight: Weight,
    right: f32,
    y: f32,
    a: impl Fn(Color) -> Color,
) {
    draw_label(frame, words, Label::weight(weight), right, y, a);
}

/// A label drawn on a card as `look` has it, its right end at `right` and
/// its middle at `y`, faded as the card is by `a`: every label of a card
/// is one shape and one size, whatever it says.
pub(super) fn draw_label(
    frame: &mut Frame,
    words: &str,
    look: Label,
    right: f32,
    y: f32,
    a: impl Fn(Color) -> Color,
) {
    let w = chip_width(words);
    let at = Point::new(right - w, y - CHIP_H / 2.0);
    if let Some(wash) = look.wash {
        let chip = Shape::rounded_rectangle(at, Size::new(w, CHIP_H), (CHIP_H / 2.0).into());
        frame.fill(&chip, a(wash));
    }
    if let Some(line) = look.line {
        // Inside its bounds by half its width: a line as sharp as a card's.
        let chip = Shape::rounded_rectangle(
            Point::new(at.x + 0.5, at.y + 0.5),
            Size::new(w - 1.0, CHIP_H - 1.0),
            ((CHIP_H - 1.0) / 2.0).into(),
        );
        frame.stroke(&chip, Stroke::default().with_width(1.0).with_color(a(line)));
    }
    say(
        frame,
        words.to_string(),
        Point::new(at.x + CHIP_PAD, y),
        CHIP,
        crate::fonts::UI,
        a(look.ink),
    );
}

/// "3/14": what is ticked, of what there is, as the Progress view says
/// it.
fn count_words(done: usize, total: usize) -> String {
    format!(
        "{}/{}",
        super::super::statusbar::thousands(done),
        super::super::statusbar::thousands(total)
    )
}

/// Whether a stop is called by a name of the code: a symbol, unless it is a
/// document's section or statement, whose name is its heading's words.
fn is_code(stop: &Stop) -> bool {
    let symbol = stop.symbol.as_ref();
    stop.kind == Kind::Symbol
        && symbol.is_none_or(|s| {
            super::super::panes::named_in_code(std::path::Path::new(&stop.rel), &s.kind)
        })
}

/// The face a stop's name is in: the code's, for a symbol.
fn name_font(stop: &Stop) -> iced::Font {
    if is_code(stop) {
        crate::fonts::CODE_SEMIBOLD
    } else {
        crate::fonts::UI_SEMIBOLD
    }
}

/// What stands under a stop's name where nothing says what it is for: a
/// symbol's kind, what a file holds by name, else where it is.
fn place_words(stop: &Stop) -> String {
    match &stop.symbol {
        Some(symbol) => kind_words(symbol),
        None if !stop.holds.is_empty() => stop.holds.join(", "),
        None if stop.rel == stop.name => String::new(),
        None => stop.rel.clone(),
    }
}

/// Whether a stop's line names code — what a file holds — and so is in
/// the code's face.
fn line_names_code(stop: &Stop) -> bool {
    let said = stop.about.as_deref().is_some_and(|a| !a.trim().is_empty());
    let document = clew_core::highlight::is_document(std::path::Path::new(&stop.rel));
    !said && stop.symbol.is_none() && !stop.holds.is_empty() && !document
}

/// The face a stop's line is in.
fn line_font(stop: &Stop) -> iced::Font {
    if line_names_code(stop) {
        crate::fonts::CODE
    } else {
        crate::fonts::UI
    }
}

/// What kind of thing a symbol is: a code's in its own word, and a text's
/// in the window's.
fn kind_words(symbol: &crate::roadmap::Symbol) -> String {
    if clew_core::passages::is_passage(&symbol.kind) {
        super::super::panes::kind_in_words(None, &symbol.kind).to_string()
    } else {
        symbol.kind.clone()
    }
}

/// What a stop's card says under its name: what it is for — its first
/// sentence, in two lines at most — else, in one, what it holds or where
/// it is ([`place_words`]). One line cut at the card's edge said "This is
/// the standalone benchma…".
fn card_lines(stop: &Stop) -> Vec<String> {
    let inner = CARD_W - 2.0 * PAD;
    let about = stop
        .about
        .as_deref()
        .and_then(|a| crate::architecture::first_sentence(a, SAID_MAX));
    match about {
        Some(about) => wrap(&about, LINE, crate::fonts::UI, inner, ABOUT_LINES).0,
        None => vec![fit(&place_words(stop), LINE, line_font(stop), inner)],
    }
}

/// How tall the cards of `map` are, all of them one height: a level of
/// symbols', which have no count, shorter; a level where a card says two
/// lines, a line taller.
fn card_height(map: &Map) -> f32 {
    let symbols = !map.stops.is_empty() && map.stops.iter().all(|s| s.kind == Kind::Symbol);
    let lines = map
        .stops
        .iter()
        .map(|s| card_lines(s).len())
        .max()
        .unwrap_or(1)
        .max(1);
    (if symbols { SYMBOL_H } else { CARD_H }) + (lines - 1) as f32 * LINE_PITCH
}

/// The room over a stage of the route for its name.
const STAGE_HEAD: f32 = 26.0;

/// The stage of the route each stop of `map` is read in: where a route is
/// planned, a line of the map holds stops of one stage.
fn stage_of(map: &Map) -> Vec<usize> {
    let mut of = vec![usize::MAX; map.stops.len()];
    for (k, stage) in map.stages.iter().enumerate() {
        for &n in &stage.stops {
            of[n] = k;
        }
    }
    of
}

/// The lines `map` is drawn in, `fits` stops to a line at most: its stops
/// in the order they are read, a line begun where the last is full, where
/// the next stop is of another part of the level or another stage of its
/// route, and where something in the line leads to it — so every road
/// runs down from a line to one under it. A row of more than fit broken under itself by count alone
/// left one stop of it alone on a line, the rest of the level's roads
/// bent round it.
fn lines(map: &Map, fits: usize) -> Vec<Vec<usize>> {
    let fits = fits.max(1);
    match map.drawn {
        Drawn::ByRoads => {}
        Drawn::BySections => return section_lines(map, fits),
        Drawn::InOrder => {
            let lines = map.stages.iter().flat_map(|stage| stage.stops.chunks(fits));
            return lines.map(<[usize]>::to_vec).collect();
        }
    }
    let mut leads: Vec<Vec<usize>> = vec![Vec::new(); map.stops.len()];
    for e in &map.roads {
        leads[e.to].push(e.from);
    }
    let stage = stage_of(map);
    let mut out: Vec<Vec<usize>> = Vec::new();
    for &n in map.rows.iter().flatten() {
        let joins = out.last().is_some_and(|line| {
            line.len() < fits
                && line.first().map(|&m| (map.zone[m], stage[m])) == Some((map.zone[n], stage[n]))
                && !leads[n].iter().any(|from| line.contains(from))
        });
        match out.last_mut() {
            Some(line) if joins => line.push(n),
            _ => out.push(vec![n]),
        }
    }
    out
}

/// The lines of a map read by its sections ([`Map::by_sections`]): each
/// section's own card begins one, and what it holds stands beside it, and
/// under that where it is more than `fits`.
fn section_lines(map: &Map, fits: usize) -> Vec<Vec<usize>> {
    let beside = fits.max(2) - 1;
    let mut out = Vec::new();
    for stage in &map.stages {
        let (first, rest) = stage.stops.split_at(stage.stops.len().min(beside + 1));
        out.push(first.to_vec());
        out.extend(rest.chunks(beside).map(<[usize]>::to_vec));
    }
    out
}

/// Whether `line` of a text's map goes on with the stage of the one before
/// it.
fn goes_on(map: &Map, line: &[usize]) -> bool {
    let begins = |stage: &Stage| stage.stops.first() == line.first();
    map.drawn != Drawn::ByRoads && !map.stages.iter().any(begins)
}

/// How many cards' room is left free before `line`: one, under the card of
/// the section it goes on with.
fn inset_of(map: &Map, line: &[usize]) -> usize {
    usize::from(map.drawn == Drawn::BySections && goes_on(map, line))
}

/// The room over `line` of `map`, under the one before it: little, where
/// it goes on with that one's stage.
fn gap_over(map: &Map, line: &[usize]) -> f32 {
    if goes_on(map, line) {
        SECTION_LINE_GAP
    } else {
        CARD_ROW_GAP
    }
}

/// The room over `stage` of `map` for its name: none, where a text's has
/// none.
fn stage_head(map: &Map, stage: &Stage) -> f32 {
    match map.drawn {
        Drawn::ByRoads => STAGE_HEAD,
        _ if stage.name.is_empty() => 0.0,
        _ => STAGE_HEAD,
    }
}

/// How large `map` is laid out, `fits` stops to a line, its cards `h`
/// tall ([`card_height`]).
fn laid_size(map: &Map, fits: usize, h: f32) -> Size {
    let lines = lines(map, fits);
    let wide = |line: &Vec<usize>| line.len() + inset_of(map, line);
    let widest = lines.iter().map(wide).max().unwrap_or(1).max(1);
    let down = lines.len().max(1);
    Size::new(
        widest as f32 * CARD_W + (widest - 1) as f32 * CARD_GAP + 2.0 * MARGIN,
        down as f32 * h
            + lines
                .iter()
                .skip(1)
                .map(|line| gap_over(map, line))
                .sum::<f32>()
            + map
                .stages
                .iter()
                .map(|stage| stage_head(map, stage))
                .sum::<f32>()
            + 2.0 * MARGIN,
    )
}

/// How many cards stand side by side in a row of `map`, for a frame of
/// `room`: the count the level is shown largest at, fitted to the frame —
/// every row whole where that reads, since a row run on under itself looks
/// like two; a long row broken only where the level would shrink for it.
/// Never more than the frame is wide enough for at the smallest a level
/// opens ([`FIT_LEAST`]): a level too large to show whole runs on down
/// the page, not off its side.
fn across(map: &Map, room: Size) -> usize {
    let longest = map.rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
    // Each count's size once, the cards' height once for them all: what
    // every card says was measured over for each count, three times.
    let h = card_height(map);
    let sizes: Vec<Size> = (1..=longest).map(|fits| laid_size(map, fits, h)).collect();
    let shown_at = |fits: usize| {
        let laid = sizes[fits - 1];
        (room.width / laid.width)
            .min(room.height / laid.height)
            .min(1.0)
    };
    let in_frame = |fits: &usize| sizes[*fits - 1].width * FIT_LEAST <= room.width;
    // Of two that show as large, the one with more side by side.
    (1..=longest)
        .filter(|fits| *fits == 1 || in_frame(fits))
        .max_by(|&a, &b| shown_at(a).total_cmp(&shown_at(b)).then(a.cmp(&b)))
        .unwrap_or(1)
}

/// `map` laid out for a frame of `room`: its [`lines`] of cards, as many
/// to a line as [`across`] says and each line centred — and the roads
/// between them.
fn lay_out_road(map: &Map, room: Size) -> Laid {
    let fits = across(map, room);
    let h = card_height(map);
    let size = laid_size(map, fits, h);
    let inner = size.width - 2.0 * MARGIN;
    let mut rects: Vec<Rectangle> = vec![Rectangle::default(); map.stops.len()];
    let mut y = MARGIN;
    // The stages of a route, each under its name: at the map's side, as
    // the architecture names its bands.
    let stage = stage_of(map);
    let mut labels: Vec<(Point, String)> = Vec::new();
    let mut headed = None;
    for (k, line) in lines(map, fits).into_iter().enumerate() {
        if k > 0 {
            y += gap_over(map, &line);
        }
        let of = line.first().map(|&n| stage[n]).filter(|&k| k != usize::MAX);
        if let Some(k) = of.filter(|k| headed != Some(*k)) {
            headed = Some(k);
            let name = &map.stages[k].name;
            if !name.is_empty() {
                labels.push((Point::new(MARGIN, y + 8.0), name.clone()));
            }
            y += stage_head(map, &map.stages[k]);
        }
        let total = line.len() as f32 * CARD_W + (line.len() - 1) as f32 * CARD_GAP;
        let mut x = if map.drawn == Drawn::ByRoads {
            MARGIN + (inner - total).max(0.0) / 2.0
        } else {
            MARGIN + inset_of(map, &line) as f32 * (CARD_W + CARD_GAP)
        };
        for n in line {
            rects[n] = Rectangle::new(Point::new(x, y), Size::new(CARD_W, h));
            x += CARD_W + CARD_GAP;
        }
        y += h;
    }
    let boxes: Vec<Boxed> = map
        .stops
        .iter()
        .zip(rects)
        .map(|(stop, rect)| {
            let enters = stop.enter.is_some();
            let inner =
                CARD_W - 2.0 * PAD - TITLE_X - if enters { 14.0 } else { 0.0 } - chip_room(stop);
            Boxed {
                rect,
                look: Look::Inner,
                title: fit(&stop.name, TITLE, name_font(stop), inner),
                badge: String::new(),
                lines: card_lines(stop),
                foot: String::new(),
                dots: Vec::new(),
                step: None,
                key: false,
                enters,
            }
        })
        .collect();
    // Each road to a little short of the card it comes into.
    let reached: Vec<Boxed> = boxes
        .iter()
        .map(|b| {
            let mut b = b.clone();
            b.rect.y -= ROAD_END_GAP;
            b.rect.height += ROAD_END_GAP;
            b
        })
        .collect();
    let mut wires = wires_apart(&map.roads, |roads| {
        let mut drawn = super::wires(roads, &reached);
        straighten(&mut drawn, roads, &reached);
        drawn
    });
    let main = main_roads(map, &reached);
    // Room at the sides for the roads that go round a line's end: past
    // the fourth round one end they left the map, where no drag reaches.
    let mut boxes = boxes;
    let (mut left, mut right) = (f32::MAX, f32::MIN);
    for curve in wires.iter().flat_map(|w| &w.path) {
        for t in 0..=12 {
            let x = bezier(curve, t as f32 / 12.0).x;
            (left, right) = (left.min(x), right.max(x));
        }
    }
    let shift = if left < ROAD_EDGE {
        ROAD_EDGE - left
    } else {
        0.0
    };
    if shift > 0.0 {
        for b in &mut boxes {
            b.rect.x += shift;
        }
        for (at, _) in &mut labels {
            at.x += shift;
        }
        for p in wires.iter_mut().flat_map(|w| w.path.iter_mut().flatten()) {
            p.x += shift;
        }
    }
    let width = (size.width + shift).max(right + shift + ROAD_EDGE);
    Laid {
        backbone: main,
        boundary: Rectangle::default(),
        title: String::new(),
        labels,
        width,
        height: size.height,
        boxes,
        wires,
    }
}

/// The roads drawn while no stop is lit: all of them, of a level of few;
/// of a level of many ([`MAIN_ROADS_FROM`]), one into each stop — from
/// what leads to it that stands nearest over it. The rest are drawn as a
/// stop at either end is lit, as the architecture's lesser arrows are.
fn main_roads(map: &Map, boxes: &[Boxed]) -> Vec<bool> {
    if map.drawn != Drawn::ByRoads {
        // From a card to the one beside it or under it: the end of a line
        // is read on from at the next, as any text is.
        let straight = |e: &Edge| {
            let (a, b) = (boxes[e.from].rect, boxes[e.to].rect);
            !e.aside && ((a.y - b.y).abs() < 1.0 || (a.x - b.x).abs() < 1.0)
        };
        return map.roads.iter().map(straight).collect();
    }
    if map.roads.len() < MAIN_ROADS_FROM {
        return vec![true; map.roads.len()];
    }
    // How far over its end a road starts, then how far to its side.
    let reach = |k: usize| {
        let e = &map.roads[k];
        let (a, b) = (boxes[e.from].rect, boxes[e.to].rect);
        (b.y - a.y, (a.center_x() - b.center_x()).abs())
    };
    let mut into: Vec<Option<usize>> = vec![None; map.stops.len()];
    for (k, e) in map.roads.iter().enumerate() {
        let nearer = into[e.to].is_none_or(|was| {
            let (new, old) = (reach(k), reach(was));
            new.0
                .total_cmp(&old.0)
                .then(new.1.total_cmp(&old.1))
                .is_lt()
        });
        if nearer {
            into[e.to] = Some(k);
        }
    }
    let mut main = vec![false; map.roads.len()];
    for k in into.into_iter().flatten() {
        main[k] = true;
    }
    main
}

/// The roads that can run straight down made to: where a card's one road
/// in starts over its middle stretch, it ends under where it starts; where
/// a card's one road out ends under its middle stretch, it starts over
/// where it ends. Its ends spread along each side as arrows' are, a road
/// between two cards one over the other bent twice on its way down.
///
/// One road of a card is one of all its roads, those drawn only as it is
/// lit too: an end moved along a side others end on came to rest on one of
/// theirs. And only where nothing stands between: the curve was led clear
/// of the cards on its way, the straight line is not.
fn straighten(wires: &mut [Wire], roads: &[Edge], boxes: &[Boxed]) {
    let mut out = vec![0usize; boxes.len()];
    let mut into = vec![0usize; boxes.len()];
    for w in wires.iter() {
        out[roads[w.edge].from] += 1;
        into[roads[w.edge].to] += 1;
    }
    // Where along a card's side its roads end.
    let within = |r: Rectangle, x: f32| x >= r.x + r.width * 0.2 && x <= r.x + r.width * 0.8;
    for w in wires.iter_mut() {
        let e = &roads[w.edge];
        let [a, _, _, b] = w.path[0];
        // Through a row of cards it has its own way.
        if w.path.len() != 1 || b.y <= a.y {
            continue;
        }
        let x = if into[e.to] == 1 && within(boxes[e.to].rect, a.x) {
            a.x
        } else if out[e.from] == 1 && within(boxes[e.from].rect, b.x) {
            b.x
        } else {
            continue;
        };
        let under = boxes.iter().enumerate().any(|(n, card)| {
            let r = card.rect;
            n != e.from
                && n != e.to
                && x >= r.x - 3.0
                && x <= r.x + r.width + 3.0
                && r.y < b.y
                && r.y + r.height > a.y
        });
        if under {
            continue;
        }
        let third = (b.y - a.y) / 3.0;
        w.path[0] = [
            Point::new(x, a.y),
            Point::new(x, a.y + third),
            Point::new(x, b.y - third),
            Point::new(x, b.y),
        ];
    }
}

/// `map` laid out for a frame of `room` (cached by `rev`).
fn laid_road(map: &Map, rev: u64, room: Size) -> Rc<Laid> {
    let key = (room.width.round() as u32, room.height.round() as u32);
    if let Some(hit) = ROAD_LAID.with(|l| {
        l.borrow()
            .as_ref()
            .filter(|(r, k, _)| *r == rev && *k == key)
            .map(|(_, _, laid)| laid.clone())
    }) {
        return hit;
    }
    let laid = Rc::new(lay_out_road(map, room));
    ROAD_LAID.with(|l| *l.borrow_mut() = Some((rev, key, laid.clone())));
    laid
}

/// Whether a stop is read: everything in it ticked.
fn is_read(reading: &Reading, n: usize) -> bool {
    reading.state.get(n) == Some(&State::Read)
}

/// The colour of a stop's mark: the accent's where it is read — the
/// outline's tick is — or begun, or the one to read next; quiet for the
/// rest.
fn dot_colour(reading: &Reading, n: usize) -> Color {
    let begun = reading.begun(n);
    if begun || reading.next == Some(n) {
        theme::accent()
    } else {
        theme::dim()
    }
}

/// The canvas: a level of the roadmap, as [`lay_out_road`] lays it out,
/// at `zoom`.
struct RoadCanvas<'a> {
    map: &'a Map,
    reading: Rc<Reading>,
    laid: Rc<Laid>,
    rev: u64,
    zoom: f32,
    about: Option<Point>,
    /// The stop the side panel says.
    pointed: Option<usize>,
}

impl Diagram for RoadCanvas<'_> {
    fn laid(&self) -> &Laid {
        &self.laid
    }

    fn rev(&self) -> u64 {
        self.rev
    }

    fn zoom(&self) -> f32 {
        self.zoom
    }

    fn about(&self) -> Option<Point> {
        self.about
    }

    fn pointed(&self) -> Option<usize> {
        self.pointed
    }

    fn says_point(&self, n: Option<usize>) -> Message {
        Message::Road(RoadMsg::Point(n))
    }

    fn says_zoom_by(&self, factor: f32, about: Option<Point>) -> Message {
        Message::Road(RoadMsg::ZoomBy { factor, about })
    }

    /// Going into stop `n`: its own level, else its code.
    fn enter(&self, n: usize) -> Option<Message> {
        let stop = self.map.stops.get(n)?;
        if stop.enter.is_some() {
            Some(Message::Road(RoadMsg::Enter(n)))
        } else if stop.open.is_some() {
            Some(Message::Road(RoadMsg::Open(n)))
        } else {
            None
        }
    }
}

impl RoadCanvas<'_> {
    /// The colour of road `k` and how wide it is drawn: with a stop lit,
    /// its own roads strong and the rest faint; at rest, the roads walked
    /// in the accent and every other plain to see — on a map nothing of
    /// is read yet, a road drawn faint for "further on" was every road,
    /// and none of them could be made out. Colours with no see-through:
    /// a line shows through nothing of its own head.
    fn road_colour(&self, k: usize, lit: Option<usize>) -> (Color, f32) {
        let (colour, width, _) = self.road_style(k, lit);
        (colour, width)
    }

    /// [`Self::road_colour`], and where the road is drawn among the rest:
    /// the higher over the lower.
    fn road_style(&self, k: usize, lit: Option<usize>) -> (Color, f32, u8) {
        let e = &self.map.roads[k];
        let r = &self.reading;
        let quiet = |part: f32| theme::mix(theme::bg(), theme::fg_muted(), part);
        match lit {
            Some(l) if e.from == l => (theme::accent(), 2.0, 4),
            Some(l) if e.to == l => (quiet(0.95), 1.8, 3),
            Some(_) => (quiet(0.16), 1.5, 0),
            // As wide as the rest: a level read through is all of it
            // walked, and wider it was a page of heavy lines.
            None if r.begun(e.from) && (r.begun(e.to) || r.next == Some(e.to)) => {
                (theme::accent(), 1.6, 2)
            }
            None => (quiet(0.5), 1.5, 1),
        }
    }
}

/// How long a road's head is, for a line `width` wide.
fn head_long(width: f32) -> f32 {
    6.5 + width * 1.5
}

/// The curve `c` as far as `t` (0 to 1) of the way along it.
fn curve_until(c: &[Point; 4], t: f32) -> [Point; 4] {
    let part = |a: Point, b: Point| Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
    let (ab, bc, cd) = (part(c[0], c[1]), part(c[1], c[2]), part(c[2], c[3]));
    let (abc, bcd) = (part(ab, bc), part(bc, cd));
    [c[0], ab, abc, part(abc, bcd)]
}

/// A road's last stretch as it is drawn where it comes down into a card:
/// the curve brought to a point over its end — the head's length and a
/// little — and from there straight down. A road swept in from the side
/// came to its card with its head on a slant.
fn landing(last: &[Point; 4], width: f32) -> Option<([Point; 4], Point)> {
    let stem = head_long(width) + 3.0;
    let [from, out, down, tip] = *last;
    let fall = tip.y - from.y;
    let upright = (out.x - from.x).abs() < 0.01 && (down.x - tip.x).abs() < 0.01;
    if !upright || down.y > tip.y || fall < stem + 12.0 {
        return None;
    }
    let over = Point::new(tip.x, tip.y - stem);
    // The same curve, in the room the stem leaves it.
    let part = (fall - stem) / fall;
    Some((
        [
            from,
            Point::new(from.x, from.y + (out.y - from.y) * part),
            Point::new(tip.x, over.y - (tip.y - down.y) * part),
            over,
        ],
        over,
    ))
}

/// One road's line, from under the card it leaves to inside its head: on
/// a halo of the page's colour, so two that cross stay apart. It stops
/// in its head, not at its point — a line run on to the point blunted it.
fn stroke_road(frame: &mut Frame, w: &Wire, colour: Color, width: f32) {
    let last = w.last();
    let tip = last[3];
    let inside = head_long(width) * 0.7;
    let before = &w.path[..w.path.len() - 1];
    let line = match landing(last, width) {
        Some((curve, _)) => Shape::new(|p| {
            p.move_to(w.start());
            for c in before {
                p.bezier_curve_to(c[1], c[2], c[3]);
            }
            p.bezier_curve_to(curve[1], curve[2], curve[3]);
            p.line_to(Point::new(tip.x, tip.y - inside));
        }),
        None => {
            let mut t = 1.0_f32;
            while t > 0.0 {
                let at = bezier(last, t);
                if (at.x - tip.x).hypot(at.y - tip.y) >= inside {
                    break;
                }
                t -= 1.0 / 64.0;
            }
            let end = curve_until(last, t.max(0.0));
            Shape::new(|p| {
                p.move_to(w.start());
                for c in before {
                    p.bezier_curve_to(c[1], c[2], c[3]);
                }
                p.bezier_curve_to(end[1], end[2], end[3]);
            })
        }
    };
    frame.stroke(
        &line,
        Stroke::default()
            .with_width(width + 3.5)
            .with_color(theme::with_alpha(theme::bg(), 0.75)),
    );
    frame.stroke(
        &line,
        Stroke::default().with_width(width).with_color(colour),
    );
}

/// One road's head, at its end and pointing along it — straight down,
/// where it comes down into a card ([`landing`]): swept back, its wings
/// wider than they are long behind its middle.
fn road_head(frame: &mut Frame, w: &Wire, colour: Color, width: f32) {
    let long = head_long(width);
    let tip = w.last()[3];
    let from = match landing(w.last(), width) {
        Some((_, over)) => over,
        None => head_base(w.last(), long),
    };
    let (dx, dy) = (tip.x - from.x, tip.y - from.y);
    let len = dx.hypot(dy).max(1e-3);
    let (ux, uy) = (dx / len, dy / len);
    let back = |by: f32| Point::new(tip.x - ux * by, tip.y - uy * by);
    let (base, middle) = (back(long), back(long * 0.8));
    let half = long * 0.46;
    let head = Shape::new(|p| {
        p.move_to(tip);
        p.line_to(Point::new(base.x - uy * half, base.y + ux * half));
        p.line_to(middle);
        p.line_to(Point::new(base.x + uy * half, base.y - ux * half));
        p.close();
    });
    frame.fill(&head, colour);
}

impl canvas::Program<Message> for RoadCanvas<'_> {
    type State = LevelState;

    fn update(
        &self,
        state: &mut LevelState,
        event: &iced::Event,
        bounds: Rectangle,
        cursor: iced::advanced::mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        self.handle(state, event, bounds, cursor)
    }

    fn draw(
        &self,
        state: &LevelState,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: iced::advanced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let size = bounds.size();
        let pan = self.pan(state, size);
        let laid = &self.laid;
        // The stop lit: the one picked, which the panel says. Its roads
        // are drawn strong, the stops they join lit with it, the rest
        // faded. The one under the pointer is shown to be there, no more.
        let lit = self.pointed;
        let over = if state.dragging { None } else { state.hover };
        let near: HashSet<usize> = match lit {
            Some(l) => self
                .map
                .roads
                .iter()
                .filter(|e| e.from == l || e.to == l)
                .flat_map(|e| [e.from, e.to])
                .chain([l])
                .collect(),
            None => HashSet::new(),
        };
        let placing = |frame: &mut Frame| {
            frame.translate(pan);
            frame.scale(self.zoom);
        };
        // The roads drawn: the level's main roads, and every road of the
        // stop lit. The faintest first, the strongest over them.
        let shown = |w: &&Wire| {
            let e = &self.map.roads[w.edge];
            laid.backbone.get(w.edge).copied().unwrap_or(true)
                || lit.is_some_and(|l| e.from == l || e.to == l)
        };
        let mut order: Vec<&Wire> = laid.wires.iter().filter(shown).collect();
        order.sort_by_key(|w| self.road_style(w.edge, lit).2);
        let mut under = Frame::new(renderer, size);
        under.with_save(|frame| {
            placing(frame);
            for w in &order {
                let (colour, width) = self.road_colour(w.edge, lit);
                stroke_road(frame, w, colour, width);
            }
        });
        let mut cards = Frame::new(renderer, size);
        cards.with_save(|frame| {
            placing(frame);
            for (n, b) in laid.boxes.iter().enumerate() {
                let dim = lit.is_some() && !near.contains(&n) && over != Some(n);
                draw_stop(
                    frame,
                    b,
                    &self.map.stops[n],
                    &self.reading,
                    n,
                    lit == Some(n),
                    dim,
                    over == Some(n),
                );
            }
        });
        // Jump mode's codes: each card a press does something on, by what
        // shows of it in the window.
        if super::super::jump::spotting() {
            for (i, b) in laid.boxes.iter().enumerate() {
                let in_window = Rectangle {
                    x: bounds.x + pan.x + b.rect.x * self.zoom,
                    y: bounds.y + pan.y + b.rect.y * self.zoom,
                    width: b.rect.width * self.zoom,
                    height: b.rect.height * self.zoom,
                };
                if let Some(seen) = in_window.intersection(&bounds)
                    && seen.width >= 8.0
                    && seen.height >= 8.0
                    && let Some(message) = self.press(i)
                {
                    super::super::jump::spot(seen, bounds, message);
                }
            }
        }
        let mut marks = Frame::new(renderer, size);
        marks.with_save(|frame| {
            placing(frame);
            // The stages' names, each on the map's own ground: a road
            // that crosses to a stage passes behind its name, not through
            // its letters.
            for (at, words) in &laid.labels {
                let w = super::super::steady::width_of(words, LINE, crate::fonts::UI_MEDIUM);
                let ground =
                    Shape::rectangle(Point::new(at.x - 4.0, at.y - 8.0), Size::new(w + 8.0, 16.0));
                frame.fill(&ground, theme::bg());
                say(
                    frame,
                    words.clone(),
                    *at,
                    LINE,
                    crate::fonts::UI_MEDIUM,
                    theme::fg_muted(),
                );
            }
            for w in &order {
                let (colour, width) = self.road_colour(w.edge, lit);
                road_head(frame, w, colour, width);
            }
            if let Some(l) = lit {
                let texts = self.map.stops.iter().all(is_text);
                draw_edge_words(frame, &self.map.roads, laid, l, texts);
            }
            if let Some(b) = self.reading.next.and_then(|n| laid.boxes.get(n)) {
                draw_next(frame, b.rect);
            }
        });
        vec![
            under.into_geometry(),
            cards.into_geometry(),
            marks.into_geometry(),
        ]
    }

    fn mouse_interaction(
        &self,
        state: &LevelState,
        bounds: Rectangle,
        cursor: iced::advanced::mouse::Cursor,
    ) -> iced::advanced::mouse::Interaction {
        self.interaction(state, bounds, cursor)
    }
}

/// The mark of the stop to read next, at its card's corner: a map's pin
/// on the accent, as the main path's numbers stand on the architecture's
/// boxes. Not a play head: that is how the app says "run".
fn draw_next(frame: &mut Frame, r: Rectangle) {
    let at = Point::new(r.x + 1.0, r.y + 1.0);
    frame.fill(&Shape::circle(at, NEXT_R + 1.5), theme::bg());
    frame.fill(&Shape::circle(at, NEXT_R), theme::accent());
    // The pin: a round head and a point under it, the two together in
    // the circle's middle.
    const HEAD: f32 = 3.7;
    let head = Point::new(at.x, at.y - 1.8);
    let tip = Point::new(at.x, at.y + 5.6);
    // A quarter of a circle as a curve.
    let k = HEAD * 0.5523;
    let pin = Shape::new(|p| {
        p.move_to(tip);
        p.bezier_curve_to(
            Point::new(tip.x - 1.2, tip.y - 2.6),
            Point::new(head.x - HEAD, head.y + 2.4),
            Point::new(head.x - HEAD, head.y),
        );
        p.bezier_curve_to(
            Point::new(head.x - HEAD, head.y - k),
            Point::new(head.x - k, head.y - HEAD),
            Point::new(head.x, head.y - HEAD),
        );
        p.bezier_curve_to(
            Point::new(head.x + k, head.y - HEAD),
            Point::new(head.x + HEAD, head.y - k),
            Point::new(head.x + HEAD, head.y),
        );
        p.bezier_curve_to(
            Point::new(head.x + HEAD, head.y + 2.4),
            Point::new(tip.x + 1.2, tip.y - 2.6),
            tip,
        );
        p.close();
    });
    frame.fill(&pin, theme::on_accent());
    frame.fill(&Shape::circle(head, 1.45), theme::accent());
}

/// A stop's card: its mark and its name, what it is for in a line or two, and —
/// where there is something in it to tick — a bar filled to what is
/// ticked with the count at its end. `lit`, its border is the accent's;
/// `dim`, it stands back for the stop that is; `over`, the pointer is on
/// it, and its border is a step stronger.
#[allow(clippy::too_many_arguments)]
fn draw_stop(
    frame: &mut Frame,
    b: &Boxed,
    stop: &Stop,
    reading: &Reading,
    n: usize,
    lit: bool,
    dim: bool,
    over: bool,
) {
    let state = reading.state.get(n).copied().unwrap_or(State::Ahead);
    let next = reading.next == Some(n);
    // Every card at its full strength: a card faded for "further on"
    // read as one that cannot be pressed, and on a map nothing of is
    // read yet that was all of them but one. Back only for the stop lit.
    let fade = if dim { 0.45 } else { 1.0 };
    let a = |c: Color| theme::with_alpha(c, c.a * fade);
    let r = b.rect;
    let body = Shape::rounded_rectangle(r.position(), r.size(), RADIUS.into());
    let shadow = theme::scrim(if theme::is_light() { 0.07 } else { 0.28 });
    let below = Shape::rounded_rectangle(Point::new(r.x, r.y + 2.0), r.size(), RADIUS.into());
    frame.fill(&below, a(shadow));
    frame.fill(&body, theme::bg_panel());
    let (border, width) = if lit || (next && !dim) {
        (theme::accent(), 1.6)
    } else if over {
        (super::over_border(), 1.0)
    } else {
        (theme::border(), 1.0)
    };
    frame.stroke(
        &body,
        Stroke::default().with_width(width).with_color(a(border)),
    );
    // Its mark, as the outline draws a symbol's: a ring, with a tick in
    // it in the accent once it is read.
    let title_y = r.y + PAD + 8.0;
    let dot = Point::new(r.x + PAD + MARK_R + 0.5, title_y);
    let ink = dot_colour(reading, n);
    let pen = |width: f32| {
        Stroke::default()
            .with_width(width)
            .with_line_cap(LineCap::Round)
            .with_line_join(iced::widget::canvas::LineJoin::Round)
            .with_color(a(ink))
    };
    frame.stroke(&Shape::circle(dot, MARK_R), pen(1.4));
    if state == State::Read {
        let tick = Shape::new(|p| {
            p.move_to(Point::new(dot.x - 2.1, dot.y + 0.2));
            p.line_to(Point::new(dot.x - 0.6, dot.y + 1.7));
            p.line_to(Point::new(dot.x + 2.1, dot.y - 1.5));
        });
        frame.stroke(&tick, pen(1.4));
    }
    // What a glance is enough for, in the ink of what is said under a
    // name: it stands back among the names of what must be read.
    let name_ink = if stop.weight == Weight::Skim {
        theme::fg_muted()
    } else {
        theme::fg()
    };
    say(
        frame,
        b.title.clone(),
        Point::new(r.x + PAD + TITLE_X, title_y),
        TITLE,
        name_font(stop),
        a(name_ink),
    );
    if let Some(words) = weight_said(stop) {
        // Its weight on the route, a label at its name's end.
        let right = r.x + r.width - PAD - if b.enters { 14.0 } else { 0.0 };
        draw_chip(frame, words, stop.weight, right, title_y, a);
    }
    if b.enters {
        // A way in: a chevron at its name's end, the accent's when lit.
        let ink = if lit { theme::accent() } else { theme::dim() };
        let cx = r.x + r.width - PAD - 3.0;
        let chevron = Shape::new(|p| {
            p.move_to(Point::new(cx - 3.0, title_y - 4.5));
            p.line_to(Point::new(cx + 1.5, title_y));
            p.line_to(Point::new(cx - 3.0, title_y + 4.5));
        });
        frame.stroke(
            &chevron,
            Stroke::default()
                .with_width(1.6)
                .with_line_cap(LineCap::Round)
                .with_color(a(ink)),
        );
    }
    for (k, line) in b.lines.iter().enumerate() {
        say(
            frame,
            line.clone(),
            Point::new(r.x + PAD, title_y + 22.0 + k as f32 * LINE_PITCH),
            LINE,
            line_font(stop),
            a(theme::fg_muted()),
        );
    }
    if stop.kind == Kind::Symbol {
        return;
    }
    let foot_y = r.y + r.height - PAD - 3.0;
    if stop.total == 0 && stop.kind == Kind::File {
        return;
    }
    if stop.total == 0 {
        // Nothing in it to tick: how much there is of it.
        say(
            frame,
            files_said(stop.sources),
            Point::new(r.x + PAD, foot_y),
            NOTE,
            crate::fonts::UI,
            a(theme::dim()),
        );
        return;
    }
    let done = reading.done.get(n).copied().unwrap_or(0);
    let count = count_words(done, stop.total);
    let count_w = super::super::steady::width_of(&count, NOTE, crate::fonts::UI);
    say(
        frame,
        count,
        Point::new(r.x + r.width - PAD - count_w, foot_y),
        NOTE,
        crate::fonts::UI,
        a(theme::fg_muted()),
    );
    let length = r.width - 2.0 * PAD - count_w - 10.0;
    let track = Shape::rounded_rectangle(
        Point::new(r.x + PAD, foot_y - BAR_GIRTH / 2.0),
        Size::new(length, BAR_GIRTH),
        (BAR_GIRTH / 2.0).into(),
    );
    // The Progress view's bar: the accent on a faint wash of it.
    frame.fill(&track, a(theme::with_alpha(theme::accent(), 0.16)));
    if done > 0 {
        let part = (done as f32 / stop.total as f32).clamp(0.0, 1.0);
        let filled = Shape::rounded_rectangle(
            Point::new(r.x + PAD, foot_y - BAR_GIRTH / 2.0),
            Size::new((length * part).max(BAR_GIRTH), BAR_GIRTH),
            (BAR_GIRTH / 2.0).into(),
        );
        frame.fill(&filled, a(theme::accent()));
    }
}

/// The page: its title and the way in to the level shown, the level's
/// map, and the panel beside it.
pub(crate) fn road_home(app: &App) -> Element<'_, Message> {
    let page = &app.proj.road;
    let close = Message::Road(RoadMsg::Close);
    fn title<'a>(app: &'a App, zoom: Option<Element<'a, Message>>) -> Element<'a, Message> {
        row![
            text(tr!("Roadmap")).size(ts::HEADING).color(theme::fg()),
            space().width(14),
            crumbs(&app.proj.road.trail, |k| Message::Road(RoadMsg::Up(k))),
            space().width(Fill),
        ]
        .push(zoom)
        .spacing(8)
        .height(HEADER_H)
        .align_y(iced::Center)
        .into()
    }
    let shown = page
        .map
        .as_ref()
        .filter(|map| !map.stops.is_empty())
        .zip(app.road_reading());
    let Some((map, reading)) = shown else {
        let header = row![
            title(app, None),
            super::super::chrome::close_button(close.clone())
        ]
        .spacing(8)
        .align_y(iced::Center);
        let said = if page.map.is_some() {
            super::super::sidebar::empty_state(Glyph::Roadmap, tr!("Nothing to Read"), "", None)
        } else {
            super::super::sidebar::loading_state(Glyph::Roadmap, tr!("Reading the Architecture…"))
        };
        return container(column![header, said].spacing(HEADER_GAP))
            .width(Fill)
            .height(Fill)
            .padding([20, 28])
            .into();
    };
    let reading = Rc::new(reading);
    let rev = page.map_rev;
    let chosen = page.zoom;
    let about = page.zoom.about;
    let pointed = page.pointed.filter(|&n| n < map.stops.len());
    let body = iced::widget::responsive(move |size| {
        let width = (size.width - PANEL_W - 16.0 - 2.0).max(240.0);
        let room = Size::new(
            width,
            (size.height - HEADER_H - HEADER_GAP - 2.0).max(120.0),
        );
        let laid = laid_road(map, rev, room);
        let content = Size::new(laid.width, laid.height);
        // A level opens fitted to its frame, no larger than it is and no
        // smaller than reads.
        let zoom = if chosen.fit {
            fit_zoom(content, room).max(FIT_LEAST)
        } else {
            chosen.zoom
        };
        ROAD_ZOOM.with(|z| z.set(zoom));
        let canvas = super::super::layered::Layered::new(RoadCanvas {
            map,
            reading: reading.clone(),
            laid,
            rev,
            zoom,
            about,
            pointed,
        })
        .width(Fill)
        .height(Fill);
        let canvas = super::super::jump::spots(canvas, map.stops.len());
        let framed = container(canvas)
            .padding(1)
            .width(Fill)
            .height(Fill)
            .style(|_| iced::widget::container::Style {
                background: Some(theme::bg().into()),
                border: iced::Border {
                    color: theme::hairline(),
                    width: 1.0,
                    radius: theme::SHEET_RADIUS.into(),
                },
                ..Default::default()
            });
        let header = row![
            title(
                app,
                Some(zoom_controls(app, zoom, |zoom| {
                    Message::Road(RoadMsg::Zoom { zoom, about: None })
                })),
            ),
            container(super::super::chrome::close_button(close.clone()))
                .width(PANEL_W)
                .align_x(iced::alignment::Horizontal::Right),
        ]
        .spacing(16)
        .align_y(iced::Center);
        let panel = match pointed {
            Some(n) => stop_panel(map, &reading, n),
            None => level_panel(app, map, &reading),
        };
        let body = row![
            container(framed).width(Fill).height(Fill),
            panel.width(PANEL_W).height(Fill),
        ]
        .spacing(16);
        container(column![header, body].spacing(HEADER_GAP))
            .width(Fill)
            .height(Fill)
            .into()
    });
    container(body)
        .width(Fill)
        .height(Fill)
        .padding([20, 28])
        .into()
}

/// A stop's mark in the panel, `size` across, as its card has it: a
/// ring, with a tick in it once it is read.
fn state_mark<'a>(reading: &Reading, n: usize, size: f32) -> Element<'a, Message> {
    let mark = if is_read(reading, n) {
        Glyph::CheckCircle
    } else {
        Glyph::Circle
    };
    glyph::icon(mark, dot_colour(reading, n), size)
}

/// A stop's mark in a row of the panel.
fn state_dot<'a>(reading: &Reading, n: usize) -> Element<'a, Message> {
    state_mark(reading, n, 12.0)
}

/// Between a line's bar and its count, at the least.
const LINE_GAP: f32 = 10.0;

/// How far a stop, or a level, is: the Progress view's own bar, filled
/// to what is ticked, and the count at its end.
fn progress_line<'a>(done: usize, total: usize) -> Element<'a, Message> {
    let part = if total == 0 {
        0.0
    } else {
        (done as f32 / total as f32).clamp(0.0, 1.0)
    };
    let count = count_words(done, total);
    let count_w = super::super::steady::width_of(&count, ts::SMALL, crate::fonts::UI);
    inset(
        row![
            super::super::meter::eased_bar(
                part,
                (LINE_ROOM - LINE_GAP - count_w).max(0.0),
                BAR_GIRTH,
                theme::progress,
                super::super::meter::PROGRESS,
            ),
            // The count ends where the rows' counts under it do, whatever
            // the bar's length comes to.
            space().width(Fill),
            text(count)
                .size(ts::SMALL)
                .color(theme::fg_muted())
                .wrapping(Wrapping::None),
        ]
        .align_y(iced::Center),
    )
}

/// A weight's label in the panel: the card's, in a row and beside a
/// title's facts.
pub(super) fn weight_label<'a>(words: &'static str, weight: Weight) -> Element<'a, Message> {
    let look = Label::weight(weight);
    container(
        text(words)
            .size(CHIP)
            .color(look.ink)
            .wrapping(Wrapping::None),
    )
    .padding(theme::chip_pad(CHIP_PAD))
    .style(move |t| {
        let chip = theme::chip(t);
        iced::widget::container::Style {
            background: look.wash.map(Into::into),
            border: iced::Border {
                color: look.line.unwrap_or(Color::TRANSPARENT),
                width: if look.line.is_some() { 1.0 } else { 0.0 },
                ..chip.border
            },
            ..chip
        }
    })
    .into()
}

/// What to look for in a stop and why it matters where it stands on the
/// route, under the stop's row: at its name's edge and nearer it than
/// what comes next.
fn why_line<'a>(why: String) -> Element<'a, Message> {
    container(
        text(why)
            .size(ts::SMALL)
            .line_height(1.45)
            .color(theme::fg_muted()),
    )
    .padding(iced::Padding {
        top: 0.0,
        right: ROW_PAD as f32,
        bottom: 4.0,
        // Past the row's mark, where its name begins.
        left: ROW_PAD as f32 + 12.0 + 8.0,
    })
    .width(Fill)
    .into()
}

/// The heading of the order a level is read in, and at its end what has
/// the model plan the route across it: before the map is drawn along one,
/// the AI's mark; along one, the mark of doing it again; while it plans,
/// that mark turning in its place. A level of more stops than an answer
/// holds keeps the mark, faded; one stop has no order to plan, and the
/// heading stands alone.
fn order_heading<'a>(app: &'a App, map: &Map) -> Element<'a, Message> {
    let page = &app.proj.road;
    let heading = inset(panel_heading(tr!("Reading Order")));
    let too_many = map.stops.len() > crate::roadplan::MOST_STOPS;
    let can = app.road_can_be_planned();
    if !can && !too_many {
        return heading;
    }
    // (A text is read in its author's order till one is planned.)
    let (glyph, colour, name, tip) = if map.stages.is_empty() || !page.planned_here() {
        (
            Glyph::Sparkle,
            theme::accent(),
            tr!("Plan Route"),
            tr!("Plan the Route with AI (One AI Call)"),
        )
    } else {
        (
            Glyph::Refresh,
            theme::fg_muted(),
            tr!("Plan Again"),
            tr!("Plan the Route Again with AI (One AI Call)"),
        )
    };
    let action = if can {
        head_action(
            glyph,
            colour,
            name,
            tip,
            Message::Road(RoadMsg::Plan),
            page.planning_here(),
        )
    } else {
        head_action_faded(glyph, colour, tip)
    };
    row![heading, action].align_y(iced::Center).into()
}

/// A stop as a row of the panel: its mark, its name, and its count at the
/// end; a click points at it.
fn stop_row<'a>(map: &Map, reading: &Reading, n: usize) -> Element<'a, Message> {
    let stop = &map.stops[n];
    let count = if stop.symbol.is_some() || stop.total == 0 {
        String::new()
    } else {
        count_words(reading.done.get(n).copied().unwrap_or(0), stop.total)
    };
    let face = if is_code(stop) {
        crate::fonts::CODE
    } else {
        crate::fonts::UI
    };
    // Its name whole where the row has the room, cut with an ellipsis
    // where it has not: the row's edge cut it mid-letter.
    let count_w = super::super::steady::width_of(&count, ts::SMALL, crate::fonts::UI);
    // Its weight on the route, a label after its name.
    let chip_w = if chip_room(stop) > 0.0 {
        chip_room(stop) - CHIP_GAP + 8.0
    } else {
        0.0
    };
    let room = LINE_ROOM - 12.0 - 8.0 - 8.0 - count_w - 2.0 - chip_w;
    let name_ink = if stop.weight == Weight::Skim {
        theme::fg_muted()
    } else {
        theme::fg()
    };
    let mut line = row![
        state_dot(reading, n),
        text(fit(&stop.name, ts::BASE, face, room))
            .size(ts::BASE)
            .font(face)
            .color(name_ink)
            .wrapping(Wrapping::None),
    ]
    .spacing(8)
    .align_y(iced::Center);
    if let Some(words) = weight_said(stop) {
        line = line.push(weight_label(words, stop.weight));
    }
    let line = line.push(space().width(Fill)).push(
        text(count)
            .size(ts::SMALL)
            .color(theme::fg_muted())
            .wrapping(Wrapping::None),
    );
    panel_link(
        container(line).clip(true),
        Some((stop.name.clone(), Message::Road(RoadMsg::Point(Some(n))))),
    )
}

/// The file a stop's code opens at.
fn way_in(stop: &Stop) -> &str {
    stop.open.as_deref().unwrap_or_default()
}

/// Whether what a stop opens is a text, and no code.
fn is_text(stop: &Stop) -> bool {
    clew_core::highlight::is_document(std::path::Path::new(way_in(stop)))
}

/// A way on from the panel, as a button the panel's width shares: the
/// app's primary one where it is the way reading goes on, else its
/// secondary one.
fn road_way<'a>(label: &'static str, message: Message, primary: bool) -> Element<'a, Message> {
    if !primary {
        return panel_way(label, Some(message));
    }
    button(
        container(
            text(label)
                .size(ts::SMALL)
                .font(crate::fonts::UI_MEDIUM)
                .color(theme::on_accent())
                .wrapping(Wrapping::None),
        )
        .center_x(Fill),
    )
    .style(theme::primary_button)
    .padding([5, 12])
    .width(Fill)
    .on_press(super::super::heard::said(label, message))
    .into()
}

/// What the stops of `map` are, counted, as a label says it.
fn stops_said(map: &Map) -> String {
    let n = map.stops.len();
    let symbols = || map.stops.iter().filter_map(|stop| stop.symbol.as_ref());
    if symbols().count() == n && symbols().any(|s| clew_core::passages::is_passage(&s.kind)) {
        trn!("1 passage", "{n} passages", n)
    } else if symbols().count() == n {
        trn!("1 symbol", "{n} symbols", n)
    } else if map.stops.iter().all(|s| s.kind == Kind::File) {
        files_said(n)
    } else {
        trn!("1 part", "{n} parts", n)
    }
}

/// The level shown: what it is and how far the reader is through it, the
/// stop to read next — with what the route says to look for in it — and
/// every stop in the order they are read in: the route's stages, each
/// under its name, where one is planned. At its foot, the way on: the
/// next stop's code.
fn level_panel<'a>(
    app: &'a App,
    map: &'a Map,
    reading: &Reading,
) -> iced::widget::Container<'a, Message> {
    let (done, total) = reading.ticked(map);
    let mut col = column![
        column![
            panel_head(
                None,
                map.title.clone(),
                false,
                vec![(stops_said(map), None)],
                None,
                None,
            ),
            progress_line(done, total),
        ]
        .spacing(12)
    ]
    .spacing(22);
    if let Some(next) = reading.next {
        let mut said = column![stop_row(map, reading, next)];
        if let Some(why) = map.stops[next].why.clone() {
            said = said.push(why_line(why));
        }
        col = col.push(section(tr!("Next"), said));
    }
    let listed = |stops: &[usize]| -> Element<'a, Message> {
        rows(stops.iter().map(|&n| stop_row(map, reading, n)).collect())
    };
    let mut order = column![order_heading(app, map)].spacing(4);
    if let Some(why) = app.proj.road.failed_here() {
        order = order.push(inset(
            text(tr!("Could not plan it: {why}", why = why.to_string()))
                .size(ts::SMALL)
                .color(theme::danger()),
        ));
    }
    if map.stages.is_empty() {
        order = order.push(listed(&map.order));
    } else {
        // Each stage under its name; what the route left out, last, under
        // none.
        let mut stages = column![].spacing(14);
        for stage in &map.stages {
            let mut of = column![].spacing(2);
            if !stage.name.is_empty() {
                of = of.push(inset(
                    text(stage.name.clone())
                        .size(ts::SMALL)
                        .font(crate::fonts::UI_MEDIUM)
                        .color(theme::fg_muted()),
                ));
            }
            stages = stages.push(of.push(listed(&stage.stops)));
        }
        order = order.push(stages);
    }
    col = col.push(order);
    let foot = reading.next.map(|next| {
        road_way(
            open_words(way_in(&map.stops[next])),
            Message::Road(RoadMsg::Open(next)),
            true,
        )
    });
    panel_frame(col, foot, false)
}

/// The stop picked: what it is and how far the reader is through it,
/// what leads to it and what it leads to — by which calls, the roads say
/// on the map while it is lit. At its foot, the ways on: its code, its
/// own level, its tick.
fn stop_panel<'a>(
    map: &'a Map,
    reading: &Reading,
    n: usize,
) -> iced::widget::Container<'a, Message> {
    let stop = &map.stops[n];
    let back_name = map.title.clone();
    let back = button(
        row![
            glyph::icon(Glyph::ChevronLeft, theme::accent(), 10.0),
            text(map.title.clone())
                .size(ts::SMALL)
                .color(theme::accent())
                .wrapping(Wrapping::None),
        ]
        .spacing(5)
        .align_y(iced::Center),
    )
    .style(theme::toolbar_button)
    .padding([2, ROW_PAD])
    .on_press(super::super::heard::row(
        move || back_name,
        Message::Road(RoadMsg::Point(None)),
    ));
    let done = reading.done.get(n).copied().unwrap_or(0);
    let facts: Vec<Fact> = match &stop.symbol {
        Some(symbol) => vec![(kind_words(symbol), None)],
        None if stop.kind == Kind::Part => vec![(files_said(stop.sources), None)],
        None => Vec::new(),
    };
    // Its weight on the route, with what it is: its card's label.
    let weight = weight_said(stop).map(|words| weight_label(words, stop.weight));
    // Its mark as its rows and its card have it: the ring, ticked once
    // it is read. A dot filled said nothing of that.
    let head = panel_head_marked(
        Some(state_mark(reading, n, 14.0)),
        stop.name.clone(),
        is_code(stop),
        facts,
        weight,
        None,
    );
    let mut top = column![head].spacing(12);
    // Where it is: a file's path, a symbol's with its line.
    let place = match &stop.symbol {
        Some(symbol) => Some(format!("{}:{}", stop.rel, symbol.line)),
        None if stop.kind == Kind::File => Some(stop.rel.clone()),
        None => None,
    };
    if let Some(place) = place {
        top = top.push(inset(
            text(place)
                .size(ts::SMALL)
                .font(crate::fonts::CODE)
                .color(theme::dim()),
        ));
    }
    if stop.symbol.is_none() && stop.total > 0 {
        top = top.push(progress_line(done, stop.total));
    }
    let mut col = column![container(back), top].spacing(18);
    if let Some(about) = stop.about.clone().filter(|a| !a.trim().is_empty()) {
        col = col.push(panel_about(about));
    }
    // What the route says to look for in it, and why it matters there.
    if let Some(why) = stop.why.clone() {
        col = col.push(section(
            tr!("Why It Matters"),
            inset(
                text(why)
                    .size(ts::BASE)
                    .line_height(1.55)
                    .color(theme::fg()),
            ),
        ));
    }
    let from: Vec<Element<'a, Message>> = map
        .reached_by(n)
        .into_iter()
        .map(|e| stop_row(map, reading, e.from))
        .collect();
    if !from.is_empty() {
        col = col.push(section(tr!("Reached From"), rows(from)));
    }
    let to: Vec<Element<'a, Message>> = map
        .leads_to(n)
        .into_iter()
        .map(|m| stop_row(map, reading, m))
        .collect();
    if !to.is_empty() {
        col = col.push(section(tr!("Leads To"), rows(to)));
    }
    // The ways on, side by side: its code first, the accent's while
    // something of it is left to read.
    let unread = reading.state.get(n) != Some(&State::Read);
    let mut ways = row![].spacing(6);
    if stop.open.is_some() {
        ways = ways.push(road_way(
            open_words(way_in(stop)),
            Message::Road(RoadMsg::Open(n)),
            unread,
        ));
    }
    if stop.enter.is_some() {
        ways = ways.push(road_way(
            tr!("Go Inside"),
            Message::Road(RoadMsg::Enter(n)),
            false,
        ));
    }
    if stop.symbol.is_some() {
        let label = if unread {
            tr!("Mark Understood")
        } else {
            tr!("Mark Not Understood")
        };
        ways = ways.push(road_way(label, Message::Road(RoadMsg::Tick(n)), false));
    }
    panel_frame(col, Some(ways.into()), false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archlevel::Edge;
    use crate::roadmap::Symbol;

    fn stop(name: &str) -> Stop {
        Stop {
            name: name.to_string(),
            kind: Kind::File,
            about: None,
            why: None,
            weight: Weight::Normal,
            rel: format!("src/{name}"),
            files: vec![format!("src/{name}")],
            sources: 1,
            held: vec![format!("src/{name}")],
            holds: Vec::new(),
            after: false,
            symbol: None,
            total: 2,
            entry: false,
            enter: None,
            open: Some(format!("src/{name}")),
        }
    }

    fn road(from: usize, to: usize) -> Edge {
        Edge {
            from,
            to,
            imports: 1,
            ..Edge::default()
        }
    }

    /// `n` stops, joined by `roads`.
    fn map(n: usize, roads: &[(usize, usize)]) -> Map {
        let stops = (0..n).map(|i| stop(&format!("f{i}.py"))).collect();
        let uses = roads.iter().map(|&(a, b)| road(a, b)).collect();
        Map::new("demo".into(), stops, uses, &[])
    }

    /// No two cards of `laid` share ground, and each is inside it.
    fn cards_stand_apart(laid: &Laid) {
        for (i, a) in laid.boxes.iter().enumerate() {
            assert!(a.rect.x >= MARGIN - 0.5 && a.rect.y >= MARGIN - 0.5, "{i}");
            assert!(a.rect.x + a.rect.width <= laid.width - MARGIN + 0.5, "{i}");
            assert!(
                a.rect.y + a.rect.height <= laid.height - MARGIN + 0.5,
                "{i}"
            );
            for (j, b) in laid.boxes.iter().enumerate().skip(i + 1) {
                assert!(
                    a.rect.intersection(&b.rect).is_none(),
                    "cards {i} and {j} overlap: {:?} {:?}",
                    a.rect,
                    b.rect
                );
            }
        }
    }

    /// A press on a stop picks it; on the one picked, goes into its own
    /// level, or opens its code where it has none. The map's canvas is the
    /// architecture's: a click that picks is told to the roadmap.
    #[test]
    fn a_press_picks_a_stop_and_goes_into_the_one_picked() {
        use iced::widget::canvas::Program;
        let mut map = map(3, &[(0, 1), (1, 2)]);
        map.stops[1].enter = Some(Vec::new());
        let laid = Rc::new(lay_out_road(&map, Size::new(1200.0, 800.0)));
        let reading = Rc::new(map.reading(Vec::new(), None));
        let canvas = |pointed| RoadCanvas {
            map: &map,
            reading: reading.clone(),
            laid: laid.clone(),
            rev: 1,
            zoom: 1.0,
            about: None,
            pointed,
        };
        let c = canvas(None);
        for n in 0..3 {
            assert!(
                matches!(c.press(n), Some(Message::Road(RoadMsg::Point(Some(m)))) if m == n),
                "{n}"
            );
        }
        assert!(matches!(
            canvas(Some(0)).press(0),
            Some(Message::Road(RoadMsg::Open(0)))
        ));
        assert!(matches!(
            canvas(Some(1)).press(1),
            Some(Message::Road(RoadMsg::Enter(1)))
        ));
        // A click on the map, by the canvas the two pages share.
        let bounds = Rectangle::new(Point::new(40.0, 120.0), Size::new(laid.width, laid.height));
        let mut state = LevelState::default();
        let mut click = |c: &RoadCanvas<'_>| {
            let r = laid.boxes[1].rect;
            let cursor = iced::advanced::mouse::Cursor::Available(Point::new(
                bounds.x + r.center_x(),
                bounds.y + r.center_y(),
            ));
            let mouse = |e| iced::Event::Mouse(e);
            let left = iced::mouse::Button::Left;
            c.update(
                &mut state,
                &mouse(iced::mouse::Event::ButtonPressed(left)),
                bounds,
                cursor,
            );
            c.update(
                &mut state,
                &mouse(iced::mouse::Event::ButtonReleased(left)),
                bounds,
                cursor,
            )
            .and_then(|action| action.into_inner().0)
        };
        assert!(matches!(
            click(&canvas(None)),
            Some(Message::Road(RoadMsg::Point(Some(1))))
        ));
        assert!(matches!(
            click(&canvas(Some(1))),
            Some(Message::Road(RoadMsg::Enter(1)))
        ));
    }

    /// A route planned is what the map is drawn along: each stage from a
    /// line of its own under its name, its stops in the order they are
    /// read — left to right, then down — and every road running down,
    /// though the route starts at what everything else uses.
    #[test]
    fn a_route_is_drawn_stage_by_stage() {
        use crate::roadmap::Planned;
        crate::fonts::load();
        // f0 uses f1 and f2, which use f3; f4 stands alone.
        let map = map(5, &[(0, 1), (0, 2), (1, 3), (2, 3)]);
        let planned = |names: &[&str]| -> Vec<Planned> {
            names
                .iter()
                .map(|n| Planned {
                    stop: format!("src/{n}"),
                    ..Planned::default()
                })
                .collect()
        };
        let map = map.planned(&[
            ("The Ground".to_string(), planned(&["f3.py"])),
            (
                "The Flow".to_string(),
                planned(&["f1.py", "f2.py", "f0.py"]),
            ),
        ]);
        assert_eq!(map.order, vec![3, 1, 2, 0, 4]);
        let room = Size::new(900.0, 900.0);
        let fits = across(&map, room);
        let lines = lines(&map, fits);
        assert_eq!(
            lines,
            vec![vec![3], vec![1, 2], vec![0], vec![4]],
            "a stage from its own line, and what a line leads to under it"
        );
        let laid = lay_out_road(&map, room);
        cards_stand_apart(&laid);
        let names: Vec<&str> = laid.labels.iter().map(|(_, n)| n.as_str()).collect();
        assert_eq!(
            names,
            vec!["The Ground", "The Flow"],
            "the rest under no name"
        );
        // Each name over its stage's first line, clear of its cards.
        for ((at, _), first) in laid.labels.iter().zip([3usize, 1]) {
            let card = laid.boxes[first].rect;
            assert!(at.y + 8.0 <= card.y, "{at:?} over {card:?}");
            assert!(at.y > card.y - STAGE_HEAD - 1.0, "{at:?} by {card:?}");
        }
        for e in &map.roads {
            let (from, to) = (laid.boxes[e.from].rect, laid.boxes[e.to].rect);
            assert!(
                from.y + from.height <= to.y,
                "the road {} → {} runs down",
                e.from,
                e.to
            );
        }
        roads_are_on_the_map(&laid, room);
        // The size it is laid out in holds the names' room.
        let last = laid.boxes[4].rect;
        assert!((laid.height - (last.y + last.height + MARGIN)).abs() < 0.5);
    }

    /// A level is laid out a row to a line where the frame has the room:
    /// one stop over two over three, each row centred under the last, and
    /// every road running down.
    #[test]
    fn a_level_is_laid_out_a_row_to_a_line() {
        crate::fonts::load();
        let map = map(6, &[(0, 1), (0, 2), (1, 3), (1, 4), (2, 5)]);
        assert_eq!(map.rows.len(), 3);
        let room = Size::new(900.0, 700.0);
        assert_eq!(across(&map, room), 3);
        let laid = lay_out_road(&map, room);
        cards_stand_apart(&laid);
        let middle = |n: usize| laid.boxes[n].rect.center_x();
        assert!((middle(0) - laid.width / 2.0).abs() < 0.5, "centred");
        for row in &map.rows {
            let y = laid.boxes[row[0]].rect.y;
            assert!(row.iter().all(|&n| laid.boxes[n].rect.y == y), "{row:?}");
        }
        for e in &map.roads {
            assert!(
                laid.boxes[e.from].rect.y < laid.boxes[e.to].rect.y,
                "{e:?} runs down"
            );
        }
        assert_eq!(laid.wires.len(), map.roads.len());
        // As tall as its three rows, and no wider than its widest.
        assert_eq!(
            laid.height,
            3.0 * CARD_H + 2.0 * CARD_ROW_GAP + 2.0 * MARGIN
        );
        assert_eq!(laid.width, 3.0 * CARD_W + 2.0 * CARD_GAP + 2.0 * MARGIN);
    }

    /// A row of more stops than read side by side runs on in lines —
    /// as many across as show the level largest in its frame — and a row
    /// that fits is never broken for a narrow frame's sake alone.
    #[test]
    fn a_long_row_runs_on_where_the_level_would_shrink() {
        crate::fonts::load();
        // Twelve stops, no road between them: one row.
        let loose = map(12, &[]);
        assert_eq!(loose.rows.len(), 1);
        let room = Size::new(900.0, 700.0);
        let fits = across(&loose, room);
        assert!((3..=4).contains(&fits), "{fits} across");
        let laid = lay_out_road(&loose, room);
        cards_stand_apart(&laid);
        assert!(fit_zoom(Size::new(laid.width, laid.height), room) > 0.9);
        // A tall frame takes them fewer across; a wide one, more.
        assert!(across(&loose, Size::new(500.0, 1400.0)) < fits);
        assert!(across(&loose, Size::new(2000.0, 500.0)) > fits);
        // Three side by side over a deep chain: kept whole, the level
        // shown smaller, since two rows of one row read as two.
        let deep = map(8, &[(0, 1), (0, 2), (0, 3), (1, 4), (4, 5), (5, 6), (6, 7)]);
        assert_eq!(across(&deep, Size::new(600.0, 600.0)), 3);
    }

    /// A text's map runs as a text does: line after line from the map's
    /// edge, an arrow from a card to the one beside it, and none back from
    /// the end of a line.
    #[test]
    fn a_texts_map_runs_line_after_line() {
        let names = |n: usize| crate::roadmap::Planned {
            stop: stop(&format!("f{n}.py")).ident(),
            ..Default::default()
        };
        let part =
            |name: &str, of: std::ops::Range<usize>| (name.to_string(), of.map(names).collect());
        let map =
            map(8, &[(0, 1), (0, 6)]).by_order(&[part("", 0..5), part("Appendix", 5..7)], &[]);
        assert_eq!(
            lines(&map, 3),
            [vec![0, 1, 2], vec![3, 4], vec![5, 6], vec![7]]
        );
        let laid = lay_out_road(&map, Size::new(900.0, 900.0));
        cards_stand_apart(&laid);
        let firsts = [0, 3, 5, 7].map(|n| laid.boxes[n].rect.x);
        assert_eq!(firsts, [MARGIN; 4], "each line from the edge");
        // The lines of one part stand nearer than the parts do.
        let over = |above: usize, n: usize| {
            laid.boxes[n].rect.y - laid.boxes[above].rect.y - laid.boxes[above].rect.height
        };
        assert_eq!(over(0, 3), SECTION_LINE_GAP);
        assert_eq!(over(3, 5), CARD_ROW_GAP + STAGE_HEAD, "its name over it");
        assert_eq!(
            laid.labels
                .iter()
                .map(|(_, name)| name.as_str())
                .collect::<Vec<_>>(),
            ["Appendix"]
        );
        let drawn: Vec<(usize, usize)> = map
            .roads
            .iter()
            .zip(&laid.backbone)
            .filter_map(|(e, drawn)| drawn.then_some((e.from, e.to)))
            .collect();
        assert_eq!(drawn, [(0, 1), (1, 2), (3, 4), (5, 6)]);
    }

    /// A file at the project's own folder says no path: it is its name.
    #[test]
    fn a_card_does_not_say_its_name_twice() {
        let mut file = stop("main.tex");
        file.rel = "main.tex".into();
        assert_eq!(place_words(&file), "");
        assert_eq!(place_words(&stop("main.tex")), "src/main.tex");
    }

    /// Under its name a card says what its stop is for; where nothing
    /// does, what a file holds, by name and in the code's face; a symbol,
    /// its kind; else where it is.
    #[test]
    fn a_card_says_what_its_stop_holds() {
        let mut file = stop("cart.py");
        assert_eq!(place_words(&file), "src/cart.py");
        assert!(!line_names_code(&file));
        file.holds = vec!["Cart".into(), "total".into()];
        assert_eq!(place_words(&file), "Cart, total");
        assert!(line_names_code(&file));
        file.about = Some("Adds up an order.".into());
        assert!(!line_names_code(&file), "what it is for is said in words");
        let mut symbol = stop("total");
        symbol.kind = Kind::Symbol;
        symbol.symbol = Some(Symbol {
            kind: "method".into(),
            line: 12,
            key: "Cart.total".into(),
        });
        assert_eq!(place_words(&symbol), "method");
        assert_eq!(
            card_height(&Map::new("m".into(), vec![symbol], vec![], &[])),
            SYMBOL_H
        );
    }

    /// What a stop is for is said on its card as plain words in two lines
    /// at most, its first sentence, cut with an ellipsis — and every card
    /// of the level is as tall as the one that says most. One line cut at
    /// the card's edge said "This is the standalone benchma…".
    #[test]
    fn a_card_says_what_its_stop_is_for_in_two_lines() {
        crate::fonts::load();
        let mut lib = stop("lib.rs");
        lib.about = Some(
            "This is the standalone benchmark binary: it builds a database of random \
             vectors and times each of its calls. A second sentence is not said."
                .into(),
        );
        let lines = card_lines(&lib);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].starts_with("This is the standalone benchmark"));
        assert!(
            lines[1].ends_with('…') || lines[1].ends_with("..."),
            "{lines:?}"
        );
        assert!(!lines.concat().contains("second sentence"));
        let inner = CARD_W - 2.0 * PAD;
        for line in &lines {
            let w = crate::ui::steady::width_of(line, LINE, crate::fonts::UI);
            assert!(w <= inner + 0.5, "{line:?} is {w} wide");
        }
        let short = stop("cart.py");
        assert_eq!(card_lines(&short), ["src/cart.py"]);
        let both = Map::new("m".into(), vec![lib, short], vec![road(0, 1)], &[]);
        assert_eq!(card_height(&both), CARD_H + LINE_PITCH);
        let laid = lay_out_road(&both, Size::new(900.0, 700.0));
        assert!(
            laid.boxes
                .iter()
                .all(|b| b.rect.height == CARD_H + LINE_PITCH)
        );
    }

    /// A road comes straight down into its card and stops a little short
    /// of it, its head upright; between two cards one over the other it
    /// runs straight. A road swept in from the side came to its card with
    /// its head on a slant, and one between two cards in line bent twice.
    #[test]
    fn a_road_comes_straight_down_into_its_card() {
        crate::fonts::load();
        // One stop over two, and one of the two over a fourth.
        let map = map(4, &[(0, 1), (0, 2), (1, 3)]);
        let laid = lay_out_road(&map, Size::new(900.0, 700.0));
        for w in &laid.wires {
            let e = &map.roads[w.edge];
            let (from, to) = (laid.boxes[e.from].rect, laid.boxes[e.to].rect);
            let (start, tip) = (w.start(), w.last()[3]);
            assert_eq!(start.y, from.y + from.height, "it leaves under its card");
            assert_eq!(tip.y, to.y - ROAD_END_GAP, "it stops short of its card");
            let (curve, over) = landing(w.last(), 1.5).expect("room to come in upright");
            assert_eq!(over.x, tip.x, "upright");
            assert!(over.y < tip.y - head_long(1.5));
            assert_eq!(curve[3], over);
            assert_eq!(curve[0], w.last()[0]);
        }
        // 1 → 3: the fourth stands under the middle of its row, to the
        // side of what leads to it, and its road bends on the way.
        let bent = laid
            .wires
            .iter()
            .find(|w| map.roads[w.edge].to == 3)
            .unwrap();
        assert!((bent.start().x - bent.last()[3].x).abs() > 10.0);
        // One card over another: straight down, every point of it.
        let chain = super::tests::map(3, &[(0, 1), (1, 2)]);
        let in_line = lay_out_road(&chain, Size::new(900.0, 700.0));
        assert_eq!(in_line.wires.len(), 2);
        for w in &in_line.wires {
            assert_eq!(w.path.len(), 1);
            let x = w.start().x;
            assert!(w.path[0].iter().all(|p| p.x == x), "{:?}", w.path[0]);
            let e = &chain.roads[w.edge];
            assert_eq!(x, in_line.boxes[e.to].rect.center_x());
        }
        // 0 → 1 and 0 → 2 leave 0 apart, and so are not both straight.
        let fan: Vec<f32> = laid
            .wires
            .iter()
            .filter(|w| map.roads[w.edge].from == 0)
            .map(|w| w.start().x)
            .collect();
        assert_eq!(fan.len(), 2);
        assert!((fan[0] - fan[1]).abs() > 10.0, "{fan:?}");
        // No room to turn: none.
        let flat = [
            Point::new(0.0, 0.0),
            Point::new(0.0, 5.0),
            Point::new(80.0, 5.0),
            Point::new(80.0, 10.0),
        ];
        assert!(landing(&flat, 1.5).is_none());
    }

    /// A level of many roads is drawn by its main roads — one into each
    /// stop, from what leads to it that stands nearest over it — and a
    /// level of few by them all. Forty symbols' every road, drawn at
    /// once, was a board of wires.
    #[test]
    fn a_level_of_many_roads_is_drawn_by_its_main_roads() {
        crate::fonts::load();
        let few = map(4, &[(0, 1), (0, 2), (1, 3), (2, 3)]);
        let laid = lay_out_road(&few, Size::new(900.0, 700.0));
        assert!(laid.backbone.iter().all(|&b| b), "all four");
        // Six over six over six over six, each of a row leading to every
        // one of the next: 108 roads.
        let mut roads = Vec::new();
        for row in 0..3 {
            for a in 0..6 {
                for b in 0..6 {
                    roads.push((row * 6 + a, (row + 1) * 6 + b));
                }
            }
        }
        let many = map(24, &roads);
        assert_eq!(many.rows.len(), 4);
        // No road says what two others say: all 108 are the map's.
        assert_eq!(many.roads.len(), 108);
        let laid = lay_out_road(&many, Size::new(1800.0, 900.0));
        let main: Vec<&Edge> = many
            .roads
            .iter()
            .zip(&laid.backbone)
            .filter(|(_, b)| **b)
            .map(|(e, _)| e)
            .collect();
        assert_eq!(main.len(), 18, "one into each stop something leads to");
        for n in 6..24 {
            let into: Vec<&&Edge> = main.iter().filter(|e| e.to == n).collect();
            assert_eq!(into.len(), 1, "stop {n}");
            let (from, to) = (laid.boxes[into[0].from].rect, laid.boxes[n].rect);
            // From the row over it, and of that row the nearest.
            let nearest = many
                .roads
                .iter()
                .filter(|e| e.to == n)
                .map(|e| (laid.boxes[e.from].rect.center_x() - to.center_x()).abs())
                .fold(f32::MAX, f32::min);
            assert!(((from.center_x() - to.center_x()).abs() - nearest).abs() < 0.5);
        }
    }

    /// A file of twenty-one functions, as one of this repository's is:
    /// five nothing leads to, and what they call, five rows deep.
    fn busy() -> Map {
        map(
            21,
            &[
                (0, 20),
                (13, 19),
                (13, 18),
                (18, 20),
                (1, 18),
                (2, 5),
                (2, 6),
                (3, 13),
                (14, 19),
                (8, 15),
                (8, 16),
                (6, 11),
                (6, 13),
                (6, 14),
                (6, 12),
                (4, 7),
                (4, 14),
                (4, 8),
                (4, 9),
                (4, 10),
                (12, 17),
            ],
        )
    }

    /// The map's lines hold its stops in the order they are read, as many
    /// to a line as fit, and never a stop beside what leads to it: every
    /// road runs down from a line to one under it. A row of five broken
    /// at four left its fifth alone on a line, in the way of every road
    /// from the four.
    #[test]
    fn a_line_never_holds_a_stop_and_what_leads_to_it() {
        let map = busy();
        assert_eq!(
            map.rows.iter().map(Vec::len).collect::<Vec<_>>(),
            [5, 6, 6, 3, 1]
        );
        for fits in 1..=6 {
            let lines = lines(&map, fits);
            let read: Vec<usize> = lines.iter().flatten().copied().collect();
            assert_eq!(read, map.order, "read as drawn, {fits} across");
            assert!(lines.iter().all(|l| !l.is_empty() && l.len() <= fits));
            let line_of = |n: usize| lines.iter().position(|l| l.contains(&n)).unwrap();
            for e in &map.roads {
                assert!(line_of(e.from) < line_of(e.to), "{e:?}, {fits} across");
            }
        }
        // Four across: six lines, where each row broken by count is eight.
        assert_eq!(lines(&map, 4).len(), 6);
        let by_count: usize = map.rows.iter().map(|r| r.len().div_ceil(4)).sum();
        assert_eq!(by_count, 8);
        // A row that fits is a line: nothing of the next row beside it.
        let small = super::tests::map(6, &[(0, 1), (0, 2), (1, 3), (1, 4), (2, 5)]);
        assert_eq!(lines(&small, 3), small.rows);
    }

    /// A line holds stops of one part of the level: what the code is made
    /// of is not run on into the code, nor the code into its tests.
    #[test]
    fn a_line_holds_one_part_of_the_level() {
        let named = |name: &str, kind: &str, after: bool| {
            let mut s = stop(name);
            s.kind = Kind::Symbol;
            s.after = after;
            s.symbol = Some(Symbol {
                kind: kind.into(),
                line: 1,
                key: name.into(),
            });
            s
        };
        let stops = vec![
            named("Cart", "struct", false),
            named("total", "function", false),
            named("add", "function", false),
            named("alone", "function", false),
            named("it_adds", "function", true),
        ];
        // total calls add; the rest nothing joins.
        let map = Map::new("cart.rs".into(), stops, vec![road(1, 2)], &[]);
        let names = |line: &Vec<usize>| -> Vec<&str> {
            line.iter().map(|&n| map.stops[n].name.as_str()).collect()
        };
        let lines = lines(&map, 4);
        let said: Vec<Vec<&str>> = lines.iter().map(names).collect();
        assert_eq!(
            said,
            [
                vec!["Cart"],
                vec!["total"],
                vec!["add"],
                vec!["alone"],
                vec!["it_adds"]
            ]
        );
    }

    /// Whether `wire` runs under `card` anywhere on its way.
    fn runs_under(wire: &Wire, card: Rectangle) -> bool {
        wire.path.iter().any(|curve| {
            (0..=40).any(|t| {
                let p = bezier(curve, t as f32 / 40.0);
                p.x > card.x + 1.0
                    && p.x < card.x + card.width - 1.0
                    && p.y > card.y + 1.0
                    && p.y < card.y + card.height - 1.0
            })
        })
    }

    /// A road turned aside through one line of cards is looked at again
    /// for the next: one card over a line of four, a line of two and a
    /// line of four, and a road from it to the last of them. Straight, it
    /// ran under the third card of the first line and clear of the line
    /// of two; turned through the gap before that card, it ran under the
    /// second of the two, and came out of it as if it were that card's.
    #[test]
    fn a_road_turned_aside_is_looked_at_again() {
        let pitch = CARD_W + CARD_GAP;
        let down = SYMBOL_H + CARD_ROW_GAP;
        let four = |y: f32| (0..4).map(move |k| (k as f32 * pitch, y));
        let places: Vec<(f32, f32)> = std::iter::once((1.5 * pitch, 0.0))
            .chain(four(down))
            .chain([
                (0.5 * pitch + 4.0, 2.0 * down),
                (1.5 * pitch + 4.0, 2.0 * down),
            ])
            .chain(four(3.0 * down))
            .collect();
        let boxes: Vec<Boxed> = places.into_iter().map(|(x, y)| card_at(x, y)).collect();
        let last = boxes.len() - 1;
        let wires = wires(&[road(0, last)], &boxes);
        assert_eq!(wires.len(), 1);
        // Through both lines between: five stretches.
        assert_eq!(wires[0].path.len(), 5, "{:?}", wires[0].path);
        for (n, b) in boxes.iter().enumerate() {
            if n != 0 && n != last {
                assert!(!runs_under(&wires[0], b.rect), "under card {n}");
            }
        }
    }

    /// A card of the size a symbol's is, at `x`, `y`.
    fn card_at(x: f32, y: f32) -> Boxed {
        Boxed {
            rect: Rectangle::new(Point::new(x, y), Size::new(CARD_W, SYMBOL_H)),
            look: Look::Inner,
            title: String::new(),
            badge: String::new(),
            lines: Vec::new(),
            foot: String::new(),
            dots: Vec::new(),
            step: None,
            key: false,
            enters: false,
        }
    }

    /// A road is made straight only where that moves no end along a side
    /// other roads end on, and where nothing stands under the straight
    /// line. Counted among the roads drawn at rest alone, a card's "one
    /// road in" was moved onto the place of another drawn as the card is
    /// lit; and the straight line, unlike the curve, was led clear of
    /// nothing.
    #[test]
    fn a_road_is_made_straight_only_where_it_is_clear() {
        let pitch = CARD_W + CARD_GAP;
        let down = SYMBOL_H + CARD_ROW_GAP;
        // Two cards over one, both leading to it; it stands under the
        // first.
        let boxes = vec![card_at(0.0, 0.0), card_at(pitch, 0.0), card_at(0.0, down)];
        let roads = [road(0, 2), road(1, 2)];
        let mut laid = wires(&roads, &boxes);
        let ends: Vec<f32> = laid.iter().map(|w| w.last()[3].x).collect();
        straighten(&mut laid, &roads, &boxes);
        let after: Vec<f32> = laid.iter().map(|w| w.last()[3].x).collect();
        assert_eq!(after, ends, "each end where its side's roads were spread");
        assert!((after[0] - after[1]).abs() > 20.0, "{after:?}");
        // The first's one road out starts over where it ends: straight.
        let first = laid.iter().find(|w| w.edge == 0).unwrap();
        assert_eq!(first.start().x, first.last()[3].x);

        // A road past a line of cards, a card of that line under where it
        // starts: left as it was led.
        let boxes = vec![
            card_at(103.0, 0.0),
            card_at(0.0, down),
            card_at(pitch, down),
            card_at(88.0, 2.0 * down),
        ];
        let roads = [road(0, 3)];
        let led = [
            Point::new(215.0, SYMBOL_H),
            Point::new(215.0, SYMBOL_H + 90.0),
            Point::new(200.0, 2.0 * down - 90.0),
            Point::new(200.0, 2.0 * down),
        ];
        let mut one = vec![Wire {
            edge: 0,
            path: vec![led],
        }];
        straighten(&mut one, &roads, &boxes);
        assert_eq!(one[0].path[0], led, "a card stands under the straight line");
        // The line between taken away, it is made straight.
        let clear = vec![
            boxes[0].clone(),
            card_at(-900.0, down),
            card_at(900.0, down),
            boxes[3].clone(),
        ];
        straighten(&mut one, &roads, &clear);
        assert_eq!(one[0].start().x, one[0].last()[3].x);
    }

    /// Every point of every road of `laid` is on it, clear of its sides.
    fn roads_are_on_the_map(laid: &Laid, room: Size) {
        for w in &laid.wires {
            for curve in &w.path {
                for t in 0..=24 {
                    let p = bezier(curve, t as f32 / 24.0);
                    assert!(
                        p.x >= ROAD_EDGE - 0.5 && p.x <= laid.width - ROAD_EDGE + 0.5,
                        "a road at x {} of a map {} wide, in a frame {room:?}",
                        p.x,
                        laid.width
                    );
                    assert!(p.y >= 0.0 && p.y <= laid.height);
                }
            }
        }
    }

    /// Every road is on the map, with room at its sides: the roads that go
    /// round the end of a line of cards are placed out from it, each
    /// further, and past the fourth left the map where no drag reaches.
    #[test]
    fn every_road_is_on_the_map() {
        crate::fonts::load();
        // One stop leading to ten, in a frame one card wide: a column of
        // eleven, and the roads to the lower ones round the cards between.
        let roads: Vec<(usize, usize)> = (1..=10).map(|k| (0, k)).collect();
        let column = map(11, &roads);
        let room = Size::new(300.0, 900.0);
        assert_eq!(across(&column, room), 1);
        let laid = lay_out_road(&column, room);
        cards_stand_apart(&laid);
        assert!(
            laid.boxes.iter().all(|b| b.rect.x > MARGIN + 0.5),
            "moved in from the side, for the roads round it"
        );
        assert!(laid.width > CARD_W + 2.0 * MARGIN + 0.5);
        roads_are_on_the_map(&laid, room);
        // Six over six over six over six, each of a row leading to every
        // one of the next.
        let mut roads = Vec::new();
        for row in 0..3 {
            for a in 0..6 {
                for b in 0..6 {
                    roads.push((row * 6 + a, (row + 1) * 6 + b));
                }
            }
        }
        let many = map(24, &roads);
        for room in [
            Size::new(500.0, 900.0),
            Size::new(900.0, 700.0),
            Size::new(1213.0, 1223.0),
        ] {
            let laid = lay_out_road(&many, room);
            cards_stand_apart(&laid);
            roads_are_on_the_map(&laid, room);
        }
    }

    /// No road of a file of many functions runs under a card, however
    /// many of its cards the frame takes side by side.
    #[test]
    fn no_road_runs_under_a_card() {
        crate::fonts::load();
        let map = busy();
        for room in [
            Size::new(700.0, 900.0),
            Size::new(1213.0, 1223.0),
            Size::new(1800.0, 900.0),
        ] {
            let laid = lay_out_road(&map, room);
            cards_stand_apart(&laid);
            for w in &laid.wires {
                let e = &map.roads[w.edge];
                for (n, card) in laid.boxes.iter().enumerate() {
                    if n == e.from || n == e.to {
                        continue;
                    }
                    assert!(
                        !runs_under(w, card.rect),
                        "{} → {} runs under {} in a frame {room:?}",
                        map.stops[e.from].name,
                        map.stops[e.to].name,
                        map.stops[n].name
                    );
                }
            }
        }
    }

    /// What is counted of a level is said as what its stops are.
    #[test]
    fn a_levels_stops_are_counted_as_what_they_are() {
        let files = map(3, &[]);
        assert_eq!(stops_said(&files), "3 files");
        let mut part = stop("web");
        part.kind = Kind::Part;
        let parts = Map::new("m".into(), vec![part.clone(), part], vec![], &[]);
        assert_eq!(stops_said(&parts), "2 parts");
    }
}
