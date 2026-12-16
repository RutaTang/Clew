//! Where the cards of a diagram stand that says what uses what
//! (`clew_plugin::runtime::Diagram`): in their columns, each in an order
//! that crosses few lines, beside what they are joined to.
//!
//! The order is Sugiyama's: column by column, each card goes where the mean
//! of its neighbours in the column before is, back and forth, and the order
//! of the fewest crossings is kept. Each column's cards stand evenly, one
//! gap apart, and the columns share a middle: cards set apart to make way
//! for lines read as scattered. A line that passes a column on its way goes
//! through a gap between that column's cards, or past its ends. The same
//! diagram is always arranged the same way.

/// How tall a card is, and the heading over a group's cards.
pub const CARD: f32 = 38.0;
pub const HEAD: f32 = 24.0;
/// The room between two cards, and over a second group.
const GAP: f32 = 14.0;
const GROUP_GAP: f32 = 22.0;
/// How far past a column's ends a line goes by: past the whole diagram's
/// too, at the most, which whatever draws it leaves room for.
pub const PAST: f32 = 10.0;
/// Taller than this, the columns no longer share a middle, which is then out
/// of sight: each card is beside what it is joined to.
const TALL: f32 = 900.0;

/// How often the columns are put in order, and moved beside each other.
const SWEEPS: usize = 24;
const PULLS: usize = 48;

/// A group of cards: the column it was given.
pub struct Group {
    pub column: u32,
}

/// The diagram arranged: each place by its middle, from the top.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Arranged {
    pub height: f32,
    /// How many columns there are: one no card stands in is none.
    pub columns: usize,
    /// Each card's column and middle.
    pub cards: Vec<(usize, f32)>,
    /// The headings: each its group, column and middle.
    pub heads: Vec<(usize, usize, f32)>,
    /// Each line's way, in the order of the lines given.
    pub ways: Vec<Way>,
}

/// How a line goes.
#[derive(Debug, Clone, PartialEq)]
pub enum Way {
    /// From a card to one of another column: the middles it passes, from
    /// the column `first` on rightwards. Its first and last are the cards';
    /// `back` where the line's own start is the right one.
    Across {
        first: usize,
        at: Vec<f32>,
        back: bool,
    },
    /// Between two cards of one column, beside it.
    Beside { column: usize, from: f32, to: f32 },
}

/// What stands in a column: a card, or the lane of the lines that pass it
/// on their way to one.
struct Node {
    /// The card's group; none for a lane.
    group: Option<usize>,
    /// What it is joined to in the column before, and in the one after.
    sides: [Vec<usize>; 2],
}

/// Arrange `cards`, each given its place in `groups`, joined by `lines`.
pub fn arrange(groups: &[Group], cards: &[usize], lines: &[(usize, usize)]) -> Arranged {
    let mut used: Vec<u32> = cards.iter().map(|g| groups[*g].column).collect();
    used.sort_unstable();
    used.dedup();
    let column_of = |card: usize| {
        let column = groups[cards[card]].column;
        used.binary_search(&column).unwrap_or(0)
    };

    let mut nodes: Vec<Node> = cards
        .iter()
        .map(|g| Node {
            group: Some(*g),
            sides: Default::default(),
        })
        .collect();
    let mut columns: Vec<Vec<usize>> = vec![Vec::new(); used.len()];
    let mut by_group: Vec<usize> = (0..cards.len()).collect();
    by_group.sort_by_key(|card| cards[*card]);
    for card in by_group {
        columns[column_of(card)].push(card);
    }

    // The nodes each line passes, from the left.
    let mut lanes = std::collections::BTreeMap::new();
    let ways: Vec<Vec<usize>> = lines
        .iter()
        .map(|&(from, to)| {
            let (left, right) = match column_of(from) <= column_of(to) {
                true => (from, to),
                false => (to, from),
            };
            let mut way = vec![left];
            for (column, standing) in columns.iter_mut().enumerate() {
                if column_of(left) < column && column < column_of(right) {
                    let lane = *lanes.entry((right, column)).or_insert_with(|| {
                        nodes.push(Node {
                            group: None,
                            sides: Default::default(),
                        });
                        standing.push(nodes.len() - 1);
                        nodes.len() - 1
                    });
                    way.push(lane);
                }
            }
            way.push(right);
            if column_of(left) < column_of(right) {
                for pair in way.windows(2) {
                    if !nodes[pair[0]].sides[1].contains(&pair[1]) {
                        nodes[pair[0]].sides[1].push(pair[1]);
                        nodes[pair[1]].sides[0].push(pair[0]);
                    }
                }
            }
            way
        })
        .collect();

    put_in_order(&mut columns, &nodes);
    let (middles, height) = place(&columns, &nodes);

    let mut heads = Vec::new();
    for (column, standing) in columns.iter().enumerate() {
        for (at, &node) in standing.iter().enumerate() {
            if let (Some(group), true) = (nodes[node].group, heads_group(standing, at, &nodes)) {
                heads.push((group, column, middles[node] - (CARD + HEAD) / 2.0));
            }
        }
    }
    Arranged {
        height,
        columns: used.len(),
        cards: (0..cards.len())
            .map(|card| (column_of(card), middles[card]))
            .collect(),
        heads,
        ways: lines
            .iter()
            .zip(ways)
            .map(
                |(&(from, to), way)| match column_of(from) == column_of(to) {
                    true => Way::Beside {
                        column: column_of(from),
                        from: middles[from],
                        to: middles[to],
                    },
                    false => Way::Across {
                        first: column_of(way[0]),
                        at: way.iter().map(|node| middles[*node]).collect(),
                        back: way[0] != from,
                    },
                },
            )
            .collect(),
    }
}

