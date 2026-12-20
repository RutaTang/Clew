//! What a plugin returns, checked before anything shows it: lists and text
//! are capped, an icon Clew has no drawing of is none, an action it could
//! not run is left out, and so is a place outside the project.

use super::*;

/// The most blocks a view may have, its panels' together, and rows in all
/// its lists.
pub const MAX_BLOCKS: usize = 500;
pub const MAX_ROWS: usize = 10_000;
/// The most rows a search finds its own among.
pub const MAX_INDEX: usize = 20_000;
/// The most text a page holds, in bytes, across all its blocks.
pub const MAX_VIEW_TEXT: usize = 4 * 1024 * 1024;
/// The notice ending a page cut short (the window says it in the reader's
/// language).
pub const CUT_NOTICE: &str = "Too much for one page: the rest is left out";
const MAX_COLUMNS: usize = 32;
/// The most bars of a chart, and the longest what one stands for may be:
/// more are thinner than a page has points for.
pub const MAX_BARS: usize = 400;
/// The most stats of one block: more are no summing up.
const MAX_STATS: usize = 8;
const BAR_LABEL_CAP: usize = 80;
/// The most groups, columns, cards and lines of a diagram: more is not read
/// as one, and its lines are drawn each time the page is.
pub const MAX_GROUPS: usize = 16;
pub const MAX_GROUP_COLUMNS: u32 = 8;
pub const MAX_CARDS: usize = 300;
pub const MAX_LINES: usize = 1500;
const LINE_LABEL_CAP: usize = 80;
/// The most nodes and edges a graph may have.
pub const MAX_NODES: usize = 4000;
pub const MAX_EDGES: usize = 20_000;
/// The longest a line of a view (a title, a cell) and a block of text may
/// be, in bytes.
const LINE_CAP: usize = 1024;
const TEXT_CAP: usize = 64 * 1024;
/// The most points of a plot, its panes, and what each of them holds: forty
/// years of days, and no more lines than are told apart.
pub const MAX_POINTS: usize = 10_000;
pub const MAX_PANES: usize = 6;
pub const MAX_SERIES: usize = 12;
const MAX_RULES: usize = 8;
const MAX_MARKS: usize = 400;
const MAX_SPANS: usize = 8;
/// The most numbers of all its plots together, each series' filled up to
/// the plot's length: a label with nothing in it costs the plugin next to
/// nothing, and a thousand plots of such were gigabytes of none.
pub const MAX_NUMBERS: usize = 500_000;
/// The furthest from nothing a number may be. A drawing is worked out from
/// the differences between its numbers, and of two such as the largest there
/// are the difference is without end.
const FURTHEST: f64 = 1e30;
/// The most points of the small line in a cell or a figure: past this two
/// share a pixel.
pub const MAX_TREND: usize = 400;
/// The most levels of a profile, and tiles and ranges of their blocks.
pub const MAX_STEPS: usize = 1000;
pub const MAX_TILES: usize = 600;
const MAX_TILE_GROUPS: usize = 64;
const MAX_RANGES: usize = 24;
/// The most of a board: rows of panels, columns of a row, panels of a
/// column, and the choices and buttons of a head.
pub const MAX_PANEL_ROWS: usize = 24;
pub const MAX_PANEL_COLUMNS: usize = 8;
const MAX_PANELS: usize = 8;
const MAX_CHOICES: usize = 16;
const MAX_TOOLS: usize = 4;
/// The tallest a panel row, a plot and tiles may ask to be, in points.
const TALLEST: u32 = 1200;
/// The longest a title on a drawing (a tile's, a series') may be, in bytes.
const NAME_CAP: usize = 160;
/// The longest address of the web a row may open, in bytes.
const LINK_CAP: usize = 2048;

/// `text`, cut at a character boundary to `max` bytes at most, with `…`
/// where it was cut.
pub(super) fn capped(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut end = max.saturating_sub('…'.len_utf8());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}

/// A line: capped, and its line breaks turned to spaces.
pub(super) fn line(text: &str) -> String {
    capped(&text.replace(['\r', '\n'], " "), LINE_CAP)
}

/// A line that names a thing on a drawing.
fn name(text: &str) -> String {
    capped(&line(text), NAME_CAP)
}

/// A line that may be missing.
fn maybe(text: &Option<String>) -> Option<String> {
    text.as_deref().map(line)
}

fn len(text: &Option<String>) -> usize {
    text.as_ref().map_or(0, String::len)
}

/// A place, if it is one in the project.
fn place(at: Option<Location>) -> Option<Location> {
    at.filter(|l| confined(&l.path).is_ok())
}

/// A page of the web, if it is the whole address of one: opened by a press,
/// once the user has seen it and said yes.
fn link(link: Option<String>) -> Option<String> {
    link.filter(|url| {
        let rest = url
            .strip_prefix("https://")
            .or_else(|| url.strip_prefix("http://"));
        url.len() <= LINK_CAP
            && rest.is_some_and(|rest| !rest.is_empty() && !rest.starts_with('/'))
            && !url.contains(|c: char| c.is_whitespace() || c.is_control())
    })
}

/// The most a row's action may give its command as input, in bytes.
pub const ACTION_INPUT_CAP: usize = 4096;
/// The longest prompt an action may ask with, in bytes.
const ASK_CAP: usize = 200;

/// What a row does when pressed, if it is something Clew can run: a
/// command named by an id, given [`ACTION_INPUT_CAP`] bytes at most. One
/// that is not is left out — the row then opens its place, or nothing —
/// rather than run with its input cut to something the plugin did not say.
fn action(action: Option<Action>) -> Option<Action> {
    action.filter(action_ok).map(|a| Action {
        ask: a.ask.map(|ask| capped(&line(&ask), ASK_CAP)),
        ..a
    })
}

/// An icon Clew has: by any other name it is none, and what it stood for
/// is said in its words.
fn icon(name: Option<String>) -> Option<String> {
    name.filter(|name| crate::manifest::ICONS.contains(&name.as_str()))
}

/// `n`, if a drawing can hold it: it is a number, and no further from
/// nothing than [`FURTHEST`].
fn drawable(n: f64) -> Option<f64> {
    (n.abs() <= FURTHEST).then_some(n)
}

/// Whether `action` is one Clew can run: its command an id
/// (`clew_rules::plugin::id_ok`), its input [`ACTION_INPUT_CAP`] bytes at
/// most.
fn action_ok(action: &Action) -> bool {
    clew_rules::plugin::id_ok(action.command.as_bytes(), 1)
        && action
            .input
            .as_ref()
            .is_none_or(|i| i.len() <= ACTION_INPUT_CAP)
}

/// A part of a whole, from 0 to 1; none of no number.
fn part(at: f32) -> f32 {
    match at.is_finite() {
        true => at.clamp(0.0, 1.0),
        false => 0.0,
    }
}

/// The small line of a cell or a figure: the last [`MAX_TREND`] of its
/// numbers that are numbers.
fn trend(mut all: Vec<f32>) -> Vec<f32> {
    all.retain(|v| drawable(f64::from(*v)).is_some());
    let over = all.len().saturating_sub(MAX_TREND);
    all.drain(..over);
    all
}

/// `values`, one for each of `points`: short of them filled with none, and
/// past them cut.
fn fitted(mut values: Vec<f64>, points: usize) -> Vec<f64> {
    for v in &mut values {
        *v = drawable(*v).unwrap_or(f64::NAN);
    }
    values.resize(points, f64::NAN);
    values
}

