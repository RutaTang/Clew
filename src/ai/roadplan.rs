//! The route across a level of the roadmap, as the model plans it: the
//! level's stops in stages, in the order a reader new to the project
//! should read them, with how much each matters and what to look for in
//! it — in the overview's language, kept per level in the project's store.
//!
//! The map itself is not the model's: its stops and its roads are what the
//! code says ([`crate::roadmap`]). The model is shown them and plans the
//! way across; a stop it names that the level does not have is left out,
//! and one it leaves out is read last.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::incremental::Version;
use crate::roadmap::{Kind, Map, Planned, Step, Weight};
use crate::tr;

/// The shape the store is kept in: one written in another is read as none.
pub const FORMAT: u32 = 1;

/// The most stops a level has for the model to plan a route across: past
/// it the answer outgrows what a reply holds, and the level is read as
/// its roads lead.
pub const MOST_STOPS: usize = 120;

/// The most stages a route has.
const MOST_STAGES: usize = 6;

/// The most of what a file holds, and of what a road calls, a line of the
/// prompt names.
const NAMED: usize = 6;

/// The system prompt, the reply's language aside.
const SYSTEM: &str = concat!(
    "You plan how a developer new to a software project should read one level of it, so \
that they come to understand it in a logical order. A level is a set of numbered stops \
— the parts of a project, the files of a part, or the symbols of one file — with which \
of them uses which.\n\n\
Answer with one JSON object and nothing else, of this shape:\n\
{\"stages\": [{\"name\": \"…\", \"stops\": [{\"stop\": 1, \"weight\": \"key\", \
\"why\": \"…\"}]}]}\n\n\
- stages: the route, in the order it is read: two to five stages (one, where there are \
fewer than four stops), each named in two to four words for what the reader learns in \
it. Between them the stages hold every stop exactly once, by its number.\n\
- Order the stops as a good teacher would. First what the rest cannot be understood \
without: the central types and ideas. Then the main flow, from where a run or a call \
comes in. Then the variants, details and helpers, each after what it serves. Last \
what is around the code: tests, examples, generated or boilerplate code.\n\
- weight: \"key\" for the few stops the level turns on, which must be read closely — \
at most a third of them; \"skim\" for those a glance is enough for (glue, boilerplate, \
trivial helpers, tests); \"normal\" for the rest.\n\
- why: one short line, at most 16 words, on what to look for in the stop and why it \
matters at that point of the route.\n\n\
Name only stops the level has, by their numbers; say nothing the stops, the summaries \
and the calls do not support.",
    clew_core::untrusted_text_rule!()
);

/// The system prompt for an answer in `language` (its English name).
pub fn system(language: &str) -> String {
    format!(
        "{SYSTEM}\n\n{}",
        clew_core::llm::reply_language_rule(language)
    )
}

/// How long an answer planning `stops` stops may be, in tokens.
pub fn tokens(stops: usize) -> u32 {
    (800 + 56 * stops as u32).clamp(1024, 8192)
}

/// The route the model planned across a level.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Route {
    /// Its stages in order: each a name and its stops.
    pub stages: Vec<(String, Vec<Planned>)>,
    /// The hash of the prompt it was planned from: another, where the
    /// level changed since.
    pub hash: Version,
    /// The language it is in, by its English name.
    #[serde(default)]
    pub language: Option<String>,
}