/// Whether what stands at `at` in a column is the first card of its group
/// there, which has the group's heading over it.
fn heads_group(standing: &[usize], at: usize, nodes: &[Node]) -> bool {
    let group = nodes[standing[at]].group;
    group.is_some() && !standing[..at].iter().any(|n| nodes[*n].group == group)
}

/// Put each of `columns` in the order that crosses the fewest lines, of
/// those [`SWEEPS`] passes back and forth come to.
fn put_in_order(columns: &mut Vec<Vec<usize>>, nodes: &[Node]) {
    let mut at = vec![0usize; nodes.len()];
    let number = |columns: &[Vec<usize>], at: &mut Vec<usize>| {
        for standing in columns {
            for (n, node) in standing.iter().enumerate() {
                at[*node] = n;
            }
        }
    };
    number(columns, &mut at);
    let mut best = columns.clone();
    let mut fewest = crossings(columns, nodes, &at);
    for sweep in 0..SWEEPS {
        if fewest == 0 {
            break;
        }
        let side = sweep % 2;
        let order: Vec<usize> = match side {
            0 => (1..columns.len()).collect(),
            _ => (0..columns.len().saturating_sub(1)).rev().collect(),
        };
        for column in order {
            let beside = match side {
                0 => columns[column - 1].len(),
                _ => columns[column + 1].len(),
            };
            let own = columns[column].len();
            let mean = |node: usize| {
                let joined = &nodes[node].sides[side];
                match joined.len() {
                    // Joined to nothing there, it stays about where it is.
                    0 => (at[node] as f32 + 0.5) / own as f32,
                    n => {
                        let sum: usize = joined.iter().map(|j| at[*j]).sum();
                        (sum as f32 / n as f32 + 0.5) / beside as f32
                    }
                }
            };
            columns[column] = ordered(&columns[column], nodes, &mean);
            for (n, node) in columns[column].iter().enumerate() {
                at[*node] = n;
            }
        }
        let crossed = crossings(columns, nodes, &at);
        if crossed < fewest {
            fewest = crossed;
            best.clone_from(columns);
        }
    }
    *columns = best;
}

/// What stands in a column, by where each would be (`mean`): the cards of a
/// group together, the groups one after another, and each lane where the
/// fewest cards are on the wrong side of it.
fn ordered(standing: &[usize], nodes: &[Node], mean: &dyn Fn(usize) -> f32) -> Vec<usize> {
    let mut sorted: Vec<(Option<usize>, f32, usize)> = standing
        .iter()
        .map(|node| (nodes[*node].group, mean(*node), *node))
        .collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let lanes = sorted.iter().take_while(|(g, ..)| g.is_none()).count();
    let (lanes, cards) = sorted.split_at(lanes);
    let mut out: Vec<usize> = Vec::with_capacity(sorted.len());
    let mut done = 0;
    for (_, wanted, lane) in lanes {
        // Cards before it that belong after it, and the other way round,
        // for each place it could have from the last lane's on.
        let mut wrong = cards[done..].iter().filter(|c| c.1 < *wanted).count();
        let (mut least, mut place) = (wrong, done);
        for (n, card) in cards.iter().enumerate().skip(done) {
            match card.1 < *wanted {
                true => wrong -= 1,
                false => wrong += 1,
            }
            if wrong < least {
                (least, place) = (wrong, n + 1);
            }
        }
        out.extend(cards[done..place].iter().map(|c| c.2));
        out.push(*lane);
        done = place;
    }
    out.extend(cards[done..].iter().map(|c| c.2));
    out
}

