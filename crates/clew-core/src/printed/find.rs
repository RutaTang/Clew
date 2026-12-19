//! A letter of one text, looked for in another that has the same words, by
//! what stands around it.
//!
//! The two are alike in runs: a sentence, half of one, and between them what
//! only one of the two has — a citation's number, a page's head, the code of
//! a picture. Every run that some place of the other text has in common with
//! what is around the letter is looked up ([`runs`]); those that follow one
//! another in both are one place ([`places`]); the one with the most of them
//! near the letter is where it is, and of some that have as much, the one
//! whose surroundings have the most in common ([`Letters::shared`]). There the
//! two texts are laid side by side ([`align`]), for the letter itself.

use std::ops::Range;

use super::letters::{Letters, weight};

/// Where a letter has its counterpart.
pub(super) struct Found {
    /// The letter there.
    pub at: usize,
    /// The letter here that it is: the one looked for, or the nearest to it
    /// that the other text has.
    pub of: usize,
    /// How much of what stands around the letter is there too, from 0 to 1.
    pub alike: f32,
}

/// How far around a letter is looked at, in letters, and the least a place
/// has in common with that to be looked at at all ([`Around::worth`]).
const REACHES: [(usize, f32); 3] = [(240, 7.0), (1200, 20.0), (4000, 40.0)];

/// How much of what stands around a letter a place has when it is the
/// letter's own without a doubt; with less, it is looked at from further
/// away: a page of formulas is told by the words before and after it.
pub(super) const SURE: f32 = 0.35;

/// And the least it has: two texts that have nothing to do with one another
/// have a few words in common, the code of a picture and any page.
const LEAST: f32 = 0.15;

/// How much of what the best place has close by a letter one that is told
/// from further away has there too: the entries of a bibliography are in
/// another order where they are written, and each is told by itself.
const CLOSE_BY: f32 = 0.5;

/// How near the best another place comes to be as likely.
const AS_LIKELY: f32 = 0.9;

/// How far from a letter its own line goes, as `apart` tells.
const ITS_LINE: f32 = 1.0;

/// How many letters of a file may come after the last that are printed.
const AFTER_THE_LAST: usize = 40;

/// The letter of `to` that letter `at` of `from` is, told by those around it,
/// of the ones `from` is given with. Where `to` does not have it — a
/// citation's number, a command's own words — the letter nearest to it that
/// it has, as `apart` tells how far one of `from` is. Of places as likely as
/// one another, the one `rank` has first. `None` where no place is like it.
pub(super) fn counterpart<R: Ord>(
    (from, within): (&Letters, &Range<usize>),
    at: usize,
    to: &Letters,
    apart: &dyn Fn(usize) -> f32,
    rank: &dyn Fn(&Found) -> R,
) -> Option<Found> {
    let (found, ended) = placed((from, within), at, to, apart, rank)?;
    // The file ends before the letter's own line: what comes next is in
    // another, which takes that one in or is taken in after it. A section's
    // number is by its title, not after the last words of the one before.
    let rest = ended
        .filter(|_| apart(found.of) >= ITS_LINE)
        .and_then(|ended| placed((from, &(ended..within.end)), at, to, apart, rank))
        .filter(|(rest, _)| rest.alike >= SURE && apart(rest.of) < apart(found.of));
    Some(rest.map_or(found, |(rest, _)| rest))
}

