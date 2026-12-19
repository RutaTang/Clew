//! The roadmap's levels: the project as stops to read and the roads
//! between them — from what uses to what it uses, what runs first on top —
//! and how far the reader is along them: what is read, what is open to
//! read now, what is further on, and which stop comes next.
//!
//! A level is one of the architecture's ([`crate::archlevel`]) — the
//! project's parts, a part's own, down to its files — and, a step further
//! than the architecture goes, a file's own: what is read through in it,
//! joined by what calls what. What is read is what the reader ticked as
//! understood, as the Progress view counts it.
//!
//! A level is read as its roads lead until a route is planned for it
//! ([`Map::planned`], from `crate::roadplan`): then in the route's stages,
//! and drawn along them — each road from what is read first to what is
//! read after, each stop with how much it matters and why.
//!
//! A text's level is read as its author wrote it ([`as_written`]) until
//! then, and runs as a text does whatever the route ([`Map::by_order`],
//! [`Map::by_sections`]): a road from each stop to the one after it.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::architecture::{self, Role};
use crate::archlevel::{self, Band, Edge, Facts, Frame, Level, Subject, What};

/// One step into the roadmap, from the level before.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Step {
    /// A step of the architecture's: into a group, into a part.
    Arch(archlevel::Step),
    /// Into the files of a stop the architecture draws no further.
    Files { name: String, files: Vec<String> },
    /// Into a file: what is read through in it.
    File(String),
}

/// What a stop is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Part,
    File,
    Symbol,
}

/// The symbol a stop is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    /// Its kind, as an outline says it.
    pub kind: String,
    /// The line it starts on, 1-based.
    pub line: usize,
    /// What its tick is kept under (`notes::note_keys`).
    pub key: String,
}

/// How much a stop matters to understanding its level, as the route
/// planned for it says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Weight {
    /// What the level turns on: read closely.
    Key,
    #[default]
    Normal,
    /// Glue, a trivial helper, a test: a glance is enough.
    Skim,
}

/// One stop of a level.
#[derive(Debug, Clone, PartialEq)]
pub struct Stop {
    pub name: String,
    pub kind: Kind,
    /// What it is for, where something says.
    pub about: Option<String>,
    /// What to look for in it and why it matters where it stands on the
    /// route planned, and how much it matters there: the plan's.
    pub why: Option<String>,
    pub weight: Weight,
    /// Its folder, or its file (`""`: none, or the root).
    pub rel: String,
    /// The files with something to read through that it holds, the one
    /// its code opens at first; a symbol's: its file.
    pub files: Vec<String>,
    /// How many source files it holds.
    pub sources: usize,
    /// The source files it holds; a symbol's: none.
    pub held: Vec<String>,
    /// The names of what is read through in it, a file's, its outermost
    /// first: what its card says it holds where nothing says what it is
    /// for.
    pub holds: Vec<String>,
    /// Around the code rather than of it — a test, an example: read after
    /// what it is about, and drawn under it.
    pub after: bool,
    pub symbol: Option<Symbol>,
    /// How many ticks have it read: what is read through in it.
    pub total: usize,
    /// Reading starts here: a program's entry, what the outside comes in
    /// by.
    pub entry: bool,
    /// The way to its own level.
    pub enter: Option<Vec<Step>>,
    /// The file its code opens at.
    pub open: Option<String>,
}

impl Stop {
    /// What the stop is known by from one reading of its level to the
    /// next, whatever its place among the others: a symbol's tick key, a
    /// file's path, a part's folder and name. No two stops of a level
    /// share one — two files of a level can share a name.
    pub fn ident(&self) -> String {
        match (&self.symbol, self.kind) {
            (Some(symbol), _) => symbol.key.clone(),
            (None, Kind::File) => self.rel.clone(),
            (None, _) => format!("{}#{}", self.rel, self.name),
        }
    }
}

/// A stage of the route planned over a level: what the reader learns in
/// it, and its stops in the order they are read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Stage {
    /// Its name; none: what the plan left out, read last, and a text's
    /// with no part of the book over it.
    pub name: String,
    pub stops: Vec<usize>,
}

/// One stop of a route as planned: the stop, by its [`Stop::ident`], how
/// much it matters and why.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Planned {
    pub stop: String,
    #[serde(default)]
    pub weight: Weight,
    #[serde(default)]
    pub why: String,
}

/// One file's symbol, as a file's level is read from: a row of its
/// outline.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Listed {
    pub name: String,
    /// Its name with what owns it, as Go to Symbol lists it
    /// (`Regex::new`), where the index says what does.
    pub full: Option<String>,
    pub kind: String,
    pub key: String,
    pub line: usize,
    /// How deep it sits under the symbols that hold it.
    pub depth: usize,
    /// Whether it is read through and ticked off.
    pub read_through: bool,
    pub about: Option<String>,
    pub entry: bool,
}

/// A level of the roadmap: its stops, the roads between them, the rows
/// they are drawn in and the order they are read in.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Map {
    pub title: String,
    pub stops: Vec<Stop>,
    /// The roads, each from what uses to what it uses: none leads back,
    /// and none says what two others say already (a → c where a → b → c).
    /// On a route planned, each joins two stops one of which uses the
    /// other, from the one read first to the one read after it. A text's
    /// lead from each stop to the next; what it uses besides stands aside.
    pub roads: Vec<Edge>,
    /// What each stop uses, as the code says it: what the roads are drawn
    /// from, again where a route is planned.
    uses: Vec<Edge>,
    /// The roads as the code leads, whatever the route
    /// ([`Map::as_the_code_leads`]).
    led: Vec<Edge>,
    /// The stops in rows, top to bottom: each a row under the lowest of
    /// what leads to it. On a route planned, a row for each stage of it; a
    /// text's, the lines it runs in.
    pub rows: Vec<Vec<usize>>,
    /// Which part of the level each stop is of ([`Zone`]): a line of the
    /// map holds stops of one part.
    pub zone: Vec<Zone>,
    /// The order to read them in: the route planned for it, where one
    /// was; else down each road from where reading starts, the most used
    /// way first.
    pub order: Vec<usize>,
    /// The route planned over it, in stages; none: read as the roads
    /// lead.
    pub stages: Vec<Stage>,
    /// What its lines follow: the roads, or the way a text runs.
    pub drawn: Drawn,
    /// The order the author of a text wrote its stops in, whatever the
    /// route; none of code.
    pub written: Vec<usize>,
}

/// What the lines of a map follow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Drawn {
    /// Its roads: a stop stands under what leads to it.
    #[default]
    ByRoads,
    /// The order it is read in, line after line as a text runs
    /// ([`Map::by_order`]).
    InOrder,
    /// So too, each section's own card before what the section holds
    /// ([`Map::by_sections`]).
    BySections,
}

/// The parts of a level, in the order they are read and drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Zone {
    /// What the code is made of that no road joins: a type, a constant.
    MadeOf,
    /// The code the roads join.
    #[default]
    Joined,
    /// The code no road joins.
    Loose,
    /// What is around the code: its tests, an example.
    Around,
}

/// How far the reader is with a stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// All of it ticked (or nothing in it to tick).
    Read,
    /// Some of it ticked.
    Started,
    /// Nothing ticked, and a way to it is open: reading starts here, or
    /// something that leads to it is begun.
    Open,
    /// Nothing ticked, and nothing that leads to it begun.
    Ahead,
}

/// How far the reader is along a level.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Reading {
    /// How much of each stop is ticked.
    pub done: Vec<usize>,
    pub state: Vec<State>,
    /// The stop holding the code on screen.
    pub here: Option<usize>,
    /// The stop to read next.
    pub next: Option<usize>,
}

impl Reading {
    /// Whether the reader has begun stop `n`: something of it ticked, or
    /// nothing in it to tick.
    pub fn begun(&self, n: usize) -> bool {
        matches!(self.state.get(n), Some(State::Read | State::Started))
    }

    /// How much of the level is ticked, of how much.
    pub fn ticked(&self, map: &Map) -> (usize, usize) {
        (
            self.done.iter().sum(),
            map.stops.iter().map(|s| s.total).sum(),
        )
    }
}

/// How strongly an edge uses what it points at.
fn weight(e: &Edge) -> usize {
    (e.imports + e.called.max(e.calls.len())).max(1)
}

impl Map {
    /// The map of `stops` and what each `uses`; `first` names the stops in
    /// the order a main path was written in, where one was: what reading
    /// follows where the code leaves the order open.
    pub fn new(title: String, stops: Vec<Stop>, uses: Vec<Edge>, first: &[String]) -> Map {
        let n = stops.len();
        let hint: Vec<usize> = stops
            .iter()
            .map(|s| {
                first
                    .iter()
                    .position(|f| *f == s.name)
                    .unwrap_or(usize::MAX)
            })
            .collect();
        let roads = reduced(forward(n, &uses, &stops));
        let (rows, zone) = layers(&stops, &roads, &hint);
        // Read as drawn: a row at a time from the top, so what leads to
        // a stop is read before it, and what no road joins last.
        let order: Vec<usize> = rows.iter().flatten().copied().collect();
        Map {
            title,
            stops,
            led: roads.clone(),
            roads,
            uses,
            rows,
            zone,
            order,
            stages: Vec::new(),
            drawn: Drawn::ByRoads,
            written: Vec::new(),
        }
    }

    /// The map read by the route planned for it: `route`'s stages in
    /// order, each stop by its [`Stop::ident`] with how much it matters
    /// and why. And drawn along it: a row for each stage, its stops in
    /// the order they are read, and each road — still between two stops
    /// one of which uses the other — from the one read first to the one
    /// read after. Drawn as the code leads, a route that starts at what
    /// everything else uses began at the map's foot and went up and down
    /// it against its roads.
    ///
    /// A stop the route does not know — written since it was planned —
    /// is read after it, in a last stage with no name; one the level no
    /// longer has is passed over. A route none of whose stops is left
    /// plans nothing.
    pub fn planned(mut self, route: &[(String, Vec<Planned>)]) -> Map {
        let at: HashMap<String, usize> = self
            .stops
            .iter()
            .enumerate()
            .map(|(i, s)| (s.ident(), i))
            .collect();
        let mut placed: Vec<bool> = vec![false; self.stops.len()];
        let mut stages: Vec<Stage> = Vec::new();
        for (name, stops) in route {
            let mut held = Vec::new();
            for p in stops {
                let Some(&i) = at.get(&p.stop) else { continue };
                if std::mem::replace(&mut placed[i], true) {
                    continue;
                }
                self.stops[i].weight = p.weight;
                self.stops[i].why = Some(p.why.trim().to_string()).filter(|w| !w.is_empty());
                held.push(i);
            }
            if !held.is_empty() {
                stages.push(Stage {
                    name: name.trim().to_string(),
                    stops: held,
                });
            }
        }
        if stages.is_empty() {
            return self;
        }
        let rest: Vec<usize> = self.order.iter().copied().filter(|&i| !placed[i]).collect();
        if !rest.is_empty() {
            stages.push(Stage {
                name: String::new(),
                stops: rest,
            });
        }
        self.order = stages
            .iter()
            .flat_map(|s| s.stops.iter().copied())
            .collect();
        let mut at: Vec<usize> = vec![usize::MAX; self.stops.len()];
        for (k, &i) in self.order.iter().enumerate() {
            at[i] = k;
        }
        self.roads = reduced(along(&self.uses, &at));
        self.rows = stages.iter().map(|s| s.stops.clone()).collect();
        self.zone = vec![Zone::Joined; self.stops.len()];
        self.stages = stages;
        self
    }