/// The blocks of `view` in the order they are read, its panels' after its
/// own: row by row, column by column. A block goes by its place among them.
pub fn all_blocks(view: &View) -> impl Iterator<Item = &Block> {
    let panels = view.board.iter().flat_map(|board| &board.rows);
    let panels = panels.flat_map(|row| &row.columns);
    let panels = panels.flat_map(|column| &column.panels);
    let own = view.blocks.iter();
    own.chain(panels.flat_map(|panel| &panel.blocks))
}

/// The choices and the buttons of `view`'s board and of its panels, and the
/// panels that are pressed as a whole.
fn heads(view: &View) -> (Vec<&Choice>, Vec<&Tool>, Vec<&Panel>) {
    let board = || view.board.iter();
    let rows = board().flat_map(|board| &board.rows);
    let columns = rows.flat_map(|row| &row.columns);
    let panels: Vec<&Panel> = columns.flat_map(|column| &column.panels).collect();
    let choices = board().flat_map(|board| &board.choices);
    let choices = choices.chain(panels.iter().flat_map(|panel| &panel.choices));
    let tools = board().flat_map(|board| &board.tools);
    let tools = tools.chain(panels.iter().flat_map(|panel| &panel.tools));
    (choices.collect(), tools.collect(), panels)
}

/// Say in the plugin's log how many of `view`'s rows, choices and buttons
/// carry an action Clew cannot run, and what one must be: a row is shown
/// without it and the others not at all, and whoever wrote the plugin would
/// else look for why. Likewise of a button with an icon Clew does not have.
pub(super) fn say_unusable_actions(host: &dyn Host, view: &View) {
    let bad = |action: &Option<Action>| action.as_ref().is_some_and(|a| !action_ok(a));
    let (choices, tools, panels) = heads(view);
    for tool in tools.iter().filter(|t| !drawn(t)).take(MAX_TOOLS) {
        host.log(
            Level::Warning,
            &format!(
                "a button was left out: \"{}\" is not an icon Clew has for plugins",
                capped(&line(&tool.icon), 80)
            ),
        );
    }
    let pressed = choices.iter().filter(|c| !action_ok(&c.action)).count()
        + tools.iter().filter(|t| !action_ok(&t.action)).count()
        + panels.iter().filter(|p| bad(&p.action)).count();
    let unusable: usize = all_blocks(view)
        .take(MAX_BLOCKS)
        .map(|block| match block {
            Block::Items(items) | Block::Index(Index { items, .. }) => {
                items.iter().filter(|i| bad(&i.action)).count()
            }
            Block::Tree(rows) => rows.iter().filter(|r| bad(&r.action)).count(),
            Block::Table(table) => table.rows.iter().filter(|r| bad(&r.action)).count(),
            Block::Diagram(diagram) => diagram.cards.iter().filter(|c| bad(&c.action)).count(),
            Block::Tiles(tiles) => tiles.tiles.iter().filter(|t| bad(&t.action)).count(),
            Block::Stats(stats) => stats.iter().filter(|s| bad(&s.action)).count(),
            _ => 0,
        })
        .sum();
    let actions = match unusable + pressed {
        0 => return,
        1 => "an action was left out".to_string(),
        n => format!("{n} actions were left out"),
    };
    host.log(
        Level::Warning,
        &format!(
            "{actions}: an action names a command by an id (a-z, 0-9 and -, starting with a letter, 40 at most) and gives it {ACTION_INPUT_CAP} bytes of input at most"
        ),
    );
}

/// Whether Clew has a drawing of the icon `tool` is.
fn drawn(tool: &Tool) -> bool {
    crate::manifest::ICONS.contains(&tool.icon.as_str())
}

/// The bytes of a page's budget an action takes: what it gives its command.
fn action_size(action: &Option<Action>) -> usize {
    action.as_ref().map_or(0, size_of_action)
}

fn size_of_action(action: &Action) -> usize {
    action.command.len() + len(&action.input) + len(&action.ask)
}

/// What a command left, checked: capped, and with its places in the
/// project. A command that says to open a place outside it is refused.
pub fn checked_outcome(outcome: Outcome) -> Result<Outcome, Failure> {
    Ok(match outcome {
        Outcome::Show(view) => Outcome::Show(checked_view(view)),
        Outcome::Open(at) => match place(Some(at)) {
            Some(at) => Outcome::Open(at),
            // Its fault, not its answer: a failure, said in Clew's words.
            None => return Err(Failure::Stopped(OUTSIDE_PLACE.into())),
        },
        Outcome::Say(text) => Outcome::Say(line(&text)),
        Outcome::Nothing => Outcome::Nothing,
    })
}

/// A view, checked: [`MAX_BLOCKS`] blocks, [`MAX_ROWS`] rows and
/// [`MAX_VIEW_TEXT`] bytes of text at most, each text capped, places
/// outside the project dropped. A view cut short ends with a notice saying
/// so, for the user to know there was more.
pub fn checked_view(view: View) -> View {
    let mut check = Check {
        blocks: MAX_BLOCKS,
        rows: MAX_ROWS,
        text: MAX_VIEW_TEXT,
        numbers: MAX_NUMBERS,
        cut: false,
    };
    let mut blocks = check.blocks(view.blocks);
    let board = view.board.map(|board| check.board(board));
    if check.cut {
        blocks.push(Block::Notice(Notice {
            level: Level::Info,
            text: CUT_NOTICE.into(),
        }));
    }
    View {
        title: line(&view.title),
        note: line(&view.note),
        blocks,
        board,
    }
}

/// What is left of a page's room as its parts are checked, and whether any
/// was left out for want of it.
struct Check {
    blocks: usize,
    rows: usize,
    text: usize,
    numbers: usize,
    cut: bool,
}

impl Check {
    /// Whether a row of `size` bytes still fits; counted if so.
    fn row(&mut self, size: usize) -> bool {
        if self.rows == 0 || size > self.text {
            return false;
        }
        self.rows -= 1;
        self.text -= size;
        true
    }

    /// Whether `size` bytes of text still fit; counted if so, and what they
    /// are of left out if not.
    fn text(&mut self, size: usize) -> bool {
        if size > self.text {
            self.cut = true;
            return false;
        }
        self.text -= size;
        true
    }

    /// The first `most` of `all`, checked by `check`, for as long as there
    /// is room for what `size` says of each.
    fn rows<T>(
        &mut self,
        all: Vec<T>,
        most: usize,
        check: impl Fn(T) -> T,
        size: impl Fn(&T) -> usize,
    ) -> Vec<T> {
        let total = all.len();
        let kept: Vec<T> = all
            .into_iter()
            .take(most)
            .map(check)
            .take_while(|row| self.row(size(row)))
            .collect();
        self.cut |= kept.len() < total;
        kept
    }

    /// `blocks`, for as long as there is room for them.
    fn blocks(&mut self, blocks: Vec<Block>) -> Vec<Block> {
        let mut kept = Vec::new();
        for block in blocks {
            if self.blocks == 0 {
                self.cut = true;
                break;
            }
            self.blocks -= 1;
            match self.block(block) {
                Some(block) => kept.push(block),
                None => break,
            }
        }
        kept
    }

    fn items(&mut self, items: Vec<Item>, most: usize) -> Vec<Item> {
        let check = |i: Item| Item {
            title: line(&i.title),
            icon: icon(i.icon),
            detail: maybe(&i.detail),
            at: place(i.at),
            tag: maybe(&i.tag),
            tag_icon: icon(i.tag_icon),
            level: i.level,
            action: action(i.action),
            link: link(i.link),
            words: line(&i.words),
            ink: i.ink,
        };
        self.rows(items, most, check, |i| {
            let words = i.title.len() + len(&i.detail) + len(&i.tag) + i.words.len();
            words + len(&i.link) + action_size(&i.action)
        })
    }

