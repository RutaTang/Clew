//! A plugin's plot (`clew_plugin::runtime::Plot`): numbers along one line of
//! time or terms, in panes one under another, each with a scale of its own
//! at its right.
//!
//! What it says is said inside it, over what is drawn: the day, the four
//! prices of a candle, and each line by its colour. Under the pointer those
//! are that day's. Dragged, or scrolled sideways, it goes back and forth;
//! with ⌘ (Ctrl) held the wheel shows less of it or more; scrolled up and
//! down, the page goes on as if it were not there.

use std::cell::Cell;
use std::hash::{Hash, Hasher};

use iced::advanced::mouse::{self, Cursor};
use iced::widget::canvas::{self, Action, Frame, Geometry, LineDash, Path, Stroke, Text};
use iced::{Color, Element, Pixels, Point, Rectangle, Size, keyboard};

use clew_plugin::runtime::{Ink, Pane, Plot, Series, Shape};

use super::layered::Layered;
use super::plugins::{ink_mark, ink_words};
use super::steady::width_of;
use super::*;

/// A line of words inside the plot, and the room over the first.
const LINE: f32 = 16.0;
const HEAD: f32 = 2.0;
/// The room between the words and what is drawn under them.
const UNDER_HEAD: f32 = 6.0;
/// The line the points' labels are on, under the last pane.
const FOOT: f32 = 22.0;
/// The room beside a number of the scale.
const AXIS_PAD: f32 = 7.0;
/// The least one label of the foot stands from the next.
const LABELS_APART: f32 = 44.0;
/// The same of two months' names, which are short.
const MONTHS_APART: f32 = 31.0;
/// How near a scale's numbers are to each other at the least.
const TICKS_APART: f32 = 34.0;
/// The fewest points a plot is brought down to.
const FEWEST: f32 = 8.0;
/// The widest a column is drawn, however few there are.
const WIDEST_COLUMN: f32 = 30.0;
/// The side of a mark's letter.
const MARK: f32 = 14.0;
/// The room over the highest of some candles and under the lowest, where
/// each says what it is.
const ENDS: f32 = 14.0;
/// What a pane is tall by itself, and what each further one adds.
const USUAL: f32 = 200.0;
const USUAL_PANE: f32 = 64.0;

/// How tall `plot` is where nothing says.
pub(super) fn usual(plot: &Plot) -> f32 {
    match plot.tall {
        0 => USUAL + USUAL_PANE * plot.panes.len().saturating_sub(1) as f32,
        tall => tall as f32,
    }
}

/// `plot`, its last `points` shown to begin with (0: all of it).
pub(super) fn plot(plot: &Plot, points: usize) -> Element<'_, Message> {
    Layered::new(Plotted { plot, points })
        .usual(usual(plot))
        .into()
}

struct Plotted<'a> {
    plot: &'a Plot,
    points: usize,
}

/// The part of a plot that is seen: from which point on, and how many.
#[derive(Debug, Clone, Copy, PartialEq)]
struct View {
    from: f32,
    shown: f32,
}

impl View {
    /// The last `points` of `all` (0: every one).
    fn opening(all: usize, points: usize) -> View {
        let all = all.max(1) as f32;
        let shown = match points {
            0 => all,
            n => (n as f32).min(all),
        };
        View {
            from: all - shown,
            shown,
        }
    }

    /// This, no further than what there is.
    fn kept(self, all: usize) -> View {
        let all = all.max(1) as f32;
        let shown = self.shown.clamp(FEWEST.min(all), all);
        View {
            from: self.from.clamp(0.0, all - shown),
            shown,
        }
    }

    /// Less of it or more, by `times`, the point `at` staying where it is.
    fn zoomed(self, times: f32, at: f32, all: usize) -> View {
        let most = all.max(1) as f32;
        let shown = (self.shown * times).clamp(FEWEST.min(most), most);
        let part = (at - self.from) / self.shown;
        View {
            from: at - part * shown,
            shown,
        }
        .kept(all)
    }
}

/// A scale: which numbers are between its foot and its top.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Scale {
    low: f64,
    high: f64,
    top: f32,
    bottom: f32,
}

/// How far `value` is from `low` on to `high`, as a part of the way. Of any
/// three numbers it is a number, and no larger than a drawing takes: one that
/// is none stops the window where a line is drawn to it.
pub(super) fn part_of(value: f64, low: f64, high: f64) -> f32 {
    // Halved first: of the largest numbers there are the difference is none.
    let way = high / 2.0 - low / 2.0;
    let part = (value / 2.0 - low / 2.0) / way;
    match part.is_finite() {
        true => part.clamp(-1e4, 1e4) as f32,
        false => 0.5,
    }
}

impl Scale {
    fn y(&self, value: f64) -> f32 {
        let part = part_of(value, self.low, self.high);
        self.bottom - part * (self.bottom - self.top)
    }

    fn value(&self, y: f32) -> f64 {
        let part = (self.bottom - y) / (self.bottom - self.top).max(1.0);
        self.low + part as f64 * (self.high - self.low)
    }
}

/// Numbers to write on a scale from `low` to `high`, `most` at the most:
/// round ones, as far from each other as each other, and each said whole
/// with `decimals` places after the point: of steps of 0.025, 2.425 was
/// written "2.43" under "2.45".
pub(super) fn ticks(low: f64, high: f64, most: usize, decimals: u32) -> Vec<f64> {
    let room = high - low;
    if !room.is_finite() || room <= 0.0 || most == 0 {
        return Vec::new();
    }
    let rough = room / most as f64;
    let unit = 10f64.powf(rough.log10().floor());
    let least = 10f64.powi(-(decimals.min(12) as i32));
    let whole = |step: &f64| {
        let times = step / least;
        (times - times.round()).abs() < 1e-6 * times.max(1.0)
    };
    let step = [1.0, 2.0, 2.5, 5.0, 10.0, 20.0, 50.0]
        .into_iter()
        .map(|n| n * unit)
        .find(|step| room / step <= most as f64 && whole(step))
        .unwrap_or(10.0 * unit);
    let first = (low / step).ceil();
    (0..=most)
        .map(|n| (first + n as f64) * step)
        .take_while(|at| *at <= high + step * 1e-9)
        // Not "-0".
        .map(|at| if at.abs() < step * 1e-9 { 0.0 } else { at })
        .collect()
}

/// How many places after the point tell the numbers of `step` apart, no more
/// than `most`.
pub(super) fn places(step: f64, most: u32) -> usize {
    let mut at = step.abs();
    let mut n = 0;
    while n < most as usize && (at - at.round()).abs() > 1e-6 * at.max(1.0) {
        at *= 10.0;
        n += 1;
    }
    n
}

/// `value` as a scale says it: its thousands set apart, a true minus.
pub(super) fn number_words(value: f64, places: usize, unit: &str) -> String {
    written(value, places, unit, true)
}

/// [`number_words`], its thousands set `apart` or not.
fn written(value: f64, places: usize, unit: &str, apart: bool) -> String {
    if !value.is_finite() {
        return "–".into();
    }
    let whole = value.abs();
    let text = crate::i18n::decimal(whole, places);
    let digits = text.chars().take_while(char::is_ascii_digit).count();
    let (head, rest) = text.split_at(digits);
    let head = match head.parse::<u64>() {
        Ok(n) if apart => crate::i18n::number(n),
        _ => head.to_string(),
    };
    // What rounds to nothing is not less than nothing.
    let nothing = !text.contains(|c: char| ('1'..='9').contains(&c));
    let sign = if value < 0.0 && !nothing { "−" } else { "" };
    // And nothing is as much in thousands as in millions: "0", not "0K".
    let of_size = matches!(unit, "K" | "M" | "B" | "T" | "万" | "亿" | "万亿");
    let unit = if nothing && of_size { "" } else { unit };
    format!("{sign}{head}{rest}{unit}")
}

/// When a label says a point is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum When {
    Day {
        year: i32,
        month: u32,
        day: u32,
    },
    Month {
        year: i32,
        month: u32,
    },
    /// No day nor month: "2026Q3", "10Y".
    Word,
}

fn when(label: &str) -> When {
    let part = |from: usize, to: usize| label.get(from..to).and_then(|s| s.parse::<u32>().ok());
    let digits = label.bytes().all(|b| b.is_ascii_digit() || b == b'-');
    if !digits {
        return When::Word;
    }
    let dashed = label.as_bytes().get(4) == Some(&b'-');
    let (year, month, day) = match (label.len(), dashed) {
        (10, true) => (part(0, 4), part(5, 7), part(8, 10)),
        (8, false) => (part(0, 4), part(4, 6), part(6, 8)),
        (7, true) => (part(0, 4), part(5, 7), None),
        _ => return When::Word,
    };
    match (year, month, day) {
        (Some(year), Some(month @ 1..=12), Some(day @ 1..=31)) => When::Day {
            year: year as i32,
            month,
            day,
        },
        (Some(year), Some(month @ 1..=12), None) if label.len() == 7 => When::Month {
            year: year as i32,
            month,
        },
        _ => When::Word,
    }
}

/// Days since the first of March of year 0: only to tell one week from the
/// next, and how far apart two days are.
fn day_number(year: i32, month: u32, day: u32) -> i64 {
    let (y, m) = match month > 2 {
        true => (i64::from(year), i64::from(month) - 3),
        false => (i64::from(year) - 1, i64::from(month) + 9),
    };
    365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + i64::from(day) - 1
}

/// A label at the plot's foot: under which point, what it says, and whether
/// it begins a year.
#[derive(Debug, Clone, PartialEq)]
struct FootLabel {
    at: usize,
    words: String,
    year: bool,
}

/// Where the middle of a label `wide` across goes, under a point at `x` of a
/// plot `whole` across: whole, at the ends too.
fn foot_x(x: f32, wide: f32, whole: f32) -> f32 {
    x.clamp(wide / 2.0, (whole - wide / 2.0).max(wide / 2.0))
}