    /// The map of what one file of a text holds, read by `route`, a stage
    /// for each of its sections: a road from one section to the next, and
    /// from each stop to the next in its section. What refers to what is a
    /// road besides ([`Edge::aside`]), drawn where one of the two is asked
    /// of: every theorem of a chapter led to the next, and the chapter was
    /// one long row of them down the page.
    pub fn by_sections(self, route: &[(String, Vec<Planned>)]) -> Map {
        let mut map = self.planned(route);
        let heads: Vec<usize> = map
            .stages
            .iter()
            .filter_map(|s| s.stops.first().copied())
            .collect();
        let within = map.stages.iter().flat_map(|stage| stage.stops.windows(2));
        let mut roads: Vec<Edge> = heads
            .windows(2)
            .chain(within)
            .map(|pair| Edge {
                from: pair[0],
                to: pair[1],
                ..Edge::default()
            })
            .collect();
        let mut at = vec![usize::MAX; map.stops.len()];
        for (k, &i) in map.order.iter().enumerate() {
            at[i] = k;
        }
        for mut e in along(&map.uses, &at) {
            if e.calls.is_empty() {
                continue;
            }
            match roads
                .iter_mut()
                .find(|road| (road.from, road.to) == (e.from, e.to))
            {
                Some(road) => *road = e,
                None => {
                    e.aside = true;
                    roads.push(e);
                }
            }
        }
        map.roads = roads;
        if !map.stages.is_empty() {
            map.drawn = Drawn::BySections;
        }
        map
    }

    /// The map of the chapters of a text, read by `route`: a road from each
    /// to the next, but to none of `begins`, where another document starts.
    /// What takes in what and refers to what is a road besides, as it is
    /// among a chapter's own sections: a book led to each of its twenty
    /// chapters, and each of those to the ones it cites.
    pub fn by_order(self, route: &[(String, Vec<Planned>)], begins: &[String]) -> Map {
        let mut map = self.planned(route);
        let read = map.places(route);
        let mut roads: Vec<Edge> = Vec::new();
        for pair in read.windows(2) {
            if !begins.contains(&map.stops[pair[1]].ident()) {
                roads.push(Edge {
                    from: pair[0],
                    to: pair[1],
                    ..Edge::default()
                });
            }
        }
        let mut at = vec![usize::MAX; map.stops.len()];
        for (k, &i) in map.order.iter().enumerate() {
            at[i] = k;
        }
        for mut e in along(&map.uses, &at) {
            match roads
                .iter_mut()
                .find(|road| (road.from, road.to) == (e.from, e.to))
            {
                // (A chapter that cites the one before it is its next all
                // the same.)
                Some(road) => *road = Edge { aside: false, ..e },
                None => {
                    e.aside = true;
                    roads.push(e);
                }
            }
        }
        map.roads = roads;
        if !map.stages.is_empty() {
            map.drawn = Drawn::InOrder;
        }
        map
    }

    /// The stops `route` names, in its order.
    pub fn places(&self, route: &[(String, Vec<Planned>)]) -> Vec<usize> {
        let at: HashMap<String, usize> = self
            .stops
            .iter()
            .enumerate()
            .map(|(i, s)| (s.ident(), i))
            .collect();
        let named = route.iter().flat_map(|(_, stops)| stops);
        named.filter_map(|p| at.get(&p.stop).copied()).collect()
    }

    /// The roads as the code leads — each from what uses to what it uses
    /// — whatever route is planned over the map: what a route is planned
    /// from.
    pub fn as_the_code_leads(&self) -> &[Edge] {
        &self.led
    }

    /// The stops `n` leads to, the most used first.
    pub fn leads_to(&self, n: usize) -> Vec<usize> {
        let mut out: Vec<&Edge> = self.roads.iter().filter(|e| e.from == n).collect();
        out.sort_by_key(|e| (e.aside, std::cmp::Reverse(weight(e)), e.to));
        out.into_iter().map(|e| e.to).collect()
    }

    /// The roads that lead to `n`, the most used first.
    pub fn reached_by(&self, n: usize) -> Vec<&Edge> {
        let mut out: Vec<&Edge> = self.roads.iter().filter(|e| e.to == n).collect();
        out.sort_by_key(|e| (e.aside, std::cmp::Reverse(weight(e)), e.from));
        out
    }

    /// How far the reader is: `done` of each stop ticked, the code on
    /// screen in stop `here`.
    ///
    /// The next stop is the one being read while something of it is left;
    /// past it, the first unread down the roads from it; else the first
    /// unread in the map's order — so a reader who wandered is led back to
    /// where the way was left. On a route planned, past the stop being
    /// read it is the route's first unread, wherever the roads lead: the
    /// route is the way. And the way to the next stop is open, whatever
    /// leads to it: a route can start at what everything else uses.
    pub fn reading(&self, done: Vec<usize>, here: Option<usize>) -> Reading {
        let n = self.stops.len();
        let done: Vec<usize> = (0..n)
            .map(|i| done.get(i).copied().unwrap_or(0).min(self.stops[i].total))
            .collect();
        let read = |i: usize| done[i] >= self.stops[i].total;
        let begun = |i: usize| read(i) || done[i] > 0;
        let mut led: Vec<bool> = vec![false; n];
        let mut reached: Vec<bool> = vec![false; n];
        for e in self.roads.iter().filter(|e| !e.aside) {
            led[e.to] = true;
            if begun(e.from) {
                reached[e.to] = true;
            }
        }
        let mut state: Vec<State> = (0..n)
            .map(|i| {
                if read(i) {
                    State::Read
                } else if done[i] > 0 {
                    State::Started
                } else if !led[i] || reached[i] || here == Some(i) {
                    State::Open
                } else {
                    State::Ahead
                }
            })
            .collect();
        let here = here.filter(|&h| h < n);
        let unread = |i: &usize| !read(*i);
        let routed = !self.stages.is_empty();
        let next = match here {
            Some(h) if !read(h) && done[h] > 0 => Some(h),
            Some(h) if read(h) && !routed => self
                .beyond(h)
                .into_iter()
                .find(unread)
                .or_else(|| self.order.iter().copied().find(unread)),
            _ => self.order.iter().copied().find(unread),
        };
        if routed
            && let Some(next) = next
            && state[next] == State::Ahead
        {
            state[next] = State::Open;
        }
        Reading {
            done,
            state,
            here,
            next,
        }
    }

    /// The stops down the roads from `n`, in the order they are read in.
    fn beyond(&self, n: usize) -> Vec<usize> {
        let mut seen: HashSet<usize> = HashSet::from([n]);
        let mut todo = vec![n];
        while let Some(m) = todo.pop() {
            for e in self.roads.iter().filter(|e| e.from == m) {
                if seen.insert(e.to) {
                    todo.push(e.to);
                }
            }
        }
        seen.remove(&n);
        self.order
            .iter()
            .copied()
            .filter(|m| seen.contains(m))
            .collect()
    }
}

/// How a level of texts was written to be read ([`as_written`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Written {
    /// Its stops in their order: a stage for each document, for each part of
    /// one in parts, and one for the documents of a single file.
    pub stages: Vec<(String, Vec<Planned>)>,
    /// The stops that begin a document, which nothing before them leads to.
    pub begins: Vec<String>,
}

/// The route a level of `texts` is read by where none is planned: the
/// order its author wrote it in. None where nothing of the level is read in
/// an order — code, or the files that set a text, which no road leads to
/// from the text then: every chapter uses its macros, and the macros are no
/// place to read on at.
pub fn as_written(
    stops: &[Stop],
    uses: &mut Vec<Edge>,
    texts: &HashMap<String, architecture::Text>,
) -> Option<Written> {
    let of = |stop: &Stop| {
        stop.held
            .iter()
            .filter_map(|file| texts.get(file))
            .collect::<Vec<_>>()
    };
    let place = |stop: &Stop| {
        let placed = |text: &&architecture::Text| Some((text.place?, text.part.clone()));
        of(stop).iter().filter_map(placed).min()
    };
    let places: Vec<Option<(usize, String)>> = stops.iter().map(place).collect();
    let mut read: Vec<(usize, &str, usize)> = places
        .iter()
        .enumerate()
        .filter_map(|(i, at)| at.as_ref().map(|(place, part)| (*place, part.as_str(), i)))
        .collect();
    if read.is_empty() {
        return None;
    }
    uses.retain(|e| places[e.from].is_some() && places[e.to].is_some());
    read.sort_by_key(|(place, ..)| *place);
    let begins = |i: usize| {
        let taken = uses
            .iter()
            .any(|e| e.to == i && e.from != i && e.imports > 0);
        !taken && of(&stops[i]).iter().any(|text| text.document)
    };
    let mut documents: Vec<Vec<(&str, usize)>> = Vec::new();
    for (_, part, i) in read {
        match documents.last_mut() {
            Some(document) if !begins(i) => document.push((part, i)),
            _ => documents.push(vec![(part, i)]),
        }
    }
    let planned = |i: usize| Planned {
        stop: stops[i].ident(),
        ..Planned::default()
    };
    let mut stages: Vec<(String, Vec<Planned>)> = Vec::new();
    let mut alone = false;
    for document in documents {
        if let [(_, only)] = document[..] {
            match stages.last_mut() {
                Some((_, stops)) if alone => stops.push(planned(only)),
                _ => stages.push((String::new(), vec![planned(only)])),
            }
            alone = true;
            continue;
        }
        alone = false;
        let parts: Vec<&[(&str, usize)]> = document.chunk_by(|a, b| a.0 == b.0).collect();
        let named = parts
            .iter()
            .filter(|part| !part[0].0.is_empty() && part.len() > 1);
        // (One part of a book has no name of its own in its own map.)
        if named.count() < 2 {
            let stops = document.iter().map(|(_, i)| planned(*i)).collect();
            stages.push((String::new(), stops));
            continue;
        }
        for part in parts {
            let stops = part.iter().map(|(_, i)| planned(*i)).collect();
            stages.push((part[0].0.to_string(), stops));
        }
    }
    let begins = (0..stops.len()).filter(|&i| places[i].is_some() && begins(i));
    Some(Written {
        begins: begins.map(|i| stops[i].ident()).collect(),
        stages,
    })
}