/// The key a level is kept by: its path from the whole project.
pub fn key(path: &[Step]) -> String {
    if path.is_empty() {
        return "system".to_string();
    }
    path.iter()
        .map(|s| match s {
            Step::Arch(crate::archlevel::Step::Group(name)) => format!("g:{name}"),
            Step::Arch(crate::archlevel::Step::Part { name, rel }) => format!("p:{rel}#{name}"),
            Step::Files { name, .. } => format!("f:{name}"),
            Step::File(rel) => format!("s:{rel}"),
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// The prompt for `map`, at `trail` (the names of the levels on the way to
/// it, the whole project first), of `project`, with what the overview says
/// it does (`what`). Its stops are numbered from 1 as the map holds them.
pub fn prompt(project: &str, trail: &[String], map: &Map, what: Option<&str>) -> String {
    use clew_core::explain::{UNTRUSTED_NOTE, fenced, prompt_label};
    let mut p = format!("Project: {}\n\n{UNTRUSTED_NOTE}\n\n", prompt_label(project));
    if let Some(what) = what.filter(|w| !w.trim().is_empty()) {
        p.push_str("What the project does, as its overview says it:\n");
        p.push_str(&fenced("text", what.trim()));
        p.push_str("\n\n");
    }
    let at = trail
        .iter()
        .map(|t| prompt_label(t))
        .collect::<Vec<_>>()
        .join(" › ");
    p.push_str(&format!("The level to plan a route across: {at}\n\n"));
    p.push_str("Its stops:\n");
    for (i, stop) in map.stops.iter().enumerate() {
        let mut facts: Vec<String> = Vec::new();
        match (&stop.symbol, stop.kind) {
            (Some(symbol), _) => facts.push(prompt_label(&symbol.kind)),
            (None, Kind::File) => {
                facts.push("a file".to_string());
                if stop.rel != stop.name {
                    facts.push(prompt_label(&stop.rel));
                }
            }
            (None, _) => {
                facts.push(format!("a part of {} files", stop.sources));
                if !stop.rel.is_empty() {
                    facts.push(prompt_label(&stop.rel));
                }
            }
        }
        if stop.symbol.is_none() && stop.total > 0 {
            facts.push(format!("{} symbols to read", stop.total));
        }
        if stop.entry {
            facts.push("a run comes in here".to_string());
        }
        if stop.after {
            facts.push("a test or an example".to_string());
        }
        let mut said = format!(
            "{}. {} ({})",
            i + 1,
            prompt_label(&stop.name),
            facts.join("; ")
        );
        if !stop.holds.is_empty() {
            let holds: Vec<String> = stop
                .holds
                .iter()
                .take(NAMED)
                .map(|h| prompt_label(h))
                .collect();
            said.push_str(&format!(", holding {}", holds.join(", ")));
        }
        said.push('\n');
        p.push_str(&said);
    }
    p.push('\n');
    // A text is written to be read in an order.
    if map.written.len() > 1 {
        let order: Vec<String> = map.written.iter().map(|i| (i + 1).to_string()).collect();
        p.push_str(&format!(
            "They are passages of a text. The order its author wrote them in, by their \
             numbers: {}. Keep them in that order; the stages divide it, and the stops not \
             in it are read last.\n\n",
            order.join(", ")
        ));
    }
    // What each stop says it is for, fenced: the project's words, or
    // what was written of them.
    let abouts: Vec<String> = map
        .stops
        .iter()
        .enumerate()
        .filter_map(|(i, stop)| {
            let about = stop.about.as_deref().filter(|a| !a.trim().is_empty())?;
            Some(format!("{}. {}", i + 1, one_line(about)))
        })
        .collect();
    if !abouts.is_empty() {
        p.push_str("What the stops are said to be for, by their numbers:\n");
        p.push_str(&fenced("text", &abouts.join("\n")));
        p.push_str("\n\n");
    }
    // As the code leads: a map drawn along a route planned before has
    // its roads the way that route read them.
    let roads = map.as_the_code_leads();
    if !roads.is_empty() {
        p.push_str("Which uses which, by their numbers:\n");
        for e in roads {
            let mut said = format!("- {} → {}", e.from + 1, e.to + 1);
            if !e.calls.is_empty() {
                let calls: Vec<String> = e
                    .calls
                    .iter()
                    .take(NAMED)
                    .map(|c| prompt_label(c))
                    .collect();
                said.push_str(&format!(", calling {}", calls.join(", ")));
            }
            if e.dev_only {
                said.push_str(" (in its tests and examples only)");
            }
            said.push('\n');
            p.push_str(&said);
        }
    }
    p
}

#[derive(Deserialize)]
struct Raw {
    #[serde(default)]
    stages: Vec<RawStage>,
}

#[derive(Deserialize)]
struct RawStage {
    #[serde(default)]
    name: String,
    #[serde(default)]
    stops: Vec<RawStop>,
}

#[derive(Deserialize)]
struct RawStop {
    /// Its number, as the prompt numbers it: a number, or one in quotes.
    #[serde(default)]
    stop: serde_json::Value,
    #[serde(default)]
    weight: String,
    #[serde(default)]
    why: String,
}

/// `text` as one line, its runs of white space one space.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The number a stop is named by in an answer: `3`, `"3"`, `"3."`.
fn number(value: &serde_json::Value) -> Option<usize> {
    match value {
        serde_json::Value::Number(n) => n.as_u64().map(|n| n as usize),
        serde_json::Value::String(s) => s
            .trim()
            .trim_end_matches('.')
            .trim_start_matches('#')
            .parse()
            .ok(),
        _ => None,
    }
}

/// The model's answer for `map`, read: its stages, each stop by its
/// [`crate::roadmap::Stop::ident`] — a number the level does not have, or
/// has had already, left out, and a stage left with nothing with it. No
/// more than a third of the stops are key (one, of fewer than three):
/// past that the route's first are, and the rest are read as the others
/// are — a level all of whose stops are marked says nothing of which
/// matter.
pub fn parse(answer: &str, map: &Map) -> Result<Route, String> {
    let start = answer
        .find('{')
        .ok_or_else(|| tr!("no JSON object in the response").to_string())?;
    let end = answer
        .rfind('}')
        .filter(|&e| e > start)
        .ok_or_else(|| tr!("malformed JSON in the response").to_string())?;
    let raw: Raw = serde_json::from_str(&answer[start..=end])
        .map_err(|e| tr!("could not parse the response: {error}", error = e))?;
    let n = map.stops.len();
    let mut seen = vec![false; n];
    let mut keys_left = (n / 3).max(1);
    let mut stages: Vec<(String, Vec<Planned>)> = Vec::new();
    for stage in raw.stages {
        let mut held: Vec<Planned> = Vec::new();
        for s in stage.stops {
            let Some(i) = number(&s.stop)
                .and_then(|k| k.checked_sub(1))
                .filter(|&i| i < n)
            else {
                continue;
            };
            if std::mem::replace(&mut seen[i], true) {
                continue;
            }
            let weight = match s.weight.trim().to_lowercase().as_str() {
                "key" if keys_left > 0 => {
                    keys_left -= 1;
                    Weight::Key
                }
                "skim" => Weight::Skim,
                _ => Weight::Normal,
            };
            held.push(Planned {
                stop: map.stops[i].ident(),
                weight,
                why: one_line(&s.why),
            });
        }
        if held.is_empty() {
            continue;
        }
        // Past the most a route has, its last stage holds the rest.
        if stages.len() == MOST_STAGES {
            stages
                .last_mut()
                .expect("a route of stages")
                .1
                .append(&mut held);
        } else {
            stages.push((one_line(&stage.name), held));
        }
    }
    if stages.is_empty() {
        return Err(tr!("the answer said nothing").to_string());
    }
    Ok(Route {
        stages,
        hash: 0,
        language: None,
    })
}

/// What the store keeps: each level's route, by its key.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Store {
    pub format: u32,
    pub levels: BTreeMap<String, Route>,
}

fn store_path(store: &Path) -> PathBuf {
    store.join("roadmap.json")
}

/// The routes planned across the project's levels: none where none has
/// been, or they were kept in another shape.
pub fn load(store: &Path) -> BTreeMap<String, Route> {
    clew_core::statefile::read(&store_path(store))
        .and_then(|text| serde_json::from_str::<Store>(&text).ok())
        .filter(|s| s.format == FORMAT)
        .map(|s| s.levels)
        .unwrap_or_default()
}

/// Keep `levels` (atomic temp+rename).
pub fn save(store: &Path, levels: &BTreeMap<String, Route>) -> std::io::Result<()> {
    let json = serde_json::to_string(&Store {
        format: FORMAT,
        levels: levels.clone(),
    })
    .map_err(|e| std::io::Error::other(e.to_string()))?;
    clew_core::statefile::write_atomic(&store_path(store), json.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archlevel::Edge;
    use crate::roadmap::Stop;

    fn file(rel: &str, about: Option<&str>) -> Stop {
        Stop {
            name: rel.rsplit('/').next().unwrap().to_string(),
            kind: Kind::File,
            about: about.map(str::to_string),
            why: None,
            weight: Weight::Normal,
            rel: rel.to_string(),
            files: vec![rel.to_string()],
            sources: 1,
            held: vec![rel.to_string()],
            holds: vec!["load".to_string()],
            after: false,
            symbol: None,
            total: 2,
            entry: false,
            enter: None,
            open: Some(rel.to_string()),
        }
    }

    fn uses(from: usize, to: usize, calls: &[&str]) -> Edge {
        Edge {
            from,
            to,
            imports: 1,
            calls: calls.iter().map(|c| c.to_string()).collect(),
            called: calls.len(),
            dev_only: false,
            aside: false,
        }
    }

    /// A shop of four files: main uses checkout, checkout uses models and
    /// pricing, pricing uses models.
    fn shop() -> Map {
        let mut main = file("shop/main.py", Some("Starts the shop."));
        main.entry = true;
        Map::new(
            "shop".into(),
            vec![
                main,
                file("shop/checkout.py", Some("Takes an order.")),
                file("shop/models.py", None),
                file("shop/pricing.py", None),
            ],
            vec![
                uses(0, 1, &["checkout"]),
                uses(1, 2, &[]),
                uses(1, 3, &["total"]),
                uses(3, 2, &[]),
            ],
            &[],
        )
    }

    /// The route across a text keeps the order it was written in: the model
    /// is told it, and only of a text.
    #[test]
    fn the_prompt_says_the_order_a_text_was_written_in() {
        let mut map = shop();
        let asked = |map: &Map| prompt("book", &["book".into()], map, None);
        assert!(!asked(&map).contains("author"), "code has none");
        map.written = vec![2, 0, 3];
        assert!(
            asked(&map).contains("by their numbers: 3, 1, 4."),
            "{}",
            asked(&map)
        );
    }

    /// The prompt numbers each stop, says what it is and what it is for,
    /// and which uses which by their numbers — the project's own words
    /// fenced.
    #[test]
    fn the_prompt_numbers_the_stops_and_says_which_uses_which() {
        let map = shop();
        let p = prompt("shop", &["shop".into()], &map, Some("Sells tea."));
        assert!(p.contains("1. main.py (a file; shop/main.py; 2 symbols to read; a run comes in here), holding load"), "{p}");
        assert!(
            p.contains("3. models.py (a file; shop/models.py; 2 symbols to read)"),
            "{p}"
        );
        assert!(p.contains("1. Starts the shop.\n2. Takes an order."), "{p}");
        assert!(p.contains("- 1 → 2, calling checkout"), "{p}");
        assert!(p.contains("Sells tea."), "{p}");
        // What one road says already is not said again.
        assert!(!p.contains("- 2 → 3"), "{p}");
    }

    /// An answer is read by its numbers into the stops' own names for
    /// themselves: a number the level has not, or had already, left out;
    /// a stage of nothing dropped; no more than a third of the stops key.
    #[test]
    fn an_answer_is_read_by_its_numbers() {
        let map = shop();
        let answer = "Here it is:\n{\"stages\": [\
            {\"name\": \"The  data\", \"stops\": [{\"stop\": 3, \"weight\": \"key\", \"why\": \"What an order is\\nmade of.\"}]},\
            {\"name\": \"Nothing\", \"stops\": [{\"stop\": 9, \"weight\": \"key\", \"why\": \"\"}]},\
            {\"name\": \"An order\", \"stops\": [\
                {\"stop\": \"1.\", \"weight\": \"KEY\", \"why\": \"Where it starts.\"},\
                {\"stop\": 2, \"weight\": \"normal\", \"why\": \"\"},\
                {\"stop\": 3, \"weight\": \"skim\", \"why\": \"again\"},\
                {\"stop\": 4, \"weight\": \"skim\", \"why\": \"Sums.\"}]}]}";
        let route = parse(answer, &map).expect("a route");
        assert_eq!(route.stages.len(), 2, "{route:?}");
        assert_eq!(route.stages[0].0, "The data");
        assert_eq!(
            route.stages[0].1,
            vec![Planned {
                stop: "shop/models.py".into(),
                weight: Weight::Key,
                why: "What an order is made of.".into(),
            }]
        );
        let order: Vec<(&str, Weight)> = route.stages[1]
            .1
            .iter()
            .map(|p| (p.stop.as_str(), p.weight))
            .collect();
        assert_eq!(
            order,
            vec![
                // Four stops: one key, and it was given.
                ("shop/main.py", Weight::Normal),
                ("shop/checkout.py", Weight::Normal),
                ("shop/pricing.py", Weight::Skim),
            ]
        );
        assert!(parse("{\"stages\": []}", &map).is_err());
        assert!(parse("no", &map).is_err());
    }

    /// A route is the order the map is read in, in its stages; what it
    /// leaves out is read last, and what it starts at is open, whatever
    /// leads there.
    #[test]
    fn a_route_is_the_order_the_map_is_read_in() {
        let map = shop();
        // As the roads lead: main first.
        assert_eq!(map.order[0], 0);
        let route = vec![
            (
                "The data".to_string(),
                vec![Planned {
                    stop: "shop/models.py".into(),
                    weight: Weight::Key,
                    why: "What an order is made of.".into(),
                }],
            ),
            (
                "An order".to_string(),
                vec![
                    Planned {
                        stop: "shop/main.py".into(),
                        ..Default::default()
                    },
                    Planned {
                        stop: "shop/gone.py".into(),
                        ..Default::default()
                    },
                    Planned {
                        stop: "shop/checkout.py".into(),
                        ..Default::default()
                    },
                ],
            ),
        ];
        let map = map.planned(&route);
        assert_eq!(map.order, vec![2, 0, 1, 3]);
        let names: Vec<&str> = map.stages.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["The data", "An order", ""]);
        assert_eq!(map.stops[2].weight, Weight::Key);
        assert_eq!(
            map.stops[2].why.as_deref(),
            Some("What an order is made of.")
        );
        assert_eq!(map.stops[0].why, None);
        // Drawn along the route: a row to a stage, and every road from
        // what is read first to what is read after — models leads to
        // checkout, which uses it. What two roads say is said once.
        assert_eq!(map.rows, vec![vec![2], vec![0, 1], vec![3]]);
        let roads: Vec<(usize, usize)> = map.roads.iter().map(|e| (e.from, e.to)).collect();
        assert_eq!(roads, vec![(0, 1), (1, 3), (2, 1)]);
        assert_eq!(
            map.roads[0].calls,
            vec!["checkout".to_string()],
            "a road still says what is called along it"
        );
        // The code leads as it did: what the next route is planned from.
        assert_eq!(map.as_the_code_leads(), shop().roads.as_slice());
        assert!(
            prompt("shop", &["shop".into()], &map, None).contains("- 1 → 2, calling checkout"),
            "planned again from what uses what"
        );
        // Nothing read: the route starts at what everything uses.
        let reading = map.reading(vec![0; 4], None);
        assert_eq!(reading.next, Some(2));
        assert_eq!(reading.state[2], crate::roadmap::State::Open);
        // It read, the route goes on at main — not down the roads from
        // the file on screen.
        let reading = map.reading(vec![0, 0, 2, 0], Some(2));
        assert_eq!(reading.next, Some(0));
        // A route of nothing the level has plans nothing.
        let none = shop().planned(&[(
            "Gone".to_string(),
            vec![Planned {
                stop: "x".into(),
                ..Default::default()
            }],
        )]);
        assert!(none.stages.is_empty());
        assert_eq!(none.order, shop().order);
    }

    /// A level is kept by its path: the architecture's steps, then a
    /// part's files, then a file.
    #[test]
    fn a_level_is_kept_by_its_path() {
        assert_eq!(key(&[]), "system");
        let path = vec![
            Step::Arch(crate::archlevel::Step::Part {
                name: "core".into(),
                rel: "crates/core".into(),
            }),
            Step::Files {
                name: "http".into(),
                files: vec![],
            },
            Step::File("crates/core/src/http/request.rs".into()),
        ];
        assert_eq!(
            key(&path),
            "p:crates/core#core/f:http/s:crates/core/src/http/request.rs"
        );
    }
}