/// The labels under points `seen`, `step` apart: years, then the months and
/// the days there is room for; of points that are no days, as many as fit,
/// the last always. `ends` is the room there is left of the first of them
/// and right of the last.
fn foot_labels(
    labels: &[String],
    seen: std::ops::Range<usize>,
    step: f32,
    ends: (f32, f32),
) -> Vec<FootLabel> {
    if seen.is_empty() || step <= 0.0 {
        return Vec::new();
    }
    let dated: Vec<(usize, When)> = seen.clone().map(|i| (i, when(&labels[i]))).collect();
    if dated.iter().any(|(_, when)| *when == When::Word) {
        let last = seen.end - 1;
        let all = seen.len();
        // Every one, every other one, every third, each clear of the next
        // where it is drawn: one at an end is moved in to be read whole.
        let whole = ends.0 + (all - 1) as f32 * step + ends.1;
        const BETWEEN: f32 = 5.0;
        let clear = |every: usize| {
            let shown: Vec<(f32, f32)> = (0..all)
                .rev()
                .step_by(every)
                .map(|n| {
                    let words = &labels[seen.start + n];
                    let wide = width_of(words, ts::CAPTION, crate::fonts::UI);
                    (foot_x(ends.0 + n as f32 * step, wide, whole), wide)
                })
                .collect();
            shown
                .windows(2)
                .all(|two| two[0].0 - two[1].0 >= (two[0].1 + two[1].1) / 2.0 + BETWEEN)
        };
        // Not looked at closer than any two stand: ten thousand names were
        // all measured for the few there is room for.
        let least = ((BETWEEN / step) as usize).clamp(1, all);
        let every = (least..=all).find(|n| clear(*n)).unwrap_or(all);
        return seen
            .filter(|i| (last - i).is_multiple_of(every))
            .map(|at| FootLabel {
                at,
                words: labels[at].clone(),
                year: false,
            })
            .collect();
    }
    let parts = |when: When| match when {
        When::Day { year, month, day } => (year, month, day),
        When::Month { year, month } => (year, month, 1),
        When::Word => (0, 1, 1),
    };
    let before = |i: usize| i.checked_sub(1).map(|b| parts(when(&labels[b])));
    let week = |(year, month, day): (i32, u32, u32)| (day_number(year, month, day) + 2) / 7;
    let of_days = matches!(dated[0].1, When::Day { .. });
    // What a point begins: a year, a quarter, a month, a week, a day.
    let begins = |i: usize, at: (i32, u32, u32)| match before(i) {
        Some(b) if b.0 != at.0 => 0,
        // The first point of all, at a year's first days, begins it too,
        // and where every point is a month of its own it begins that.
        None if at.1 == 1 && at.2 < 10 => 0,
        None if !of_days && at.1 % 3 == 1 => 1,
        None if !of_days => 2,
        Some(b) if b.1 != at.1 && at.1 % 3 == 1 => 1,
        Some(b) if b.1 != at.1 => 2,
        Some(b) if week(b) != week(at) => 3,
        _ => 4,
    };
    let kinds: Vec<(usize, (i32, u32, u32), usize)> = dated
        .into_iter()
        .map(|(i, when)| (i, parts(when)))
        .map(|(i, at)| (i, at, begins(i, at)))
        .collect();
    let mut placed: Vec<FootLabel> = Vec::new();
    let x = |i: usize| i as f32 * step;
    for kind in 0..if of_days { 5 } else { 3 } {
        // A month is as wide as it is long in days, and a short one's name
        // still stands clear of the next.
        let apart = match kind {
            0..=2 => MONTHS_APART,
            _ => LABELS_APART * 0.8,
        };
        let clear =
            |placed: &[FootLabel], i: usize| placed.iter().all(|p| (x(p.at) - x(i)).abs() >= apart);
        let of: Vec<_> = kinds.iter().filter(|(_, _, k)| *k == kind).collect();
        let mut more = placed.clone();
        for (i, (year, month, day), _) in &of {
            if !clear(&more, *i) {
                continue;
            }
            more.push(FootLabel {
                at: *i,
                words: match kind {
                    0 => year.to_string(),
                    1 | 2 => super::panes::short_month(*month),
                    _ => day.to_string(),
                },
                year: kind == 0,
            });
        }
        // All the months, or none of them: every other one read as if those
        // between were missing. The days inside a month stand under nearly
        // every month or under none, where one by itself would read as the
        // month's own name.
        let fits = match kind {
            0 => true,
            1 | 2 => more.len() - placed.len() == of.len(),
            _ => {
                let edges = placed.iter().map(|p| p.at).chain([seen.end]);
                let mut from = seen.start;
                let (mut gaps, mut filled) = (0, 0);
                let mut edges: Vec<usize> = edges.collect();
                edges.sort_unstable();
                for to in edges {
                    if x(to) - x(from) >= LABELS_APART {
                        gaps += 1;
                        let inside = |p: &FootLabel| (from + 1..to).contains(&p.at);
                        filled += usize::from(more.iter().any(inside));
                    }
                    from = to;
                }
                filled * 3 >= gaps * 2
            }
        };
        if !fits {
            break;
        }
        placed = more;
    }
    placed.sort_by_key(|p| p.at);
    // No month said anywhere: the first says its own.
    let said = kinds
        .iter()
        .any(|(i, _, kind)| *kind < 3 && placed.iter().any(|p| p.at == *i));
    if let (false, Some(first)) = (said, placed.first_mut())
        && let Some((_, (_, month, day), _)) = kinds.iter().find(|(i, ..)| *i == first.at)
    {
        first.words = super::panes::month_and_day(*month, *day);
    }
    placed
}

/// A pane where it stands.
struct Strip<'a> {
    pane: &'a Pane,
    /// Its whole room, its words' included.
    top: f32,
    bottom: f32,
    scale: Scale,
    /// What its columns say over themselves, each its own number: it then
    /// has no scale.
    own: Option<Vec<String>>,
}

/// One thing the words of a pane say: "MA5 1,405.12".
struct Said {
    /// The colour of the mark before it, and whether that is dashed.
    mark: Option<(Color, bool)>,
    name: String,
    value: String,
    ink: Option<Color>,
}

/// Where everything is, for one view and one size.
struct Laid<'a> {
    view: View,
    /// How wide what is drawn is, the scale beside it left out.
    width: f32,
    /// How wide all of it is, the scale with it.
    whole: f32,
    /// From one point to the next.
    step: f32,
    strips: Vec<Strip<'a>>,
    /// Where the points' labels begin.
    foot: f32,
}

impl Laid<'_> {
    fn x(&self, point: f32) -> f32 {
        (point - self.view.from + 0.5) * self.step
    }

    /// The points seen, half of one included.
    fn seen(&self, all: usize) -> std::ops::Range<usize> {
        let from = self.view.from.floor().max(0.0) as usize;
        let to = (self.view.from + self.view.shown).ceil().max(0.0) as usize;
        from.min(all)..to.min(all)
    }

    /// What is written under the points seen.
    fn foot_labels(&self, labels: &[String]) -> Vec<FootLabel> {
        let seen = self.seen(labels.len());
        let ends = (
            self.x(seen.start as f32),
            self.whole - self.x(seen.end.saturating_sub(1) as f32),
        );
        foot_labels(labels, seen, self.step, ends)
    }

    /// The point under `x`.
    fn point(&self, x: f32, all: usize) -> Option<usize> {
        if x < 0.0 || x >= self.width || all == 0 {
            return None;
        }
        let at = (x / self.step + self.view.from).floor().max(0.0) as usize;
        Some(at.min(all - 1))
    }
}

/// How many points are drawn as one: where more than one share `least`
/// points of room, they are taken together.
fn together(step: f32, least: f32) -> usize {
    ((least / step.max(1e-6)).ceil() as usize).max(1)
}

fn bars(shape: Shape) -> bool {
    matches!(shape, Shape::Columns | Shape::Stacked)
}

impl<'a> Plotted<'a> {
    fn all(&self) -> usize {
        self.plot.labels.len()
    }

    /// What tells this plot from another, and the span picked from the one
    /// before.
    fn key(&self) -> u64 {
        let mut hash = std::hash::DefaultHasher::new();
        self.points.hash(&mut hash);
        self.all().hash(&mut hash);
        self.plot.labels.first().hash(&mut hash);
        self.plot.labels.last().hash(&mut hash);
        for pane in &self.plot.panes {
            pane.series.len().hash(&mut hash);
            for series in &pane.series {
                series.name.hash(&mut hash);
                series.values.last().map(|v| v.to_bits()).hash(&mut hash);
            }
        }
        hash.finish()
    }

    fn view(&self, state: &State) -> View {
        let kept = (state.key == self.key()).then_some(state.view).flatten();
        kept.unwrap_or_else(|| View::opening(self.all(), self.points))
            .kept(self.all())
    }

    /// The lowest and the highest of `pane` among the points `seen`.
    fn reach(&self, pane: &Pane, seen: std::ops::Range<usize>) -> Option<(f64, f64)> {
        let mut reach: Option<(f64, f64)> = None;
        let mut take = |value: f64| {
            if value.is_finite() {
                let (low, high) = reach.unwrap_or((value, value));
                reach = Some((low.min(value), high.max(value)));
            }
        };
        let mut over = vec![(0.0f64, 0.0f64); seen.len()];
        for series in &pane.series {
            let values = |of: &[f64]| of.get(seen.clone()).unwrap_or_default().to_vec();
            match series.shape {
                Shape::Candles => {
                    values(&series.highs).into_iter().for_each(&mut take);
                    values(&series.lows).into_iter().for_each(&mut take);
                    values(&series.values).into_iter().for_each(&mut take);
                }
                Shape::Stacked => {
                    for (value, (up, down)) in values(&series.values).into_iter().zip(&mut over) {
                        if value.is_finite() {
                            *(if value < 0.0 { &mut *down } else { &mut *up }) += value;
                        }
                        take(*up);
                        take(*down);
                    }
                }
                Shape::Columns => {
                    take(0.0);
                    over = values(&series.values)
                        .into_iter()
                        .map(|v| match v.is_finite() {
                            true => (v.max(0.0), v.min(0.0)),
                            false => (0.0, 0.0),
                        })
                        .collect();
                    values(&series.values).into_iter().for_each(&mut take);
                }
                _ => values(&series.values).into_iter().for_each(&mut take),
            }
        }
        for rule in &pane.rules {
            // One far from what is drawn would leave that a flat line.
            if let Some((low, high)) = reach {
                let room = (high - low).max(high.abs() * 0.01);
                if rule.value >= low - room && rule.value <= high + room {
                    reach = Some((low.min(rule.value), high.max(rule.value)));
                }
            }
        }
        reach
    }

    /// The scale of `pane` between `top` and `bottom`, for the points seen.
    fn scale(&self, pane: &Pane, seen: std::ops::Range<usize>, top: f32, bottom: f32) -> Scale {
        let (mut low, mut high) = self.reach(pane, seen).unwrap_or((0.0, 1.0));
        let based = pane.series.iter().any(|s| bars(s.shape));
        if high - low < 1e-12 {
            let room = high.abs().max(1.0) * 0.05;
            low -= room;
            high += room;
        } else {
            let candles = pane.series.iter().any(|s| s.shape == Shape::Candles);
            let tall = (bottom - top - 2.0 * ENDS).max(2.0 * ENDS);
            let air = match candles {
                true => (ENDS / tall).max(0.06),
                false => 0.06,
            };
            let air = (high - low) * f64::from(air);
            // Columns stand on the pane's foot, or hang from a line of their
            // own where some are less than nothing.
            if !based || low < 0.0 {
                low -= air;
            }
            if !based || high > 0.0 {
                high += air;
            }
        }
        Scale {
            low,
            high,
            top,
            bottom,
        }
    }