    fn facts(&mut self, facts: Vec<Fact>) -> Vec<Fact> {
        let check = |f: Fact| Fact {
            name: line(&f.name),
            value: line(&f.value),
            ink: f.ink,
        };
        self.rows(facts, MAX_ROWS, check, |f| f.name.len() + f.value.len())
    }

    /// `block`, checked; none where there is no room left for it.
    fn block(&mut self, block: Block) -> Option<Block> {
        let checked = match block {
            Block::Heading(words) => Block::Heading(line(&words)),
            Block::Text(words) => Block::Text(capped(&words, TEXT_CAP)),
            Block::Notice(n) => Block::Notice(Notice {
                level: n.level,
                text: capped(&n.text, TEXT_CAP),
            }),
            Block::Items(items) => Block::Items(self.items(items, MAX_ROWS)),
            Block::Index(index) => {
                // No rows of the page's: none is drawn until it is found.
                let rows = std::mem::replace(&mut self.rows, MAX_INDEX);
                let items = self.items(index.items, MAX_INDEX);
                self.rows = rows;
                Block::Index(Index {
                    prompt: name(&index.prompt),
                    items,
                })
            }
            Block::Tree(tree) => {
                let check = |r: TreeRow| TreeRow {
                    depth: r.depth.min(32),
                    title: line(&r.title),
                    icon: icon(r.icon),
                    detail: maybe(&r.detail),
                    at: place(r.at),
                    tag: maybe(&r.tag),
                    tag_icon: icon(r.tag_icon),
                    action: action(r.action),
                };
                Block::Tree(self.rows(tree, MAX_ROWS, check, |r| {
                    r.title.len() + len(&r.detail) + len(&r.tag) + action_size(&r.action)
                }))
            }
            Block::Table(t) => Block::Table(self.table(t)?),
            Block::Facts(facts) => Block::Facts(self.facts(facts)),
            Block::Stats(stats) => {
                let check = |s: Stat| Stat {
                    value: line(&s.value),
                    label: line(&s.label),
                    icon: icon(s.icon),
                    level: s.level,
                    action: action(s.action),
                };
                Block::Stats(self.rows(stats, MAX_STATS, check, |s| {
                    s.value.len() + s.label.len() + action_size(&s.action)
                }))
            }
            Block::Chart(c) => {
                let total = c.bars.len();
                let bars = c.bars.into_iter().take(MAX_BARS);
                let kept: Vec<Bar> = bars
                    .map(|b| Bar {
                        label: capped(&line(&b.label), BAR_LABEL_CAP),
                        // A bar of no number, or of less than none, has no
                        // height to draw.
                        value: drawable(b.value).unwrap_or(0.0).max(0.0),
                    })
                    .take_while(|b| self.text(b.label.len()))
                    .collect();
                self.cut |= kept.len() < total;
                Block::Chart(Chart {
                    title: line(&c.title),
                    total: line(&c.total),
                    bars: kept,
                    level: c.level,
                })
            }
            Block::Diagram(d) => Block::Diagram(self.diagram(d)),
            Block::Code(c) => Block::Code(Code {
                language: c.language.as_deref().map(|l| capped(l, 32)),
                text: capped(&c.text, TEXT_CAP),
                at: place(c.at),
            }),
            Block::Figure(f) => Block::Figure(Figure {
                value: line(&f.value),
                change: line(&f.change),
                note: line(&f.note),
                ink: f.ink,
                trend: trend(f.trend),
                base: f.base.filter(|base| drawable(f64::from(*base)).is_some()),
                above: f.above,
                below: f.below,
                bars: trend(f.bars).into_iter().map(|bar| bar.max(0.0)).collect(),
                facts: self.facts(f.facts),
            }),
            Block::Plot(p) => Block::Plot(self.plot(p)?),
            Block::Profile(p) => {
                let total = p.steps.len();
                let steps: Vec<ProfileStep> = p
                    .steps
                    .into_iter()
                    .filter(|s| drawable(s.level).and(drawable(s.amount)).is_some())
                    .take(MAX_STEPS)
                    .map(|s| ProfileStep {
                        level: s.level,
                        amount: s.amount.max(0.0),
                    })
                    .collect();
                self.cut |= total > MAX_STEPS;
                Block::Profile(Profile {
                    steps,
                    now: drawable(p.now).unwrap_or(f64::NAN),
                    decimals: p.decimals.min(8),
                    facts: self.facts(p.facts),
                    ..p
                })
            }
            Block::Tiles(t) => {
                let groups: Vec<String> = t.groups.iter().map(|g| name(g)).collect();
                let groups: Vec<String> = groups.into_iter().take(MAX_TILE_GROUPS).collect();
                let last = groups.len().saturating_sub(1) as u32;
                let check = |t: Tile| Tile {
                    title: name(&t.title),
                    text: name(&t.text),
                    size: drawable(t.size).unwrap_or(0.0).max(0.0),
                    value: drawable(t.value).unwrap_or(f64::NAN),
                    group: t.group.min(last),
                    action: action(t.action),
                };
                let tiles = self.rows(t.tiles, MAX_TILES, check, |t| {
                    t.title.len() + t.text.len() + action_size(&t.action)
                });
                Block::Tiles(Tiles {
                    groups,
                    tiles,
                    full: drawable(t.full).unwrap_or(f64::NAN),
                    above: t.above,
                    below: t.below,
                    unit: name(&t.unit),
                    tall: t.tall.min(TALLEST),
                })
            }
            Block::Ranges(ranges) => {
                let check = |r: Range| Range {
                    title: line(&r.title),
                    value: line(&r.value),
                    low: line(&r.low),
                    high: line(&r.high),
                    at: part(r.at),
                    ink: r.ink,
                };
                Block::Ranges(self.rows(ranges, MAX_RANGES, check, |r| {
                    r.title.len() + r.value.len() + r.low.len() + r.high.len()
                }))
            }
            Block::Empty(e) => Block::Empty(Empty {
                title: line(&e.title),
                icon: icon(e.icon),
            }),
        };
        // A block of text spends the same room as rows do.
        let size = match &checked {
            Block::Heading(t) | Block::Text(t) => t.len(),
            Block::Notice(n) => n.text.len(),
            Block::Code(c) => c.text.len(),
            Block::Chart(c) => c.title.len() + c.total.len(),
            Block::Diagram(d) => {
                let heads = d.groups.iter().map(|g| g.title.len());
                let labels = d.lines.iter().map(|l| l.label.len());
                heads.chain(labels).sum()
            }
            Block::Figure(f) => f.value.len() + f.change.len() + f.note.len(),
            Block::Tiles(t) => t.groups.iter().map(String::len).sum(),
            Block::Empty(e) => e.title.len(),
            _ => 0,
        };
        self.text(size).then_some(checked)
    }

