//! Where the cards of a flow go: what runs first at the start, and each
//! after what it waits for, its lines round the cards between.
//!
//! Sugiyama's way: the cards in layers, the longest way from a start; a
//! line over several layers given a place in each; the layers put in an
//! order that crosses few lines; and each card brought as near the middle
//! of what it is joined to as its neighbours let it. The same flow is
//! always laid out the same way.

use super::schemalayout::Size;

/// The room between two layers, where their lines run, and between two
/// cards of one: across, and down.
const ACROSS: (f32, f32) = (84.0, 28.0);
const DOWN: (f32, f32) = (48.0, 36.0);
/// The room a line passing a layer takes of it.
const LINE_ROOM: f32 = 14.0;
/// The room between two flows with nothing between them.
const APART: f32 = 64.0;

/// How often the layers are put in order, and the cards moved.
const SWEEPS: usize = 18;
const PULLS: usize = 24;

/// The cards placed, by their top left corners, and each line's way: from
/// the card it leaves to the one it reaches, and where it passes between.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Placed {
    pub cards: Vec<(f32, f32)>,
    pub ways: Vec<Vec<(f32, f32)>>,
}

/// What stands in a layer: a card, or a line on its way past.
struct Item {
    /// How much of the layer it takes: a card's side, a line's room.
    side: f32,
    card: Option<usize>,
    /// The items it is joined to in the layer before, and after.
    before: Vec<usize>,
    after: Vec<usize>,
}

/// Place `cards`, joined by `links` (each from a card to one after it): the
/// layers one under another if `down`, or side by side.
pub(crate) fn place(cards: &[Size], links: &[(usize, usize)], down: bool) -> Placed {
    let n = cards.len();
    let mut out = Placed {
        cards: vec![(0.0, 0.0); n],
        ways: vec![Vec::new(); links.len()],
    };
    let real: Vec<usize> = (0..links.len())
        .filter(|&l| {
            let (a, b) = links[l];
            a != b && a < n && b < n
        })
        .collect();
    let mut part: Vec<usize> = (0..n).collect();
    fn root(part: &mut [usize], mut i: usize) -> usize {
        while part[i] != i {
            part[i] = part[part[i]];
            i = part[i];
        }
        i
    }
    for &l in &real {
        let (a, b) = (root(&mut part, links[l].0), root(&mut part, links[l].1));
        part[a.max(b)] = a.min(b);
    }
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut group_of = vec![usize::MAX; n];
    for card in 0..n {
        let first = root(&mut part, card);
        if group_of[first] == usize::MAX {
            group_of[first] = groups.len();
            groups.push(Vec::new());
        }
        group_of[card] = group_of[first];
        groups[group_of[card]].push(card);
    }
    // The flows first, then — in rows — what is joined to nothing.
    let (flows, lone): (Vec<_>, Vec<_>) = groups.into_iter().partition(|group| group.len() > 1);
    let mut at = 0.0f32;
    let mut reach = 0.0f32;
    for group in &flows {
        let within: Vec<usize> = real
            .iter()
            .copied()
            .filter(|&l| group_of[links[l].0] == group_of[group[0]])
            .collect();
        let (main, side) = flow(cards, links, group, &within, down, at, &mut out);
        reach = reach.max(main);
        at += side + APART;
    }
    let reach = reach.max(1200.0);
    let gap = if down { DOWN } else { ACROSS }.1;
    let (mut x, mut y, mut row) = (0.0f32, 0.0f32, 0.0f32);
    for card in lone.into_iter().flatten() {
        let size = cards[card];
        let wide = if down { 1600.0 } else { reach };
        if x > 0.0 && x + size.w > wide {
            (x, y, row) = (0.0, y + row + gap, 0.0);
        }
        out.cards[card] = match down {
            true => (at + x, y),
            false => (x, at + y),
        };
        x += size.w + gap;
        row = row.max(size.h);
    }
    out
}