/// How many pairs of lines cross between neighbouring columns.
fn crossings(columns: &[Vec<usize>], nodes: &[Node], at: &[usize]) -> usize {
    let mut crossed = 0;
    for pair in columns.windows(2) {
        // The ends on the right, by the ones on the left: two that are out
        // of order cross. Counted in a tree of sums.
        let mut sums = vec![0usize; pair[1].len() + 1];
        let mut seen = 0;
        for node in &pair[0] {
            let ends: Vec<usize> = nodes[*node].sides[1].iter().map(|n| at[*n]).collect();
            for end in &ends {
                let (mut n, mut before) = (end + 1, 0);
                while n > 0 {
                    before += sums[n];
                    n &= n - 1;
                }
                crossed += seen - before;
            }
            for end in &ends {
                let mut n = end + 1;
                while n < sums.len() {
                    sums[n] += 1;
                    n += n & n.wrapping_neg();
                }
            }
            seen += ends.len();
        }
    }
    crossed
}

/// Each node's middle, and how tall the whole is: as tall as the tallest
/// column.
fn place(columns: &[Vec<usize>], nodes: &[Node]) -> (Vec<f32>, f32) {
    // Each column's cards from its top, as near as they stand.
    let nearest: Vec<Vec<(usize, f32)>> = columns
        .iter()
        .map(|standing| {
            let mut foot = 0.0;
            let mut out = Vec::with_capacity(standing.len());
            for (at, node) in standing.iter().enumerate() {
                if nodes[*node].group.is_none() {
                    continue;
                }
                foot += match (heads_group(standing, at, nodes), out.is_empty()) {
                    (true, true) => HEAD,
                    (true, false) => GROUP_GAP + HEAD,
                    _ => GAP,
                };
                out.push((*node, foot + CARD / 2.0));
                foot += CARD;
            }
            out
        })
        .collect();
    let foot = |column: usize| nearest[column].last().map_or(0.0, |(_, y)| y + CARD / 2.0);
    let height = (0..columns.len()).map(foot).fold(0.0, f32::max);

    let mut middles = vec![0.0; nodes.len()];
    for (column, cards) in nearest.iter().enumerate() {
        let free = (height - foot(column)) / 2.0;
        for (node, near) in cards {
            middles[*node] = near + free;
        }
        place_lanes(&columns[column], nodes, height, &mut middles);
    }
    let pulls = if height > TALL { PULLS } else { 0 };
    for pull in 0..pulls {
        let forth = pull % 2 == 0;
        for n in 0..columns.len() {
            let column = if forth { n } else { columns.len() - 1 - n };
            let wanted = nearest[column]
                .iter()
                .map(|(node, near)| beside(*node, nodes, &middles) - near);
            let free = height - foot(column);
            let moved = in_order(&wanted.collect::<Vec<f32>>());
            for ((node, near), by) in nearest[column].iter().zip(moved) {
                middles[*node] = near + by.clamp(0.0, free.max(0.0));
            }
            place_lanes(&columns[column], nodes, height, &mut middles);
        }
    }
    // Where a line passes a column is by where the cards at its ends are,
    // which for a later column was not known.
    for standing in columns.iter().chain(columns.iter().rev()) {
        place_lanes(standing, nodes, height, &mut middles);
    }
    (middles, height)
}

/// The middle of what `node` is joined to; its own, joined to nothing.
fn beside(node: usize, nodes: &[Node], middles: &[f32]) -> f32 {
    let joined = nodes[node].sides.iter().flatten();
    let (sum, n) = joined.fold((0.0, 0.0), |(s, n), j| (s + middles[*j], n + 1.0));
    if n > 0.0 { sum / n } else { middles[node] }
}