    fn table(&mut self, t: Table) -> Option<Table> {
        let columns: Vec<String> = t
            .columns
            .iter()
            .take(MAX_COLUMNS)
            .map(|c| line(c))
            .collect();
        // Its headings are text of the page too: 32 of a kilobyte each, in
        // each of 500 tables, were 16 MB the budget did not see.
        if !self.text(columns.iter().map(String::len).sum()) {
            return None;
        }
        let width = columns.len().max(1);
        let cell = |c: Cell| Cell {
            text: line(&c.text),
            icon: icon(c.icon),
            number: c.number.filter(|n| n.is_finite()),
            bar: c
                .bar
                .filter(|bar| bar.is_finite())
                .map(|bar| bar.clamp(-1.0, 1.0)),
            trend: trend(c.trend),
            ..c
        };
        let check = |r: Row| Row {
            cells: r.cells.into_iter().take(width).map(cell).collect(),
            at: place(r.at),
            action: action(r.action),
            link: link(r.link),
        };
        let rows = self.rows(t.rows, MAX_ROWS, check, |r| {
            let cells = r.cells.iter().map(|c| c.text.len()).sum::<usize>();
            cells + len(&r.link) + action_size(&r.action)
        });
        let sorted = t.sorted.filter(|at| (*at as usize) < columns.len());
        Some(Table {
            columns,
            rows,
            sorted,
        })
    }

    fn diagram(&mut self, d: Diagram) -> Diagram {
        let given = d.groups.len();
        let groups: Vec<DiagramGroup> = d
            .groups
            .into_iter()
            .take(MAX_GROUPS)
            .map(|g| DiagramGroup {
                title: line(&g.title),
                icon: icon(g.icon),
                column: g.column.min(MAX_GROUP_COLUMNS - 1),
            })
            .collect();
        self.cut |= d.cards.len() > MAX_CARDS || d.lines.len() > MAX_LINES;
        // A card of no group there is stands nowhere: kept out, and the
        // lines by their places among the rest. One whose group was past the
        // most there may be is left out as too much, which the page says.
        let mut places: Vec<Option<u32>> = Vec::new();
        let mut cards: Vec<DiagramCard> = Vec::new();
        for c in d.cards.into_iter().take(MAX_CARDS) {
            let card = DiagramCard {
                title: line(&c.title),
                at: place(c.at),
                tag: maybe(&c.tag),
                tag_icon: icon(c.tag_icon),
                action: action(c.action),
                ..c
            };
            let size = card.title.len() + len(&card.tag) + action_size(&card.action);
            let grouped = (card.group as usize) < groups.len();
            let stands = grouped && self.row(size);
            self.cut |= grouped && !stands;
            self.cut |= !grouped && (card.group as usize) < given;
            places.push(stands.then_some(cards.len() as u32));
            cards.extend(stands.then_some(card));
        }
        let mut seen = std::collections::BTreeSet::new();
        let lines: Vec<DiagramLine> = d
            .lines
            .into_iter()
            .take(MAX_LINES)
            .filter_map(|l| {
                let of = |at: u32| places.get(at as usize).copied().flatten();
                let (from, to) = (of(l.from)?, of(l.to)?);
                (from != to && seen.insert((from, to))).then(|| DiagramLine {
                    from,
                    to,
                    label: capped(&line(&l.label), LINE_LABEL_CAP),
                })
            })
            .collect();
        let about = d.about.and_then(|at| places.get(at as usize).copied()?);
        Diagram {
            groups,
            cards,
            lines,
            about,
        }
    }

    /// A plot, every series of it as long as its labels: the last
    /// [`MAX_POINTS`] of them, where there are more.
    fn plot(&mut self, p: Plot) -> Option<Plot> {
        let over = p.labels.len().saturating_sub(MAX_POINTS);
        self.cut |= over > 0 || p.panes.len() > MAX_PANES || p.marks.len() > MAX_MARKS;
        let labels: Vec<String> = p.labels[over..]
            .iter()
            .map(|l| capped(&line(l), BAR_LABEL_CAP))
            .collect();
        let points = labels.len();
        // Counted as they will be, before any is made.
        let lists = |s: &Series| match s.shape {
            Shape::Candles => 5,
            _ => 1,
        };
        let series = p.panes.iter().take(MAX_PANES);
        let series = series.flat_map(|pane| pane.series.iter().take(MAX_SERIES));
        let numbers = points * (1 + series.map(lists).sum::<usize>());
        if numbers > self.numbers {
            self.cut = true;
            return None;
        }
        self.numbers -= numbers;
        let values = |mut all: Vec<f64>| {
            all.drain(..over.min(all.len()));
            fitted(all, points)
        };
        let of_candles = |shape: Shape, all: Vec<f64>| match shape {
            Shape::Candles => values(all),
            _ => Vec::new(),
        };
        let series = |s: Series| Series {
            name: name(&s.name),
            shape: s.shape,
            ink: s.ink,
            values: values(s.values),
            joined: s.joined,
            falling: s.falling,
            inks: match s.inks.is_empty() {
                true => Vec::new(),
                false => {
                    let mut inks = s.inks;
                    inks.drain(..over.min(inks.len()));
                    inks.resize(points, s.ink);
                    inks
                }
            },
            opens: of_candles(s.shape, s.opens),
            highs: of_candles(s.shape, s.highs),
            lows: of_candles(s.shape, s.lows),
            bases: of_candles(s.shape, s.bases),
        };
        let panes: Vec<Pane> = p
            .panes
            .into_iter()
            .take(MAX_PANES)
            .map(|pane| Pane {
                share: pane.share.clamp(1, 100),
                series: pane
                    .series
                    .into_iter()
                    .take(MAX_SERIES)
                    .map(series)
                    .collect(),
                rules: pane
                    .rules
                    .into_iter()
                    .filter(|r| drawable(r.value).is_some())
                    .take(MAX_RULES)
                    .map(|r| Rule {
                        value: r.value,
                        title: name(&r.title),
                        ink: r.ink,
                    })
                    .collect(),
                decimals: pane.decimals.min(8),
                unit: name(&pane.unit),
            })
            .collect();
        let marks: Vec<PlotMark> = p
            .marks
            .into_iter()
            .filter_map(|m| {
                let at = (m.at as usize)
                    .checked_sub(over)
                    .filter(|at| *at < points)?;
                Some(PlotMark {
                    at: at as u32,
                    letter: m.letter.chars().take(2).collect(),
                    text: line(&m.text),
                    ink: m.ink,
                })
            })
            .take(MAX_MARKS)
            .collect();
        let spans: Vec<Span> = p
            .spans
            .into_iter()
            .take(MAX_SPANS)
            .map(|s| Span {
                title: name(&s.title),
                points: s.points,
            })
            .collect();
        let words = labels.iter().map(String::len).sum::<usize>()
            + marks.iter().map(|m| m.text.len()).sum::<usize>();
        self.text(words).then(|| Plot {
            span: p.span.min(spans.len().saturating_sub(1) as u32),
            labels,
            panes,
            marks,
            spans,
            tall: p.tall.min(TALLEST),
        })
    }

    /// `choices`, those that can be made. Each only shows something.
    fn choices(&mut self, choices: Vec<Choice>) -> Vec<Choice> {
        let choice = |c: Choice| {
            let action = action(Some(c.action))?;
            Some(Choice {
                title: name(&c.title),
                action: Action {
                    only_shows: true,
                    ..action
                },
                chosen: c.chosen,
            })
        };
        let choices = choices.into_iter().filter_map(choice);
        let choices: Vec<Choice> = choices.take(MAX_CHOICES).collect();
        let size = |c: &Choice| c.title.len() + size_of_action(&c.action);
        match self.text(choices.iter().map(size).sum()) {
            true => choices,
            false => Vec::new(),
        }
    }

    /// `tools`, those Clew has a drawing of and can run.
    fn tools(&mut self, tools: Vec<Tool>) -> Vec<Tool> {
        let tool = |t: Tool| {
            let action = action(Some(t.action))?;
            Some(Tool {
                title: name(&t.title),
                action,
                ..t
            })
        };
        let tools = tools.into_iter().filter(drawn).filter_map(tool);
        let tools: Vec<Tool> = tools.take(MAX_TOOLS).collect();
        let size = |t: &Tool| t.title.len() + size_of_action(&t.action);
        match self.text(tools.iter().map(size).sum()) {
            true => tools,
            false => Vec::new(),
        }
    }