/// [`counterpart`]'s letter, and where in `from` the file that has it ends, if
/// that is before letter `at`.
fn placed<R: Ord>(
    (from, within): (&Letters, &Range<usize>),
    at: usize,
    to: &Letters,
    apart: &dyn Fn(usize) -> f32,
    rank: &dyn Fn(&Found) -> R,
) -> Option<(Found, Option<usize>)> {
    let window =
        |reach: usize| at.saturating_sub(reach).max(within.start)..(at + reach).min(within.end);
    let close = Around::new(from, at, window(REACHES[0].0), REACHES[0].0 as f32 / 6.0);
    let mut alike = 0.0;
    let mut likely: Vec<Place> = Vec::new();
    for (reach, enough) in REACHES {
        let around = Around::new(from, at, window(reach), reach as f32 / 6.0);
        let mut there = places(&around, runs(from, &around.window, to), enough);
        let Some(best) = there.first() else {
            continue;
        };
        let (worth, its) = (best.worth, close.alike(best));
        let sure = worth / around.worth(around.window.clone()) >= SURE;
        if likely.is_empty() || sure && its >= alike * CLOSE_BY {
            there.retain(|place| place.worth >= worth * AS_LIKELY);
            (alike, likely) = (its, there);
        }
        if sure {
            break;
        }
    }
    if alike < LEAST {
        return None;
    }
    let here = |place: Place| {
        let (of, there) = at_place((from, within), at, to, &place.runs, apart);
        let found = Found {
            at: there,
            of,
            alike,
        };
        (found, ended(&place, at, to))
    };
    let mut found: Vec<(Found, Option<usize>)> = likely.into_iter().map(here).collect();
    for (reach, _) in REACHES {
        if found.len() < 2 {
            break;
        }
        let shares =
            |(found, _): &(Found, _)| from.shared(&window(reach), to, found.at, reach * 3 / 2);
        let most = found.iter().map(shares).max().unwrap_or(0);
        found.retain(|found| shares(found) as f32 >= most as f32 * AS_LIKELY);
    }
    found.into_iter().min_by_key(|(found, _)| rank(found))
}

/// What is around a letter, and what each letter of it says of where it is.
struct Around {
    window: Range<usize>,
    /// What the letters up to each say together.
    summed: Vec<f32>,
}

impl Around {
    /// What is at `window`, of which what is further than `wide` from letter
    /// `at` says little.
    fn new(from: &Letters, at: usize, window: Range<usize>, wide: f32) -> Around {
        let mut sum = 0.0;
        let mut summed = Vec::with_capacity(window.len() + 1);
        summed.push(0.0);
        for (i, &letter) in from.get(window.clone()).iter().enumerate() {
            let off = (window.start + i).abs_diff(at) as f32 / wide;
            sum += weight(letter) as f32 / 2.0 / (1.0 + off * off);
            summed.push(sum);
        }
        Around { window, summed }
    }

    /// What the letters `run` say of where the one looked for is.
    fn worth(&self, run: Range<usize>) -> f32 {
        let start = self.window.start;
        self.summed[run.end - start] - self.summed[run.start - start]
    }

    /// How much of these letters `place` has, from 0 to 1.
    fn alike(&self, place: &Place) -> f32 {
        let here = |at: usize| at.clamp(self.window.start, self.window.end);
        let has = |run: &Run| self.worth(here(run.a)..here(run.a + run.long));
        place.runs.iter().map(has).sum::<f32>() / self.worth(self.window.clone())
    }
}

/// Letters both texts have, one after another.
#[derive(Debug, Clone, Copy)]
struct Run {
    /// Where they begin, in the one and in the other.
    a: usize,
    b: usize,
    long: usize,
}

/// How many places of the other text are looked at, the rarest words' first:
/// "that there is a" is found everywhere, and says nothing.
const MOST_SEEN: usize = 20_000;

/// How many runs are put in order.
const MOST_RUNS: usize = 1200;