    /// What `pane`'s columns, `step` apart, say over themselves, each its
    /// own number, where there is room for all of them: the pane then needs
    /// no scale. Their thousands set apart, or not where that is too wide.
    fn own(&self, pane: &Pane, step: f32) -> Option<Vec<String>> {
        let [series] = pane.series.as_slice() else {
            return None;
        };
        if series.shape != Shape::Columns || series.values.len() > 16 {
            return None;
        }
        let values = &series.values;
        // Where there is none, no column stands to have a 0 over it.
        let words = |apart: bool| -> Vec<String> {
            let one = |v: &f64| match *v == 0.0 {
                true => String::new(),
                false => written(*v, pane.decimals as usize, &pane.unit, apart),
            };
            values.iter().map(one).collect()
        };
        let most = values.iter().copied().filter(|v| v.is_finite());
        let most = most.map(f64::abs).fold(0.0, f64::max).max(1e-12);
        // Two beside each other have room for both, or stand so far apart
        // in height that they do not meet.
        let fit = |words: &Vec<String>| {
            let wide: Vec<f32> = words
                .iter()
                .map(|w| width_of(w, ts::CAPTION, crate::fonts::UI))
                .collect();
            let clear = |n: usize| {
                let apart = ((values[n] - values[n + 1]) / most).abs() > 0.16;
                apart || (wide[n] + wide[n + 1]) / 2.0 + 4.0 <= step
            };
            wide.iter().all(|w| *w <= step * 1.4) && (0..words.len() - 1).all(clear)
        };
        if values.is_empty() {
            return None;
        }
        [true, false].into_iter().map(words).find(fit)
    }

    /// Whether its points are times, the last of them the latest: what is
    /// said where nothing is pointed at is of that one. Of kinds or terms
    /// the last is no more than any other.
    fn timed(&self) -> bool {
        let year =
            |label: &String| label.len() >= 4 && label.bytes().take(4).all(|b| b.is_ascii_digit());
        self.plot.labels.last().is_some_and(year)
    }

    /// How wide the scales are: for the longest any of them says, so that
    /// what is drawn keeps its width however it is moved.
    fn axis(&self, step: f32) -> f32 {
        let scaled = |pane: &&Pane| self.own(pane, step).is_none();
        let widest = self.plot.panes.iter().filter(scaled).map(|pane| {
            let (low, high) = self.reach(pane, 0..self.all()).unwrap_or((0.0, 1.0));
            let air = (high - low) * 0.1;
            [low - air, high + air]
                .map(|v| {
                    let words = number_words(v, pane.decimals as usize, tick_unit(&pane.unit));
                    let words = super::steady::widest_figure(&words);
                    width_of(&words, ts::CAPTION, crate::fonts::UI_MEDIUM)
                })
                .into_iter()
                .fold(0.0, f32::max)
        });
        match widest.fold(0.0, f32::max) {
            0.0 => 0.0,
            widest => widest + 2.0 * AXIS_PAD,
        }
    }