/// The same for what one file of a text holds, `listed` as its stops were
/// made from ([`of_symbols`]): a stage for each of its sections, the widest
/// it has two or more of.
pub fn as_written_in(stops: &[Stop], listed: &[Listed]) -> Vec<(String, Vec<Planned>)> {
    let sections = |depth: usize| {
        let heading = move |s: &&Listed| {
            s.read_through && s.depth == depth && s.kind == clew_core::passages::kind::HEADING
        };
        listed
            .iter()
            .filter(heading)
            .map(|s| s.line)
            .collect::<Vec<_>>()
    };
    let deepest = listed.iter().map(|s| s.depth).max().unwrap_or(0);
    let begins = (0..=deepest)
        .map(sections)
        .find(|lines| lines.len() > 1)
        .unwrap_or_default();
    let mut stages: Vec<(String, Vec<Planned>)> = vec![Default::default()];
    for stop in stops {
        let line = stop.symbol.as_ref().map(|symbol| symbol.line);
        if line.is_some_and(|line| begins.contains(&line)) {
            stages.push(Default::default());
        }
        if let Some((_, held)) = stages.last_mut() {
            held.push(Planned {
                stop: stop.ident(),
                ..Planned::default()
            });
        }
    }
    stages.retain(|(_, stops)| !stops.is_empty());
    stages
}

/// The uses as roads along a route: each between two stops one of which
/// uses the other, from the one read first (`at` says where each stop is
/// read) to the one read after — two that use each other one road. What
/// is around the code and uses it — a test — leads nowhere, as on a map
/// drawn as the code leads.
fn along(uses: &[Edge], at: &[usize]) -> Vec<Edge> {
    let n = at.len();
    let mut by: HashMap<(usize, usize), Edge> = HashMap::new();
    for e in uses {
        if e.from == e.to || e.from >= n || e.to >= n || e.dev_only {
            continue;
        }
        let (from, to) = if at[e.from] <= at[e.to] {
            (e.from, e.to)
        } else {
            (e.to, e.from)
        };
        match by.get_mut(&(from, to)) {
            Some(had) => {
                had.imports += e.imports;
                had.called += e.called;
                for c in &e.calls {
                    if !had.calls.contains(c) {
                        had.calls.push(c.clone());
                    }
                }
            }
            None => {
                by.insert(
                    (from, to),
                    Edge {
                        from,
                        to,
                        ..e.clone()
                    },
                );
            }
        }
    }
    let mut roads: Vec<Edge> = by.into_values().collect();
    // In one order whatever the table's: which of two roads as weak goes
    // first is by where they stand.
    roads.sort_by_key(|e| (e.from, e.to));
    roads
}

/// The uses between `n` stops with each cycle cut where it is weakest: of
/// two that use each other the lesser use goes, and of what is left, the
/// use that closes a walk from where reading starts back on itself.
fn forward(n: usize, uses: &[Edge], stops: &[Stop]) -> Vec<Edge> {
    let mut by: HashMap<(usize, usize), Edge> = HashMap::new();
    for e in uses {
        if e.from == e.to || e.from >= n || e.to >= n || e.dev_only {
            continue;
        }
        match by.get_mut(&(e.from, e.to)) {
            Some(had) => {
                had.imports += e.imports;
                had.called += e.called;
                for c in &e.calls {
                    if !had.calls.contains(c) {
                        had.calls.push(c.clone());
                    }
                }
            }
            None => {
                by.insert((e.from, e.to), e.clone());
            }
        }
    }
    let mut kept: Vec<Edge> = by
        .values()
        .filter(|e| {
            by.get(&(e.to, e.from)).is_none_or(|back| {
                let (w, b) = (weight(e), weight(back));
                w > b || (w == b && e.from < e.to)
            })
        })
        .cloned()
        .collect();
    kept.sort_by(|x, y| {
        weight(y)
            .cmp(&weight(x))
            .then(x.from.cmp(&y.from))
            .then(x.to.cmp(&y.to))
    });
    let mut out: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut used: HashSet<usize> = HashSet::new();
    for e in &kept {
        out.entry(e.from).or_default().push(e.to);
        used.insert(e.to);
    }
    // The walk starts where reading does, then at what nothing uses, then
    // anywhere left.
    let mut starts: Vec<usize> = (0..n).filter(|&i| stops[i].entry).collect();
    starts.extend((0..n).filter(|i| !used.contains(i)));
    starts.extend(0..n);
    // 1: on the walk's way; 2: done.
    let mut seen: Vec<u8> = vec![0; n];
    let mut back: HashSet<(usize, usize)> = HashSet::new();
    for start in starts {
        if seen[start] != 0 {
            continue;
        }
        // Each stop on the way, and how many of its roads are walked.
        let mut way: Vec<(usize, usize)> = vec![(start, 0)];
        seen[start] = 1;
        while let Some(&(at, k)) = way.last() {
            let next = out.get(&at).and_then(|to| to.get(k)).copied();
            match next {
                Some(m) => {
                    way.last_mut().expect("a stop on the way").1 += 1;
                    match seen[m] {
                        0 => {
                            seen[m] = 1;
                            way.push((m, 0));
                        }
                        1 => {
                            back.insert((at, m));
                        }
                        _ => {}
                    }
                }
                None => {
                    seen[at] = 2;
                    way.pop();
                }
            }
        }
    }
    kept.retain(|e| !back.contains(&(e.from, e.to)));
    kept
}

/// `roads` without those two others say already: a → c goes where
/// a → b → c stays. The weakest goes first, so what is left of a graph
/// with no way back says every reach it said.
fn reduced(mut roads: Vec<Edge>) -> Vec<Edge> {
    let stops = roads
        .iter()
        .map(|e| e.from.max(e.to) + 1)
        .max()
        .unwrap_or(0);
    // Each stop's roads out: where to, and which road.
    let mut out: Vec<Vec<(usize, usize)>> = vec![Vec::new(); stops];
    for (k, e) in roads.iter().enumerate() {
        out[e.from].push((e.to, k));
    }
    let mut alive = vec![true; roads.len()];
    let mut order: Vec<usize> = (0..roads.len()).collect();
    order.sort_by_key(|&k| (weight(&roads[k]), std::cmp::Reverse(k)));
    for k in order {
        let (from, to) = (roads[k].from, roads[k].to);
        let mut seen = vec![false; stops];
        seen[from] = true;
        let mut todo = vec![from];
        let mut another = false;
        'walk: while let Some(n) = todo.pop() {
            for &(m, road) in &out[n] {
                if road == k || !alive[road] || seen[m] {
                    continue;
                }
                if m == to {
                    another = true;
                    break 'walk;
                }
                seen[m] = true;
                todo.push(m);
            }
        }
        if another {
            alive[k] = false;
        }
    }
    let mut k = 0;
    roads.retain(|_| {
        k += 1;
        alive[k - 1]
    });
    roads.sort_by_key(|e| (e.from, e.to));
    roads
}

/// The rows the stops are drawn in, and the part of the level each stop
/// is of. The rows run from where reading starts down: each
/// stop as deep as its longest way in, so every road runs down the map.
/// A stop no road joins to another stands in a row of its own where the
/// level has roads at all — over them, a type or a constant, what the
/// code is made of; under them, the rest. What is around the code — its
/// tests — comes under all of the code. In a row, a stop stands
/// under the middle of what leads to it; where nothing does, where a
/// program starts first, then as `hint` orders them.
fn layers(stops: &[Stop], roads: &[Edge], hint: &[usize]) -> (Vec<Vec<usize>>, Vec<Zone>) {
    let n = stops.len();
    let mut preds: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut joined: Vec<bool> = vec![false; n];
    for e in roads {
        preds[e.to].push(e.from);
        joined[e.from] = true;
        joined[e.to] = true;
    }
    let mut depth: Vec<Option<usize>> = vec![None; n];
    // No way back is left; each stop is as deep as its deepest way in.
    fn deep(i: usize, preds: &[Vec<usize>], depth: &mut Vec<Option<usize>>, on: &mut Vec<bool>) {
        if depth[i].is_some() || on[i] {
            return;
        }
        on[i] = true;
        let mut d = 0;
        for &p in &preds[i] {
            deep(p, preds, depth, on);
            d = d.max(depth[p].map_or(0, |x| x + 1));
        }
        on[i] = false;
        depth[i] = Some(d);
    }
    let mut on = vec![false; n];
    for i in 0..n {
        deep(i, &preds, &mut depth, &mut on);
    }
    // What is around the code starts under the last of the code: nothing
    // leads to a module of tests, and it is not where reading starts.
    let code_deep = (0..n)
        .filter(|&i| !stops[i].after)
        .filter_map(|i| depth[i])
        .max();
    if let Some(under) = code_deep.map(|d| d + 1) {
        // Deepest first settled, so what an `after` stop leads to follows.
        let mut lowered = true;
        while lowered {
            lowered = false;
            for i in 0..n {
                if !stops[i].after {
                    continue;
                }
                let from = preds[i]
                    .iter()
                    .filter_map(|&p| depth[p].map(|d| d + 1))
                    .max()
                    .unwrap_or(0)
                    .max(under);
                if depth[i] != Some(from) {
                    depth[i] = Some(from);
                    lowered = true;
                }
            }
        }
    }
    // The rows, top to bottom: what the code is made of — the types and
    // constants no road joins — the code by its roads, the code no road
    // joins, and last what is around the code. A file's types stood
    // under its tests, the last of it to be read.
    let loose = |i: usize| !joined[i] && !roads.is_empty();
    let made_of = |i: usize| {
        stops[i]
            .symbol
            .as_ref()
            .is_some_and(|s| !clew_core::outline::is_callable(&s.kind))
    };
    let place = |i: usize| -> (Zone, usize) {
        let d = depth[i].unwrap_or(0);
        if stops[i].after {
            (Zone::Around, d)
        } else if loose(i) && made_of(i) {
            (Zone::MadeOf, 0)
        } else if loose(i) {
            (Zone::Loose, 0)
        } else {
            (Zone::Joined, d)
        }
    };
    let zone: Vec<Zone> = (0..n).map(|i| place(i).0).collect();
    let mut placed: Vec<((Zone, usize), usize)> = (0..n).map(|i| (place(i), i)).collect();
    placed.sort_unstable();
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut last = None;
    for (key, i) in placed {
        if last != Some(key) {
            rows.push(Vec::new());
            last = Some(key);
        }
        if let Some(row) = rows.last_mut() {
            row.push(i);
        }
    }
    let mut at: Vec<f32> = vec![0.5; n];
    for row in rows.iter_mut() {
        let place = |i: usize| -> f32 {
            if preds[i].is_empty() {
                return f32::MAX;
            }
            preds[i].iter().map(|&p| at[p]).sum::<f32>() / preds[i].len() as f32
        };
        let mut keyed: Vec<(f32, bool, usize, usize)> = row
            .iter()
            .map(|&i| (place(i), !stops[i].entry, hint[i], i))
            .collect();
        keyed.sort_by(|a, b| {
            a.0.total_cmp(&b.0)
                .then(a.1.cmp(&b.1))
                .then(a.2.cmp(&b.2))
                .then(a.3.cmp(&b.3))
        });
        *row = keyed.into_iter().map(|(.., i)| i).collect();
        let len = row.len().max(1) as f32;
        for (k, &i) in row.iter().enumerate() {
            at[i] = (k as f32 + 0.5) / len;
        }
    }
    (rows, zone)
}