/// The runs of letters that a place of `to` has in common with `window` of
/// `from`, each as long as it is.
fn runs(from: &Letters, window: &Range<usize>, to: &Letters) -> Vec<Run> {
    let mut seen: Vec<(&[(u32, u32)], usize)> = window
        .clone()
        .filter_map(|a| Some((to.reading(from.gram(a, window.end)?), a)))
        .filter(|(there, _)| !there.is_empty())
        .collect();
    seen.sort_unstable_by_key(|(there, _)| there.len());
    let mut left = MOST_SEEN;
    let mut pairs: Vec<(i64, usize)> = Vec::new();
    for (there, a) in seen {
        let Some(less) = left.checked_sub(there.len()) else {
            break;
        };
        left = less;
        pairs.extend(there.iter().map(|&(_, b)| (i64::from(b) - a as i64, a)));
    }
    // Those on a line in both texts are of one run.
    pairs.sort_unstable();
    let mut out: Vec<(i64, Run)> = Vec::new();
    for (off, a) in pairs {
        if let Some((last, run)) = out.last()
            && *last == off
            && a < run.a + run.long
        {
            continue;
        }
        let b = (a as i64 + off) as usize;
        let same = |(a, b): (&char, &char)| a == b;
        let (ours, theirs) = (from.get(a..window.end), to.get(b..to.len()));
        let on = ours
            .iter()
            .zip(theirs)
            .take_while(|&pair| same(pair))
            .count();
        let (ours, theirs) = (from.get(window.start..a), to.get(0..b));
        let back = ours.iter().rev().zip(theirs.iter().rev());
        let back = back.take_while(|&pair| same(pair)).count();
        // (Two that read as one another by their numbers alone.)
        if on > 0 {
            out.push((
                off,
                Run {
                    a: a - back,
                    b: b - back,
                    long: back + on,
                },
            ));
        }
    }
    out.into_iter().map(|(_, run)| run).collect()
}

/// A place of the other text: the runs it has in common with the one, in
/// order, and what they say together.
struct Place {
    runs: Vec<Run>,
    worth: f32,
}

/// What is lost where, between two runs, the one text goes on for `a` letters
/// and the other for `b`: little for what both have in their own way, more
/// the more one has that the other has not.
fn lost(a: usize, b: usize) -> f32 {
    let odd = a.abs_diff(b) as f32;
    1.0 + 0.5 * (1.0 + odd).log2() + 0.02 * odd + 0.002 * a.min(b) as f32
}

/// The places `runs` are of that have `enough` of them, the likeliest first:
/// each the runs that follow one another in both texts.
fn places(around: &Around, mut runs: Vec<Run>, enough: f32) -> Vec<Place> {
    let whole = |run: &Run| around.worth(run.a..run.a + run.long);
    if runs.len() > MOST_RUNS {
        runs.sort_by(|a, b| whole(b).total_cmp(&whole(a)));
        runs.truncate(MOST_RUNS);
    }
    runs.sort_unstable_by_key(|run| (run.a, run.b));
    // The most that ends with each run, the run before it, and how much of it
    // the one before has already.
    let mut ends: Vec<(f32, Option<usize>, usize)> = Vec::with_capacity(runs.len());
    for (j, run) in runs.iter().enumerate() {
        let mut best = (whole(run), None, 0);
        for (i, before) in runs[..j].iter().enumerate() {
            let (a, b) = (before.a + before.long, before.b + before.long);
            let shared = a.saturating_sub(run.a).max(b.saturating_sub(run.b));
            if shared >= run.long || before.b >= run.b {
                continue;
            }
            let own = around.worth(run.a + shared..run.a + run.long);
            let worth = ends[i].0 + own - lost(run.a + shared - a, run.b + shared - b);
            if worth > best.0 {
                best = (worth, Some(i), shared);
            }
        }
        ends.push(best);
    }
    let mut order: Vec<usize> = (0..runs.len()).collect();
    order.sort_by(|&a, &b| ends[b].0.total_cmp(&ends[a].0));
    let mut taken = vec![false; runs.len()];
    let mut out: Vec<Place> = Vec::new();
    for end in order {
        let mut place = Place {
            runs: Vec::new(),
            worth: ends[end].0,
        };
        let mut at = Some(end);
        while let Some(i) = at {
            if taken[i] {
                // What it shares with a likelier place is that one's.
                place.worth -= ends[i].0;
                break;
            }
            taken[i] = true;
            let (run, (_, before, shared)) = (runs[i], ends[i]);
            place.runs.push(Run {
                a: run.a + shared,
                b: run.b + shared,
                long: run.long - shared,
            });
            at = before;
        }
        if place.runs.is_empty() || place.worth < enough {
            continue;
        }
        place.runs.reverse();
        out.push(place);
    }
    out.sort_by(|a, b| b.worth.total_cmp(&a.worth));
    out
}