    fn laid(&self, view: View, size: Size) -> Laid<'a> {
        let rough = size.width / view.shown.max(1.0);
        let axis = self.axis(rough).min(size.width * 0.4);
        let width = (size.width - axis).max(1.0);
        let step = width / view.shown.max(1.0);
        let foot = (size.height - FOOT).max(1.0);
        let mut laid = Laid {
            view,
            width,
            whole: size.width,
            step,
            strips: Vec::new(),
            foot,
        };
        let seen = laid.seen(self.all());
        let shares: u32 = self.plot.panes.iter().map(|p| p.share.max(1)).sum();
        let mut top = 0.0;
        for pane in &self.plot.panes {
            let tall = foot * pane.share.max(1) as f32 / shares.max(1) as f32;
            let bottom = top + tall;
            let own = self.own(pane, step);
            let lines = match own.is_some() && self.plot.panes.len() == 1 {
                // Its numbers are on its columns, and what they are of is
                // what its panel goes by.
                true => 0,
                false => self.lines(pane, laid.strips.is_empty(), width).len(),
            };
            let over = if own.is_some() { 14.0 } else { 0.0 };
            let head = HEAD + lines as f32 * LINE + UNDER_HEAD + over;
            let based = pane.series.iter().any(|s| bars(s.shape));
            // The marks stand under all there is in it.
            let marked = laid.strips.is_empty() && !self.plot.marks.is_empty();
            let under = match based {
                true => 1.0,
                false if marked => MARK + 4.0,
                false => 6.0,
            };
            let inner = (top + head).min(bottom - 8.0);
            let scale = self.scale(pane, seen.clone(), inner, (bottom - under).max(inner + 1.0));
            laid.strips.push(Strip {
                pane,
                top,
                bottom,
                scale,
                own,
            });
            top = bottom;
        }
        laid
    }

    /// What the words of `pane` say at point `at`; of none, what its lines
    /// are.
    fn said(&self, pane: &Pane, first: bool, at: Option<usize>) -> Vec<Said> {
        let mut out = Vec::new();
        let Some(at) = at else {
            let named = pane.series.iter().filter(|s| !s.name.is_empty());
            let named: Vec<&Series> = named.collect();
            // One by itself is what its panel goes by.
            if named.len() < 2 {
                return out;
            }
            out.extend(named.into_iter().map(|series| Said {
                mark: Some((ink_mark(series.ink), series.shape == Shape::Dashed)),
                name: series.name.clone(),
                value: String::new(),
                ink: None,
            }));
            return out;
        };
        let words = |value: f64| number_words(value, pane.decimals as usize, &pane.unit);
        if first && let Some(label) = self.plot.labels.get(at) {
            out.push(Said {
                mark: None,
                name: label.clone(),
                value: String::new(),
                ink: None,
            });
        }
        for series in &pane.series {
            let of = |values: &[f64]| values.get(at).copied().unwrap_or(f64::NAN);
            if series.shape == Shape::Candles {
                let ink = ink_words(self.ink(series, at));
                for (name, value) in [
                    (tr!("O"), of(&series.opens)),
                    (tr!("H"), of(&series.highs)),
                    (tr!("L"), of(&series.lows)),
                    (tr!("C"), of(&series.values)),
                ] {
                    out.push(Said {
                        mark: None,
                        name: name.to_string(),
                        value: words(value),
                        ink: Some(ink),
                    });
                }
                // Its change is from where its source measures it, else from
                // the close before it.
                let is_one = |v: &f64| v.is_finite() && *v != 0.0;
                let before = at.checked_sub(1).map(|b| of_at(&series.values, b));
                let base = Some(of(&series.bases)).filter(is_one).or(before);
                if let Some(base) = base.filter(is_one) {
                    let part = (of(&series.values) / base - 1.0) * 100.0;
                    let ink = match part < 0.0 {
                        true => series.falling,
                        false => series.ink,
                    };
                    out.push(Said {
                        mark: None,
                        name: String::new(),
                        value: signed(part, 2, "%"),
                        ink: Some(ink_words(ink)),
                    });
                }
                continue;
            }
            // A pane of one unnamed line has nothing to say of it.
            if series.name.is_empty() {
                continue;
            }
            let dashed = series.shape == Shape::Dashed;
            let own = self.ink(series, at);
            out.push(Said {
                mark: Some((ink_mark(own), dashed)),
                name: series.name.clone(),
                value: words(of(&series.values)),
                ink: None,
            });
        }
        out
    }

    /// The words of `pane` in lines `width` wide, as the places of what
    /// [`Plotted::said`] gives: for the longest each can say, so that what
    /// is under them stays where it is as the pointer moves.
    fn lines(&self, pane: &Pane, first: bool, width: f32) -> Vec<Vec<usize>> {
        if self.all() == 0 {
            return Vec::new();
        }
        let last = self.all() - 1;
        let said = self.said(pane, first, Some(last));
        let widest: Vec<f32> = said.iter().map(|one| one.width(true)).collect();
        let mut lines: Vec<Vec<usize>> = Vec::new();
        let mut used = 0.0;
        // The candle's own prices on one line, the lines drawn over it on
        // the next.
        let candle = pane.series.iter().any(|s| s.shape == Shape::Candles);
        let mut marked = false;
        for (n, wide) in widest.iter().enumerate() {
            let begins = candle && said[n].mark.is_some() && !marked;
            marked |= said[n].mark.is_some();
            let fits = used + wide <= width - 8.0;
            match lines.last_mut() {
                Some(line) if fits && !begins => line.push(n),
                _ => {
                    lines.push(vec![n]);
                    used = 0.0;
                }
            }
            used += wide + SAID_GAP;
        }
        lines
    }

    /// How far the words of `pane`, one under the first, go to the right.
    fn said_width(&self, pane: &Pane, width: f32) -> f32 {
        let said = self.said(pane, false, self.all().checked_sub(1));
        let line = |line: &Vec<usize>| -> f32 {
            line.iter().map(|n| said[*n].width(true) + SAID_GAP).sum()
        };
        let lines = self.lines(pane, false, width);
        lines.iter().map(line).fold(0.0, f32::max)
    }

    /// The ink point `at` of `series` is drawn in.
    fn ink(&self, series: &Series, at: usize) -> Ink {
        let value = of_at(&series.values, at);
        let falls = match series.shape {
            Shape::Candles => value < of_at(&series.opens, at),
            shape if bars(shape) => value < 0.0,
            _ => return series.ink,
        };
        match series.inks.get(at) {
            Some(ink) => *ink,
            None if falls => series.falling,
            None => series.ink,
        }
    }

    fn draw_grid(&self, frame: &mut Frame, laid: &Laid<'_>, labels: &[FootLabel]) {
        let faint = theme::with_alpha(theme::fg(), if theme::is_light() { 0.06 } else { 0.05 });
        for (n, strip) in laid.strips.iter().enumerate() {
            if n > 0 {
                fill(
                    frame,
                    0.0,
                    strip.top.round(),
                    laid.width,
                    1.0,
                    theme::hairline(),
                );
            }
            if strip.own.is_some() {
                continue;
            }
            for at in strip.ticks() {
                let y = strip.scale.y(at).round();
                fill(frame, 0.0, y, laid.width, 1.0, faint);
            }
        }
        for label in labels {
            // Under the points themselves, where there are few: the columns
            // say where they stand.
            if matches!(when(&label.words), When::Word) && laid.step > 24.0 && !label.year {
                continue;
            }
            let x = laid.x(label.at as f32).round();
            if x <= 0.0 || x >= laid.width {
                continue;
            }
            // One line down through the panes, but for where it would go
            // through one's words.
            for (n, strip) in laid.strips.iter().enumerate() {
                let top = match n > 0 && x > self.said_width(strip.pane, laid.width) {
                    true => strip.top,
                    false => strip.scale.top.min(strip.bottom),
                };
                fill(frame, x, top, 1.0, strip.bottom - top, faint);
            }
        }
        // What columns hang from, where some are less than nothing.
        for strip in &laid.strips {
            let based = strip.pane.series.iter().any(|s| bars(s.shape));
            if based && strip.scale.low < 0.0 && strip.scale.high > 0.0 {
                let y = strip.scale.y(0.0).round();
                let line = theme::with_alpha(theme::fg(), 0.18);
                fill(frame, 0.0, y, laid.width, 1.0, line);
            }
        }
    }

    fn draw_candles(&self, frame: &mut Frame, laid: &Laid<'_>, strip: &Strip<'_>, series: &Series) {
        let k = together(laid.step, 1.7);
        let step = laid.step * k as f32;
        // A body is whole points wide, its wick in its middle.
        let body = match step {
            s if s < 2.5 => 0.0,
            s => ((s * 0.72).round().min(WIDEST_COLUMN) as i32 | 1) as f32,
        };
        let body = if body >= step { body - 2.0 } else { body };
        let seen = laid.seen(self.all());
        let mut paths = Inked::default();
        let mut start = seen.start / k * k;
        while start < seen.end {
            let of = start..(start + k).min(self.all());
            start += k;
            let all = |values: &[f64]| -> Vec<f64> {
                let part = values.get(of.clone()).unwrap_or_default();
                part.iter().copied().filter(|v| v.is_finite()).collect()
            };
            let (opens, closes) = (all(&series.opens), all(&series.values));
            let (Some(open), Some(close)) = (opens.first(), closes.last()) else {
                continue;
            };
            let high = all(&series.highs).into_iter().fold(f64::MIN, f64::max);
            let low = all(&series.lows).into_iter().fold(f64::MAX, f64::min);
            let high = high.max(open.max(*close));
            let low = low.min(open.min(*close));
            let ink = match (k, close < open) {
                (1, _) => self.ink(series, of.start),
                (_, true) => series.falling,
                (_, false) => series.ink,
            };
            let middle = laid.x((of.start + of.end - 1) as f32 / 2.0);
            let wick = (middle - 0.5).round();
            let (top, foot) = (strip.scale.y(high), strip.scale.y(low));
            let into = paths.of(ink);
            into.push(Rectangle::new(
                Point::new(wick, top),
                Size::new(1.0, (foot - top).max(1.0)),
            ));
            if body >= 1.0 {
                let (upper, lower) = (open.max(*close), open.min(*close));
                let (top, foot) = (strip.scale.y(upper), strip.scale.y(lower));
                into.push(Rectangle::new(
                    Point::new(wick - (body - 1.0) / 2.0, top),
                    Size::new(body, (foot - top).max(1.0)),
                ));
            }
        }
        for (ink, rects) in paths.0 {
            fill_all(frame, laid.width, &rects, ink_mark(ink));
        }
    }

    fn draw_columns(&self, frame: &mut Frame, laid: &Laid<'_>, strip: &Strip<'_>) {
        // Side by side, each with those that stand on it.
        let mut stacks: Vec<Vec<&Series>> = Vec::new();
        for series in strip.pane.series.iter().filter(|s| bars(s.shape)) {
            match stacks.last_mut() {
                Some(stack) if series.shape == Shape::Stacked => stack.push(series),
                _ => stacks.push(vec![series]),
            }
        }
        let beside = stacks.len().max(1) as f32;
        let k = together(laid.step, 1.0);
        let step = laid.step * k as f32;
        let gap = if step > 12.0 { 2.0 } else { 0.0 };
        let room = match step {
            s if s < 3.0 => s,
            s => (s * 0.72).min(WIDEST_COLUMN * beside + gap * (beside - 1.0)),
        };
        let wide = ((room - gap * (beside - 1.0)) / beside).max(0.7);
        // So few that each is looked at, or so many that they are a shape.
        let strength = if step > 14.0 { 0.92 } else { 0.62 };
        let radius: f32 = if wide >= 8.0 { 2.5 } else { 0.0 };
        let seen = laid.seen(self.all());
        let first = seen.start / k * k;
        for (place, stack) in stacks.iter().enumerate() {
            let mut plain = Inked::default();
            for start in (first..seen.end).step_by(k) {
                let of = start..(start + k).min(self.all());
                let Some(at) = furthest(stack, of.clone()) else {
                    continue;
                };
                let values = || stack.iter().map(|series| of_at(&series.values, at));
                // Only what stands outermost has its corners cut.
                let outermost =
                    |under: bool| values().rposition(|v| if under { v < 0.0 } else { v > 0.0 });
                let outermost = [outermost(true), outermost(false)];
                let middle = laid.x((of.start + of.end - 1) as f32 / 2.0);
                let left = middle - room / 2.0 + place as f32 * (wide + gap);
                let (mut up, mut down) = (0.0f64, 0.0f64);
                for (n, (series, value)) in stack.iter().zip(values()).enumerate() {
                    if !value.is_finite() {
                        continue;
                    }
                    let under = value < 0.0;
                    let base = if under { &mut down } else { &mut up };
                    let a = strip.scale.y(*base);
                    *base += value;
                    let b = strip.scale.y(*base);
                    let tall = (a - b).abs();
                    if let Some(words) = strip.own.as_ref().and_then(|own| own.get(at)) {
                        // Whole, at the sides too.
                        let half = width_of(words, ts::CAPTION, crate::fonts::UI) / 2.0;
                        let x = middle.clamp(half, (laid.width - half).max(half));
                        frame.fill_text(Text {
                            content: words.clone(),
                            position: Point::new(x, if under { b + 3.0 } else { b - 3.0 }),
                            align_x: iced::alignment::Horizontal::Center.into(),
                            align_y: match under {
                                true => iced::alignment::Vertical::Top,
                                false => iced::alignment::Vertical::Bottom,
                            },
                            ..words_in(theme::fg_muted(), ts::CAPTION)
                        });
                    }
                    // Nothing is drawn as nothing; something never is.
                    if value == 0.0 {
                        continue;
                    }
                    let rect =
                        Rectangle::new(Point::new(left, a.min(b)), Size::new(wide, tall.max(1.0)));
                    let ink = self.ink(series, at);
                    if radius <= 0.0 || !outermost.contains(&Some(n)) {
                        plain.of(ink).push(rect);
                        continue;
                    }
                    let radius = radius.min(tall);
                    let corners = match under {
                        true => iced::border::bottom(radius),
                        false => iced::border::top(radius),
                    };
                    if let Some(rect) = within(rect, laid.width) {
                        let path = Path::rounded_rectangle(rect.position(), rect.size(), corners);
                        frame.fill(&path, theme::with_alpha(ink_mark(ink), strength));
                    }
                }
            }
            for (ink, rects) in plain.0 {
                let ink = theme::with_alpha(ink_mark(ink), strength);
                fill_all(frame, laid.width, &rects, ink);
            }
        }
    }

    /// The points of `series` as they are drawn, in runs: one ends where
    /// there is no number, unless the line is `joined` over it. Of several
    /// there is no room to tell apart, the lowest, the highest and the last:
    /// a leap of one day is seen among twenty years too.
    fn runs(&self, laid: &Laid<'_>, scale: &Scale, series: &Series) -> Vec<Vec<Point>> {
        let k = together(laid.step, 0.8);
        let seen = laid.seen(self.all());
        let value = |at: usize| of_at(&series.values, at);
        // One more at either end, for the line to go on past the edge: the
        // next there is a number of, where it goes on over what has none.
        let (mut first, mut end) = (seen.start.saturating_sub(1), seen.end + k);
        if series.joined {
            let is_one = |at: &usize| value(*at).is_finite();
            first = (0..=first).rev().find(is_one).unwrap_or(first);
            let next = (end.saturating_sub(1)..self.all()).find(is_one);
            end = next.map_or(end, |at| at + 1);
        }
        let from = first / k * k;
        let to = end.min(self.all());
        let mut runs: Vec<Vec<Point>> = vec![Vec::new()];
        for start in (from..to).step_by(k) {
            let of = start..(start + k).min(self.all());
            let there = || of.clone().filter(|at| value(*at).is_finite());
            let by_value = |a: &usize, b: &usize| value(*a).total_cmp(&value(*b));
            let drawn = [
                there().min_by(by_value),
                there().max_by(by_value),
                there().next_back(),
            ];
            let mut drawn: Vec<usize> = drawn.into_iter().flatten().collect();
            drawn.sort_unstable();
            drawn.dedup();
            let run = runs.last_mut().expect("one is begun");
            let place = |at: usize| Point::new(laid.x(at as f32), scale.y(value(at)));
            match drawn.is_empty() {
                true if run.is_empty() || series.joined => {}
                true => runs.push(Vec::new()),
                false => run.extend(drawn.into_iter().map(place)),
            }
        }
        runs.retain(|run| !run.is_empty());
        runs
    }

    /// Where the dots of `series` are: one at each of its numbers, and of
    /// those on one another, one.
    fn dots(&self, laid: &Laid<'_>, scale: &Scale, series: &Series) -> Vec<Point> {
        let mut drawn = std::collections::HashSet::new();
        let numbers = laid
            .seen(self.all())
            .map(|at| (at, of_at(&series.values, at)));
        let places = numbers
            .filter(|(_, value)| value.is_finite())
            .map(|(at, value)| Point::new(laid.x(at as f32), scale.y(value)));
        places
            .filter(|at| (0.0..=laid.width).contains(&at.x))
            .filter(|at| drawn.insert((at.x.round() as i32, at.y.round() as i32)))
            .collect()
    }

    fn draw_line(&self, frame: &mut Frame, laid: &Laid<'_>, strip: &Strip<'_>, series: &Series) {
        let color = ink_mark(series.ink);
        if series.shape == Shape::Dots {
            for at in self.dots(laid, &strip.scale, series) {
                // So many that they are a cloud are small, and cost little.
                match laid.step < 2.0 {
                    true => fill(frame, at.x - 1.2, at.y - 1.2, 2.4, 2.4, color),
                    false => frame.fill(&Path::circle(at, 2.4), color),
                }
            }
            return;
        }
        for run in self.runs(laid, &strip.scale, series) {
            let run = cut_at_sides(&run, laid.width, strip.scale.top, strip.bottom);
            let Some((first, last)) = run.first().zip(run.last()) else {
                continue;
            };
            let path = Path::new(|p| {
                p.move_to(*first);
                run[1..].iter().for_each(|at| p.line_to(*at));
            });
            if series.shape == Shape::Area && run.len() > 1 {
                let foot = match strip.scale.low < 0.0 && strip.scale.high > 0.0 {
                    true => strip.scale.y(0.0),
                    false => strip.scale.bottom,
                };
                let top = run.iter().map(|p| p.y).fold(f32::MAX, f32::min);
                let under = Path::new(|p| {
                    p.move_to(Point::new(first.x, foot));
                    run.iter().for_each(|at| p.line_to(*at));
                    p.line_to(Point::new(last.x, foot));
                    p.close();
                });
                frame.fill(&under, fading(color, top.min(foot), foot));
            }
            let pen = Stroke {
                line_join: canvas::LineJoin::Round,
                ..Stroke::default()
            }
            .with_color(color);
            match series.shape {
                Shape::Dashed => frame.stroke(
                    &path,
                    Stroke {
                        line_dash: LineDash {
                            segments: &[4.0, 3.0],
                            offset: 0,
                        },
                        ..pen.with_width(1.4)
                    },
                ),
                // Thinner over candles, which are what is read there.
                _ => {
                    let candles = strip.pane.series.iter().any(|s| s.shape == Shape::Candles);
                    frame.stroke(&path, pen.with_width(if candles { 1.2 } else { 1.6 }));
                }
            }
            // One point by itself is a line of no length.
            if run.len() == 1 {
                frame.fill(&Path::circle(*first, 2.4), color);
            }
        }
    }

    fn draw_rules(&self, frame: &mut Frame, laid: &Laid<'_>, strip: &Strip<'_>) {
        for rule in &strip.pane.rules {
            if rule.value < strip.scale.low || rule.value > strip.scale.high {
                continue;
            }
            let y = strip.scale.y(rule.value).round() + 0.5;
            let ink = ink_mark(rule.ink);
            dashes(frame, Point::new(0.0, y), Point::new(laid.width, y), ink);
            if !rule.title.is_empty() {
                frame.fill_text(Text {
                    content: rule.title.clone(),
                    position: Point::new(0.0, y - 2.0),
                    align_y: iced::alignment::Vertical::Bottom,
                    ..words_in(theme::fg_muted(), ts::CAPTION)
                });
            }
        }
    }

    /// The highest and the lowest of the candles seen, each said at its own:
    /// over the one and under the other, where no candle is.
    fn draw_ends(&self, frame: &mut Frame, laid: &Laid<'_>, strip: &Strip<'_>) {
        let candles = |s: &&Series| s.shape == Shape::Candles;
        let Some(series) = strip.pane.series.iter().find(candles) else {
            return;
        };
        let seen = laid.seen(self.all());
        let values = |values: &[f64]| -> Vec<(usize, f64)> {
            let points = seen.clone().map(|i| (i, of_at(values, i)));
            points.filter(|(_, v)| v.is_finite()).collect()
        };
        let highest = values(&series.highs)
            .into_iter()
            .max_by(|a, b| a.1.total_cmp(&b.1));
        let lowest = values(&series.lows)
            .into_iter()
            .min_by(|a, b| a.1.total_cmp(&b.1));
        for (end, over) in [(highest, true), (lowest, false)] {
            let Some((at, value)) = end else { continue };
            let words = number_words(value, strip.pane.decimals as usize, "");
            let half = width_of(&words, ts::CAPTION, crate::fonts::UI) / 2.0;
            let x = laid.x(at as f32).min(laid.width - half).max(half);
            let y = strip.scale.y(value);
            frame.fill_text(Text {
                content: words,
                position: Point::new(x, if over { y - 1.0 } else { y + 1.0 }),
                align_x: iced::alignment::Horizontal::Center.into(),
                align_y: match over {
                    true => iced::alignment::Vertical::Bottom,
                    false => iced::alignment::Vertical::Top,
                },
                ..words_in(theme::fg_muted(), ts::CAPTION)
            });
        }
    }

    /// Where each mark stands, the latest first: one that would lie over a
    /// later one is left out.
    fn marks(&self, laid: &Laid<'_>) -> Vec<(usize, Rectangle)> {
        let Some(strip) = laid.strips.first() else {
            return Vec::new();
        };
        let mut out: Vec<(usize, Rectangle)> = Vec::new();
        let mut order: Vec<usize> = (0..self.plot.marks.len()).collect();
        order.sort_by_key(|n| std::cmp::Reverse(self.plot.marks[*n].at));
        for n in order {
            let x = laid.x(self.plot.marks[n].at as f32);
            let wide = (width_of(&self.plot.marks[n].letter, 9.5, crate::fonts::UI_SEMIBOLD) + 7.0)
                .max(MARK);
            let at = Rectangle::new(
                Point::new(x - wide / 2.0, strip.bottom - MARK - 2.0),
                Size::new(wide, MARK),
            );
            let free = out.iter().all(|(_, other)| !other.intersects(&at));
            if free && at.x >= 0.0 && at.x + at.width <= laid.width {
                out.push((n, at));
            }
        }
        out
    }

    fn draw_marks(&self, frame: &mut Frame, laid: &Laid<'_>) {
        for (n, at) in self.marks(laid) {
            let mark = &self.plot.marks[n];
            let ink = ink_mark(mark.ink);
            let body = Path::rounded_rectangle(at.position(), at.size(), 4.0.into());
            frame.fill(&body, theme::mix(theme::bg(), ink, 0.22));
            frame.fill_text(Text {
                content: mark.letter.clone(),
                position: at.center(),
                font: crate::fonts::UI_SEMIBOLD,
                align_x: iced::alignment::Horizontal::Center.into(),
                align_y: iced::alignment::Vertical::Center,
                ..words_in(ink_words(mark.ink), 9.5)
            });
        }
    }

    /// The scales' numbers, and the last number of each pane as a tag on its
    /// own.
    fn draw_axis(&self, frame: &mut Frame, laid: &Laid<'_>) {
        let seen = laid.seen(self.all());
        for strip in laid.strips.iter().filter(|s| s.own.is_none()) {
            let tags = self.tags(laid, strip, seen.clone());
            let ticks = strip.ticks();
            let step = match ticks.as_slice() {
                [a, b, ..] => b - a,
                _ => 1.0,
            };
            for at in ticks {
                let y = strip.scale.y(at);
                let covered = tags.iter().any(|(tag, ..)| (tag - y).abs() < 16.0);
                // Not over the pane's words, nor half out of its room.
                if covered || y < strip.top + 6.0 || y > strip.bottom - 4.0 {
                    continue;
                }
                let words = number_words(
                    at,
                    places(step, strip.pane.decimals),
                    tick_unit(&strip.pane.unit),
                );
                frame.fill_text(Text {
                    content: words,
                    position: Point::new(laid.width + AXIS_PAD, y),
                    align_y: iced::alignment::Vertical::Center,
                    ..words_in(theme::dim(), ts::CAPTION)
                });
            }
            for (y, value, ink) in tags {
                let across = y.round() + 0.5;
                if strip.pane.series.iter().any(|s| s.shape == Shape::Candles) {
                    let line = theme::with_alpha(ink, 0.6);
                    dashes(
                        frame,
                        Point::new(0.0, across),
                        Point::new(laid.width, across),
                        line,
                    );
                }
                let words = number_words(
                    value,
                    strip.pane.decimals as usize,
                    tick_unit(&strip.pane.unit),
                );
                tag(frame, laid.width, y, words, ink);
            }
        }
    }

    /// The last numbers of `strip` that are lines or candles: where each is,
    /// and in what colour. Clear of each other; none where there are too
    /// many to be told apart there.
    fn tags(
        &self,
        laid: &Laid<'_>,
        strip: &Strip<'_>,
        seen: std::ops::Range<usize>,
    ) -> Vec<(f32, f64, Color)> {
        let candle = strip.pane.series.iter().find(|s| s.shape == Shape::Candles);
        let lines: Vec<&Series> = match candle {
            Some(candle) => vec![candle],
            None => {
                let lined = |s: &&Series| !bars(s.shape);
                strip.pane.series.iter().filter(lined).collect()
            }
        };
        if lines.len() > 4 || laid.width <= 0.0 {
            return Vec::new();
        }
        let mut tags: Vec<(f32, f64, Color)> = Vec::new();
        for series in lines {
            let last = seen.clone().rev().map(|i| (i, of_at(&series.values, i)));
            let Some((at, value)) = last.into_iter().find(|(_, v)| v.is_finite()) else {
                continue;
            };
            // A line that ended before the last point has no number now.
            if at + 2 < seen.end && seen.len() > 8 {
                continue;
            }
            let ink = ink_mark(self.ink(series, at));
            tags.push((strip.scale.y(value), value, ink));
        }
        tags.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Pushed apart down the pane, and back up from its foot.
        for n in 1..tags.len() {
            tags[n].0 = tags[n].0.max(tags[n - 1].0 + TAG_H + 1.0);
        }
        let mut floor = strip.bottom - TAG_H / 2.0 - 1.0;
        for tag in tags.iter_mut().rev() {
            tag.0 = tag.0.min(floor);
            floor = tag.0 - TAG_H - 1.0;
        }
        tags
    }

    fn draw_foot(&self, frame: &mut Frame, laid: &Laid<'_>, labels: &[FootLabel]) {
        for label in labels {
            // Nothing is under the scale: the last label has its room too.
            let wide = width_of(&label.words, ts::CAPTION, crate::fonts::UI);
            let x = foot_x(laid.x(label.at as f32), wide, laid.whole);
            frame.fill_text(Text {
                content: label.words.clone(),
                position: Point::new(x, laid.foot + FOOT / 2.0 + 1.0),
                align_x: iced::alignment::Horizontal::Center.into(),
                align_y: iced::alignment::Vertical::Center,
                ..words_in(
                    if label.year {
                        theme::fg_muted()
                    } else {
                        theme::dim()
                    },
                    ts::CAPTION,
                )
            });
        }
    }

    /// The words in the panes, at point `at`.
    fn draw_said(&self, frame: &mut Frame, laid: &Laid<'_>, at: Option<usize>) {
        for (n, strip) in laid.strips.iter().enumerate() {
            if strip.own.is_some() && laid.strips.len() == 1 {
                continue;
            }
            let said = self.said(strip.pane, n == 0, at);
            let lines = match at {
                Some(_) => self.lines(strip.pane, n == 0, laid.width),
                None => vec![(0..said.len()).collect()],
            };
            for (row, line) in lines.iter().enumerate() {
                let middle = strip.top + HEAD + (row as f32 + 0.5) * LINE;
                let mut x = 0.0;
                for one in line.iter().filter_map(|n| said.get(*n)) {
                    one.draw(frame, x, middle);
                    x += one.width(false) + SAID_GAP;
                }
            }
        }
    }

    /// The lines that cross at the pointer, what each says where it ends,
    /// and the lines' own points there.
    fn draw_cross(&self, frame: &mut Frame, laid: &Laid<'_>, over: Point, at: usize) {
        let ink = theme::with_alpha(theme::fg_muted(), 0.7);
        let x = laid.x(at as f32).round() + 0.5;
        dashes(frame, Point::new(x, 0.0), Point::new(x, laid.foot), ink);
        for strip in &laid.strips {
            for series in strip.pane.series.iter() {
                let value = of_at(&series.values, at);
                let lined = !bars(series.shape) && series.shape != Shape::Candles;
                if lined && value.is_finite() {
                    let point = Point::new(x, strip.scale.y(value));
                    frame.fill(&Path::circle(point, 4.0), theme::bg());
                    frame.fill(&Path::circle(point, 2.8), ink_mark(series.ink));
                }
            }
            let within = over.y >= strip.top && over.y < strip.bottom;
            if within && strip.own.is_none() {
                let y = over.y.round() + 0.5;
                dashes(frame, Point::new(0.0, y), Point::new(laid.width, y), ink);
                let words = number_words(
                    strip.scale.value(over.y),
                    strip.pane.decimals as usize,
                    tick_unit(&strip.pane.unit),
                );
                tag(frame, laid.width, over.y, words, theme::fg_muted());
            }
        }
        let Some(label) = self.plot.labels.get(at) else {
            return;
        };
        let wide = width_of(label, ts::CAPTION, crate::fonts::UI_MEDIUM) + 12.0;
        let left = (x - wide / 2.0).clamp(0.0, (laid.width - wide).max(0.0));
        let place = Rectangle::new(
            Point::new(left, laid.foot + (FOOT - TAG_H) / 2.0 + 1.0),
            Size::new(wide, TAG_H),
        );
        boxed(frame, place, label.clone(), theme::fg_muted());
    }
}