/// The stops and the uses of the architecture's `level`, drawn from
/// `frame`, at `path`: each box inside its boundary with a source file,
/// the files it holds, and the way to its own level — the architecture's,
/// else its files', else, one file, that file's. `read_through` says how
/// many of a file's symbols are read through. What sets a text, with
/// nothing to read in it — its style, its works — is no stop.
pub fn of_level(
    level: &Level,
    frame: &Frame,
    path: &[Step],
    read_through: &dyn Fn(&str) -> usize,
) -> (Vec<Stop>, Vec<Edge>) {
    let inside = level.in_band(Band::Inside);
    let entered: HashSet<usize> = level
        .edges
        .iter()
        .filter(|e| matches!(level.nodes[e.from].what, What::Outside { .. }))
        .map(|e| e.to)
        .collect();
    // The files of each box: a part's, a group's members', and for the
    // rest said as one, what no other box holds.
    let mut held: Vec<Option<Vec<&str>>> = Vec::with_capacity(inside.len());
    let mut claimed: HashSet<&str> = HashSet::new();
    for &n in &inside {
        let node = &level.nodes[n];
        let files: Option<Vec<&str>> = match &node.what {
            What::Part => archlevel::find(frame, &node.name, &node.rel).map(|c| frame.files_of(c)),
            // Each member the one component the architecture took for
            // its name: of two parts of one name, every one was taken,
            // and the other's files were this stop's as well as its own.
            What::Group(names) => Some(
                names
                    .iter()
                    .filter_map(|m| archlevel::member(frame, m))
                    .flat_map(|c| frame.files_of(c))
                    .collect(),
            ),
            _ => None,
        };
        if let Some(files) = &files {
            claimed.extend(files.iter().copied());
        }
        held.push(files);
    }
    let mut rest: Vec<&str> = match level.subject {
        Subject::Group => Vec::new(),
        _ => frame
            .held
            .keys()
            .map(String::as_str)
            .filter(|f| !claimed.contains(f))
            .collect(),
    };
    rest.sort_unstable();
    let mut at: HashMap<usize, usize> = HashMap::new();
    let mut stops: Vec<Stop> = Vec::new();
    for (k, &n) in inside.iter().enumerate() {
        let node = &level.nodes[n];
        let files: Vec<&str> = match (&held[k], &node.what) {
            (Some(files), _) => files.clone(),
            (None, What::More(_)) => rest.clone(),
            (None, _) => continue,
        };
        let sources: Vec<&str> = files
            .iter()
            .copied()
            .filter(|f| architecture::is_source(f))
            .collect();
        if sources.is_empty() {
            continue;
        }
        // The file its code opens at first.
        let mut read: Vec<String> = sources
            .iter()
            .filter(|f| read_through(f) > 0)
            .map(|f| f.to_string())
            .collect();
        if let Some(open) = &node.open
            && let Some(i) = read.iter().position(|f| f == open)
        {
            let first = read.remove(i);
            read.insert(0, first);
        }
        let total = read.iter().map(|f| read_through(f)).sum();
        let is_text = matches!(node.role(), Some(Role::App | Role::Feature));
        if total == 0 && frame.arch.of_texts && !is_text {
            continue;
        }
        let own = |step: Step| -> Vec<Step> {
            let mut to = path.to_vec();
            to.push(step);
            to
        };
        let enter = if sources.len() == 1 {
            read.first().map(|f| own(Step::File(f.clone())))
        } else if let Some(way) = &node.enter {
            Some(way.iter().cloned().map(Step::Arch).collect())
        } else {
            Some(own(Step::Files {
                name: node.name.clone(),
                files: sources.iter().map(|f| f.to_string()).collect(),
            }))
        };
        let more = matches!(node.what, What::More(_));
        let one = (sources.len() == 1).then(|| sources[0].to_string());
        at.insert(n, stops.len());
        stops.push(Stop {
            name: node.name.clone(),
            kind: if more || one.is_none() {
                Kind::Part
            } else {
                Kind::File
            },
            about: node.about.clone(),
            why: None,
            weight: Weight::Normal,
            rel: one.clone().unwrap_or_else(|| node.rel.clone()),
            open: node
                .open
                .clone()
                .filter(|f| sources.contains(&f.as_str()))
                .or_else(|| read.first().cloned())
                .or_else(|| sources.first().map(|f| f.to_string())),
            files: read,
            sources: sources.len(),
            held: sources.iter().map(|f| f.to_string()).collect(),
            holds: Vec::new(),
            after: false,
            symbol: None,
            total,
            entry: entered.contains(&n),
            enter,
        });
    }
    let uses = level
        .edges
        .iter()
        .filter_map(|e| {
            Some(Edge {
                from: *at.get(&e.from)?,
                to: *at.get(&e.to)?,
                ..e.clone()
            })
        })
        .collect();
    (stops, uses)
}

/// The stops and the uses of `files`, at `path`: each source file of
/// them with something to read through — and each a program starts in —
/// entered as its own level, and the imports and calls between them. What
/// is around the code — a test, an example, a benchmark — comes after the
/// code, a road to it from the code it is about ([`subject_roads`]). A
/// file with nothing to read through is no stop, and what led through it
/// leads past it.
pub fn of_files(
    files: &[String],
    facts: &Facts,
    path: &[Step],
    read_through: &dyn Fn(&str) -> usize,
    about: &dyn Fn(&str) -> Option<String>,
) -> (Vec<Stop>, Vec<Edge>) {
    let sources: Vec<&String> = files
        .iter()
        .filter(|f| architecture::is_source(f))
        .collect();
    let at: HashMap<&str, usize> = sources
        .iter()
        .enumerate()
        .map(|(i, f)| (f.as_str(), i))
        .collect();
    let around: Vec<bool> = sources
        .iter()
        .map(|f| architecture::is_around_code(f) || is_bench_file(f))
        .collect();
    let mut all: Vec<Edge> = Vec::new();
    let mut by: HashMap<(usize, usize), usize> = HashMap::new();
    // The use of `b` by `a`.
    let mut edge = |a: usize, b: usize, all: &mut Vec<Edge>| -> Option<usize> {
        if a == b {
            return None;
        }
        Some(*by.entry((a, b)).or_insert_with(|| {
            all.push(Edge {
                from: a,
                to: b,
                ..Edge::default()
            });
            all.len() - 1
        }))
    };
    for (importer, imported) in &facts.imports {
        if let (Some(&a), Some(&b)) = (at.get(importer.as_str()), at.get(imported.as_str()))
            && let Some(k) = edge(a, b, &mut all)
        {
            all[k].imports += 1;
        }
    }
    // Each name a use calls, once: past the eight kept to be said, one
    // listed again was counted again.
    let mut called: HashSet<(usize, &str)> = HashSet::new();
    for (caller, callee, name) in &facts.calls {
        if let (Some(&a), Some(&b)) = (at.get(caller.as_str()), at.get(callee.as_str()))
            && let Some(k) = edge(a, b, &mut all)
            && called.insert((k, name.as_str()))
        {
            all[k].called += 1;
            if all[k].calls.len() < 8 {
                all[k].calls.push(name.clone());
            }
        }
    }
    // What is no stop, and the uses past it — before the tests' uses are
    // told apart: a test that imports the code through a package's empty
    // `__init__` is about that code, and was left with no road to it.
    let totals: Vec<usize> = sources.iter().map(|f| read_through(f)).collect();
    let stays = |i: usize| totals[i] > 0 || facts.mains.contains(sources[i].as_str());
    for gone in (0..sources.len()).filter(|&i| !stays(i)) {
        let into: Vec<usize> = all
            .iter()
            .filter(|e| e.to == gone)
            .map(|e| e.from)
            .collect();
        let out: Vec<usize> = all
            .iter()
            .filter(|e| e.from == gone)
            .map(|e| e.to)
            .collect();
        all.retain(|e| e.from != gone && e.to != gone);
        for &from in &into {
            for &to in &out {
                if from != to && !all.iter().any(|e| e.from == from && e.to == to) {
                    all.push(Edge {
                        from,
                        to,
                        imports: 1,
                        ..Edge::default()
                    });
                }
            }
        }
    }
    // A test's use of the code is no road as it stands — the test would
    // lead to the code, and be read before it. What the tests are about
    // is kept apart, for the roads to them ([`subject_roads`]).
    let (tested, mut uses): (Vec<Edge>, Vec<Edge>) = all
        .into_iter()
        .partition(|e| around[e.from] && !around[e.to]);
    // A name two files share is said with its folder.
    let base = |f: &str| f.rsplit('/').next().unwrap_or(f).to_string();
    let mut named: HashMap<String, usize> = HashMap::new();
    for i in (0..sources.len()).filter(|&i| stays(i)) {
        *named.entry(base(sources[i])).or_default() += 1;
    }
    // To each test, a road from the code it is about, saying what the
    // test calls of it.
    let used: Vec<(usize, usize)> = tested.iter().map(|e| (e.from, e.to)).collect();
    for (code, test) in subject_roads(&used, &uses) {
        if let Some(e) = tested.iter().find(|e| e.from == test && e.to == code) {
            uses.push(Edge {
                from: code,
                to: test,
                ..e.clone()
            });
        }
    }
    let mut stop_of: Vec<Option<usize>> = vec![None; sources.len()];
    let mut stops: Vec<Stop> = Vec::new();
    for (i, f) in sources.iter().enumerate() {
        if !stays(i) {
            continue;
        }
        let mut to = path.to_vec();
        to.push(Step::File(f.to_string()));
        let name = if named.get(&base(f)).copied().unwrap_or(0) > 1 {
            let mut parts = f.rsplit('/');
            let (file, folder) = (parts.next().unwrap_or(f), parts.next());
            folder.map_or_else(|| file.to_string(), |d| format!("{d}/{file}"))
        } else {
            base(f)
        };
        stop_of[i] = Some(stops.len());
        stops.push(Stop {
            name,
            kind: Kind::File,
            about: about(f),
            why: None,
            weight: Weight::Normal,
            rel: f.to_string(),
            files: if totals[i] > 0 {
                vec![f.to_string()]
            } else {
                Vec::new()
            },
            sources: 1,
            held: vec![f.to_string()],
            holds: Vec::new(),
            after: around[i],
            symbol: None,
            total: totals[i],
            entry: facts.mains.contains(f.as_str()),
            enter: (totals[i] > 0).then_some(to),
            open: Some(f.to_string()),
        });
    }
    let uses = uses
        .into_iter()
        .filter_map(|e| {
            Some(Edge {
                from: stop_of[e.from]?,
                to: stop_of[e.to]?,
                ..e
            })
        })
        .collect();
    (stops, uses)
}