/// The end of what `place` has, where that is before letter `at` and its file
/// ends there too, of several.
fn ended(place: &Place, at: usize, to: &Letters) -> Option<usize> {
    let last = place.runs.last()?;
    let (end, there) = (last.a + last.long, last.b + last.long);
    let file = to.file(there - 1);
    let ends = there + AFTER_THE_LAST >= file.end && file != (0..to.len());
    (end <= at && ends).then_some(end)
}

/// How much of a text between two runs is laid beside the other's, at most.
const MOST_LAID: usize = 1500;

/// The letter of `to` that letter `at` is, at the place the two texts have
/// `runs` in common; or else the letter nearest to it that has one, and that.
fn at_place(
    (from, within): (&Letters, &Range<usize>),
    at: usize,
    to: &Letters,
    runs: &[Run],
    apart: &dyn Fn(usize) -> f32,
) -> (usize, usize) {
    let next = runs.partition_point(|run| run.a + run.long <= at);
    let after = runs.get(next);
    if let Some(run) = after.filter(|run| run.a <= at) {
        return (at, run.b + (at - run.a));
    }
    let before = next.checked_sub(1).map(|i| &runs[i]);
    // Between the two, each text's own; past the last run, or before the
    // first, as much as may be the letter's: of the file that run is of, for
    // another has not what comes next.
    let ours =
        before.map_or(within.start, |run| run.a + run.long)..after.map_or(within.end, |run| run.a);
    let theirs = match (before, after) {
        (Some(before), Some(after)) => before.b + before.long..after.b,
        (Some(last), None) => last.b + last.long..to.file(last.b + last.long - 1).end,
        (None, Some(first)) => to.file(first.b).start..first.b,
        (None, None) => 0..to.len(),
    };
    let a = ours.start.max(at.saturating_sub(MOST_LAID))..ours.end.min(at + MOST_LAID);
    let (a, b) = match (before, after) {
        (Some(_), Some(_)) => {
            let end = theirs.end.min(theirs.start + 4 * MOST_LAID);
            (a, theirs.start..end)
        }
        (Some(_), None) => {
            let a = a.start..a.end.min(at + 60);
            let end = (theirs.start + a.len() * 2 + 40).min(theirs.end);
            (a, theirs.start..end)
        }
        _ => {
            let a = a.start.max(at.saturating_sub(60))..a.end;
            let start = theirs
                .end
                .saturating_sub(a.len() * 2 + 40)
                .max(theirs.start);
            (a, start..theirs.end)
        }
    };
    let pairs = align(from.get(a.clone()), to.get(b.clone()));
    let pairs = pairs.iter().map(|&(i, j)| (a.start + i, b.start + j));
    let goes_on = before.map(|run| (run.a + run.long, run.b + run.long));
    let pairs = meant(from, pairs, [goes_on, after.map(|run| (run.a, run.b))]);
    // The letter itself, or the nearest one either side of it.
    let mut sides: [Option<(usize, usize)>; 2] = [
        before.map(|run| (run.a + run.long - 1, run.b + run.long - 1)),
        after.map(|run| (run.a, run.b)),
    ];
    for pair in pairs {
        if pair.0 <= at {
            sides[0] = Some(pair);
        } else {
            sides[1] = Some(pair);
            break;
        }
    }
    let nearest = sides
        .into_iter()
        .flatten()
        .min_by(|a, b| apart(a.0).total_cmp(&apart(b.0)));
    nearest.unwrap_or((at, 0))
}