/// What is between two things said on a line.
const SAID_GAP: f32 = 10.0;
/// The mark before a line's name, and what is between a name and its value.
const SWATCH: f32 = 9.0;
const SWATCH_GAP: f32 = 5.0;
const NAME_GAP: f32 = 4.0;
/// How tall a tag on a scale is.
const TAG_H: f32 = 16.0;

impl Said {
    /// How wide it is as drawn; `most`, for the longest number of as many
    /// figures.
    fn width(&self, most: bool) -> f32 {
        let value = match most {
            true => super::steady::widest_figure(&self.value),
            false => self.value.clone(),
        };
        let mark = if self.mark.is_some() {
            SWATCH + SWATCH_GAP
        } else {
            0.0
        };
        let name = width_of(&self.name, ts::CAPTION, crate::fonts::UI);
        let gap = match self.name.is_empty() || self.value.is_empty() {
            true => 0.0,
            false => NAME_GAP,
        };
        mark + name + gap + width_of(&value, ts::CAPTION, crate::fonts::UI)
    }

    fn draw(&self, frame: &mut Frame, mut x: f32, middle: f32) {
        if let Some((color, dashed)) = self.mark {
            let y = middle.round() - 1.0;
            if dashed {
                fill(frame, x, y, 3.5, 2.0, color);
                fill(frame, x + SWATCH - 3.5, y, 3.5, 2.0, color);
            } else {
                let body =
                    Path::rounded_rectangle(Point::new(x, y), Size::new(SWATCH, 2.5), 1.25.into());
                frame.fill(&body, color);
            }
            x += SWATCH + SWATCH_GAP;
        }
        let words = |content: &str, x: f32, color: Color| Text {
            content: content.to_string(),
            position: Point::new(x, middle),
            align_y: iced::alignment::Vertical::Center,
            ..words_in(color, ts::CAPTION)
        };
        if !self.name.is_empty() {
            // A day by itself is what the rest is of.
            let ink = match self.value.is_empty() {
                true => theme::fg_muted(),
                false => theme::dim(),
            };
            frame.fill_text(words(&self.name, x, ink));
            x += width_of(&self.name, ts::CAPTION, crate::fonts::UI) + NAME_GAP;
        }
        if !self.value.is_empty() {
            frame.fill_text(words(&self.value, x, self.ink.unwrap_or_else(theme::fg)));
        }
    }
}

