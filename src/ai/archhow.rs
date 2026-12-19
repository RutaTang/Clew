//! How a level of the architecture works, as the model writes it: a few
//! short paragraphs on what it is for and how a run moves through it, its
//! main path through its parts in order, and a line on each part — in the
//! overview's language, kept per level in the project's store.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::archlevel::{Band, Level, Step, What};
use crate::incremental::Version;
use crate::tr;

/// The shape the store is kept in: one written in another is read as none.
pub const FORMAT: u32 = 1;

/// The most steps a level's main path has.
const MOST_STEPS: usize = 6;

/// The system prompt, the reply's language aside.
const SYSTEM: &str = concat!(
    "You explain how one part of a software project works, to a developer new to it, \
from a diagram of it: the parts inside its boundary, those that use it from outside \
(above the boundary), and those it uses (below it), with who uses whom and what each \
calls of the other.\n\n\
Answer with one JSON object and nothing else, of this shape:\n\
{\"how\": \"…\", \"path\": [{\"part\": \"…\", \"does\": \"…\"}], \
\"abouts\": [{\"name\": \"…\", \"about\": \"…\"}], \"key\": [\"…\"]}\n\n\
- how: two or three short paragraphs, separated by a blank line, at most 120 words in \
all, plain text with no Markdown: what this part of the project is for; how a request, \
a call or a run moves through its parts; and where its boundary is — what comes in from \
above it and what it relies on below.\n\
- path: the main path through it, in the order a run goes: two to six of the parts \
inside its boundary, each named exactly as the diagram names it, with what it does \
there in a few words (at most 8).\n\
- abouts: one for each part inside the boundary, named exactly as the diagram names it: \
what it is for, in one short line (at most 12 words).\n\
- key: the names of the parts inside the boundary that the rest turns on — those a \
reader must understand to understand the others: one to three of them and at most a \
third of the parts, each named exactly as the diagram names it; none, where no part \
stands out.\n\n\
Name only parts the diagram names; say nothing the diagram and the summaries do not \
support.",
    clew_core::untrusted_text_rule!()
);

/// The system prompt for an answer in `language` (its English name).
pub fn system(language: &str) -> String {
    format!(
        "{SYSTEM}\n\n{}",
        clew_core::llm::reply_language_rule(language)
    )
}

/// What the model wrote of a level.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Written {
    /// Its paragraphs.
    pub how: Vec<String>,
    /// Its main path: each part, by its name, and what it does there.
    pub path: Vec<(String, String)>,
    /// What each part is for, by its name.
    pub abouts: Vec<(String, String)>,
    /// The parts the level turns on, by their names; `None`: written
    /// before the model was asked which.
    #[serde(default)]
    pub key: Option<Vec<String>>,
    /// The hash of the prompt it was written from: another, where the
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
            Step::Group(name) => format!("g:{name}"),
            Step::Part { name, rel } => format!("p:{rel}#{name}"),
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// The name a box is given in the prompt and the answer: its own, or, for
/// those that have none, what it is.
pub fn node_name(level: &Level, n: usize) -> String {
    let node = &level.nodes[n];
    match &node.what {
        What::Outside { program } => match (level.is_of_texts(), program) {
            (false, true) => "(the people who run it)".to_string(),
            (false, false) => "(code that uses it)".to_string(),
            (true, true) => "(the people who read it)".to_string(),
            (true, false) => "(the documents that use it)".to_string(),
        },
        What::More(k) => format!("({k} more)"),
        _ => node.name.clone(),
    }
}