/// Place one flow, its layers' sides from `from` on: how far its layers go,
/// and how much of the other way it takes.
fn flow(
    cards: &[Size],
    links: &[(usize, usize)],
    group: &[usize],
    within: &[usize],
    down: bool,
    from: f32,
    out: &mut Placed,
) -> (f32, f32) {
    let (layer_gap, gap) = if down { DOWN } else { ACROSS };
    let main = |size: Size| if down { size.h } else { size.w };
    let side = |size: Size| if down { size.w } else { size.h };
    let n = cards.len();
    let mut next: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &l in within {
        next[links[l].0].push(l);
    }
    // A line that closes a ring goes back: laid out the other way round.
    let mut back = vec![false; links.len()];
    let mut seen = vec![0u8; n];
    let mut order = Vec::with_capacity(group.len());
    let mut entered = vec![false; n];
    for &l in within {
        entered[links[l].1] = true;
    }
    let starts = group.iter().copied().filter(|&card| !entered[card]);
    for start in starts.chain(group.iter().copied()).collect::<Vec<_>>() {
        if seen[start] != 0 {
            continue;
        }
        seen[start] = 1;
        let mut stack = vec![(start, 0)];
        while let Some((card, at)) = stack.last_mut() {
            match next[*card].get(*at) {
                Some(&l) => {
                    *at += 1;
                    let to = links[l].1;
                    match seen[to] {
                        0 => {
                            seen[to] = 1;
                            stack.push((to, 0));
                        }
                        1 => back[l] = true,
                        _ => {}
                    }
                }
                None => {
                    seen[*card] = 2;
                    order.push(*card);
                    stack.pop();
                }
            }
        }
    }
    order.reverse();
    let ends = |l: usize| match back[l] {
        true => (links[l].1, links[l].0),
        false => links[l],
    };
    // `order` has each card before those after it, but for a ring's line:
    // gone over until nothing moves.
    let mut layer = vec![0usize; n];
    for _ in 0..group.len() {
        let mut moved = false;
        for &card in &order {
            for &l in &next[card] {
                let (a, b) = ends(l);
                if layer[b] < layer[a] + 1 {
                    layer[b] = layer[a] + 1;
                    moved = true;
                }
            }
        }
        if !moved {
            break;
        }
    }
    // A start stands just before the first of what comes after it.
    for &card in group {
        if within.iter().any(|&l| ends(l).1 == card) {
            continue;
        }
        let first = within.iter().filter(|&&l| ends(l).0 == card);
        if let Some(first) = first.map(|&l| layer[ends(l).1]).min() {
            layer[card] = first.saturating_sub(1);
        }
    }
    let count = group.iter().map(|&card| layer[card]).max().unwrap_or(0) + 1;
    let mut items: Vec<Item> = Vec::with_capacity(group.len());
    let mut layers: Vec<Vec<usize>> = vec![Vec::new(); count];
    let mut item_of = vec![usize::MAX; n];
    let add = |items: &mut Vec<Item>, layers: &mut Vec<Vec<usize>>, at: usize, side, card| {
        items.push(Item {
            side,
            card,
            before: Vec::new(),
            after: Vec::new(),
        });
        layers[at].push(items.len() - 1);
        items.len() - 1
    };
    let mut placing: Vec<usize> = group.to_vec();
    placing.sort_by_key(|&card| order.iter().position(|&c| c == card));
    for card in placing {
        item_of[card] = add(
            &mut items,
            &mut layers,
            layer[card],
            side(cards[card]),
            Some(card),
        );
    }
    // Each line's items: the cards at its ends, and its place in each layer
    // between.
    let mut passes: Vec<(usize, Vec<usize>)> = Vec::with_capacity(within.len());
    for &l in within {
        let (a, b) = ends(l);
        let mut pass = vec![item_of[a]];
        for at in layer[a] + 1..layer[b] {
            pass.push(add(&mut items, &mut layers, at, LINE_ROOM, None));
        }
        pass.push(item_of[b]);
        for two in pass.windows(2) {
            items[two[0]].after.push(two[1]);
            items[two[1]].before.push(two[0]);
        }
        passes.push((l, pass));
    }
    put_in_order(&items, &mut layers);
    let middles = set_beside(&items, &layers, gap);
    // Where each layer begins, and where the widest of its cards ends.
    let mut begins = Vec::with_capacity(count);
    let mut at = 0.0;
    for items_in in &layers {
        let long = items_in
            .iter()
            .filter_map(|&item| items[item].card)
            .map(|card| main(cards[card]))
            .fold(0.0f32, f32::max);
        begins.push((at, at + long));
        at += long + layer_gap;
    }
    let least = layers
        .iter()
        .flatten()
        .map(|&item| middles[item] - items[item].side / 2.0)
        .fold(f32::INFINITY, f32::min);
    let most = layers
        .iter()
        .flatten()
        .map(|&item| middles[item] + items[item].side / 2.0)
        .fold(f32::NEG_INFINITY, f32::max);
    let shift = from - least;
    let point = |main: f32, side: f32| if down { (side, main) } else { (main, side) };
    for &card in group {
        let begins = begins[layer[card]].0;
        let top = middles[item_of[card]] - side(cards[card]) / 2.0 + shift;
        out.cards[card] = point(begins, top);
    }
    for (l, pass) in passes {
        let (a, b) = ends(l);
        let mut way = Vec::with_capacity(pass.len() * 2);
        let leaves = begins[layer[a]].0 + main(cards[a]);
        way.push(point(leaves, middles[pass[0]] + shift));
        for (k, &item) in pass[1..pass.len() - 1].iter().enumerate() {
            let (start, end) = begins[layer[a] + 1 + k];
            way.push(point(start, middles[item] + shift));
            way.push(point(end, middles[item] + shift));
        }
        let last = pass[pass.len() - 1];
        way.push(point(begins[layer[b]].0, middles[last] + shift));
        if back[l] {
            way.reverse();
        }
        out.ways[l] = way;
    }
    (at - layer_gap, most - least)
}