impl Strip<'_> {
    /// The numbers of its scale.
    fn ticks(&self) -> Vec<f64> {
        let room = self.scale.bottom - self.scale.top;
        let most = ((room / TICKS_APART) as usize).clamp(1, 8);
        ticks(self.scale.low, self.scale.high, most, self.pane.decimals)
    }
}

/// A unit a scale's numbers each say: one letter or sign, not a word that
/// its pane's words say once.
fn tick_unit(unit: &str) -> &str {
    match unit.chars().count() {
        1 => unit,
        _ => "",
    }
}

/// `value` with its sign, a rise's too.
pub(super) fn signed(value: f64, places: usize, unit: &str) -> String {
    let words = number_words(value, places, unit);
    match value > 0.0 {
        true => format!("+{words}"),
        false => words,
    }
}

/// What is drawn in each ink, all of one ink as one shape.
#[derive(Default)]
struct Inked(Vec<(Ink, Vec<Rectangle>)>);

impl Inked {
    fn of(&mut self, ink: Ink) -> &mut Vec<Rectangle> {
        let at = self.0.iter().position(|(of, _)| *of == ink);
        let at = at.unwrap_or_else(|| {
            self.0.push((ink, Vec::new()));
            self.0.len() - 1
        });
        &mut self.0[at].1
    }
}

/// Of the points `of`, drawn as one, the one whose columns, standing on one
/// another as `stack` does, go furthest from nothing: the furthest of each by
/// itself are of different days, and stood higher together than any did.
fn furthest(stack: &[&Series], of: std::ops::Range<usize>) -> Option<usize> {
    let far = |at: &usize| -> f64 {
        let values = stack.iter().map(|series| of_at(&series.values, *at));
        values.filter(|v| v.is_finite()).map(f64::abs).sum()
    };
    of.max_by(|a, b| far(a).total_cmp(&far(b)))
}

fn of_at(values: &[f64], at: usize) -> f64 {
    values.get(at).copied().unwrap_or(f64::NAN)
}

/// Words on a drawing, in the interface's face.
pub(super) fn words_in(color: Color, size: f32) -> Text {
    Text {
        color,
        size: Pixels(size),
        font: crate::fonts::UI,
        ..Text::default()
    }
}

/// The part of the line `run` that is between the sides of what is drawn,
/// its ends where it crosses them: it begins a point before what is seen,
/// and goes on to one after. The point before may be out of the pane's scale,
/// which is of what is seen: there it is kept off the words over it.
fn cut_at_sides(run: &[Point], width: f32, top: f32, bottom: f32) -> Vec<Point> {
    let crossing = |a: Point, b: Point, x: f32| {
        let part = (x - a.x) / (b.x - a.x).max(1e-6);
        Point::new(x, a.y + (b.y - a.y) * part)
    };
    let mut out: Vec<Point> = Vec::with_capacity(run.len());
    for (n, at) in run.iter().enumerate() {
        let before = n.checked_sub(1).map(|b| run[b]);
        if let Some(before) = before {
            for side in [0.0, width] {
                if before.x < side && at.x > side {
                    out.push(crossing(before, *at, side));
                }
            }
        }
        if (0.0..=width).contains(&at.x) {
            out.push(*at);
        }
    }
    for at in &mut out {
        at.y = at.y.clamp(top, bottom);
    }
    out
}

/// The part of `rect` that is within `width` of the left edge.
fn within(rect: Rectangle, width: f32) -> Option<Rectangle> {
    let left = rect.x.max(0.0);
    let right = (rect.x + rect.width).min(width);
    (right - left > 0.3).then(|| {
        Rectangle::new(
            Point::new(left, rect.y),
            Size::new(right - left, rect.height),
        )
    })
}

pub(super) fn fill(frame: &mut Frame, x: f32, y: f32, width: f32, height: f32, color: Color) {
    frame.fill_rectangle(Point::new(x, y), Size::new(width, height), color);
}

/// `rects` in one colour, as one shape: a year of candles is a thousand of
/// them.
fn fill_all(frame: &mut Frame, width: f32, rects: &[Rectangle], color: Color) {
    if rects.is_empty() {
        return;
    }
    let path = Path::new(|p| {
        for rect in rects.iter().filter_map(|r| within(*r, width)) {
            p.rectangle(rect.position(), rect.size());
        }
    });
    frame.fill(&path, color);
}

/// A tint of `color` from `top`, gone at `foot`.
pub(super) fn fading(color: Color, top: f32, foot: f32) -> canvas::Fill {
    let strong = if theme::is_light() { 0.20 } else { 0.26 };
    canvas::gradient::Linear::new(Point::new(0.0, top), Point::new(0.0, foot.max(top + 1.0)))
        .add_stop(0.0, theme::with_alpha(color, strong))
        .add_stop(1.0, theme::with_alpha(color, 0.0))
        .into()
}

pub(super) fn dashes(frame: &mut Frame, from: Point, to: Point, color: Color) {
    frame.stroke(
        &Path::line(from, to),
        Stroke {
            line_dash: LineDash {
                segments: &[3.0, 3.0],
                offset: 0,
            },
            ..Stroke::default().with_width(1.0).with_color(color)
        },
    );
}

/// `words` in a box filled with `color` on the scale that begins at `left`,
/// level with `middle`.
pub(super) fn tag(frame: &mut Frame, left: f32, middle: f32, words: String, color: Color) {
    let wide = width_of(&words, ts::CAPTION, crate::fonts::UI_MEDIUM) + 2.0 * (AXIS_PAD - 2.0);
    let at = Rectangle::new(
        Point::new(left + 2.0, (middle - TAG_H / 2.0).round()),
        Size::new(wide, TAG_H),
    );
    boxed(frame, at, words, color);
}

/// `words` in the box `at`, filled with `color`.
fn boxed(frame: &mut Frame, at: Rectangle, words: String, color: Color) {
    let body = Path::rounded_rectangle(at.position(), at.size(), 4.0.into());
    frame.fill(&body, color);
    frame.fill_text(Text {
        content: words,
        position: at.center(),
        font: crate::fonts::UI_MEDIUM,
        align_x: iced::alignment::Horizontal::Center.into(),
        align_y: iced::alignment::Vertical::Center,
        ..words_in(on(color), ts::CAPTION)
    });
}

/// The colour words read in on a ground of `color`: white or near black,
/// whichever is further from it.
pub(super) fn on(color: Color) -> Color {
    let dark = Color::from_rgb8(0x14, 0x14, 0x16);
    let ground = theme::with_alpha(color, 1.0);
    // White as long as it reads: on a colour, dark words look like a hole.
    match theme::contrast(Color::WHITE, ground) >= 3.0 {
        true => Color::WHITE,
        false => dark,
    }
}

#[derive(Debug, Clone, Copy)]
struct Drag {
    from: Point,
    view: View,
}

/// What a plot keeps between frames: which part of it is seen, and what is
/// under the pointer.
#[derive(Default)]
pub(super) struct State {
    key: u64,
    view: Option<View>,
    drag: Option<Drag>,
    command: bool,
    /// The point under the pointer and how far down, as last drawn.
    over: Option<(usize, i32)>,
    scene: canvas::Cache,
    /// What the scene was drawn for.
    drawn: Cell<u64>,
}

impl Plotted<'_> {
    /// What the drawing under the pointer's is made from: drawn again only
    /// where any of it changed.
    fn scene_key(&self, view: View) -> u64 {
        let mut hash = std::hash::DefaultHasher::new();
        self.key().hash(&mut hash);
        view.from.to_bits().hash(&mut hash);
        view.shown.to_bits().hash(&mut hash);
        theme::revision().hash(&mut hash);
        theme::is_light().hash(&mut hash);
        crate::i18n::current().code().hash(&mut hash);
        (std::ptr::from_ref(self.plot) as usize).hash(&mut hash);
        hash.finish()
    }
}