/// Whether `rel` is a benchmark by its name or its folder: a program that
/// times the code, read after it as a test is — `src/bin/benchmark.rs`
/// was where a library's reading started, ahead of the library.
fn is_bench_file(rel: &str) -> bool {
    let mut segs = rel.rsplit('/');
    let name = segs.next().unwrap_or(rel).to_ascii_lowercase();
    let stem = name.split('.').next().unwrap_or(&name);
    let named = |s: &str| matches!(s, "bench" | "benches" | "benchmark" | "benchmarks");
    named(stem)
        || name.contains(".bench.")
        || ["bench_", "benchmark_"].iter().any(|p| stem.starts_with(p))
        || ["_bench", "_benchmark", "_benchmarks"]
            .iter()
            .any(|p| stem.ends_with(p))
        || segs.any(|seg| named(&seg.to_ascii_lowercase()))
}

/// The roads to what is around the code, each from the code it is about
/// to it: of the code a test uses (`used`: the test, the code), what none
/// of the rest of it leads to along `uses`. A test of the cart, which
/// prices with money, is the cart's — one road, where a road from
/// everything a test reaches for made a level of tests a tangle.
fn subject_roads(used: &[(usize, usize)], uses: &[Edge]) -> Vec<(usize, usize)> {
    let mut next: HashMap<usize, Vec<usize>> = HashMap::new();
    for e in uses {
        next.entry(e.from).or_default().push(e.to);
    }
    let reaches = |from: usize, to: usize| -> bool {
        let mut seen: HashSet<usize> = HashSet::from([from]);
        let mut open = vec![from];
        while let Some(n) = open.pop() {
            for &m in next.get(&n).map_or(&[][..], Vec::as_slice) {
                if m == to {
                    return true;
                }
                if seen.insert(m) {
                    open.push(m);
                }
            }
        }
        false
    };
    let mut tests: Vec<usize> = Vec::new();
    for &(test, _) in used {
        if !tests.contains(&test) {
            tests.push(test);
        }
    }
    let mut roads = Vec::new();
    for test in tests {
        let mut codes: Vec<usize> = Vec::new();
        for &(t, code) in used {
            if t == test && !codes.contains(&code) {
                codes.push(code);
            }
        }
        for &code in &codes {
            // Led to by another it uses — and not, in a ring, leading
            // back to it.
            let led_to = codes
                .iter()
                .any(|&o| o != code && reaches(o, code) && !reaches(code, o));
            if !led_to {
                roads.push((code, test));
            }
        }
    }
    roads
}

/// Whether a symbol is a test by what it is called: a module of tests, a
/// `test_…` function.
fn is_test_symbol(s: &Listed) -> bool {
    (matches!(s.kind.as_str(), "module" | "mod" | "namespace")
        && matches!(s.name.as_str(), "tests" | "test"))
        || s.name.starts_with("test_")
}