/// Put each layer in the order that crosses the fewest lines found.
fn put_in_order(items: &[Item], layers: &mut [Vec<usize>]) {
    let mut place = vec![0usize; items.len()];
    let number = |layers: &[Vec<usize>], place: &mut [usize]| {
        for layer in layers {
            for (at, &item) in layer.iter().enumerate() {
                place[item] = at;
            }
        }
    };
    number(layers, &mut place);
    let mut best = layers.to_vec();
    let mut fewest = crossings(items, layers, &place);
    for sweep in 0..SWEEPS {
        if fewest == 0 {
            break;
        }
        let onward = sweep % 2 == 0;
        let turn = |k: usize| if onward { k } else { layers.len() - 1 - k };
        for k in (1..layers.len()).map(turn).collect::<Vec<_>>() {
            let mean = |item: usize| -> Option<f32> {
                let of = match onward {
                    true => &items[item].before,
                    false => &items[item].after,
                };
                let sum: usize = of.iter().map(|&other| place[other]).sum();
                (!of.is_empty()).then(|| sum as f32 / of.len() as f32)
            };
            // One joined to nothing there stays where it is.
            let mut keyed: Vec<(f32, usize)> = layers[k]
                .iter()
                .enumerate()
                .map(|(at, &item)| (mean(item).unwrap_or(at as f32), item))
                .collect();
            keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (at, (_, item)) in keyed.into_iter().enumerate() {
                layers[k][at] = item;
                place[item] = at;
            }
        }
        let now = crossings(items, layers, &place);
        if now < fewest {
            fewest = now;
            best = layers.to_vec();
        }
    }
    layers.clone_from_slice(&best);
}