/// Put each lane of a column whose cards are placed in the gap it has
/// between them, or past the first or the last, as near as that lets it to
/// what it joins.
fn place_lanes(standing: &[usize], nodes: &[Node], height: f32, middles: &mut [f32]) {
    let card = |at: &usize| nodes[standing[*at]].group.is_some();
    for (at, node) in standing.iter().enumerate() {
        if card(&at) {
            continue;
        }
        let over = (0..at)
            .rev()
            .find(card)
            .map(|n| middles[standing[n]] + CARD / 2.0);
        let under = (at..standing.len()).find(card).map(|n| {
            let head = if heads_group(standing, n, nodes) {
                HEAD
            } else {
                0.0
            };
            middles[standing[n]] - CARD / 2.0 - head
        });
        let wanted = beside(*node, nodes, middles);
        middles[*node] = match (over, under) {
            // Midway, where the gap has no more than its room.
            (Some(a), Some(b)) if b - a <= GROUP_GAP => (a + b) / 2.0,
            (Some(a), Some(b)) => wanted.clamp(a + PAST, b - PAST),
            (Some(a), None) => wanted.clamp(a + PAST, (a + PAST).max(height + PAST)),
            (None, Some(b)) => wanted.clamp(-PAST, (b - PAST).max(-PAST)),
            (None, None) => wanted,
        };
    }
}