/// The prompt for `level`, at `trail` (the names of the levels on the way
/// to it, the whole project first), of `project`, with what the overview
/// says it does (`what`).
pub fn prompt(project: &str, trail: &[String], level: &Level, what: Option<&str>) -> String {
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
    p.push_str(&format!("The level explained: {at}\n\n"));
    let line = |n: usize| -> String {
        let node = &level.nodes[n];
        let mut said = format!("- {}", prompt_label(&node_name(level, n)));
        let mut facts: Vec<String> = Vec::new();
        if let What::Group(members) = &node.what {
            facts.push(format!(
                "a group of {}",
                members
                    .iter()
                    .map(|m| prompt_label(m))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if let Some(role) = node.role() {
            facts.push(role.word().to_string());
        }
        if !node.rel.is_empty() {
            facts.push(prompt_label(&node.rel));
        }
        if node.files > 0 {
            facts.push(format!("{} files", node.files));
        }
        if node.what == What::Library {
            facts.push("a library".to_string());
        }
        if !facts.is_empty() {
            said.push_str(&format!(" ({})", facts.join("; ")));
        }
        said.push('\n');
        said
    };
    for (band, head) in [
        (Band::Inside, "Inside its boundary, its parts:"),
        (Band::Above, "Above it, what uses it:"),
        (Band::Below, "Below it, what it uses:"),
    ] {
        let of = level.in_band(band);
        if of.is_empty() {
            continue;
        }
        p.push_str(head);
        p.push('\n');
        for n in of {
            p.push_str(&line(n));
        }
        p.push('\n');
    }
    // What each part says it is for, fenced: the project's words.
    let abouts: Vec<String> = level
        .in_band(Band::Inside)
        .into_iter()
        .filter_map(|n| {
            let about = level.nodes[n].about.as_deref()?;
            Some(format!("{}: {}", level.nodes[n].name, about))
        })
        .collect();
    if !abouts.is_empty() {
        p.push_str("What the parts say they are for (the project's own words):\n");
        p.push_str(&fenced("text", &abouts.join("\n")));
        p.push_str("\n\n");
    }
    if !level.edges.is_empty() {
        p.push_str("Who uses whom:\n");
        for e in &level.edges {
            let mut said = format!(
                "- {} → {}",
                prompt_label(&node_name(level, e.from)),
                prompt_label(&node_name(level, e.to))
            );
            if !e.calls.is_empty() {
                let calls: Vec<String> = e.calls.iter().map(|c| prompt_label(c)).collect();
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
    how: String,
    #[serde(default)]
    path: Vec<RawStep>,
    #[serde(default)]
    abouts: Vec<RawAbout>,
    /// Names, as an array of strings; anything else is read as none.
    #[serde(default)]
    key: serde_json::Value,
}

#[derive(Deserialize)]
struct RawStep {
    #[serde(default)]
    part: String,
    #[serde(default)]
    does: String,
}

#[derive(Deserialize)]
struct RawAbout {
    #[serde(default)]
    name: String,
    #[serde(default)]
    about: String,
}

/// A name as compared: its case, its `-`/`_` and the space round it set
/// aside.
fn same(name: &str) -> String {
    name.trim().to_lowercase().replace('_', "-")
}

/// `text` as one line, its runs of white space one space.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The model's answer for `level`, read: its paragraphs, and its path and
/// lines on the parts inside the boundary, by their names as the level
/// has them — a name it does not have, left out.
pub fn parse(answer: &str, level: &Level) -> Result<Written, String> {
    let start = answer
        .find('{')
        .ok_or_else(|| tr!("no JSON object in the response").to_string())?;
    let end = answer
        .rfind('}')
        .filter(|&e| e > start)
        .ok_or_else(|| tr!("malformed JSON in the response").to_string())?;
    let raw: Raw = serde_json::from_str(&answer[start..=end])
        .map_err(|e| tr!("could not parse the response: {error}", error = e))?;
    let how: Vec<String> = raw
        .how
        .split("\n\n")
        .map(one_line)
        .filter(|p| !p.is_empty())
        .collect();
    if how.is_empty() {
        return Err(tr!("the answer said nothing").to_string());
    }
    let inside: BTreeMap<String, String> = level
        .in_band(Band::Inside)
        .into_iter()
        .map(|n| (same(&level.nodes[n].name), level.nodes[n].name.clone()))
        .collect();
    let mut stepped: HashSet<String> = HashSet::new();
    let path: Vec<(String, String)> = raw
        .path
        .iter()
        .filter_map(|s| {
            let name = inside.get(&same(&s.part))?.clone();
            stepped
                .insert(name.clone())
                .then(|| (name, one_line(&s.does)))
        })
        .take(MOST_STEPS)
        .collect();
    let mut said: HashSet<String> = HashSet::new();
    let abouts: Vec<(String, String)> = raw
        .abouts
        .iter()
        .filter_map(|a| {
            let name = inside.get(&same(&a.name))?.clone();
            let about = one_line(&a.about);
            (!about.is_empty() && said.insert(name.clone())).then_some((name, about))
        })
        .collect();
    // No more than a third of the parts: where most are marked, none is.
    let most = (inside.len() / 3).max(1);
    let mut marked: HashSet<String> = HashSet::new();
    let key: Vec<String> = raw
        .key
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|name| inside.get(&same(name.as_str()?)).cloned())
        .filter(|name| marked.insert(name.clone()))
        .take(most)
        .collect();
    Ok(Written {
        how,
        path,
        abouts,
        key: Some(key),
        hash: 0,
        language: None,
    })
}

/// What the store keeps: each level's, by its key.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Store {
    pub format: u32,
    pub levels: BTreeMap<String, Written>,
}

fn store_path(store: &Path) -> PathBuf {
    store.join("architecture.json")
}

/// What has been written of the project's levels: none where nothing has,
/// or it was kept in another shape.
pub fn load(store: &Path) -> BTreeMap<String, Written> {
    clew_core::statefile::read(&store_path(store))
        .and_then(|text| serde_json::from_str::<Store>(&text).ok())
        .filter(|s| s.format == FORMAT)
        .map(|s| s.levels)
        .unwrap_or_default()
}

/// Keep `levels` (atomic temp+rename).
pub fn save(store: &Path, levels: &BTreeMap<String, Written>) -> std::io::Result<()> {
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
    use crate::archlevel::{Edge, Made, Node, Subject};

    fn node(name: &str, band: Band, what: What) -> Node {
        Node {
            name: name.to_string(),
            band,
            what,
            roles: Vec::new(),
            kind: None,
            language: None,
            about: None,
            rel: String::new(),
            files: 3,
            members: 1,
            open: None,
            enter: None,
            walk: None,
            built_on: Vec::new(),
        }
    }

    fn level() -> Level {
        Level {
            title: "core".into(),
            subject: Subject::Part,
            made: Made::Folders,
            kind: None,
            role: None,
            language: None,
            files: 9,
            nodes: vec![
                node("routing", Band::Inside, What::Part),
                node("http_body", Band::Inside, What::Part),
                node("web", Band::Above, What::Part),
                node("hyper", Band::Below, What::Library),
            ],
            edges: vec![Edge {
                from: 2,
                to: 0,
                imports: 2,
                calls: vec!["Router::push".into()],
                called: 1,
                dev_only: false,
                aside: false,
            }],
        }
    }

    /// The prompt says each part in its band and who calls what.
    #[test]
    fn the_prompt_says_the_level_by_its_bands() {
        let p = prompt(
            "demo",
            &["demo".into(), "core".into()],
            &level(),
            Some("Serves."),
        );
        assert!(p.contains("The level explained: demo › core"));
        let inside = p.find("Inside its boundary").unwrap();
        let above = p.find("Above it").unwrap();
        assert!(inside < p.find("- routing").unwrap());
        assert!(above < p.find("- web").unwrap());
        assert!(p.contains("- web → routing, calling Router::push"));
        assert!(p.contains("a library"));
    }

    /// The answer's names are the level's, whatever their case or dashes;
    /// a name it has not, and a part twice, left out.
    #[test]
    fn the_answer_is_read_by_the_levels_names() {
        let answer = r#"Here: {"how": "It routes.\n\nThen it  serves.",
            "path": [{"part": "Routing", "does": "finds the handler"},
                     {"part": "nowhere", "does": "x"},
                     {"part": "http-body", "does": "reads it"},
                     {"part": "routing", "does": "again"}],
            "abouts": [{"name": "HTTP_BODY", "about": "The body."},
                       {"name": "hyper", "about": "below, not inside"}],
            "key": ["hyper", "Routing", "routing", "http-body"]}"#;
        let w = parse(answer, &level()).unwrap();
        // The parts it turns on: inside it, each once, no more than a
        // third of them — of two, one.
        assert_eq!(w.key, Some(vec!["routing".to_string()]));
        // Asked and none named: none, not "not asked".
        let none = parse(r#"{"how": "It routes.", "key": "routing"}"#, &level()).unwrap();
        assert_eq!(none.key, Some(Vec::new()));
        // Written before the model was asked: not known.
        let before: Written =
            serde_json::from_str(r#"{"how": ["It routes."], "path": [], "abouts": [], "hash": 1}"#)
                .unwrap();
        assert_eq!(before.key, None);
        assert_eq!(w.how, vec!["It routes.", "Then it serves."]);
        assert_eq!(
            w.path,
            vec![
                ("routing".to_string(), "finds the handler".to_string()),
                ("http_body".to_string(), "reads it".to_string()),
            ]
        );
        assert_eq!(
            w.abouts,
            vec![("http_body".to_string(), "The body.".to_string())]
        );
        assert!(parse(r#"{"how": ""}"#, &level()).is_err());
        assert!(parse("no json", &level()).is_err());
    }

    /// A level is kept by its path, the whole project's by a word.
    #[test]
    fn a_level_is_kept_by_its_path() {
        assert_eq!(key(&[]), "system");
        assert_eq!(
            key(&[
                Step::Group("Auth".into()),
                Step::Part {
                    name: "jwt".into(),
                    rel: "crates/jwt".into()
                }
            ]),
            "g:Auth/p:crates/jwt#jwt"
        );
    }

    #[test]
    fn what_is_written_is_kept_and_read_back() {
        let dir = std::env::temp_dir().join(format!("clew-archhow-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut levels = BTreeMap::new();
        levels.insert(
            "system".to_string(),
            Written {
                how: vec!["It works.".into()],
                hash: 7,
                ..Written::default()
            },
        );
        save(&dir, &levels).unwrap();
        assert_eq!(load(&dir), levels);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