/// How many pairs of lines cross between one layer and the next.
fn crossings(items: &[Item], layers: &[Vec<usize>], place: &[usize]) -> usize {
    let mut all = 0;
    for pair in layers.windows(2) {
        // The lines by where they leave, and each counted against those
        // before it that end further on.
        let mut ends: Vec<usize> = Vec::new();
        for &item in &pair[0] {
            let mut to: Vec<usize> = items[item].after.iter().map(|&b| place[b]).collect();
            to.sort_unstable();
            ends.extend(to);
        }
        let size = pair[1].len();
        let mut tree = vec![0usize; size + 1];
        for (n, &end) in ends.iter().enumerate() {
            let (mut k, mut upto) = (end + 1, 0);
            while k > 0 {
                upto += tree[k];
                k &= k - 1;
            }
            all += n - upto;
            let mut k = end + 1;
            while k <= size {
                tree[k] += 1;
                k += k & k.wrapping_neg();
            }
        }
    }
    all
}

/// The middle of each item in its layer: as near the mean of what it is
/// joined to as the order and the gaps let it be.
fn set_beside(items: &[Item], layers: &[Vec<usize>], gap: f32) -> Vec<f32> {
    let mut middles = vec![0.0f32; items.len()];
    for layer in layers {
        let mut at = 0.0;
        for &item in layer {
            middles[item] = at + items[item].side / 2.0;
            at += items[item].side + gap;
        }
        let half = (at - gap) / 2.0;
        for &item in layer {
            middles[item] -= half;
        }
    }
    // A line keeps straight before a card comes nearer.
    let weight = |item: usize| if items[item].card.is_none() { 6.0 } else { 1.0 };
    for pull in 0..PULLS {
        // On, back, and at the last by both sides.
        let both = pull + 4 >= PULLS;
        let onward = pull % 2 == 0;
        let turn = |k: usize| if onward { k } else { layers.len() - 1 - k };
        for layer in (0..layers.len()).map(turn).map(|k| &layers[k]) {
            let wanted: Vec<(f32, f32)> = layer
                .iter()
                .map(|&item| {
                    let (before, after) = (&items[item].before, &items[item].after);
                    let of: Vec<usize> = match (both, onward) {
                        (true, _) => before.iter().chain(after).copied().collect(),
                        (_, true) => before.clone(),
                        (_, false) => after.clone(),
                    };
                    match of.is_empty() {
                        true => (middles[item], 0.1),
                        false => {
                            let all: f32 = of.iter().map(|&o| weight(o)).sum();
                            let sum: f32 = of.iter().map(|&o| weight(o) * middles[o]).sum();
                            (sum / all, weight(item))
                        }
                    }
                })
                .collect();
            let sides: Vec<f32> = layer.iter().map(|&item| items[item].side).collect();
            for (at, middle) in apart(&wanted, &sides, gap).into_iter().enumerate() {
                middles[layer[at]] = middle;
            }
        }
    }
    middles
}