/// The stops and the uses of the file `rel`: each of its `symbols` that
/// is read through, a road to each from what holds it, and one for each
/// of `calls` — the line of the function calling, the line of the one
/// called. A test — a module of tests and what is in it — comes after
/// the code: what holds it leads to it, and a test nothing holds is led
/// to by the code it is about ([`subject_roads`]). A name the file has
/// twice is said with what holds it, as its tick is kept.
pub fn of_symbols(
    rel: &str,
    symbols: &[Listed],
    calls: &[(usize, usize)],
) -> (Vec<Stop>, Vec<Edge>) {
    let mut stops: Vec<Stop> = Vec::new();
    // The stop of each symbol, and of each line one starts on.
    let mut stop_of: Vec<Option<usize>> = vec![None; symbols.len()];
    let mut by_line: HashMap<usize, usize> = HashMap::new();
    // What holds each symbol, outermost first, and which symbols are
    // tests: by name, or held by one that is.
    let mut holders: Vec<usize> = Vec::new();
    let mut held_by: Vec<Option<usize>> = vec![None; symbols.len()];
    let mut test: Vec<bool> = vec![false; symbols.len()];
    // The names the file has more than one stop of.
    let mut times: HashMap<&str, usize> = HashMap::new();
    for s in symbols.iter().filter(|s| s.read_through) {
        *times.entry(s.name.as_str()).or_default() += 1;
    }
    for (i, s) in symbols.iter().enumerate() {
        holders.truncate(s.depth);
        test[i] = is_test_symbol(s) || holders.iter().any(|&h| test[h]);
        held_by[i] = holders
            .iter()
            .rev()
            .copied()
            .find(|&h| symbols[h].read_through);
        holders.push(i);
        if !s.read_through {
            continue;
        }
        // A name the file has twice, with what owns it (`Store::begin`,
        // `Cart.total`): as the index says it, else as its key does,
        // without the count that tells two of one key apart. Two cards
        // named `begin` were one name twice; every method of a type
        // named with it, the type's name over and over.
        let said = s.key.split('#').next().unwrap_or(&s.key);
        let twice = times.get(s.name.as_str()).is_some_and(|&n| n > 1);
        let name = match &s.full {
            // (A text's section stands with what holds it as it is.)
            _ if clew_core::passages::is_passage(&s.kind) => s.name.clone(),
            Some(full) if twice => full.clone(),
            _ if said.len() > s.name.len() && said.ends_with(s.name.as_str()) => said.to_string(),
            _ => s.name.clone(),
        };
        stop_of[i] = Some(stops.len());
        // Of two that start on one line (`class A: def f(self): ...`),
        // what is called there is the one that can be.
        let callable = |kind: &str| clew_core::outline::is_callable(kind);
        match by_line.get(&s.line).map(|&was| &stops[was]) {
            Some(was)
                if !callable(&s.kind) || was.symbol.as_ref().is_some_and(|y| callable(&y.kind)) => {
            }
            _ => {
                by_line.insert(s.line, stops.len());
            }
        }
        stops.push(Stop {
            name,
            kind: Kind::Symbol,
            about: s.about.clone(),
            why: None,
            weight: Weight::Normal,
            rel: rel.to_string(),
            files: vec![rel.to_string()],
            sources: 1,
            held: Vec::new(),
            holds: Vec::new(),
            after: test[i],
            symbol: Some(Symbol {
                kind: s.kind.clone(),
                line: s.line,
                key: s.key.clone(),
            }),
            total: 1,
            entry: s.entry,
            enter: None,
            open: Some(rel.to_string()),
        });
    }
    let mut uses: Vec<Edge> = Vec::new();
    for i in 0..symbols.len() {
        if let (Some(to), Some(from)) = (stop_of[i], held_by[i].and_then(|h| stop_of[h])) {
            uses.push(Edge {
                from,
                to,
                ..Edge::default()
            });
        }
    }
    // The stops a road already leads to from what holds them, and what
    // each test alone calls of the code.
    let mut held = vec![false; stops.len()];
    for e in &uses {
        held[e.to] = true;
    }
    let mut tested: Vec<(usize, usize)> = Vec::new();
    let mut by: HashMap<(usize, usize), usize> = uses
        .iter()
        .enumerate()
        .map(|(k, e)| ((e.from, e.to), k))
        .collect();
    for &(caller, callee) in calls {
        let (Some(&a), Some(&b)) = (by_line.get(&caller), by_line.get(&callee)) else {
            continue;
        };
        if a == b {
            continue;
        }
        // A test's call of the code is no road as it stands. A test
        // something holds — a module of tests — is led to by that; one
        // that stands alone, by the code it is about.
        if stops[a].after && !stops[b].after {
            if !held[a] {
                tested.push((a, b));
            }
            continue;
        }
        let k = *by.entry((a, b)).or_insert_with(|| {
            uses.push(Edge {
                from: a,
                to: b,
                ..Edge::default()
            });
            uses.len() - 1
        });
        let name = stops[b].name.clone();
        if !uses[k].calls.contains(&name) {
            uses[k].calls.push(name);
            uses[k].called += 1;
        }
    }
    for (code, test) in subject_roads(&tested, &uses) {
        uses.push(Edge {
            from: code,
            to: test,
            calls: vec![stops[code].name.clone()],
            called: 1,
            ..Edge::default()
        });
    }
    (stops, uses)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stop(name: &str, total: usize) -> Stop {
        Stop {
            name: name.to_string(),
            kind: Kind::Part,
            about: None,
            why: None,
            weight: Weight::Normal,
            rel: String::new(),
            files: Vec::new(),
            sources: 1,
            held: Vec::new(),
            holds: Vec::new(),
            after: false,
            symbol: None,
            total,
            entry: false,
            enter: None,
            open: None,
        }
    }

    fn uses(from: usize, to: usize, calls: usize) -> Edge {
        Edge {
            from,
            to,
            called: calls,
            ..Edge::default()
        }
    }

    /// A shop: `main` places an order, the order checks out, checkout
    /// prices it, takes stock and pays; pricing asks the discounts.
    fn shop() -> Map {
        let mut stops: Vec<Stop> = [
            ("main", 1),
            ("order", 2),
            ("checkout", 3),
            ("pricing", 4),
            ("stock", 4),
            ("payment", 2),
            ("discounts", 3),
        ]
        .into_iter()
        .map(|(n, t)| stop(n, t))
        .collect();
        stops[0].entry = true;
        let uses = vec![
            uses(0, 1, 1),
            uses(1, 2, 1),
            uses(2, 3, 3),
            uses(2, 4, 2),
            uses(2, 5, 1),
            uses(3, 6, 1),
            // Said already by the way through checkout.
            uses(1, 3, 1),
            // A way back: the weaker of two that use each other.
            uses(6, 3, 0),
        ];
        Map::new("shop".into(), stops, uses, &[])
    }

    fn name(map: &Map, n: usize) -> &str {
        &map.stops[n].name
    }

    /// The roads lead one way, none said twice; the rows run from where
    /// reading starts down; the order follows the most used road first.
    #[test]
    fn a_map_is_laid_from_where_reading_starts() {
        let map = shop();
        let roads: Vec<(usize, usize)> = map.roads.iter().map(|e| (e.from, e.to)).collect();
        assert_eq!(
            roads,
            [(0, 1), (1, 2), (2, 3), (2, 4), (2, 5), (3, 6)],
            "no way back, and order → pricing said by the way through checkout"
        );
        let rows: Vec<Vec<&str>> = map
            .rows
            .iter()
            .map(|r| r.iter().map(|&n| name(&map, n)).collect())
            .collect();
        assert_eq!(
            rows,
            [
                vec!["main"],
                vec!["order"],
                vec!["checkout"],
                vec!["pricing", "stock", "payment"],
                vec!["discounts"],
            ]
        );
        let order: Vec<&str> = map.order.iter().map(|&n| name(&map, n)).collect();
        assert_eq!(
            order,
            [
                "main",
                "order",
                "checkout",
                "pricing",
                "stock",
                "payment",
                "discounts"
            ],
            "a row at a time, as drawn"
        );
    }

    /// Nothing read: reading starts at the top, and all past it is ahead.
    /// As stops are ticked the ways past them open, and the next stop
    /// moves on.
    #[test]
    fn what_is_read_opens_the_way_past_it() {
        let map = shop();
        let fresh = map.reading(vec![0; 7], None);
        assert_eq!(fresh.next, Some(0));
        assert_eq!(fresh.state[0], State::Open);
        assert!(fresh.state[1..].iter().all(|s| *s == State::Ahead));

        // main and order read, one of checkout's three.
        let some = map.reading(vec![1, 2, 1, 0, 0, 0, 0], None);
        assert_eq!(
            some.state,
            [
                State::Read,
                State::Read,
                State::Started,
                State::Open,
                State::Open,
                State::Open,
                State::Ahead,
            ]
        );
        assert_eq!(some.next, Some(2), "what is begun is finished first");
        assert_eq!(some.ticked(&map), (4, 19));

        // Everything read: nothing is next.
        let all = map.reading(vec![1, 2, 3, 4, 4, 2, 3], None);
        assert!(all.state.iter().all(|s| *s == State::Read));
        assert_eq!(all.next, None);
    }

    /// The reader's place leads: a stop begun is the next while something
    /// of it is left; read, the way goes on down its roads before the
    /// map's order is taken up again; unread and not begun, it changes
    /// nothing but being open.
    #[test]
    fn the_next_stop_follows_where_the_reader_is() {
        let map = shop();
        // In stock, one of its four ticked, out of the map's order.
        let wandered = map.reading(vec![1, 0, 0, 0, 1, 0, 0], Some(4));
        assert_eq!(wandered.next, Some(4));
        // Pricing read, the reader in it: on to what it leads to, past
        // order and checkout left unread behind.
        let on = map.reading(vec![1, 0, 0, 4, 0, 0, 0], Some(3));
        assert_eq!(on.next, Some(6));
        // Discounts read too: nothing past it, back to the map's order.
        let back = map.reading(vec![1, 0, 0, 4, 0, 0, 3], Some(6));
        assert_eq!(back.next, Some(1));
        // In payment, nothing of it ticked: open, and the order's first
        // unread is still next.
        let looking = map.reading(vec![1, 0, 0, 0, 0, 0, 0], Some(5));
        assert_eq!(looking.state[5], State::Open);
        assert_eq!(looking.next, Some(1));
    }

    /// A stop with nothing to tick is passed: it holds no one up.
    #[test]
    fn a_stop_with_nothing_to_tick_is_read() {
        let stops = vec![stop("constants", 0), stop("uses them", 2)];
        let map = Map::new("m".into(), stops, vec![uses(0, 1, 1)], &[]);
        let reading = map.reading(vec![0, 0], None);
        assert_eq!(reading.state, [State::Read, State::Open]);
        assert_eq!(reading.next, Some(1));
    }

    /// A main path written of the level orders what the code leaves open:
    /// two stops nothing leads to, and two ways out of one.
    #[test]
    fn a_written_main_path_orders_what_the_code_leaves_open() {
        let stops = vec![stop("a", 1), stop("b", 1), stop("c", 1), stop("d", 1)];
        let roads = vec![uses(1, 2, 5), uses(1, 3, 1)];
        let plain = Map::new("m".into(), stops.clone(), roads.clone(), &[]);
        assert_eq!(plain.rows, [vec![1], vec![2, 3], vec![0]]);
        assert_eq!(plain.order, [1, 2, 3, 0], "what no road joins comes last");
        let first = ["b".to_string(), "d".to_string()];
        let led = Map::new("m".into(), stops, roads, &first);
        assert_eq!(led.order, [1, 3, 2, 0]);
    }

    /// A file's level: what is read through in it, each under what holds
    /// it, joined by its calls; what is not read through is no stop.
    #[test]
    fn a_files_symbols_are_stops_joined_by_calls() {
        let listed = |name: &str, kind: &str, line: usize, depth: usize| Listed {
            name: name.to_string(),
            kind: kind.to_string(),
            key: name.to_string(),
            line,
            depth,
            read_through: !matches!(kind, "constant" | "field"),
            ..Listed::default()
        };
        let symbols = vec![
            listed("RATE", "constant", 1, 0),
            listed("Cart", "class", 3, 0),
            listed("items", "field", 4, 1),
            listed("total", "method", 6, 1),
            listed("tax", "function", 12, 0),
            listed("main", "function", 16, 0),
        ];
        // total calls tax; main calls total; a call to a line no stop
        // starts on is no road.
        let (stops, uses) = of_symbols("shop.py", &symbols, &[(6, 12), (16, 6), (16, 99)]);
        let names: Vec<&str> = stops.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Cart", "total", "tax", "main"]);
        assert!(stops.iter().all(|s| s.total == 1 && s.kind == Kind::Symbol));
        assert_eq!(stops[1].symbol.as_ref().unwrap().line, 6);
        let mut roads: Vec<(usize, usize)> = uses.iter().map(|e| (e.from, e.to)).collect();
        roads.sort_unstable();
        assert_eq!(roads, [(0, 1), (1, 2), (3, 1)]);
        let call = uses.iter().find(|e| e.from == 1 && e.to == 2).unwrap();
        assert_eq!(call.calls, ["tax"]);
    }

    /// A folder's files as a level: its source files, entered each as its
    /// own, joined by their imports and calls; the program's entry file is
    /// where reading starts.
    #[test]
    fn files_are_stops_joined_by_imports_and_calls() {
        let files: Vec<String> = ["app/main.py", "app/cart.py", "app/notes.md"]
            .into_iter()
            .map(String::from)
            .collect();
        let facts = Facts {
            files: files.clone(),
            imports: vec![("app/main.py".into(), "app/cart.py".into())],
            calls: vec![("app/main.py".into(), "app/cart.py".into(), "Cart".into())],
            mains: HashSet::from(["app/main.py".to_string()]),
            ..Facts::default()
        };
        let read_through = |f: &str| if f.ends_with("cart.py") { 3 } else { 0 };
        let (stops, uses) = of_files(&files, &facts, &[], &read_through, &|_| None);
        let names: Vec<&str> = stops.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["main.py", "cart.py"], "the notes are no code");
        assert!(stops[0].entry && stops[0].enter.is_none() && stops[0].total == 0);
        assert_eq!(stops[1].enter, Some(vec![Step::File("app/cart.py".into())]));
        assert_eq!(uses.len(), 1);
        assert_eq!(
            (uses[0].imports, uses[0].calls.as_slice()),
            (1, &["Cart".to_string()][..])
        );
    }

    /// A library is read before the program that times it, which is led
    /// to from it — `src/bin/benchmark.rs`, a main, was where the reading
    /// of a library started. A test that reaches for the cart and for the
    /// money the cart prices with is the cart's alone.
    #[test]
    fn a_benchmark_follows_the_library_it_times() {
        let files: Vec<String> = ["src/lib.rs", "src/bin/benchmark.rs"]
            .into_iter()
            .map(String::from)
            .collect();
        let facts = Facts {
            files: files.clone(),
            imports: vec![("src/bin/benchmark.rs".into(), "src/lib.rs".into())],
            calls: vec![(
                "src/bin/benchmark.rs".into(),
                "src/lib.rs".into(),
                "query".into(),
            )],
            mains: ["src/bin/benchmark.rs".to_string()].into_iter().collect(),
            ..Facts::default()
        };
        let (stops, uses) = of_files(&files, &facts, &[], &|_| 3, &|_| None);
        let names: Vec<&str> = stops.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["lib.rs", "benchmark.rs"]);
        assert_eq!(uses.len(), 1);
        assert_eq!((uses[0].from, uses[0].to), (0, 1));
        assert_eq!(uses[0].calls, ["query"]);
        let map = Map::new("nano".into(), stops, uses, &[]);
        assert_eq!(map.rows, [[0], [1]]);
        assert_eq!(map.order, [0, 1]);
        assert_eq!(map.reading(vec![0, 0], None).next, Some(0));

        for (rel, bench) in [
            ("benches/search.rs", true),
            ("src/bin/benchmark.rs", true),
            ("pkg/query_bench.go", true),
            ("src/bench_utils.py", true),
            ("src/workbench.rs", false),
            ("src/bin/serve.rs", false),
        ] {
            assert_eq!(is_bench_file(rel), bench, "{rel}");
        }

        // cart → money; the test uses both: the cart's.
        let road = |from: usize, to: usize| Edge {
            from,
            to,
            ..Edge::default()
        };
        assert_eq!(subject_roads(&[(2, 0), (2, 1)], &[road(0, 1)]), [(0, 2)]);
        // Two it uses that neither leads to the other: both.
        assert_eq!(subject_roads(&[(2, 0), (2, 1)], &[]), [(0, 2), (1, 2)]);
    }

    /// Two methods of one name are each named with what owns them, as Go
    /// to Symbol lists them; a name the file has once stands alone, its
    /// owner's name not said over on every card.
    #[test]
    fn twins_are_named_with_what_owns_them() {
        let method = |name: &str, full: &str, key: &str, line: usize| Listed {
            name: name.into(),
            full: Some(full.into()),
            kind: "method".into(),
            key: key.into(),
            line,
            depth: 0,
            read_through: true,
            about: None,
            entry: false,
        };
        let symbols = [
            method("begin", "Store::begin", "begin", 10),
            method("finish", "Store::finish", "finish", 20),
            method("begin", "Download::begin", "begin#2", 30),
            // A function of the same name, owned by nothing.
            Listed {
                full: None,
                kind: "function".into(),
                ..method("finish", "", "finish#2", 40)
            },
            method("flush", "Download::flush", "flush", 50),
        ];
        // Store::begin calls Download::begin.
        let (stops, uses) = of_symbols("src/models.rs", &symbols, &[(10, 30)]);
        let names: Vec<&str> = stops.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Store::begin",
                "Store::finish",
                "Download::begin",
                "finish",
                "flush"
            ]
        );
        // The road says what is called by the name its card has.
        assert_eq!(uses.len(), 1);
        assert_eq!(uses[0].calls, ["Download::begin"]);
    }

    /// In a file, a module of tests and what is in it come after the code
    /// — under it on the map and last in the reading order, with no road
    /// for what they call of it — and a name the file has twice is said
    /// with what holds it. A type no road joins is read first, a function
    /// none joins after the rest of the code.
    #[test]
    fn a_files_tests_come_after_its_code() {
        let listed = |name: &str, kind: &str, key: &str, line: usize, depth: usize| Listed {
            name: name.into(),
            full: None,
            kind: kind.into(),
            key: key.into(),
            line,
            depth,
            read_through: true,
            about: None,
            entry: false,
        };
        let symbols = [
            listed("tests", "module", "tests", 1, 0),
            listed("it_adds", "function", "it_adds", 2, 1),
            listed("Cart", "class", "Cart", 10, 0),
            listed("total", "method", "Cart.total", 11, 1),
            listed("Order", "class", "Order", 20, 0),
            listed("total", "method", "Order.total", 21, 1),
            listed("new", "function", "new#2", 30, 0),
            listed("Money", "struct", "Money", 40, 0),
        ];
        // The test calls Cart.total; Order.total calls Cart.total.
        let (stops, uses) = of_symbols("src/cart.rs", &symbols, &[(2, 11), (21, 11)]);
        let names: Vec<&str> = stops.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "tests",
                "it_adds",
                "Cart",
                "Cart.total",
                "Order",
                "Order.total",
                "new",
                "Money"
            ]
        );
        let after: Vec<bool> = stops.iter().map(|s| s.after).collect();
        assert_eq!(
            after,
            [true, true, false, false, false, false, false, false]
        );
        assert!(
            !uses
                .iter()
                .any(|e| (e.from, e.to) == (1, 3) || (e.from, e.to) == (3, 1)),
            "no road for a test's call of the code: {uses:?}"
        );
        assert!(uses.iter().any(|e| (e.from, e.to) == (0, 1)), "{uses:?}");
        let map = Map::new("cart.rs".into(), stops, uses, &[]);
        let row_of = |n: usize| map.rows.iter().position(|r| r.contains(&n)).unwrap();
        let code_rows = [2, 3, 4, 5].map(row_of);
        assert!(
            code_rows.iter().all(|&r| r < row_of(0) && r < row_of(1)),
            "{:?}",
            map.rows
        );
        assert!(row_of(0) < row_of(1), "the module over what is in it");
        // A type no road joins is read first, a function none joins after
        // the rest of the code — and both before the tests.
        assert_eq!(map.order.first(), Some(&7), "{:?}", map.order);
        assert!(code_rows.iter().all(|&r| r < row_of(6)), "{:?}", map.rows);
        assert!(row_of(6) < row_of(0), "{:?}", map.rows);
        let last_code = map.order.iter().rposition(|n| [2, 3, 4, 5].contains(n));
        let first_test = map.order.iter().position(|n| [0, 1].contains(n));
        assert!(last_code < first_test, "{:?}", map.order);
    }

    /// A test file comes after the code, a road to it from the code it is
    /// about; a file with nothing to read through is no stop, and what
    /// imported through it leads past it; two files of one name are said
    /// with their folders.
    #[test]
    fn tests_follow_the_code_and_empty_files_are_passed() {
        let files: Vec<String> = [
            "shop/__init__.py",
            "shop/cart.py",
            "shop/util/__init__.py",
            "shop/util/money.py",
            "tests/test_cart.py",
            "web/cart.py",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let import = |a: &str, b: &str| (a.to_string(), b.to_string());
        let facts = Facts {
            files: files.clone(),
            imports: vec![
                import("tests/test_cart.py", "shop/cart.py"),
                import("web/cart.py", "shop/__init__.py"),
                import("shop/__init__.py", "shop/cart.py"),
                import("shop/cart.py", "shop/util/money.py"),
            ],
            calls: vec![(
                "tests/test_cart.py".into(),
                "shop/cart.py".into(),
                "Cart".into(),
            )],
            ..Facts::default()
        };
        let read_through = |f: &str| if f.ends_with("__init__.py") { 0 } else { 2 };
        let (stops, uses) = of_files(&files, &facts, &[], &read_through, &|_| None);
        let names: Vec<&str> = stops.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            ["shop/cart.py", "money.py", "test_cart.py", "web/cart.py"]
        );
        let mut roads: Vec<(&str, &str)> =
            uses.iter().map(|e| (names[e.from], names[e.to])).collect();
        roads.sort_unstable();
        assert_eq!(
            roads,
            [
                ("shop/cart.py", "money.py"),
                ("shop/cart.py", "test_cart.py"),
                ("web/cart.py", "shop/cart.py"),
            ]
        );
        let to_test = uses.iter().find(|e| names[e.to] == "test_cart.py").unwrap();
        assert_eq!(to_test.calls, ["Cart"], "what the test calls of the code");
        let after: Vec<bool> = stops.iter().map(|s| s.after).collect();
        assert_eq!(after, [false, false, true, false]);
        let map = Map::new("shop".into(), stops, uses, &[]);
        assert_eq!(map.order.last(), Some(&2), "the test is read last");
    }

    /// A test that imports the code through a package's empty `__init__`
    /// (`from shop import Cart`) has its road from that code, as one that
    /// imports the file itself has; and a name a use calls is counted
    /// once, listed however often.
    #[test]
    fn a_test_through_an_empty_file_keeps_its_road() {
        let files: Vec<String> = ["shop/__init__.py", "shop/cart.py", "tests/test_cart.py"]
            .into_iter()
            .map(String::from)
            .collect();
        let import = |a: &str, b: &str| (a.to_string(), b.to_string());
        let call = |name: &str| {
            (
                "shop/cart.py".to_string(),
                "shop/cart.py".to_string(),
                name.to_string(),
            )
        };
        let facts = Facts {
            files: files.clone(),
            imports: vec![
                import("tests/test_cart.py", "shop/__init__.py"),
                import("shop/__init__.py", "shop/cart.py"),
            ],
            // A file's calls of itself are no use of another.
            calls: vec![call("total"), call("total")],
            ..Facts::default()
        };
        let read_through = |f: &str| if f.ends_with("__init__.py") { 0 } else { 2 };
        let (stops, uses) = of_files(&files, &facts, &[], &read_through, &|_| None);
        let names: Vec<&str> = stops.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["cart.py", "test_cart.py"]);
        let roads: Vec<(&str, &str)> = uses.iter().map(|e| (names[e.from], names[e.to])).collect();
        assert_eq!(roads, [("cart.py", "test_cart.py")]);

        // Ten names called of one file by another, each listed twice:
        // ten counted, eight kept to be said.
        let two: Vec<String> = ["a.py", "b.py"].into_iter().map(String::from).collect();
        let mut calls = Vec::new();
        for _ in 0..2 {
            for k in 0..10 {
                calls.push(("a.py".to_string(), "b.py".to_string(), format!("f{k}")));
            }
        }
        let facts = Facts {
            files: two.clone(),
            calls,
            ..Facts::default()
        };
        let (_, uses) = of_files(&two, &facts, &[], &|_| 1, &|_| None);
        assert_eq!(uses.len(), 1);
        assert_eq!((uses[0].called, uses[0].calls.len()), (10, 8));
    }

    /// A group's stop holds what the group holds: of two parts of one
    /// name, the one the architecture took for it. Every part of that
    /// name was taken, and the other's files were read twice — in the
    /// group's stop and in its own.
    #[test]
    fn a_groups_stop_holds_the_groups_own_parts() {
        let texts: Vec<(&str, &str)> = vec![
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"crates/*\", \"legacy/*\"]\n",
            ),
            ("crates/store/Cargo.toml", "[package]\nname = \"store\"\n"),
            ("crates/store/src/lib.rs", "//! The store.\n"),
            (
                "crates/cache/Cargo.toml",
                "[package]\nname = \"cache\"\n[dependencies]\nstore = { path = \"../store\" }\n",
            ),
            ("crates/cache/src/lib.rs", "//! The cache.\n"),
            ("legacy/store/Cargo.toml", "[package]\nname = \"store\"\n"),
            ("legacy/store/src/lib.rs", "//! The store as it was.\n"),
            (
                "crates/web/Cargo.toml",
                "[package]\nname = \"web\"\n[dependencies]\ncache = { path = \"../cache\" }\n",
            ),
            ("crates/web/src/lib.rs", "//! The web.\n"),
        ];
        let text: HashMap<String, String> = texts
            .iter()
            .map(|(f, t)| (f.to_string(), t.to_string()))
            .collect();
        let files: Vec<&str> = texts.iter().map(|(f, _)| *f).collect();
        let read = |rel: &str| text.get(rel).cloned();
        let arch = architecture::read(&architecture::Inputs {
            files: files.clone(),
            imports: vec![
                (
                    "crates/cache/src/lib.rs".into(),
                    "crates/store/src/lib.rs".into(),
                ),
                (
                    "crates/web/src/lib.rs".into(),
                    "crates/cache/src/lib.rs".into(),
                ),
            ],
            externals: Vec::new(),
            read: &read,
            summaries: HashMap::new(),
            mains: Default::default(),
            texts: HashMap::new(),
        });
        let frame = Frame::new(arch, &files);
        let twins: Vec<usize> = (0..frame.arch.components.len())
            .filter(|&c| frame.arch.components[c].name == "store")
            .collect();
        assert_eq!(twins.len(), 2, "{:?}", frame.arch.components);
        let groups = vec![(
            "Storage".to_string(),
            vec!["store".to_string(), "cache".to_string()],
        )];
        let level = archlevel::system("demo", &frame, &groups);
        let (stops, _) = of_level(&level, &frame, &[], &|_| 1);
        // What going into the group shows.
        let inside = archlevel::group(&frame, &groups, "Storage").expect("the group");
        let mut members: Vec<&str> = inside
            .in_band(Band::Inside)
            .into_iter()
            .map(|n| inside.nodes[n].rel.as_str())
            .collect();
        members.sort_unstable();
        let storage = stops.iter().find(|s| s.name == "Storage").expect("a stop");
        let mut held: Vec<&str> = storage
            .files
            .iter()
            .filter_map(|f| f.strip_suffix("/src/lib.rs"))
            .collect();
        held.sort_unstable();
        assert_eq!(held, members, "{stops:?}");
        // No file is two stops'.
        let mut seen: HashSet<&str> = HashSet::new();
        for stop in &stops {
            for file in &stop.files {
                assert!(seen.insert(file), "{file} twice: {stops:?}");
            }
        }
        assert!(
            ["crates/store/src/lib.rs", "legacy/store/src/lib.rs"]
                .iter()
                .all(|f| seen.contains(f)),
            "each store is read once: {stops:?}"
        );
    }

    /// Of two symbols that start on one line, what is called there is the
    /// one that can be called.
    #[test]
    fn a_call_on_a_shared_line_is_the_callable_ones() {
        let listed = |name: &str, kind: &str, line: usize, depth: usize| Listed {
            name: name.into(),
            full: None,
            kind: kind.into(),
            key: name.into(),
            line,
            depth,
            read_through: true,
            about: None,
            entry: false,
        };
        let symbols = [
            listed("Cart", "class", 1, 0),
            listed("total", "method", 1, 1),
            listed("checkout", "function", 5, 0),
        ];
        // checkout calls what starts on line 1.
        let (stops, uses) = of_symbols("cart.py", &symbols, &[(5, 1)]);
        let names: Vec<&str> = stops.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Cart", "total", "checkout"]);
        assert!(
            uses.iter().any(|e| (e.from, e.to) == (2, 1)),
            "to the method, not its class: {uses:?}"
        );
        assert!(!uses.iter().any(|e| (e.from, e.to) == (2, 0)), "{uses:?}");
    }

    /// The stops of `names`, each a file of its name, and what each is to
    /// who reads them: its place, its part, whether it is a document.
    fn book(
        names: &[(&str, Option<usize>, &str, bool)],
    ) -> (Vec<Stop>, HashMap<String, architecture::Text>) {
        let stops = names.iter().map(|(name, ..)| {
            let mut stop = stop(name, 2);
            stop.kind = Kind::File;
            stop.rel = name.to_string();
            stop.held = vec![name.to_string()];
            stop
        });
        let texts = names.iter().map(|(name, place, part, document)| {
            let text = architecture::Text {
                place: *place,
                part: part.to_string(),
                document: *document,
                ..architecture::Text::default()
            };
            (name.to_string(), text)
        });
        (stops.collect(), texts.collect())
    }

    fn takes(from: usize, to: usize) -> Edge {
        Edge {
            from,
            to,
            imports: 1,
            ..Edge::default()
        }
    }

    fn cites(from: usize, to: usize) -> Edge {
        Edge {
            aside: true,
            calls: vec!["thm:main".into()],
            ..uses(from, to, 1)
        }
    }

    /// The names of `map`'s stops, by stage.
    fn staged(map: &Map) -> Vec<Vec<&str>> {
        let named = |stage: &Stage| {
            stage
                .stops
                .iter()
                .map(|&i| map.stops[i].name.as_str())
                .collect()
        };
        map.stages.iter().map(named).collect()
    }

    /// The roads of `map` drawn at rest, by their stops' names.
    fn at_rest(map: &Map) -> Vec<(&str, &str)> {
        let drawn = map.roads.iter().filter(|e| !e.aside);
        let name = |i: usize| map.stops[i].name.as_str();
        drawn.map(|e| (name(e.from), name(e.to))).collect()
    }

    /// A book is read in the order it is written: each chapter leads to the
    /// next, whichever file takes them in and whatever they cite, and what
    /// sets the book comes after it all, with no road to it.
    #[test]
    fn a_books_chapters_lead_each_to_the_next() {
        let (stops, texts) = book(&[
            ("macros.tex", None, "", false),
            ("sets.tex", Some(2), "", false),
            ("main.tex", Some(0), "", true),
            ("logic.tex", Some(1), "", false),
        ]);
        let mut uses = vec![
            takes(2, 1),
            takes(2, 3),
            takes(2, 0),
            takes(1, 0),
            cites(1, 3),
        ];
        let written = as_written(&stops, &mut uses, &texts).expect("a text");
        assert_eq!(written.begins, ["main.tex"]);
        assert!(
            uses.iter().all(|e| e.to != 0),
            "the macros are no place to read on at"
        );
        let map = Map::new("book".into(), stops, uses, &[]);
        let map = map.by_order(&written.stages, &written.begins);
        assert_eq!(
            staged(&map),
            [
                vec!["main.tex", "logic.tex", "sets.tex"],
                vec!["macros.tex"]
            ]
        );
        assert_eq!(
            at_rest(&map),
            [("main.tex", "logic.tex"), ("logic.tex", "sets.tex")]
        );
        assert_eq!(map.drawn, Drawn::InOrder);
        // What it takes in further on, and only there, is a road besides.
        assert!(
            map.roads
                .iter()
                .any(|e| e.aside && e.from == 2 && e.to == 1)
        );
        assert_eq!(map.leads_to(2), [3, 1], "the next first");
        // Read on from where the reader is, down the book.
        let reading = map.reading(vec![0, 0, 2, 0], None);
        assert_eq!(reading.next, Some(3));
    }

    /// Nothing before a document leads to it; those of one file each stand
    /// together, after the book.
    #[test]
    fn a_document_begins_a_way_of_its_own() {
        let (stops, texts) = book(&[
            ("main.tex", Some(0), "", true),
            ("logic.tex", Some(1), "", false),
            ("errata.tex", Some(2), "", true),
            ("solutions.tex", Some(3), "", true),
        ]);
        let mut uses = vec![takes(0, 1), cites(2, 1)];
        let written = as_written(&stops, &mut uses, &texts).expect("a text");
        let map = Map::new("book".into(), stops, uses, &[]);
        let map = map.by_order(&written.stages, &written.begins);
        assert_eq!(
            staged(&map),
            [
                vec!["main.tex", "logic.tex"],
                vec!["errata.tex", "solutions.tex"]
            ]
        );
        assert_eq!(at_rest(&map), [("main.tex", "logic.tex")]);
    }

    /// A book's parts head its chapters where it has two of several; one
    /// part has no name in its own map.
    #[test]
    fn a_books_parts_are_its_stages() {
        let chapters = [
            ("main.tex", Some(0), "", true),
            ("types.tex", Some(1), "Foundations", false),
            ("sets.tex", Some(2), "Foundations", false),
            ("reals.tex", Some(3), "Mathematics", false),
            ("spaces.tex", Some(4), "Mathematics", false),
        ];
        let stages = |names: &[(&str, Option<usize>, &str, bool)]| {
            let (stops, texts) = book(names);
            let written = as_written(&stops, &mut Vec::new(), &texts).expect("a text");
            let of = written
                .stages
                .into_iter()
                .map(|(name, stops)| (name, stops.len()));
            of.collect::<Vec<_>>()
        };
        let named = |name: &str, many: usize| (name.to_string(), many);
        assert_eq!(
            stages(&chapters),
            [
                named("", 1),
                named("Foundations", 2),
                named("Mathematics", 2)
            ]
        );
        assert_eq!(stages(&chapters[1..3]), [named("", 2)]);
        // Code is read as its roads lead, every one of them.
        let (stops, _) = book(&chapters);
        let mut roads = vec![takes(0, 1), takes(1, 2)];
        assert_eq!(as_written(&stops, &mut roads, &HashMap::new()), None);
        assert_eq!(roads.len(), 2);
    }

    /// A chapter is read a section after another: a road from each section
    /// to the next, and from each statement to the next in it. What a proof
    /// cites is a road besides.
    #[test]
    fn a_chapters_sections_are_its_rows() {
        let listed = |name: &str, kind: &str, line: usize, depth: usize| Listed {
            name: name.to_string(),
            full: Some(format!("Types.{name}")),
            kind: kind.to_string(),
            key: name.to_string(),
            line,
            depth,
            read_through: true,
            about: None,
            entry: false,
        };
        let all = [
            listed("Types", "heading", 1, 0),
            listed("Functions", "heading", 3, 1),
            listed("Function", "definition", 4, 2),
            listed("Unique", "theorem", 8, 2),
            listed("Pairs", "heading", 12, 1),
            listed("Pair", "definition", 13, 2),
        ];
        let (stops, uses) = of_symbols("types.tex", &all, &[(8, 4), (13, 4)]);
        let route = as_written_in(&stops, &all);
        let map = Map::new("types.tex".into(), stops, uses, &[]).by_sections(&route);
        assert_eq!(
            staged(&map),
            [
                vec!["Types"],
                vec!["Functions", "Function", "Unique"],
                vec!["Pairs", "Pair"]
            ]
        );
        assert_eq!(
            at_rest(&map),
            [
                ("Types", "Functions"),
                ("Functions", "Pairs"),
                ("Functions", "Function"),
                ("Function", "Unique"),
                ("Pairs", "Pair"),
            ]
        );
        assert!(
            map.roads.iter().any(|e| e.aside),
            "the citation: {:?}",
            map.roads
        );
        assert_eq!(map.drawn, Drawn::BySections);
    }
}