    fn panel(&mut self, p: Panel) -> Panel {
        Panel {
            title: line(&p.title),
            note: line(&p.note),
            search: name(&p.search),
            choices: self.choices(p.choices),
            tools: self.tools(p.tools),
            blocks: self.blocks(p.blocks),
            share: p.share.min(100),
            action: action(p.action),
        }
    }

    fn board(&mut self, board: Board) -> Board {
        let choices = self.choices(board.choices);
        let tools = self.tools(board.tools);
        self.cut |= board.rows.len() > MAX_PANEL_ROWS;
        let mut rows = Vec::new();
        for row in board.rows.into_iter().take(MAX_PANEL_ROWS) {
            self.cut |= row.columns.len() > MAX_PANEL_COLUMNS;
            let mut columns = Vec::new();
            for column in row.columns.into_iter().take(MAX_PANEL_COLUMNS) {
                self.cut |= column.panels.len() > MAX_PANELS;
                let panels = column.panels.into_iter().take(MAX_PANELS);
                columns.push(PanelColumn {
                    share: column.share.clamp(1, 100),
                    least: column.least.min(TALLEST),
                    panels: panels.map(|panel| self.panel(panel)).collect(),
                });
            }
            rows.push(PanelRow {
                tall: row.tall.min(TALLEST),
                columns,
            });
        }
        Board {
            choices,
            tools,
            rows,
        }
    }
}