/// The middles nearest to those `wanted` — each with how much it matters —
/// that keep their order and `gap` between one's end and the next one's
/// start: what is wanted too near is moved together.
fn apart(wanted: &[(f32, f32)], sides: &[f32], gap: f32) -> Vec<f32> {
    let mut offsets = Vec::with_capacity(sides.len());
    let mut at = 0.0;
    for (n, side) in sides.iter().enumerate() {
        if n > 0 {
            at += sides[n - 1] / 2.0 + gap + side / 2.0;
        }
        offsets.push(at);
    }
    // Less their offsets, they need only not fall: runs that do are one,
    // at their mean.
    let mut runs: Vec<(f32, f32, usize)> = Vec::new();
    for (&(want, weight), offset) in wanted.iter().zip(&offsets) {
        let mut run = ((want - offset) * weight, weight, 1);
        while let Some(&(sum, all, count)) = runs.last() {
            if sum / all <= run.0 / run.1 {
                break;
            }
            runs.pop();
            run = (run.0 + sum, run.1 + all, run.2 + count);
        }
        runs.push(run);
    }
    let mut out = Vec::with_capacity(wanted.len());
    for (sum, all, count) in runs {
        for _ in 0..count {
            out.push(sum / all + offsets[out.len()]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(w: f32, h: f32) -> Size {
        Size { w, h }
    }

    /// No two cards touch, and every line runs on from the card it leaves
    /// to the one it reaches.
    fn check(cards: &[Size], links: &[(usize, usize)], down: bool) -> Placed {
        let placed = place(cards, links, down);
        for a in 0..cards.len() {
            for b in a + 1..cards.len() {
                let ((ax, ay), (bx, by)) = (placed.cards[a], placed.cards[b]);
                let clear = ax + cards[a].w < bx + 0.01
                    || bx + cards[b].w < ax + 0.01
                    || ay + cards[a].h < by + 0.01
                    || by + cards[b].h < ay + 0.01;
                assert!(clear, "{a} and {b}: {:?}", placed.cards);
            }
        }
        for (&(a, b), way) in links.iter().zip(&placed.ways) {
            if a == b {
                assert!(way.is_empty());
                continue;
            }
            let on = |card: usize, at: (f32, f32)| {
                let ((x, y), size) = (placed.cards[card], cards[card]);
                (x - 0.01..=x + size.w + 0.01).contains(&at.0)
                    && (y - 0.01..=y + size.h + 0.01).contains(&at.1)
            };
            assert!(on(a, way[0]) && on(b, way[way.len() - 1]), "{a} {b}");
        }
        placed
    }

    #[test]
    fn each_is_after_what_it_waits_for() {
        let cards = vec![size(100.0, 40.0); 5];
        // 0 → 1, 2 → 3, and 0 → 3 past the layer between; 4 on its own.
        let links = [(0, 1), (0, 2), (1, 3), (2, 3), (0, 3)];
        let across = check(&cards, &links, false);
        let x = |n: usize| across.cards[n].0;
        assert!(x(0) < x(1) && x(1) == x(2) && x(2) < x(3));
        // The line past the layer between goes through it, by its own room.
        assert_eq!(across.ways[4].len(), 4);
        assert!(across.cards[4].1 > across.cards[3].1);
        let down = check(&cards, &links, true);
        assert!(down.cards[0].1 < down.cards[1].1 && down.cards[1].1 < down.cards[3].1);
        // A lone pair is in one line.
        let two = check(&cards[..2], &[(0, 1)], false);
        assert_eq!(two.cards[0].1, two.cards[1].1);
    }

    #[test]
    fn a_start_is_beside_what_it_starts() {
        let cards = vec![size(100.0, 40.0); 4];
        let placed = check(&cards, &[(0, 1), (1, 2), (3, 2)], false);
        assert_eq!(placed.cards[3].0, placed.cards[1].0);
    }

    #[test]
    fn a_ring_is_laid_out_and_its_last_line_goes_back() {
        let cards = vec![size(100.0, 40.0); 3];
        let placed = check(&cards, &[(0, 1), (1, 2), (2, 0), (1, 1)], false);
        let back = &placed.ways[2];
        assert!(back[0].0 > back[back.len() - 1].0);
    }

    #[test]
    fn any_flow_is_laid_out_the_same_way_each_time() {
        let mut chance = 3u32;
        let mut next = |below: usize| {
            chance = chance.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (chance >> 8) as usize % below
        };
        for round in 0..40 {
            let n = 1 + next(40);
            let cards: Vec<Size> = (0..n)
                .map(|_| size(40.0 + next(200) as f32, 20.0 + next(120) as f32))
                .collect();
            let links: Vec<(usize, usize)> = (0..next(2 * n)).map(|_| (next(n), next(n))).collect();
            let down = round % 2 == 0;
            assert_eq!(check(&cards, &links, down), place(&cards, &links, down));
        }
    }

    #[test]
    fn a_long_flow_is_laid_out_at_once() {
        let n = 3000;
        let cards = vec![size(210.0, 80.0); n];
        let links: Vec<(usize, usize)> = (1..n)
            .flat_map(|k| [(k - 1, k), (k.saturating_sub(7), k)])
            .collect();
        let started = std::time::Instant::now();
        place(&cards, &links, true);
        // Debug code: a tenth of this when built to be used.
        assert!(started.elapsed().as_secs() < 8, "{:?}", started.elapsed());
    }
}