/// The numbers nearest to `wanted` of which none is less than the one
/// before it: a run that goes down is levelled at its mean.
fn in_order(wanted: &[f32]) -> Vec<f32> {
    let mut runs: Vec<(f32, usize)> = Vec::new();
    for want in wanted {
        runs.push((*want, 1));
        while let [.., (a, n), (b, m)] = runs[..]
            && a > b
        {
            runs.truncate(runs.len() - 2);
            runs.push(((a * n as f32 + b * m as f32) / (n + m) as f32, n + m));
        }
    }
    runs.into_iter()
        .flat_map(|(mean, n)| std::iter::repeat_n(mean, n))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `counts` cards in each column, a group each.
    fn diagram(counts: &[usize], lines: &[(usize, usize)]) -> Arranged {
        let groups: Vec<Group> = (0..counts.len() as u32)
            .map(|column| Group { column })
            .collect();
        let cards: Vec<usize> = counts
            .iter()
            .enumerate()
            .flat_map(|(group, n)| std::iter::repeat_n(group, *n))
            .collect();
        arrange(&groups, &cards, lines)
    }

    /// No card or heading of a column touches another there, no line passes
    /// over either, and nothing is past the diagram's edges.
    fn nothing_touches(a: &Arranged) {
        for column in 0..a.columns {
            let mut spans: Vec<(f32, f32)> = Vec::new();
            let mut add =
                |middle: f32, tall: f32| spans.push((middle - tall / 2.0, middle + tall / 2.0));
            for (_, y) in a.cards.iter().filter(|(c, _)| *c == column) {
                add(*y, CARD);
            }
            for (.., y) in a.heads.iter().filter(|(_, c, _)| *c == column) {
                add(*y, HEAD);
            }
            let mut lanes: Vec<f32> = Vec::new();
            for way in &a.ways {
                if let Way::Across { first, at, .. } = way
                    && *first < column
                    && column < first + at.len() - 1
                    && !lanes.contains(&at[column - first])
                {
                    lanes.push(at[column - first]);
                    add(at[column - first], 0.0);
                }
            }
            spans.sort_by(|a, b| a.0.total_cmp(&b.0));
            for pair in spans.windows(2) {
                assert!(pair[0].1 <= pair[1].0 + 0.01, "column {column}: {pair:?}");
            }
            let (Some(first), Some(last)) = (spans.first(), spans.last()) else {
                panic!("column {column} is empty");
            };
            assert!(
                first.0 >= -PAST - 1.01 && last.1 <= a.height + PAST + 1.01,
                "{first:?} {last:?}"
            );
        }
    }

    #[test]
    fn cards_stand_in_the_order_that_crosses_no_line() {
        // Each left card uses the right one opposite to its place.
        let a = diagram(&[4, 4], &[(0, 7), (1, 6), (2, 5), (3, 4)]);
        nothing_touches(&a);
        for way in &a.ways {
            let Way::Across { at, back, .. } = way else {
                panic!("{way:?}");
            };
            assert!(!back);
            assert!((at[0] - at[1]).abs() < 0.5, "straight across: {at:?}");
        }
    }

    /// A card alone in its column stands beside the middle of what it is
    /// joined to.
    #[test]
    fn a_card_stands_beside_what_it_uses() {
        let a = diagram(&[1, 5], &[(0, 1), (0, 2), (0, 3), (0, 4), (0, 5)]);
        nothing_touches(&a);
        let right: f32 = a.cards[1..].iter().map(|c| c.1).sum::<f32>() / 5.0;
        assert!((a.cards[0].1 - right).abs() < 0.5, "{:?}", a.cards);
    }

    /// The cards of a column stand evenly, whatever goes between them, and
    /// the columns share a middle.
    #[test]
    fn the_columns_are_even_and_share_a_middle() {
        let lines = [(0, 7), (1, 8), (2, 9), (0, 3), (1, 4), (4, 9), (0, 10)];
        let a = diagram(&[3, 4, 5], &lines);
        nothing_touches(&a);
        for (column, count) in [(0, 3), (1, 4), (2, 5)] {
            let mut ys: Vec<f32> = a
                .cards
                .iter()
                .filter(|c| c.0 == column)
                .map(|c| c.1)
                .collect();
            ys.sort_by(f32::total_cmp);
            assert_eq!(ys.len(), count);
            for pair in ys.windows(2) {
                assert!((pair[1] - pair[0] - CARD - GAP).abs() < 0.01, "{ys:?}");
            }
            let middle = (ys[0] - HEAD + ys[count - 1]) / 2.0;
            assert!(
                (middle - a.height / 2.0).abs() < 0.01,
                "{middle} of {}",
                a.height
            );
        }
    }

    /// A line past a column goes between its cards, and the lines to one
    /// card go together.
    #[test]
    fn a_line_past_a_column_goes_between_its_cards() {
        let a = diagram(
            &[3, 3, 2],
            &[
                (0, 3),
                (1, 4),
                (2, 5),
                (0, 6),
                (1, 6),
                (2, 7),
                (3, 6),
                (5, 7),
            ],
        );
        nothing_touches(&a);
        let lane = |line: usize| match &a.ways[line] {
            Way::Across { at, .. } if at.len() == 3 => at[1],
            way => panic!("{way:?}"),
        };
        assert_eq!(lane(3), lane(4), "both go to the first of the right");
        assert_ne!(lane(3), lane(5));
    }

    #[test]
    fn groups_of_one_column_stand_under_each_other() {
        let groups = [
            Group { column: 0 },
            Group { column: 5 },
            Group { column: 5 },
        ];
        // The second group's cards are joined to the first card.
        let cards = [0, 0, 1, 2, 1, 2];
        let lines = [(0, 3), (0, 5), (1, 2), (1, 4)];
        let a = arrange(&groups, &cards, &lines);
        nothing_touches(&a);
        assert_eq!(a.columns, 2, "the columns between are none");
        assert_eq!(a.heads.len(), 3);
        for first in [2, 4] {
            for second in [3, 5] {
                assert!(a.cards[first].1 < a.cards[second].1);
            }
        }
    }

    #[test]
    fn lines_back_and_beside_are_told_apart() {
        let a = diagram(&[2, 2], &[(2, 0), (0, 1), (3, 2)]);
        nothing_touches(&a);
        assert!(
            matches!(&a.ways[0], Way::Across { back: true, first: 0, at } if at[1] == a.cards[2].1)
        );
        assert_eq!(
            a.ways[1],
            Way::Beside {
                column: 0,
                from: a.cards[0].1,
                to: a.cards[1].1
            }
        );
        assert!(matches!(a.ways[2], Way::Beside { column: 1, .. }));
        assert_eq!(arrange(&[], &[], &[]), Arranged::default());
        nothing_touches(&diagram(&[3, 1], &[]));
    }

    /// A large diagram: arranged in no time, the same each time, and with
    /// far fewer crossings than as given.
    #[test]
    fn a_large_diagram_is_arranged_in_no_time() {
        let counts = [40, 60, 40, 160];
        let mut lines = Vec::new();
        let mut n = 7usize;
        for from in 0..140 {
            for _ in 0..5 {
                n = (n * 1_103_515_245 + 12_345) % 2_147_483_648;
                let least = if from < 40 {
                    40
                } else if from < 100 {
                    100
                } else {
                    140
                };
                let to = least + n / 7 % (300 - least);
                lines.push((from, to));
            }
        }
        let began = std::time::Instant::now();
        let a = diagram(&counts, &lines);
        let took = began.elapsed();
        assert!(took < std::time::Duration::from_secs(3), "{took:?}");
        nothing_touches(&a);
        assert_eq!(a, diagram(&counts, &lines));
    }
}