/// Of `pairs` of letters that are each other's, those that are no accident. A
/// page has any two letters somewhere: they are the same ones where the two
/// texts have little else there, after the end — or before the start — of
/// what they have in common, which `between` gives.
fn meant(
    of: &Letters,
    pairs: impl Iterator<Item = (usize, usize)>,
    between: [Option<(usize, usize)>; 2],
) -> Vec<(usize, usize)> {
    let mut runs: Vec<(Run, bool)> = Vec::new();
    for (a, b) in pairs {
        match runs.last_mut() {
            Some((run, _)) if (run.a + run.long, run.b + run.long) == (a, b) => run.long += 1,
            _ => runs.push((Run { a, b, long: 1 }, false)),
        }
    }
    // What it says, against how many places it might be at by chance.
    let says = |run: &Run, ours: usize, theirs: usize| {
        let letters = of.get(run.a..run.a + run.long).iter();
        let said: u32 = letters.map(|&letter| weight(letter)).sum();
        let places = (ours + 1) as f32 * (theirs + 1) as f32;
        said as f32 * 1.1 > places.ln() + 1.0
    };
    if let [Some((mut a, mut b)), _] = between {
        for (run, is_meant) in &mut runs {
            if says(run, run.a - a, run.b - b) {
                *is_meant = true;
                (a, b) = (run.a + run.long, run.b + run.long);
            }
        }
    }
    if let [_, Some((mut a, mut b))] = between {
        for (run, is_meant) in runs.iter_mut().rev() {
            let (end, there) = (run.a + run.long, run.b + run.long);
            *is_meant = *is_meant || says(run, a - end, b - there);
            if *is_meant {
                (a, b) = (run.a, run.b);
            }
        }
    }
    let meant = runs.into_iter().filter(|(_, is_meant)| *is_meant);
    meant
        .flat_map(|(run, _)| (0..run.long).map(move |i| (run.a + i, run.b + i)))
        .collect()
}

/// What a run costs to begin, in halves of a letter: two letters that happen
/// to be alike in two words are nothing in common.
const BEGUN: i32 = 3;

/// The letters of `a` and of `b` that are each other's, in order: as many as
/// can be, and rather a few long runs than many short.
fn align(a: &[char], b: &[char]) -> Vec<(usize, usize)> {
    // Whether a letter goes on a run, is a pair at all; else which of the two
    // texts goes on alone.
    const GOES_ON: u8 = 1;
    const PAIR: u8 = 2;
    const OURS: u8 = 4;
    const NONE: i32 = i32::MIN / 2;
    let wide = b.len() + 1;
    let mut steps = vec![0u8; (a.len() + 1) * wide];
    // The most alike up to each letter of `b`: in all, and ending in a pair.
    let mut all = vec![0i32; wide];
    let mut run = vec![NONE; wide];
    for (i, &ours) in a.iter().enumerate() {
        let (mut all_before, mut run_before) = (all[0], run[0]);
        let row = &mut steps[(i + 1) * wide..];
        for (j, &theirs) in b.iter().enumerate() {
            let (all_over, run_over) = (all[j + 1], run[j + 1]);
            let mut step = 0;
            let mut pair = NONE;
            if ours == theirs {
                pair = all_before - BEGUN;
                if run_before >= pair {
                    pair = run_before;
                    step |= GOES_ON;
                }
                pair += weight(ours) as i32;
            }
            let mut most = all[j];
            if all_over >= most {
                most = all_over;
                step |= OURS;
            }
            if pair > most {
                most = pair;
                step |= PAIR;
            }
            (all[j + 1], run[j + 1]) = (most, pair);
            (all_before, run_before) = (all_over, run_over);
            row[j + 1] = step;
        }
    }
    let mut pairs = Vec::new();
    let (mut i, mut j, mut on) = (a.len(), b.len(), false);
    while i > 0 && j > 0 {
        let step = steps[i * wide + j];
        if on || step & PAIR != 0 {
            on = step & GOES_ON != 0;
            (i, j) = (i - 1, j - 1);
            pairs.push((i, j));
        } else if step & OURS != 0 {
            i -= 1;
        } else {
            j -= 1;
        }
    }
    pairs.reverse();
    pairs
}