/// A graph, checked: [`MAX_NODES`] nodes and [`MAX_EDGES`] edges at most,
/// an edge only between nodes there are, places outside the project
/// dropped.
pub fn checked_graph(graph: Graph) -> Graph {
    let nodes: Vec<GraphNode> = graph
        .nodes
        .into_iter()
        .take(MAX_NODES)
        .map(|n| GraphNode {
            label: line(&n.label),
            kind: capped(&n.kind, 64),
            at: place(n.at),
            detail: capped(&n.detail, 4096),
        })
        .collect();
    let n = nodes.len() as u32;
    let edges = graph
        .edges
        .into_iter()
        .filter(|e| e.from < n && e.to < n)
        .take(MAX_EDGES)
        .map(|e| GraphEdge {
            from: e.from,
            to: e.to,
            label: line(&e.label),
        })
        .collect();
    Graph { nodes, edges }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page of `blocks`.
    fn page(blocks: Vec<Block>) -> View {
        View {
            title: "t".into(),
            blocks,
            ..View::default()
        }
    }

    fn cut(view: &View) -> bool {
        matches!(view.blocks.last(), Some(Block::Notice(n)) if n.text == CUT_NOTICE)
    }

    fn act(command: &str) -> Option<Action> {
        Some(Action {
            command: command.into(),
            ..Action::default()
        })
    }

    #[test]
    fn places_outside_the_project_are_dropped() {
        let at = |p: &str| {
            Some(Location {
                path: p.into(),
                line: 3,
            })
        };
        assert!(place(at("src/main.rs")).is_some());
        for bad in ["../secret", "/etc/passwd", "", "a/../../b"] {
            assert!(place(at(bad)).is_none(), "{bad}");
        }
        let open = checked_outcome(Outcome::Open(Location {
            path: "../x".into(),
            line: 1,
        }));
        // Refused by Clew, in Clew's words (translated where shown): not
        // the plugin's own answer.
        assert!(matches!(open, Err(Failure::Stopped(why)) if why == OUTSIDE_PLACE));
    }

    /// A chart is held to what a page has room for, and a bar to a height
    /// there is: one of no number, or of less than none, is nothing.
    #[test]
    fn a_chart_is_held_to_what_can_be_drawn() {
        let bar = |label: &str, value| Bar {
            label: label.into(),
            value,
        };
        let mut bars = vec![
            bar("a", f64::NAN),
            bar("b", f64::INFINITY),
            bar("c", -3.0),
            bar(&"d".repeat(BAR_LABEL_CAP + 1), 2.5),
        ];
        bars.resize(MAX_BARS + 5, bar("e", 1.0));
        let view = checked_view(page(vec![Block::Chart(Chart {
            title: "Requests\nby hour".into(),
            total: "12".into(),
            bars,
            level: None,
        })]));
        let Block::Chart(chart) = &view.blocks[0] else {
            panic!("{:?}", view.blocks)
        };
        assert_eq!(chart.title, "Requests by hour");
        assert_eq!(chart.bars.len(), MAX_BARS);
        let first: Vec<f64> = chart.bars[..4].iter().map(|b| b.value).collect();
        assert_eq!(first, [0.0, 0.0, 0.0, 2.5]);
        assert!(chart.bars[3].label.len() <= BAR_LABEL_CAP + '…'.len_utf8());
        assert!(
            matches!(view.blocks.last(), Some(Block::Notice(n)) if n.text == CUT_NOTICE),
            "said to be cut short"
        );
    }

    /// A diagram keeps the groups there is room for. A card of a group
    /// past them is left out with its lines, and the page says so; a card
    /// that names no group at all was never part of it, and groups past
    /// the most that hold no card are no loss.
    #[test]
    fn a_diagram_says_when_its_groups_were_too_many() {
        let group = |n: usize| DiagramGroup {
            title: format!("Group {n}"),
            icon: None,
            column: (n % 3) as u32,
        };
        let card = |group: usize| DiagramCard {
            title: format!("Card of {group}"),
            group: group as u32,
            at: None,
            tag: None,
            tag_icon: None,
            level: None,
            action: None,
        };
        let line = |from: usize, to: usize| DiagramLine {
            from: from as u32,
            to: to as u32,
            label: "uses".into(),
        };
        let checked = |groups: usize, cards: Vec<DiagramCard>, lines: Vec<DiagramLine>| {
            checked_view(page(vec![Block::Diagram(Diagram {
                groups: (0..groups).map(group).collect(),
                cards,
                lines,
                about: None,
            })]))
        };
        let said = |view: &View| matches!(view.blocks.last(), Some(Block::Notice(n)) if n.text == CUT_NOTICE);
        let drawn = |view: &View| match &view.blocks[0] {
            Block::Diagram(d) => (d.groups.len(), d.cards.len(), d.lines.len()),
            other => panic!("{other:?}"),
        };

        // Two groups too many, a card in each, each joined to the first.
        let all = MAX_GROUPS + 2;
        let view = checked(
            all,
            (0..all).map(card).collect(),
            (1..all).map(|n| line(n, 0)).collect(),
        );
        assert_eq!(drawn(&view), (MAX_GROUPS, MAX_GROUPS, MAX_GROUPS - 1));
        assert!(said(&view), "what was left out is said");

        // As many as there may be: all of it, and nothing to say.
        let view = checked(
            MAX_GROUPS,
            (0..MAX_GROUPS).map(card).collect(),
            (1..MAX_GROUPS).map(|n| line(n, 0)).collect(),
        );
        assert_eq!(drawn(&view), (MAX_GROUPS, MAX_GROUPS, MAX_GROUPS - 1));
        assert!(!said(&view));

        // Groups past the most with no card in them: nothing is missing.
        let view = checked(all, (0..3).map(card).collect(), vec![line(1, 0)]);
        assert_eq!(drawn(&view), (MAX_GROUPS, 3, 1));
        assert!(!said(&view));

        // A card of a group that was never given is not of the diagram.
        let view = checked(
            2,
            vec![card(0), card(1), card(7)],
            vec![line(1, 0), line(2, 0)],
        );
        assert_eq!(drawn(&view), (2, 2, 1));
        assert!(!said(&view));
    }

    /// A row's action is kept when Clew can run it, and left out — the
    /// row with it — when it names no command or gives more than a command
    /// may be given; what it gives is counted in the page's text.
    #[test]
    fn a_rows_action_is_a_command_and_what_it_is_given() {
        let act = |command: &str, input: Option<String>| {
            Some(Action {
                command: command.into(),
                input,
                ..Action::default()
            })
        };
        assert!(action(act("open-table", None)).is_some());
        assert!(action(act("open-table", Some("users".into()))).is_some());
        assert!(action(act("t", Some("x".repeat(ACTION_INPUT_CAP)))).is_some());
        for bad in ["", "Open", "open table", "-x", "9lives", &"a".repeat(41)] {
            assert!(action(act(bad, None)).is_none(), "{bad:?}");
        }
        assert!(action(act("t", Some("x".repeat(ACTION_INPUT_CAP + 1)))).is_none());
        assert!(action(None).is_none());

        let row = |action| Row {
            cells: vec!["users".into()],
            action,
            ..Row::default()
        };
        let view = checked_view(page(vec![Block::Table(Table {
            columns: vec!["Table".into()],
            rows: vec![
                row(act("open-table", Some("users".into()))),
                row(act("Not An Id", None)),
            ],
            ..Table::default()
        })]));
        let Block::Table(table) = &view.blocks[0] else {
            panic!()
        };
        assert_eq!(
            table.rows[0].action,
            act("open-table", Some("users".into()))
        );
        assert_eq!(table.rows[1].action, None, "the row stays, without it");

        // What actions give their commands is text of the page: rows of a
        // few bytes each carrying kilobytes are cut by the same budget.
        let heavy = (0..MAX_ROWS)
            .map(|_| row(act("t", Some("x".repeat(ACTION_INPUT_CAP)))))
            .collect();
        let view = checked_view(page(vec![Block::Table(Table {
            columns: vec!["c".into()],
            rows: heavy,
            ..Table::default()
        })]));
        let Block::Table(table) = &view.blocks[0] else {
            panic!()
        };
        assert!(table.rows.len() <= MAX_VIEW_TEXT / ACTION_INPUT_CAP);
        assert!(matches!(view.blocks.last(), Some(Block::Notice(_))));
    }

    #[test]
    fn a_view_is_capped() {
        let items = (0..MAX_ROWS + 50)
            .map(|i| Item {
                title: format!("row {i}\nsecond line"),
                at: Some(Location {
                    path: "../out".into(),
                    line: 1,
                }),
                ..Item::default()
            })
            .collect();
        let more = vec![Item {
            title: "never shown".into(),
            ..Item::default()
        }];
        let view = checked_view(View {
            title: "t".repeat(5000),
            ..page(vec![Block::Items(items), Block::Items(more)])
        });
        assert!(view.title.len() <= LINE_CAP);
        let Block::Items(first) = &view.blocks[0] else {
            panic!()
        };
        assert_eq!(first.len(), MAX_ROWS);
        assert_eq!(first[0].title, "row 0 second line");
        assert!(first[0].at.is_none());
        let Block::Items(second) = &view.blocks[1] else {
            panic!()
        };
        assert!(second.is_empty());
        // Cut short, the page says so.
        assert!(matches!(
            view.blocks.last(),
            Some(Block::Notice(n)) if n.text.contains("the rest is left out")
        ));

        // Fewer rows, but long ones: the page's text runs out first.
        let wide = (0..2000)
            .map(|_| Row {
                cells: vec!["x".repeat(LINE_CAP).as_str().into(); MAX_COLUMNS],
                ..Row::default()
            })
            .collect();
        let view = checked_view(page(vec![
            Block::Table(Table {
                columns: vec!["c".into(); MAX_COLUMNS],
                rows: wide,
                ..Table::default()
            }),
            Block::Text("after".into()),
        ]));
        let Block::Table(table) = &view.blocks[0] else {
            panic!()
        };
        // Its headings, a byte each, are counted before its rows.
        assert_eq!(
            table.rows.len(),
            (MAX_VIEW_TEXT - MAX_COLUMNS) / (LINE_CAP * MAX_COLUMNS)
        );
        let text: usize = table
            .rows
            .iter()
            .flat_map(|r| &r.cells)
            .map(|c| c.text.len())
            .sum();
        assert!(text <= MAX_VIEW_TEXT);
        assert!(matches!(view.blocks.last(), Some(Block::Notice(_))));

        // Tables of headings alone: the headings are counted too.
        let headings = (0..MAX_BLOCKS)
            .map(|_| {
                Block::Table(Table {
                    columns: vec!["h".repeat(LINE_CAP); MAX_COLUMNS],
                    ..Table::default()
                })
            })
            .collect();
        let view = checked_view(page(headings));
        let text: usize = view
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::Table(t) => Some(t.columns.iter().map(String::len).sum::<usize>()),
                _ => None,
            })
            .sum();
        assert!(text <= MAX_VIEW_TEXT, "{text}");
        assert_eq!(
            view.blocks.len(),
            MAX_VIEW_TEXT / (LINE_CAP * MAX_COLUMNS) + 1
        );
        assert!(matches!(view.blocks.last(), Some(Block::Notice(_))));

        // A page within its limits is not marked.
        let small = checked_view(page(vec![Block::Text("hello".into())]));
        assert_eq!(small.blocks.len(), 1);
    }

    #[test]
    fn a_graph_keeps_only_edges_between_its_nodes() {
        let node = |l: &str| GraphNode {
            label: l.into(),
            kind: "k".into(),
            at: None,
            detail: String::new(),
        };
        let graph = checked_graph(Graph {
            nodes: vec![node("a"), node("b")],
            edges: vec![
                GraphEdge {
                    from: 0,
                    to: 1,
                    label: "ok".into(),
                },
                GraphEdge {
                    from: 1,
                    to: 2,
                    label: "dangling".into(),
                },
                GraphEdge {
                    from: 7,
                    to: 0,
                    label: "dangling".into(),
                },
            ],
        });
        assert_eq!(graph.edges.len(), 1);
        assert_eq!(graph.edges[0].label, "ok");
    }

    /// Each number of a plot stands under its label: what a series is short
    /// of is none, what it has too many of is left out, and of more points
    /// than are drawn the last are kept, the marks on their own.
    #[test]
    fn a_plots_numbers_are_one_for_each_label() {
        let series = |values: Vec<f64>| Series {
            values,
            ..Series::default()
        };
        let mark = |at: u32| PlotMark {
            at,
            letter: "Div".into(),
            text: "Dividend".into(),
            ink: Ink::Amber,
        };
        let all = MAX_POINTS + 10;
        let plot = Plot {
            labels: (0..all).map(|n| n.to_string()).collect(),
            panes: vec![Pane {
                share: 0,
                series: vec![
                    series((0..all).map(|n| n as f64).collect()),
                    series(vec![1.0, f64::INFINITY]),
                    Series {
                        inks: vec![Ink::Red; all - 3],
                        opens: vec![1.0; 3],
                        ..series(vec![2.0; all + 50])
                    },
                    Series {
                        shape: Shape::Candles,
                        opens: vec![1.0; 12],
                        bases: vec![f64::INFINITY; all],
                        ..series(vec![2.0; all])
                    },
                ],
                rules: vec![Rule {
                    value: f64::NAN,
                    title: "nowhere".into(),
                    ink: Ink::Red,
                }],
                decimals: 40,
                unit: "%".into(),
            }],
            marks: vec![mark(3), mark(10), mark(all as u32)],
            spans: vec![Span {
                title: "1Y".into(),
                points: 250,
            }],
            span: 9,
            tall: 100_000,
        };
        let view = checked_view(page(vec![Block::Plot(plot)]));
        assert!(cut(&view), "ten days were left out");
        let Block::Plot(plot) = &view.blocks[0] else {
            panic!("{:?}", view.blocks)
        };
        assert_eq!(plot.labels.len(), MAX_POINTS);
        assert_eq!(plot.labels[0], "10");
        let pane = &plot.panes[0];
        assert!(pane.series.iter().all(|s| s.values.len() == MAX_POINTS));
        assert_eq!(pane.series[0].values[0], 10.0);
        assert!(pane.series[1].values.iter().all(|v| v.is_nan()));
        assert_eq!(pane.series[2].inks.len(), MAX_POINTS);
        let inks = &pane.series[2].inks;
        assert_eq!(inks[0], Ink::Red);
        assert_eq!(inks[MAX_POINTS - 1], Ink::Accent, "as the rest of it");
        // Only a candle opens.
        assert!(pane.series[2].opens.is_empty());
        let opens = &pane.series[3].opens;
        assert_eq!((opens.len(), opens[1]), (MAX_POINTS, 1.0));
        assert!(opens[2].is_nan());
        let bases = &pane.series[3].bases;
        assert!(bases.len() == MAX_POINTS && bases[0].is_nan());
        assert!(pane.rules.is_empty());
        assert_eq!((pane.share, pane.decimals), (1, 8));
        let marks: Vec<(u32, &str)> = plot
            .marks
            .iter()
            .map(|m| (m.at, m.letter.as_str()))
            .collect();
        assert_eq!(marks, [(0, "Di")], "the one on a day that is kept");
        assert_eq!((plot.span, plot.tall), (0, TALLEST));
    }

    /// What has no number is none, and a part of a whole is one.
    #[test]
    fn numbers_that_are_none_are_left_out() {
        let cell = |bar: f32, number: f64| Cell {
            bar: Some(bar),
            number: Some(number),
            trend: vec![1.0, f32::NAN, 2.0],
            ..Cell::from("1")
        };
        let view = checked_view(page(vec![
            Block::Table(Table {
                columns: vec!["a".into(), "b".into(), "c".into()],
                rows: vec![Row {
                    cells: vec![
                        cell(f32::NAN, f64::NAN),
                        cell(-7.0, -2.0),
                        cell(0.5, f64::INFINITY),
                    ],
                    ..Row::default()
                }],
                sorted: Some(3),
            }),
            Block::Figure(Figure {
                trend: (0..MAX_TREND + 5).map(|n| n as f32).collect(),
                base: Some(f32::NAN),
                bars: vec![-1.0, 3.0],
                ..Figure::default()
            }),
            Block::Profile(Profile {
                steps: [
                    (1.0, 2.0),
                    (f64::NAN, 1.0),
                    (2.0, f64::INFINITY),
                    (3.0, -4.0),
                ]
                .map(|(level, amount)| ProfileStep { level, amount })
                .to_vec(),
                ..Profile::default()
            }),
            Block::Ranges(vec![Range {
                title: "P/E".into(),
                value: "20".into(),
                low: "10".into(),
                high: "40".into(),
                at: f32::NAN,
                ink: Ink::Accent,
            }]),
        ]));
        let Block::Table(table) = &view.blocks[0] else {
            panic!()
        };
        let cells = &table.rows[0].cells;
        let said: Vec<(Option<f32>, Option<f64>)> =
            cells.iter().map(|c| (c.bar, c.number)).collect();
        assert_eq!(
            said,
            [(None, None), (Some(-1.0), Some(-2.0)), (Some(0.5), None)]
        );
        assert_eq!(cells[0].trend, [1.0, 2.0]);
        assert_eq!(table.sorted, None, "there is no such column");
        let Block::Figure(figure) = &view.blocks[1] else {
            panic!()
        };
        assert_eq!(figure.trend.len(), MAX_TREND);
        assert_eq!(figure.trend[0], 5.0, "the last of them");
        assert_eq!((figure.base, &figure.bars[..]), (None, &[0.0, 3.0][..]));
        let Block::Profile(profile) = &view.blocks[2] else {
            panic!()
        };
        let steps: Vec<(f64, f64)> = profile.steps.iter().map(|s| (s.level, s.amount)).collect();
        assert_eq!(steps, [(1.0, 2.0), (3.0, 0.0)]);
        let Block::Ranges(ranges) = &view.blocks[3] else {
            panic!()
        };
        assert_eq!(ranges[0].at, 0.0);
        assert!(!cut(&view));
    }

    /// Tiles are of a group there is, and of a size; more than are drawn
    /// are left out, which the page says.
    #[test]
    fn tiles_are_held_to_what_can_be_drawn() {
        let tile = |size: f64, group: u32| Tile {
            title: "Banks".into(),
            text: "+1.2%".into(),
            size,
            value: 1.2,
            group,
            action: act("Not An Id"),
        };
        let mut all = vec![tile(f64::NAN, 0), tile(-1.0, 1), tile(3.0, 9)];
        all.resize(MAX_TILES + 1, tile(1.0, 0));
        let view = checked_view(page(vec![Block::Tiles(Tiles {
            groups: vec!["Finance".into(), "Metals".into()],
            tiles: all,
            ..Tiles::default()
        })]));
        let Block::Tiles(tiles) = &view.blocks[0] else {
            panic!()
        };
        assert_eq!(tiles.tiles.len(), MAX_TILES);
        let first: Vec<(f64, u32)> = tiles.tiles[..3].iter().map(|t| (t.size, t.group)).collect();
        assert_eq!(first, [(0.0, 0), (0.0, 1), (3.0, 1)]);
        assert!(tiles.tiles[0].action.is_none());
        assert!(cut(&view));
    }

    /// A row opens a page of the web by its whole address, and nothing else
    /// by the name of one.
    #[test]
    fn a_rows_link_is_an_address_of_the_web() {
        let ok = |url: &str| link(Some(url.into())).is_some();
        assert!(ok("https://example.com/a?b=c"));
        assert!(ok("http://example.com"));
        for bad in [
            "",
            "example.com",
            "https://",
            "https:///etc/passwd",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://example.com/a b",
            "https://example.com/\nX-Header: 1",
        ] {
            assert!(!ok(bad), "{bad:?}");
        }
        assert!(!ok(&format!(
            "https://example.com/{}",
            "a".repeat(LINK_CAP)
        )));
    }

    /// A question is asked on one line, and no longer than fits it.
    #[test]
    fn what_an_action_asks_is_one_line() {
        let asked = action(Some(Action {
            ask: Some(format!("Which\nstock{}", "?".repeat(500))),
            ..act("open").expect("is one")
        }));
        let ask = asked.and_then(|a| a.ask).expect("asks");
        assert!(ask.starts_with("Which stock?"));
        assert!(ask.len() <= ASK_CAP);
    }

    /// So is what a choice or a button asks, which is no row's: a question
    /// as long as a page was one text to lay out. And a choice only shows
    /// something, whatever its action says.
    #[test]
    fn choices_and_buttons_are_held_to_what_a_row_is() {
        let long = Action {
            ask: Some("Which\nstock? ".repeat(9000)),
            ..act("open").expect("is one")
        };
        let choice = Choice {
            title: "Day".into(),
            action: long.clone(),
            chosen: false,
        };
        let tool = Tool {
            title: "Watch".into(),
            icon: "star".into(),
            action: long,
            on: false,
            ready: true,
        };
        let panel = Panel {
            choices: vec![choice.clone()],
            tools: vec![tool.clone()],
            ..Panel::default()
        };
        let column = PanelColumn {
            panels: vec![panel],
            ..PanelColumn::default()
        };
        let view = checked_view(View {
            board: Some(Board {
                choices: vec![choice],
                tools: vec![tool],
                rows: vec![PanelRow {
                    tall: 0,
                    columns: vec![column],
                }],
            }),
            ..page(Vec::new())
        });
        let (choices, tools, _) = heads(&view);
        assert_eq!((choices.len(), tools.len()), (2, 2));
        assert!(choices.iter().all(|c| c.action.only_shows));
        assert!(!tools.iter().any(|t| t.action.only_shows));
        let actions = choices.iter().map(|c| &c.action);
        for action in actions.chain(tools.iter().map(|t| &t.action)) {
            let ask = action.ask.as_ref().expect("asks");
            assert!(ask.len() <= ASK_CAP && !ask.contains('\n'));
        }
    }

    /// A number as large as there are is none, as one without end is: the
    /// room between two of them is no number to draw by.
    #[test]
    fn numbers_past_any_drawing_are_none() {
        let far = f64::MIN;
        let view = checked_view(page(vec![
            Block::Plot(Plot {
                labels: vec!["a".into(), "b".into()],
                panes: vec![Pane {
                    share: 1,
                    series: vec![Series {
                        values: vec![far, 2.0],
                        ..Series::default()
                    }],
                    rules: vec![Rule {
                        value: f64::MAX,
                        title: "nowhere".into(),
                        ink: Ink::Red,
                    }],
                    decimals: 0,
                    unit: String::new(),
                }],
                ..Plot::default()
            }),
            Block::Profile(Profile {
                steps: [(far, 1.0), (1.0, f64::MAX), (2.0, 3.0)]
                    .map(|(level, amount)| ProfileStep { level, amount })
                    .to_vec(),
                now: f64::INFINITY,
                ..Profile::default()
            }),
            Block::Figure(Figure {
                trend: vec![f32::MIN, 1.0, f32::MAX],
                base: Some(f32::MAX),
                ..Figure::default()
            }),
        ]));
        let Block::Plot(plot) = &view.blocks[0] else {
            panic!()
        };
        let values = &plot.panes[0].series[0].values;
        assert!(values[0].is_nan() && values[1] == 2.0);
        assert!(plot.panes[0].rules.is_empty());
        let Block::Profile(profile) = &view.blocks[1] else {
            panic!()
        };
        assert!(profile.now.is_nan());
        assert_eq!(profile.steps.len(), 1);
        let Block::Figure(figure) = &view.blocks[2] else {
            panic!()
        };
        assert_eq!((&figure.trend[..], figure.base), (&[1.0][..], None));
    }

    /// A page's plots share the room for numbers: labels with nothing under
    /// them cost the plugin nothing, and each is as many numbers here as its
    /// plot has lines.
    #[test]
    fn a_pages_plots_share_the_room_for_numbers() {
        let empty = Plot {
            labels: vec![String::new(); MAX_POINTS],
            panes: vec![
                Pane {
                    share: 1,
                    series: vec![
                        Series {
                            shape: Shape::Candles,
                            ..Series::default()
                        };
                        MAX_SERIES
                    ],
                    rules: Vec::new(),
                    decimals: 0,
                    unit: String::new(),
                };
                MAX_PANES
            ],
            ..Plot::default()
        };
        let view = checked_view(page(vec![Block::Plot(empty)]));
        assert!(cut(&view) && view.blocks.len() == 1, "more than a page's");

        let line = Plot {
            labels: vec![String::new(); MAX_POINTS],
            panes: vec![Pane {
                share: 1,
                series: vec![Series::default()],
                rules: Vec::new(),
                decimals: 0,
                unit: String::new(),
            }],
            ..Plot::default()
        };
        let view = checked_view(page(vec![Block::Plot(line); 60]));
        let plots = view.blocks.iter().filter(|b| matches!(b, Block::Plot(_)));
        assert_eq!(plots.count(), MAX_NUMBERS / (2 * MAX_POINTS));
        assert!(cut(&view));
    }

    /// A board keeps the choices and buttons Clew can run and draw, and is
    /// held to what a page has room for; its panels' blocks are the page's,
    /// after its own.
    #[test]
    fn a_board_is_held_to_what_can_be_drawn() {
        let choice = |command: &str| Choice {
            title: "Day".into(),
            action: act(command).expect("is one"),
            chosen: true,
        };
        let tool = |icon: &str, command: &str| Tool {
            title: "Watch".into(),
            icon: icon.into(),
            action: act(command).expect("is one"),
            on: false,
            ready: true,
        };
        let panel = |words: &str| Panel {
            title: words.into(),
            blocks: vec![Block::Text(words.into())],
            choices: vec![choice("day"), choice("Not An Id")],
            tools: vec![
                tool("star", "watch"),
                tool("no-such", "watch"),
                tool("star", "-"),
            ],
            action: act("Not An Id"),
            share: 900,
            ..Panel::default()
        };
        let column = |panels: Vec<Panel>| PanelColumn {
            share: 0,
            least: 90_000,
            panels,
        };
        let view = checked_view(View {
            board: Some(Board {
                choices: vec![choice("day"); MAX_CHOICES + 3],
                tools: vec![tool("star", "watch"); MAX_TOOLS + 3],
                rows: vec![
                    PanelRow {
                        tall: 90_000,
                        columns: vec![column(vec![panel("one"), panel("two")]), column(vec![])],
                    },
                    PanelRow {
                        tall: 0,
                        columns: vec![column(vec![panel("three")])],
                    },
                ],
            }),
            ..page(vec![Block::Text("zero".into())])
        });
        let board = view.board.as_ref().expect("has one");
        assert_eq!(
            (board.choices.len(), board.tools.len()),
            (MAX_CHOICES, MAX_TOOLS)
        );
        assert_eq!(board.rows[0].tall, TALLEST);
        let first = &board.rows[0].columns[0];
        assert_eq!((first.share, first.least), (1, TALLEST));
        let panel = &first.panels[0];
        assert_eq!((panel.choices.len(), panel.tools.len()), (1, 1));
        assert_eq!((panel.share, &panel.action), (100, &None));
        let words: Vec<&str> = all_blocks(&view)
            .map(|block| match block {
                Block::Text(words) => words.as_str(),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(words, ["zero", "one", "two", "three"]);
        assert!(!cut(&view));
    }

    /// The panels of a board share the room of one page with the blocks
    /// outside it, and one too full says so at the page's end.
    #[test]
    fn a_boards_panels_share_the_room_of_one_page() {
        let full = Panel {
            blocks: vec![Block::Text("x".into()); MAX_BLOCKS],
            ..Panel::default()
        };
        let column = PanelColumn {
            panels: vec![full.clone(), full],
            ..PanelColumn::default()
        };
        let view = checked_view(View {
            board: Some(Board {
                rows: vec![PanelRow {
                    tall: 0,
                    columns: vec![column],
                }],
                ..Board::default()
            }),
            ..page(vec![Block::Text("x".into())])
        });
        assert_eq!(all_blocks(&view).count(), MAX_BLOCKS + 1, "and the notice");
        assert!(cut(&view));
    }
}