impl canvas::Program<Message> for Plotted<'_> {
    type State = State;

    fn update(
        &self,
        state: &mut State,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Option<Action<Message>> {
        use iced::Event;
        let key = self.key();
        if state.key != key {
            state.view = None;
            state.drag = None;
            state.key = key;
        }
        let view = self.view(state);
        let all = self.all();
        if all == 0 {
            return None;
        }
        let laid = self.laid(view, bounds.size());
        match event {
            Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                state.command = modifiers.command();
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let at = cursor.position_over(bounds)?;
                // All of it is seen: there is nowhere to drag it.
                if view.shown >= all as f32 {
                    return None;
                }
                state.drag = Some(Drag { from: at, view });
                return Some(Action::request_redraw().and_capture());
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                return state
                    .drag
                    .take()
                    .map(|_| Action::request_redraw().and_capture());
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let Some(drag) = state.drag {
                    let at = cursor.land().position()?;
                    let moved = View {
                        from: drag.view.from - (at.x - drag.from.x) / laid.step,
                        ..drag.view
                    };
                    state.view = Some(moved.kept(all));
                    return Some(Action::request_redraw().and_capture());
                }
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let at = cursor.position_in(bounds)?;
                let (x, y) = match delta {
                    mouse::ScrollDelta::Lines { x, y } => (*x * 40.0, *y * 40.0),
                    mouse::ScrollDelta::Pixels { x, y } => (*x, *y),
                };
                let moved = if state.command && y != 0.0 {
                    let point = view.from + at.x.min(laid.width) / laid.step;
                    view.zoomed(0.998f32.powf(y.clamp(-120.0, 120.0)), point, all)
                } else if x.abs() > y.abs() && view.shown < all as f32 {
                    View {
                        from: view.from - x / laid.step,
                        ..view
                    }
                    .kept(all)
                } else {
                    return None;
                };
                state.view = Some(moved);
                return Some(Action::request_redraw().and_capture());
            }
            _ => {}
        }
        let over = cursor
            .position_in(bounds)
            .and_then(|at| Some((laid.point(at.x, all)?, at.y.round() as i32)));
        (std::mem::replace(&mut state.over, over) != over).then(Action::request_redraw)
    }

    fn draw(
        &self,
        state: &State,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Vec<Geometry> {
        if self.all() == 0 {
            return Vec::new();
        }
        let view = self.view(state);
        let laid = self.laid(view, bounds.size());
        let key = self.scene_key(view);
        if state.drawn.replace(key) != key {
            state.scene.clear();
        }
        let scene = state.scene.draw(renderer, bounds.size(), |frame| {
            let labels = laid.foot_labels(&self.plot.labels);
            self.draw_grid(frame, &laid, &labels);
            for strip in &laid.strips {
                self.draw_columns(frame, &laid, strip);
                for series in &strip.pane.series {
                    match series.shape {
                        Shape::Candles => self.draw_candles(frame, &laid, strip, series),
                        shape if bars(shape) => {}
                        _ => self.draw_line(frame, &laid, strip, series),
                    }
                }
                self.draw_rules(frame, &laid, strip);
                self.draw_ends(frame, &laid, strip);
            }
            self.draw_marks(frame, &laid);
            self.draw_axis(frame, &laid);
            self.draw_foot(frame, &laid, &labels);
        });
        let mut frame = Frame::new(renderer, bounds.size());
        let pointer = match state.drag {
            Some(_) => None,
            None => cursor.position_in(bounds),
        };
        let over = pointer.and_then(|at| Some((at, laid.point(at.x, self.all())?)));
        if let Some((pointer, at)) = over {
            self.draw_cross(&mut frame, &laid, pointer, at);
        }
        // The last of what is seen, where nothing is under the pointer.
        let last = laid.seen(self.all()).end.saturating_sub(1);
        let last = self.timed().then_some(last);
        self.draw_said(&mut frame, &laid, over.map(|(_, at)| at).or(last));
        let mut layers = vec![scene, frame.into_geometry()];
        let mark = pointer.and_then(|at| {
            let marks = self.marks(&laid);
            marks.into_iter().find(|(_, r)| r.expand(3.0).contains(at))
        });
        if let Some((n, at)) = mark {
            let mut over = Frame::new(renderer, bounds.size());
            let words = self.plot.marks[n].text.clone();
            super::diagram::draw_tip(&mut over, bounds.size(), at, words);
            layers.push(over.into_geometry());
        }
        layers
    }

    fn mouse_interaction(
        &self,
        state: &State,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> mouse::Interaction {
        if state.drag.is_some() {
            return mouse::Interaction::Grabbing;
        }
        match cursor.is_over(bounds) {
            true => mouse::Interaction::Crosshair,
            false => mouse::Interaction::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn days(n: usize) -> Vec<String> {
        // Every day from 2025-11-03 on but Saturdays and Sundays.
        let lengths = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
        let (mut y, mut m, mut d, mut week) = (2025, 11, 3, 0);
        let mut out = Vec::new();
        while out.len() < n {
            if week < 5 {
                out.push(format!("{y}-{m:02}-{d:02}"));
            }
            week = (week + 1) % 7;
            d += 1;
            if d > lengths[m - 1] {
                (d, m) = (1, m + 1);
            }
            if m > 12 {
                (m, y) = (1, y + 1);
            }
        }
        out
    }

    /// A scale's numbers are round, as far from each other as each other,
    /// and each said whole with the places it has.
    #[test]
    fn a_scales_numbers_are_round_and_said_whole() {
        assert_eq!(
            ticks(1383.0, 1447.0, 5, 2),
            [1400.0, 1420.0, 1440.0],
            "steps of 20"
        );
        assert_eq!(ticks(0.0, 100.0, 4, 0), [0.0, 25.0, 50.0, 75.0, 100.0]);
        // Steps of 0.025 would be said "2.43" and "2.45".
        let near = |a: Vec<f64>, b: &[f64]| {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-9)
        };
        assert!(near(ticks(2.4, 2.5, 4, 2), &[2.4, 2.45, 2.5]));
        // Over and under nothing, and nothing is not less than itself.
        let around = ticks(-1.1, 1.1, 4, 1);
        assert!(near(around.clone(), &[-1.0, 0.0, 1.0]), "{around:?}");
        assert!(around.iter().all(|v| !v.is_sign_negative() || *v < 0.0));
        for (low, high) in [
            (1.0, 1.0),
            (f64::NAN, 2.0),
            (3.0, f64::INFINITY),
            (2.0, 1.0),
        ] {
            assert!(ticks(low, high, 5, 2).is_empty());
        }
        for most in 2..9 {
            let many = ticks(13.7, 911.2, most, 2);
            assert!(
                many.len() <= most + 1 && !many.is_empty(),
                "{most}: {many:?}"
            );
        }
    }

    #[test]
    fn numbers_are_said_with_their_thousands_and_a_true_minus() {
        assert_eq!(number_words(-1234567.891, 1, ""), "−1,234,567.9");
        assert_eq!(number_words(0.5, 2, "%"), "0.50%");
        assert_eq!(number_words(-0.0004, 2, ""), "0.00");
        assert_eq!(number_words(f64::NAN, 2, "%"), "–");
        assert_eq!(number_words(0.0, 0, "K"), "0");
        assert_eq!(number_words(0.0, 0, "%"), "0%");
        assert_eq!(number_words(1200.0, 0, "万"), "1,200万");
        assert_eq!(places(0.25, 4), 2);
        assert_eq!(places(20.0, 4), 0);
        assert_eq!(places(1.0 / 3.0, 3), 3);
    }

    #[test]
    fn a_label_is_a_day_a_month_or_a_word() {
        let day = |year, month, day| When::Day { year, month, day };
        assert_eq!(when("2026-12-18"), day(2026, 12, 18));
        assert_eq!(when("20261218"), day(2026, 12, 18));
        assert_eq!(
            when("2026-12"),
            When::Month {
                year: 2026,
                month: 12
            }
        );
        for word in ["2026Q3", "10Y", "", "2026-13-01", "1234", "茅台", "09:30"] {
            assert_eq!(when(word), When::Word, "{word}");
        }
        assert_eq!(day_number(2024, 3, 1) - day_number(2024, 2, 28), 2);
        assert_eq!(day_number(2026, 1, 1) - day_number(2025, 12, 31), 1);
    }

    /// What is said under a plot is clear of what is said beside it, in the
    /// order of the points, however near the points are.
    #[test]
    fn the_labels_under_a_plot_stand_apart() {
        let labels = days(300);
        for (seen, step) in [
            (0..300, 2.4),
            (180..300, 6.0),
            (270..300, 24.0),
            (292..300, 90.0),
        ] {
            let shown = foot_labels(&labels, seen.clone(), step, (step / 2.0, step / 2.0));
            assert!(!shown.is_empty(), "{seen:?}");
            for two in shown.windows(2) {
                let apart = (two[1].at - two[0].at) as f32 * step;
                assert!(apart >= LABELS_APART * 0.8 - 0.1, "{shown:?}");
            }
            assert!(shown.iter().all(|l| seen.contains(&l.at)));
        }
        // A year of days with a short February: each month is named, or the
        // quarters only, and never one day by itself among them.
        let year: Vec<String> = (0..365)
            .filter(|n| n % 7 < 5 && !(47..57).contains(n))
            .map(|n| {
                let month = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
                let (mut at, mut day) = (0, n);
                while day >= month[at] {
                    day -= month[at];
                    at += 1;
                }
                format!("2026-{:02}-{:02}", at + 1, day + 1)
            })
            .collect();
        for step in [1.0, 1.4, 1.9, 2.3, 2.9] {
            let shown = foot_labels(&year, 0..year.len(), step, (1.0, 1.0));
            let words: Vec<&str> = shown.iter().map(|l| l.words.as_str()).collect();
            assert!(
                matches!(words.len(), 4 | 12),
                "at {step} a year is told as {words:?}"
            );
            assert!(
                words
                    .iter()
                    .all(|w| w.parse::<u32>().is_err() || *w == "2026")
            );
        }
        let year = foot_labels(&labels, 0..120, 6.0, (3.0, 3.0));
        let said: Vec<&str> = year
            .iter()
            .filter(|l| l.year)
            .map(|l| &l.words[..])
            .collect();
        assert_eq!(said, ["2026"]);
        // Of points that are no days, the last always has its label.
        let quarters: Vec<String> = (0..12)
            .map(|q| format!("{}Q{}", 2024 + q / 4, q % 4 + 1))
            .collect();
        let wide = width_of("2026Q3", ts::CAPTION, crate::fonts::UI);
        for step in [9.0, 24.0, 60.0] {
            for after in [step / 2.0, 40.0] {
                let shown = foot_labels(&quarters, 0..12, step, (step / 2.0, after));
                assert_eq!(shown.last().map(|l| l.at), Some(11));
                // The last is moved in from the edge, and the one before it
                // is clear of it there.
                let whole = step * 11.5 + after;
                let x = |l: &FootLabel| foot_x((l.at as f32 + 0.5) * step, wide, whole);
                let clear = |two: &[FootLabel]| x(&two[1]) - x(&two[0]) >= wide;
                assert!(shown.windows(2).all(clear), "{step} {after}: {shown:?}");
            }
        }
        assert!(foot_labels(&quarters, 3..3, 10.0, (5.0, 5.0)).is_empty());
    }

    /// What the highest candle is stands over it and what the lowest is under
    /// it, inside the pane however low that is, and the marks under both.
    #[test]
    fn candles_leave_room_for_their_ends() {
        let candles = Series {
            shape: Shape::Candles,
            highs: vec![12.0, 16.0, 14.0],
            lows: vec![6.0, 9.0, 11.0],
            values: vec![10.0, 15.0, 12.0],
            ..Series::default()
        };
        let mark = clew_plugin::runtime::PlotMark {
            at: 1,
            letter: "D".into(),
            text: "Dividend".into(),
            ink: clew_plugin::runtime::Ink::Amber,
        };
        for (tall, marked) in [(140.0, false), (140.0, true), (400.0, false), (400.0, true)] {
            let plot = Plot {
                labels: days(3),
                panes: vec![Pane {
                    series: vec![candles.clone()],
                    ..Pane::default()
                }],
                marks: if marked {
                    vec![mark.clone()]
                } else {
                    Vec::new()
                },
                ..Plot::default()
            };
            let plotted = Plotted {
                plot: &plot,
                points: 0,
            };
            let laid = plotted.laid(View::opening(3, 0), Size::new(400.0, tall));
            let strip = &laid.strips[0];
            let (top, foot) = (strip.scale.y(16.0), strip.scale.y(6.0));
            assert!(top - strip.scale.top >= ENDS - 0.1, "{tall}: {top}");
            let marks = plotted.marks(&laid);
            assert_eq!(marks.len(), usize::from(marked));
            let floor = marks.first().map_or(strip.bottom, |(_, at)| at.y);
            assert!(foot + ENDS <= floor + 0.1, "{tall}: {foot}, {floor}");
        }
    }

    /// A candle's change is from the close before it, or from the number its
    /// source measures it from, where it says one.
    #[test]
    fn a_candles_change_is_from_its_base() {
        let pane = |bases: Vec<f64>| Pane {
            series: vec![Series {
                shape: Shape::Candles,
                values: vec![100.0, 110.0, 99.0],
                bases,
                ..Series::default()
            }],
            ..Pane::default()
        };
        let plot = Plot {
            labels: days(3),
            ..Plot::default()
        };
        let plotted = Plotted {
            plot: &plot,
            points: 0,
        };
        let change = |pane: &Pane, at: usize| {
            let said = plotted.said(pane, false, Some(at));
            let last = said.last().unwrap();
            last.name.is_empty().then(|| last.value.clone())
        };
        let bare = pane(Vec::new());
        assert_eq!(change(&bare, 0), None, "nothing came before it");
        assert_eq!(change(&bare, 1).as_deref(), Some("+10.00%"));
        assert_eq!(change(&bare, 2).as_deref(), Some("\u{2212}10.00%"));
        let settled = pane(vec![80.0, f64::NAN, 90.0]);
        assert_eq!(change(&settled, 0).as_deref(), Some("+25.00%"));
        assert_eq!(change(&settled, 1).as_deref(), Some("+10.00%"));
        assert_eq!(change(&settled, 2).as_deref(), Some("+10.00%"));
    }

    /// Of any three numbers the place between two is a number a drawing holds.
    #[test]
    fn every_number_has_a_place() {
        assert_eq!(part_of(15.0, 10.0, 20.0), 0.5);
        assert_eq!(part_of(5.0, 10.0, 20.0), -0.5);
        assert_eq!(part_of(0.0, f64::MIN, f64::MAX), 0.5);
        assert_eq!(part_of(f64::MAX, f64::MIN, f64::MAX), 1.0);
        let odd = [
            f64::MIN,
            -1e30,
            -0.0,
            5e-324,
            1e30,
            f64::MAX,
            f64::INFINITY,
            f64::NAN,
        ];
        for value in odd {
            for low in odd {
                for high in odd {
                    let part = part_of(value, low, high);
                    assert!(part.abs() <= 1e4, "{value} from {low} to {high}");
                }
            }
        }
    }

    /// `series` of `n` points seen whole in a plot `wide` across, and what
    /// `of` reads of it as it is laid out.
    fn seen_whole<T>(
        series: Vec<Series>,
        n: usize,
        wide: f32,
        of: impl FnOnce(&Plotted<'_>, &Laid<'_>) -> T,
    ) -> T {
        let plot = Plot {
            labels: (0..n).map(|n| format!("p{n}")).collect(),
            panes: vec![Pane {
                series,
                ..Pane::default()
            }],
            ..Plot::default()
        };
        let plotted = Plotted {
            plot: &plot,
            points: 0,
        };
        let laid = plotted.laid(View::opening(n, 0), Size::new(wide, 300.0));
        of(&plotted, &laid)
    }

    /// Of thousands of points a line is drawn through the furthest of each
    /// few, and breaks where there is nothing, as it does of a hundred.
    #[test]
    fn a_line_of_thousands_shows_its_leaps_and_its_gaps() {
        let mut values = vec![1.0; 4000];
        values[1237] = 9.0;
        values[2000..2400].fill(f64::NAN);
        values[3999] = 4.0;
        let line = Series {
            values,
            ..Series::default()
        };
        let runs = seen_whole(vec![line.clone()], 4000, 500.0, |plotted, laid| {
            let scale = laid.strips[0].scale;
            let runs = plotted.runs(laid, &scale, &line);
            let highest = runs[0].iter().map(|p| p.y).fold(f32::MAX, f32::min);
            assert!((highest - scale.y(9.0)).abs() < 0.1, "the leap");
            let end = *runs.last().unwrap().last().unwrap();
            assert!((end.y - scale.y(4.0)).abs() < 0.1, "the last of all");
            let points: usize = runs.iter().map(Vec::len).sum();
            assert!(points < 2000, "{points}");
            let on = |run: &Vec<Point>| run.windows(2).all(|two| two[0].x <= two[1].x);
            assert!(runs.iter().all(on));
            runs.len()
        });
        assert_eq!(runs, 2);
        // A number now and then: each by itself, near or far.
        let mut now_and_then = vec![f64::NAN; 4000];
        for at in (30..4000).step_by(60) {
            now_and_then[at] = 2.0;
        }
        let sparse = Series {
            values: now_and_then,
            ..Series::default()
        };
        let runs = seen_whole(vec![sparse.clone()], 4000, 500.0, |plotted, laid| {
            plotted.runs(laid, &laid.strips[0].scale, &sparse).len()
        });
        assert_eq!(runs, 67);
    }

    /// A curve by terms goes on over one that was not there, and past the
    /// edge to the next there is.
    #[test]
    fn a_joined_line_goes_on_over_what_is_missing() {
        let nan = f64::NAN;
        let curve = |joined| Series {
            values: vec![nan, 2.0, nan, nan, 3.0, 4.0, nan, nan, nan, 5.0],
            joined,
            ..Series::default()
        };
        let runs = |joined, from: f32, shown: f32| {
            let series = curve(joined);
            seen_whole(vec![series.clone()], 10, 400.0, |plotted, _| {
                let laid = plotted.laid(View { from, shown }, Size::new(400.0, 300.0));
                let runs = plotted.runs(&laid, &laid.strips[0].scale, &series);
                let at = |p: &Point| {
                    let near = |n: &usize| (laid.x(*n as f32) - p.x).abs() < 0.1;
                    (0..10).find(near).expect("a point of its own")
                };
                let at = |run: &Vec<Point>| run.iter().map(at).collect::<Vec<usize>>();
                runs.iter().map(at).collect::<Vec<_>>()
            })
        };
        assert_eq!(runs(false, 0.0, 10.0), [vec![1], vec![4, 5], vec![9]]);
        assert_eq!(runs(true, 0.0, 10.0), [vec![1, 4, 5, 9]]);
        // In between two there are, the line from the one to the other.
        assert_eq!(runs(false, 6.2, 1.6), [vec![5]]);
        assert_eq!(runs(true, 6.2, 1.6), [vec![5, 9]]);
        assert_eq!(runs(true, 2.1, 1.0), [vec![1, 4]]);
    }

    /// A dot is of a number there is, and every number has one.
    #[test]
    fn a_dot_is_at_every_number_and_nowhere_else() {
        let dots = |n: usize, wide: f32| {
            let series = Series {
                shape: Shape::Dots,
                values: (0..n).map(|n| (n % 7) as f64).collect(),
                ..Series::default()
            };
            seen_whole(vec![series.clone()], n, wide, |plotted, laid| {
                let scale = laid.strips[0].scale;
                let dots = plotted.dots(laid, &scale, &series);
                let on = |dot: &Point| {
                    let near = |n: i32| (dot.y - scale.y(f64::from(n))).abs() < 0.1;
                    (0..7).any(near) && (0.0..=laid.width).contains(&dot.x)
                };
                assert!(dots.iter().all(on));
                dots.len()
            })
        };
        assert_eq!(dots(40, 800.0), 40);
        // Four to a point of room: all but those on one another.
        assert!(dots(2000, 500.0) > 1500);
        // Scrolled, none is at the side, where the line between two crosses.
        let series = Series {
            shape: Shape::Dots,
            values: vec![1.0, 5.0, 3.0, 4.0],
            ..Series::default()
        };
        seen_whole(vec![series.clone()], 4, 400.0, |plotted, _| {
            let view = View {
                from: 0.7,
                shown: 2.0,
            };
            let laid = plotted.laid(view, Size::new(400.0, 300.0));
            let dots = plotted.dots(&laid, &laid.strips[0].scale, &series);
            let at: Vec<f32> = dots.iter().map(|dot| dot.x / laid.step).collect();
            assert_eq!(at.len(), 2, "{at:?}");
            for (is, should) in at.iter().zip([0.8, 1.8]) {
                assert!((is - should).abs() < 0.01, "{at:?}");
            }
        });
    }

    /// Columns drawn as one are of one day: the highest of each kind, stood
    /// on one another, were higher than any day was.
    #[test]
    fn columns_taken_together_are_of_one_point() {
        let stacked = |values: Vec<f64>| Series {
            shape: Shape::Stacked,
            values,
            ..Series::default()
        };
        let (a, b) = (
            stacked(vec![9.0, 1.0, 4.0, f64::NAN]),
            stacked(vec![0.0, 8.0, 6.0, f64::NAN]),
        );
        assert_eq!(furthest(&[&a, &b], 0..3), Some(2));
        assert_eq!(furthest(&[&a], 0..3), Some(0));
        let down = stacked(vec![-3.0, -9.0, 1.0, f64::NAN]);
        assert_eq!(furthest(&[&a, &down], 0..4), Some(0));
        assert_eq!(furthest(&[&down], 0..4), Some(1));
        assert_eq!(furthest(&[&a], 4..4), None);
    }

    /// Ten thousand names under a plot: the few there is room for, found
    /// without measuring the rest.
    #[test]
    fn of_many_names_the_few_with_room_are_shown() {
        let names: Vec<String> = (0..10_000).map(|n| format!("Name {n}")).collect();
        let shown = foot_labels(&names, 0..10_000, 0.08, (0.04, 40.0));
        assert!((5..20).contains(&shown.len()), "{}", shown.len());
        assert_eq!(shown.last().unwrap().at, 9_999);
        let narrow = foot_labels(&names, 0..10_000, 0.0001, (0.0, 1.0));
        assert_eq!(narrow.len(), 1);
    }

    /// Less of a plot or more: the point under the pointer stays there, and
    /// nothing past either end is shown.
    #[test]
    fn a_view_stays_within_its_plot() {
        let all = View::opening(244, 60);
        assert_eq!((all.from, all.shown), (184.0, 60.0));
        assert_eq!(View::opening(40, 60).shown, 40.0);
        assert_eq!(View::opening(0, 0).shown, 1.0);
        let closer = all.zoomed(0.5, 214.0, 244);
        assert_eq!(closer.shown, 30.0);
        let part = |view: View| (214.0 - view.from) / view.shown;
        assert!((part(all) - part(closer)).abs() < 1e-4);
        let wide = all.zoomed(100.0, 214.0, 244);
        assert_eq!((wide.from, wide.shown), (0.0, 244.0));
        assert_eq!(all.zoomed(0.001, 214.0, 244).shown, FEWEST);
        // Of fewer points than before, from a run that came meanwhile.
        let kept = all.kept(100);
        assert_eq!((kept.from, kept.shown), (40.0, 60.0));
        assert_eq!(all.kept(3).shown, 3.0);
    }
}
