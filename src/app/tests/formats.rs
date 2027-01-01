//! A sample of every format Clew has kept its files in, read for good.
//!
//! What is in `formats/` is Clew's own folder, and a project's `.clew`, as
//! one Clew left them: `overview.2.json` is `overview.json` in its second
//! format. Each store is held to the rule of [`clew_core::kept`] here, by its
//! own functions: what it keeps today is what its newest sample holds, every
//! sample is still read, a later Clew's file stays as it is, and so does
//! what a later Clew added.
//!
//! **A sample is never changed**: readers have files like it. A test that
//! fails here says that what Clew keeps is no longer what the newest sample
//! holds, or that a sample is no longer read. What was changed decides what
//! to do:
//!
//! - A field was added that a reader can do without (`#[serde(default)]`):
//!   the sample with it goes beside the one before, as `overview.2b.json`,
//!   and both are listed.
//! - Anything else is a new format: the store's `FORMAT` is given a step, and
//!   its sample is `overview.3.json`.

use std::collections::BTreeMap;
use std::fmt::Debug;
use std::path::{Path, PathBuf};

use clew_core::embed;
use clew_core::explain::{self, Basis, Cached, CallWhy, Node};
use clew_core::lsp::choices;
use clew_core::mcp::oauth;
use clew_core::testutil::TempDir;
use clew_core::trust::{self, Trust};
use clew_plugin::manifest::{Connection, SettingValue};
use clew_plugin::store::{Origin, Record, Store as Plugins};
use clew_plugin::tokens;
use serde_json::{Value, json};

use crate::app::{ask_sessions, breakpoints_store, runchoice, usage};
use crate::archhow::Written;
use crate::overview::{About, Group, Overview};
use crate::roadmap::{Planned, Weight};
use crate::roadplan::Route;
use crate::session::{bookmarks, history, notes, reading};
use crate::walkthrough::{self, Link, Step, StopFacts, Walked, Walkthrough};

/// Clew's own folder, for one test alone: what is in it names agents and
/// services, which a window another test opens meanwhile would take up.
struct DataDir {
    // Dropped in this order: the folder goes once nothing points to it.
    _env: super::DataDirOverride,
    dir: TempDir,
}

impl DataDir {
    fn new(tag: &str) -> DataDir {
        let dir = TempDir::new(tag);
        DataDir {
            _env: super::data_dir_override(&dir),
            dir,
        }
    }
}

impl std::ops::Deref for DataDir {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.dir
    }
}

/// The samples of one store, oldest first.
macro_rules! samples {
    ($($name:literal),+) => { &[$(include_str!(concat!("formats/", $name))),+] };
}

/// One of Clew's stores, by its own functions.
struct Store<'a, T> {
    /// Its file.
    at: PathBuf,
    /// The field its format's number is in.
    number: &'a str,
    samples: &'a [&'a str],
    /// What the newest sample holds, every field of it given.
    holds: T,
    /// What is read of the file: `None` where it is not used.
    read: &'a dyn Fn() -> Option<T>,
    /// Keep what it holds, as Clew keeps it.
    keep: &'a dyn Fn(&T),
}

impl<T: PartialEq + Debug> Store<'_, T> {
    fn put(&self, text: &str) {
        std::fs::create_dir_all(self.at.parent().unwrap()).unwrap();
        std::fs::write(&self.at, text).unwrap();
    }

    fn text(&self) -> String {
        std::fs::read_to_string(&self.at).unwrap()
    }

    fn is_toml(&self) -> bool {
        self.at.extension().is_some_and(|e| e == "toml")
    }

    fn value_of(&self, text: &str) -> Value {
        match self.is_toml() {
            true => toml::from_str(text).unwrap(),
            false => serde_json::from_str(text).unwrap(),
        }
    }

    fn text_of(&self, value: &Value) -> String {
        match self.is_toml() {
            true => toml::to_string_pretty(value).unwrap(),
            false => serde_json::to_string_pretty(value).unwrap(),
        }
    }

    fn newest(&self) -> Value {
        self.value_of(self.samples.last().unwrap())
    }

    /// What Clew keeps is what the newest sample holds, every sample is
    /// read, and a later Clew's file is left as it is.
    fn is_kept(&self) -> &Self {
        self.is_kept_spelled(|value| value)
    }

    /// [`Store::is_kept`], for a store whose kept text spells a place as
    /// this system spells it where the sample spells it as the system it
    /// was left on did — a trust record's root is `C:\p\shop` on Windows
    /// for the sample's `/p/shop`, the same place in the only spelling
    /// that names it here. `spelled` writes what was kept as the sample
    /// writes it, for the comparison alone; the file is not touched.
    fn is_kept_spelled(&self, spelled: impl Fn(Value) -> Value) -> &Self {
        let name = self.at.file_name().unwrap().to_string_lossy();
        (self.keep)(&self.holds);
        let now = spelled(self.value_of(&self.text()));
        assert!(
            now == self.newest(),
            "{name} is no longer kept as its newest sample has it: see the top of \
             src/app/tests/formats.rs for what to do. It is now\n{}",
            self.text_of(&now)
        );
        for sample in self.samples {
            self.put(sample);
            assert!(
                (self.read)().is_some(),
                "{name} is no longer read:\n{sample}"
            );
        }
        assert_eq!((self.read)().as_ref(), Some(&self.holds), "{name}");

        let mut later = self.newest();
        if later.is_array() {
            later = json!({ "entries": later });
        }
        let number = later.get(self.number).and_then(Value::as_u64).unwrap_or(1);
        later[self.number] = (number + 1).into();
        let later = self.text_of(&later);
        self.put(&later);
        assert_eq!((self.read)(), None, "a later {name} is not used");
        (self.keep)(&self.holds);
        assert_eq!(self.text(), later, "nor written over");
        self
    }

    /// What a later Clew added without a new format stays through a
    /// `change`: a field of its own on each record of the newest sample, of
    /// which there are `records`.
    fn keeps_what_a_later_clew_added(&self, records: usize, change: impl Fn()) {
        let mut held = self.newest();
        let mut places = Vec::new();
        objects(&held, String::new(), &mut places);
        let mut added = Vec::new();
        for place in places {
            let mut with = held.clone();
            let field = format!("later <{place}>");
            with.pointer_mut(&place).unwrap()["later"] = field.clone().into();
            self.put(&self.text_of(&with));
            // What is no record, but holds one for each key, takes none.
            if (self.read)().as_ref() == Some(&self.holds) {
                held = with;
                added.push(field);
            }
        }
        assert_eq!(added.len(), records, "{added:?}");
        let before = self.text_of(&held);
        self.put(&before);
        change();
        let now = self.text();
        assert_ne!(now, before, "nothing was changed");
        for field in added {
            assert!(now.contains(&field), "{field} is gone:\n{now}");
        }
    }
}

/// Where each object in `value` is, `value` itself among them.
fn objects(value: &Value, at: String, places: &mut Vec<String>) {
    match value {
        Value::Object(fields) => {
            for (name, field) in fields {
                let name = name.replace('~', "~0").replace('/', "~1");
                objects(field, format!("{at}/{name}"), places);
            }
            places.push(at);
        }
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                objects(item, format!("{at}/{i}"), places);
            }
        }
        _ => {}
    }
}

/// `value` with every string — a field's value or a table's key — that is
/// `keyed` written `sample` instead: a place as the sample spells it, for
/// the one store whose kept text names a root this system spells its own
/// way (see `what_the_user_allowed`).
fn spelled_as_sample(value: Value, keyed: &str, sample: &str) -> Value {
    match value {
        Value::String(text) if text == keyed => Value::String(sample.to_string()),
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(|item| spelled_as_sample(item, keyed, sample))
                .collect(),
        ),
        Value::Object(fields) => Value::Object(
            fields
                .into_iter()
                .map(|(name, field)| {
                    let name = if name == keyed {
                        sample.to_string()
                    } else {
                        name
                    };
                    (name, spelled_as_sample(field, keyed, sample))
                })
                .collect(),
        ),
        other => other,
    }
}

/// A walkthrough with every field given.
fn tour(scope: &str) -> Walkthrough {
    Walkthrough {
        title: "From a Click to the Page".into(),
        scope: scope.into(),
        steps: vec![
            Step {
                title: "The server starts".into(),
                file: "src/main.rs".into(),
                symbol: Some("main".into()),
                line: Some(12),
                narration: "Opens the **port** and waits.".into(),
                depth: 0,
                stop: None,
            },
            Step {
                title: "The total".into(),
                file: "src/cart.rs".into(),
                symbol: None,
                line: None,
                narration: String::new(),
                depth: 1,
                stop: Some(StopFacts {
                    ordinal: 2,
                    reason: "breakpoint".into(),
                    caller: Some(("main".into(), "src/main.rs".into(), 14)),
                    of: 5,
                }),
            },
        ],
        made: Some(1_766_188_800),
        about: Some("How a page is made.".into()),
        links: vec![Link {
            from: 0,
            to: 1,
            calls: true,
            when: Some("if the cart holds something".into()),
        }],
        walked: Some(Walked {
            at: 1,
            stops: vec![0, 1],
            trail: vec![0, 1],
        }),
    }
}

#[test]
fn the_overview() {
    let dir = TempDir::new("format-overview");
    let overview = Overview {
        what: "A shop.".into(),
        why: "To sell **tea**.".into(),
        why_from: vec!["README.md".into()],
        how: "A cart, then a till.".into(),
        flow: vec!["main".into(), "Cart".into(), "total".into()],
        groups: vec![Group {
            name: "Selling".into(),
            members: vec!["cart".into(), "till".into()],
        }],
        abouts: vec![About {
            name: "cart".into(),
            about: "What is bought.".into(),
        }],
        walkthroughs: vec![tour(crate::overview::MAIN_SCOPE)],
        language: Some("French".into()),
    };
    Store {
        at: dir.join("overview.json"),
        number: "format",
        samples: samples!["overview.2.json"],
        holds: (overview, 7),
        read: &|| {
            let kept = crate::overview::load(&dir).ok().flatten()?;
            Some((kept.overview, kept.prompt_hash))
        },
        keep: &|(overview, prompt_hash)| {
            let kept = crate::overview::Cached {
                overview: overview.clone(),
                prompt_hash: *prompt_hash,
            };
            let _ = crate::overview::save(&dir, kept);
        },
    }
    .is_kept()
    .keeps_what_a_later_clew_added(10, || {
        let mut kept = crate::overview::load(&dir).unwrap().unwrap();
        kept.overview.what = "A tea shop.".into();
        crate::overview::save(&dir, kept).unwrap();
    });
}

/// How each level works, and the route across each: one way to keep both.
#[test]
fn the_levels() {
    let dir = TempDir::new("format-levels");
    let written = Written {
        how: vec!["It sells.".into(), "Then it posts.".into()],
        path: vec![("cart".into(), "adds up".into())],
        abouts: vec![("till".into(), "takes the money".into())],
        key: Some(vec!["cart".into()]),
        hash: 7,
        language: Some("French".into()),
    };
    Store {
        at: dir.join("architecture.json"),
        number: "format",
        samples: samples!["architecture.1.json"],
        holds: BTreeMap::from([("system".to_string(), written)]),
        read: &|| crate::levels::load(&dir).ok().filter(|l| !l.is_empty()),
        keep: &|levels| {
            for (key, written) in levels.clone() {
                let _ = crate::levels::keep(&dir, BTreeMap::new(), key, written);
            }
        },
    }
    .is_kept()
    .keeps_what_a_later_clew_added(2, || {
        let written = Written::default();
        let (_, saved) = crate::levels::keep(&dir, BTreeMap::new(), "g:Till".into(), written);
        saved.unwrap();
    });

    let stop = |stop: &str, weight, why: &str| Planned {
        stop: stop.into(),
        weight,
        why: why.into(),
    };
    let route = Route {
        stages: vec![
            (
                "The Cart".into(),
                vec![
                    stop("cart", Weight::Key, "What is sold."),
                    stop("price", Weight::Normal, ""),
                ],
            ),
            ("The Till".into(), vec![stop("till", Weight::Skim, "Glue.")]),
        ],
        hash: 7,
        language: Some("French".into()),
    };
    Store {
        at: dir.join("roadmap.json"),
        number: "format",
        samples: samples!["roadmap.1.json"],
        holds: BTreeMap::from([("system".to_string(), route)]),
        read: &|| crate::levels::load(&dir).ok().filter(|l| !l.is_empty()),
        keep: &|levels| {
            for (key, route) in levels.clone() {
                let _ = crate::levels::keep(&dir, BTreeMap::new(), key, route);
            }
        },
    }
    .is_kept()
    .keeps_what_a_later_clew_added(5, || {
        let route = Route::default();
        let (_, saved) = crate::levels::keep(&dir, BTreeMap::new(), "f:src".into(), route);
        saved.unwrap();
    });
}

#[test]
fn the_conversations() {
    let dir = TempDir::new("format-sessions");
    let turn = |question: &str, spoken, answer: &str| ask_sessions::SavedTurn {
        question: question.into(),
        spoken,
        answer: answer.into(),
    };
    let sessions = vec![
        ask_sessions::AskSession {
            id: 2,
            title: "What calls total?".into(),
            updated: 1_766_188_800,
            turns: vec![
                turn("What calls total?", false, "`main` does."),
                turn("And why?", true, "To show **the sum**."),
            ],
        },
        ask_sessions::AskSession {
            id: 1,
            title: "Untitled".into(),
            updated: 1_766_102_400,
            turns: vec![turn("", true, "Say it again?")],
        },
    ];
    Store {
        at: dir.join("ask-sessions.json"),
        number: "version",
        samples: samples!["ask-sessions.1.json"],
        holds: sessions,
        read: &|| ask_sessions::load(&dir).ok().filter(|s| !s.is_empty()),
        keep: &|sessions| drop(ask_sessions::save(&dir, sessions)),
    }
    .is_kept()
    .keeps_what_a_later_clew_added(6, || {
        let more = turn("And then?", false, "It posts.");
        let (_, saved) = ask_sessions::edit(&dir, &[], |kept| kept[0].turns.push(more));
        saved.unwrap();
    });
}

#[test]
fn the_breakpoints() {
    let dir = TempDir::new("format-breakpoints");
    let at = |rel: &str, line, condition: Option<&str>| breakpoints_store::Saved {
        rel: rel.into(),
        line,
        condition: condition.map(str::to_string),
    };
    Store {
        at: dir.join("breakpoints.json"),
        number: "version",
        samples: samples!["breakpoints.1.json"],
        holds: vec![
            at("src/cart.rs", 12, Some("total > 5")),
            at("src/main.rs", 3, None),
        ],
        read: &|| breakpoints_store::load(&dir).ok().filter(|b| !b.is_empty()),
        keep: &|breakpoints| {
            for b in breakpoints {
                let now = Some(b.condition.clone());
                let _ = breakpoints_store::edit(&dir, &b.rel, b.line, now);
            }
        },
    }
    .is_kept()
    .keeps_what_a_later_clew_added(3, || {
        breakpoints_store::edit(&dir, "src/main.rs", 3, Some(Some("n == 2".into()))).unwrap();
    });
}

#[test]
fn the_run_configurations() {
    use runchoice::{Given, Kept, RunTarget};
    let dir = TempDir::new("format-runs");
    let kept = vec![
        Kept {
            id: 1,
            target: RunTarget::File {
                rel: "tools/seed.py".into(),
            },
            name: None,
            given: Given {
                args: "--all 'two words'".into(),
                cwd: "tools".into(),
                env: "DEBUG=1 TZ=UTC".into(),
            },
        },
        Kept {
            id: 2,
            target: RunTarget::Cargo {
                manifest: "crates/shop/Cargo.toml".into(),
                package: "shop".into(),
                example: true,
                name: "demo".into(),
            },
            name: Some("Demo, Fast".into()),
            given: Given::default(),
        },
        Kept {
            id: 3,
            target: RunTarget::Test {
                rel: "src/cart.rs".into(),
                within: vec!["tests".into()],
                name: "adds_up".into(),
                line: 0,
            },
            name: None,
            given: Given::default(),
        },
    ];
    Store {
        at: dir.join("runs.json"),
        number: "version",
        samples: samples!["runs.1.json"],
        holds: kept,
        read: &|| runchoice::load(&dir).ok().filter(|k| !k.is_empty()),
        keep: &|kept| drop(runchoice::change(&dir, &[], |now| *now = kept.clone())),
    }
    .is_kept()
    .keeps_what_a_later_clew_added(10, || {
        let change = |now: &mut Vec<Kept>| now[0].given.args = "--none".into();
        runchoice::change(&dir, &[], change).1.unwrap();
    });
}

#[test]
fn the_walkthroughs() {
    let root = TempDir::new("format-walkthroughs");
    let keep = |library: &Vec<Walkthrough>| {
        let change = |now: &mut Vec<Walkthrough>| *now = library.clone();
        drop(walkthrough::edit_library(&root, &[], change));
    };
    Store {
        at: walkthrough::library_path(&root),
        number: "schema_version",
        samples: samples!["walkthroughs.1.json"],
        holds: vec![tour("How is a page made?")],
        read: &|| {
            let library = walkthrough::load_library_checked(&root).ok();
            library.filter(|l| !l.is_empty())
        },
        keep: &keep,
    }
    .is_kept()
    .keeps_what_a_later_clew_added(6, || {
        let change = |now: &mut Vec<Walkthrough>| now[0].made = None;
        walkthrough::edit_library(&root, &[], change).1.unwrap();
    });
}

/// The two files that grow large are read straight into their types: a later
/// Clew's are left alone, and nothing is carried over.
#[test]
fn the_explanations() {
    let store = TempDir::new("format-explain");
    let root = Path::new("/p/shop");
    // The sample spells the file `/p/shop/src/cart.rs`; joined onto the
    // root it would be written `/p/shop\src/cart.rs` on Windows, a
    // different text for the same place. Written whole, it is kept as the
    // sample has it on every system.
    let cart = PathBuf::from("/p/shop/src/cart.rs");
    let node = |name: &str| Node::Function {
        file: cart.clone(),
        name: name.into(),
        ordinal: 1,
    };
    let cached = |summary: &str| Cached {
        summary: summary.into(),
        prompt_hash: 7,
        detail: None,
        basis: None,
        calls: Vec::new(),
        language: None,
    };
    let whole = Cached {
        detail: Some("First it **adds**.".into()),
        basis: Some(Basis {
            inputs: 11,
            source: Some(12),
            unchecked: true,
            recipe: 2,
        }),
        calls: vec![CallWhy {
            to: 13,
            why: "to round it".into(),
        }],
        language: Some("French".into()),
        ..cached("Adds up the cart.")
    };
    let file = Node::File(cart.clone());
    let folder = Node::Folder(PathBuf::from("/p/shop/src"));
    let kinds = Node::Type {
        file: cart.clone(),
        name: "Cart".into(),
        ordinal: 0,
    };
    for (at, sample, holds) in [
        (
            explain::cache_path(&store),
            samples!["explain.1.json"],
            vec![
                (node("total"), whole),
                (file, cached("The cart.")),
                (folder, cached("The code.")),
            ],
        ),
        (
            explain::types_path(&store),
            samples!["explain-types.1.json"],
            vec![(kinds, cached("What is bought."))],
        ),
    ] {
        Store {
            at: at.clone(),
            number: "format",
            samples: sample,
            holds,
            read: &|| {
                let cache = explain::load_checked(&store, root).ok()?;
                Some(explain::cache_to_pairs(&cache)).filter(|pairs| !pairs.is_empty())
            },
            keep: &|pairs| {
                let change = |now: &mut _| *now = explain::cache_from_pairs(pairs.clone());
                drop(explain::edit(&store, root, change));
            },
        }
        .is_kept();
        std::fs::remove_file(at).unwrap();
    }
}

#[test]
fn the_search_index() {
    // The store's space is the settings': the test's own, which has none.
    let _data = DataDir::new("format-index-data");
    let store = TempDir::new("format-index");
    let root = Path::new("/p/shop");
    let service = embed::Config::from_parts(
        String::new(),
        "text-embedding-3-small".into(),
        "https://api.openai.com/v1".into(),
    );
    let entry = |node, vec: [f32; 3]| embed::Entry {
        node,
        hash: 7,
        vec: vec.to_vec(),
    };
    let index = embed::Index {
        model: service.model.clone(),
        base_url: service.base_url.clone(),
        entries: vec![
            entry(
                Node::File(PathBuf::from("/p/shop/src/cart.rs")),
                [0.5, -0.25, 1.0],
            ),
            entry(Node::Folder(PathBuf::from("/p/shop/src")), [0.1, 0.0, -1.0]),
        ],
    };
    Store {
        at: store.join("embeddings.json"),
        number: "format",
        samples: samples!["embeddings.1.json"],
        holds: serde_json::to_value(&index).unwrap(),
        read: &|| {
            let index = embed::load_for(&store, root, Some(&service));
            (!index.entries.is_empty()).then(|| serde_json::to_value(&index).unwrap())
        },
        keep: &|index| {
            let built = serde_json::from_value(index.clone()).unwrap();
            drop(embed::merge_built(&store, root, &built));
        },
    }
    .is_kept();
}

/// The project's own stores, some of which its team shares.
#[test]
fn the_projects_own() {
    let root = TempDir::new("format-project");
    let clew = root.join(".clew");
    let bookmark = |line, note: Option<&str>| bookmarks::Bookmark {
        rel: "src/cart.rs".into(),
        line,
        preview: "fn total()".into(),
        note: note.map(str::to_string),
    };
    Store {
        at: clew.join("bookmarks.json"),
        number: "schema_version",
        samples: samples!["bookmarks.1.json"],
        holds: vec![bookmark(12, Some("Look again.")), bookmark(40, None)],
        read: &|| {
            let list = bookmarks::load_checked(&root).ok();
            list.filter(|l| !l.is_empty())
        },
        keep: &|list| drop(bookmarks::save(&root, list)),
    }
    .is_kept()
    .keeps_what_a_later_clew_added(2, || {
        let change = |list: &mut Vec<bookmarks::Bookmark>| list[1].note = Some("And here.".into());
        bookmarks::edit(&root, change).1.unwrap();
    });

    let note = |symbol: &str, understood, text: &str| notes::Note {
        rel: "src/cart.rs".into(),
        symbol: symbol.into(),
        understood,
        text: text.into(),
    };
    Store {
        at: clew.join("notes.json"),
        number: "schema_version",
        samples: samples!["notes.1.json"],
        holds: vec![
            note("total", true, ""),
            note("Cart", false, "Who empties it?"),
        ],
        read: &|| notes::load_checked(&root).ok().filter(|l| !l.is_empty()),
        keep: &|list| drop(notes::save(&root, list)),
    }
    .is_kept()
    .keeps_what_a_later_clew_added(2, || {
        let change = |list: &mut Vec<notes::Note>| list[1].understood = true;
        notes::edit(&root, change).1.unwrap();
    });

    // The trail is one reader's, and written whole: nothing is carried over.
    let mut trail = history::History::default();
    let at = |rel: &str, line| history::Loc {
        path: root.join(rel),
        line,
    };
    trail.push(at("src/main.rs", Some(12)), Some("main".into()));
    trail.push(at("src/cart.rs", Some(40)), Some("total".into()));
    trail.back().unwrap();
    trail.push(at("README.md", None), None);
    Store {
        at: clew.join("history.json"),
        number: "schema_version",
        samples: samples!["history.1.json"],
        holds: history::to_text(&root, &trail).unwrap(),
        read: &|| history::to_text(&root, &history::load_checked(&root).ok()?),
        keep: &|text| drop(history::save_text(&root, Some(text))),
    }
    .is_kept();

    let target = crate::inactive::Target::from_label;
    Store {
        at: clew.join("reading.toml"),
        number: "schema_version",
        samples: samples!["reading.1.toml"],
        holds: target("Windows (x86_64)"),
        read: &|| reading::load_target_checked(&root).ok().flatten(),
        keep: &|target| drop(reading::save_target(&root, target)),
    }
    .is_kept()
    .keeps_what_a_later_clew_added(1, || {
        reading::save_target(&root, &target("Linux (x86_64)")).unwrap();
    });
}

/// What the user allowed. A new kind of it is a new format: an earlier Clew
/// that forgets a project could not take back what it has no name for.
#[test]
fn what_the_user_allowed() {
    let data = DataDir::new("format-trust");
    let root = Path::new("/p/shop");
    let allow = |trust: &mut Trust| {
        trust.trust_root(None, root);
        trust.trust_root(Some("me@box"), Path::new("/srv/shop"));
        trust.approve_lsp(None, root, "python", "0a1b");
        trust.approve_lsp(None, root, &trust::build_key("java"), "2c3d");
    };
    let mut allowed = Trust::default();
    allow(&mut allowed);
    // The sample's root as this system keys it (`C:\p\shop` on Windows,
    // where a rooted path without a drive names no place until the drive
    // it is on is said), and back: what is compared is the record, not
    // the spelling one system gives its root.
    let keyed = clew_core::derived::project_key(None, root);
    let as_sample = |value: Value| spelled_as_sample(value, &keyed, "/p/shop");
    let holds = as_sample(serde_json::to_value(&allowed).unwrap());
    Store {
        at: data.join("trust.toml"),
        number: "format",
        samples: samples!["trust.1.toml"],
        holds,
        read: &|| {
            let trust = Trust::load_checked().ok()?;
            Some(as_sample(serde_json::to_value(&trust).unwrap()))
        },
        keep: &|_| drop(Trust::default().update(allow)),
    }
    .is_kept_spelled(as_sample)
    .keeps_what_a_later_clew_added(1, || {
        let more = |trust: &mut Trust| trust.trust_root(None, Path::new("/p/other"));
        Trust::default().update(more).unwrap();
    });
}

#[test]
fn the_languages_choices() {
    use clew_protocol::{CChoices, GoChoices, LanguageChoices, RustChoices, ServerChoice};
    let data = DataDir::new("format-languages");
    let (host, root) = (Some("me@box"), Path::new("/srv/shop"));
    let text = |text: &str| Some(text.to_string());
    let chosen = LanguageChoices {
        python: text("/envs/shop/bin/python"),
        rust: Some(RustChoices {
            all_features: false,
            features: vec!["shop/cards".into()],
            no_default_features: true,
            target: text("wasm32-wasip2"),
        }),
        go: Some(GoChoices {
            tags: vec!["e2e".into()],
            goos: text("linux"),
            goarch: text("arm64"),
        }),
        c: Some(CChoices {
            compile_commands: text("build"),
            flags: vec!["-DNAME=a b".into()],
        }),
        typescript: text("node_modules/typescript/lib"),
        zig: text("/opt/zig/zig"),
        java: text("/usr/lib/jvm/temurin-21"),
        php: text("8.2"),
        csharp: text("Shop.sln"),
        servers: Some(BTreeMap::from([(
            "lean".into(),
            ServerChoice {
                command: "/opt/elan/bin/lake".into(),
                args: Some(vec!["serve".into()]),
            },
        )])),
    };
    Store {
        at: data.join("languages.toml"),
        number: "format",
        samples: samples!["languages.1.toml"],
        holds: chosen,
        read: &|| Some(choices::load(host, root)).filter(|c| *c != LanguageChoices::default()),
        keep: &|chosen| drop(choices::save(host, root, chosen)),
    }
    .is_kept()
    .keeps_what_a_later_clew_added(6, || {
        let other = LanguageChoices {
            php: text("8.3"),
            ..Default::default()
        };
        choices::save(host, Path::new("/srv/other"), &other).unwrap();
    });
}

#[test]
fn the_connections() {
    use crate::connect::{self, SavedConnection};
    let data = DataDir::new("format-connections");
    let box_of = |name: &str, host: &str, send_ai_keys| SavedConnection {
        name: name.into(),
        host: host.into(),
        user: "me".into(),
        port: 2222,
        identity: "/keys/id_ed25519".into(),
        send_ai_keys,
    };
    Store {
        at: data.join("connections.toml"),
        number: "format",
        samples: samples!["connections.1.toml"],
        holds: vec![
            box_of("Build Box", "box.example.com", true),
            box_of("", "10.0.0.7", false),
        ],
        read: &|| Some(connect::load()).filter(|list| !list.is_empty()),
        keep: &|list| {
            for connection in list.iter().rev() {
                drop(connect::upsert(connection.clone()));
            }
        },
    }
    .is_kept()
    .keeps_what_a_later_clew_added(3, || {
        connect::upsert(box_of("Renamed", "10.0.0.7", true)).unwrap();
    });
}

#[test]
fn the_installed_plugins() {
    let data = TempDir::new("format-plugins");
    let record = |origin| Record {
        fingerprint: "0a1b".into(),
        sha256: "2c3d".into(),
        permissions: vec!["files".into(), "history".into()],
        enabled: true,
        installed: 1_766_188_800,
        first_installed: 1_766_102_400,
        origin,
        manifest: "[plugin]\nid = \"made-up\"\n".into(),
        auto_update: true,
        settings: BTreeMap::new(),
        later: toml::Table::new(),
    };
    let at = "https://github.com/someone/made-up/releases/download/v1.0.0/made-up.wasm";
    let installed = BTreeMap::from([
        ("by-ask".to_string(), record(Origin::Ask)),
        ("by-agent".into(), record(Origin::Agent("Claude".into()))),
        ("by-file".into(), record(Origin::File("/d/a.wasm".into()))),
        (
            "by-registry".into(),
            Record {
                enabled: false,
                auto_update: false,
                settings: BTreeMap::from([
                    ("compact".into(), SettingValue::Switch(true)),
                    ("rows".into(), SettingValue::Number(40)),
                    ("colours".into(), SettingValue::Text("red-up".into())),
                ]),
                ..record(Origin::Registry(at.into()))
            },
        ),
    ]);
    Store {
        at: clew_plugin::store::store_path(&data),
        number: "format",
        samples: samples!["plugins.1.toml"],
        holds: installed,
        read: &|| {
            let mut plugins = Plugins::load_checked(&data).ok()?.plugin;
            // A later Clew's fields are read as that.
            for record in plugins.values_mut() {
                record.later.clear();
            }
            Some(plugins).filter(|p| !p.is_empty())
        },
        keep: &|installed| {
            let change = |plugins: &mut Plugins| {
                plugins.plugin = installed.clone();
                Ok(())
            };
            drop(Plugins::update(&data, change));
        },
    }
    .is_kept()
    .keeps_what_a_later_clew_added(5, || {
        let off = |plugins: &mut Plugins| {
            plugins.plugin.get_mut("by-ask").unwrap().enabled = false;
            Ok(())
        };
        Plugins::update(&data, off).unwrap();
    });
}

/// The plugins' tokens and the MCP servers' sign-ins are written by what
/// asks a service: here, as one more of them is forgotten.
#[test]
fn the_sign_ins() {
    let data = DataDir::new("format-tokens");
    let connection = |id: &str, address: &str| Connection {
        id: id.into(),
        title: "Service".into(),
        address: address.into(),
        get: Vec::new(),
        post: Vec::new(),
        token: String::new(),
        header: String::new(),
        field: String::new(),
        probe: String::new(),
        refused: Vec::new(),
        description: String::new(),
        translations: Default::default(),
    };
    let (listed, own) = (
        connection("api", "https://api.example.com"),
        connection("own", ""),
    );
    let at = data.join("plugins").join("tokens.json");
    // The file with what `pointer` names in it too, or a new one of the
    // sample with it.
    let with = |at: &Path, sample: &str, pointer: [&str; 2], more: Value| {
        let text = std::fs::read_to_string(at).unwrap_or_else(|_| sample.to_string());
        let mut value: Value = serde_json::from_str(&text).unwrap();
        if value["format"] == 1 {
            value[pointer[0]][pointer[1]] = more;
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, value.to_string()).unwrap();
        }
    };
    let sample = include_str!("formats/tokens.1.json");
    let forget_one_more = || {
        let more = json!({"https://api.example.com": "t-3"});
        with(&at, sample, ["plugins", "gone"], more);
        drop(tokens::disconnect(&data, "gone", &listed));
    };
    Store {
        at: at.clone(),
        number: "format",
        samples: &[sample],
        holds: [
            "https://api.example.com".to_string(),
            "https://me.example.com".into(),
        ],
        read: &|| {
            let of = |plugin, connection| tokens::address(&data, plugin, connection);
            Some([of("made-up", &listed)?, of("made-up", &own)?])
        },
        keep: &|_| forget_one_more(),
    }
    .is_kept()
    .keeps_what_a_later_clew_added(3, forget_one_more);

    let at = data.join("mcp-oauth.json");
    let sample = include_str!("formats/mcp-oauth.1.json");
    let text = |text: &str| Some(text.to_string());
    let (url, gone) = ("https://mcp.example.com/v1", "https://gone.example.com");
    let sign_out_of_one_more = || {
        let more = json!({
            "issuer": "i", "token_endpoint": "t", "client_id": "c", "access_token": "t-4",
        });
        with(&at, sample, ["servers", gone], more);
        drop(oauth::sign_out(gone));
    };
    Store {
        at: at.clone(),
        number: "format",
        samples: &[sample],
        holds: oauth::Session {
            issuer: "https://login.example.com".into(),
            token_endpoint: "https://login.example.com/token".into(),
            client_id: "clew".into(),
            client_secret: text("s-1"),
            redirect_uri: text("http://127.0.0.1:4321/callback"),
            access_token: "t-1".into(),
            refresh_token: text("t-2"),
            expires_at: Some(1_766_188_800),
            scope: text("read write"),
        },
        read: &|| oauth::session(url),
        keep: &|_| sign_out_of_one_more(),
    }
    .is_kept()
    .keeps_what_a_later_clew_added(2, sign_out_of_one_more);
}

/// The folders opened before: two that are on every Mac and Linux, since one
/// that is not there is forgotten.
#[cfg(unix)]
#[test]
fn the_recent_folders() {
    use crate::app::recent;
    let data = TempDir::new("format-recent");
    let at = data.join("recent.json");
    Store {
        at: at.clone(),
        number: "format",
        samples: samples!["recent.1.json"],
        holds: vec![PathBuf::from("/usr/bin"), PathBuf::from("/usr")],
        read: &|| Some(recent::load_from(&at)).filter(|folders| !folders.is_empty()),
        keep: &|folders| {
            for folder in folders.iter().rev() {
                recent::remember_in(&at, folder);
            }
        },
    }
    .is_kept()
    .keeps_what_a_later_clew_added(1, || recent::remember_in(&at, Path::new("/")));
}

/// The settings have no number: each is read by the name it was first given,
/// for good, and one that is saved leaves every other as it is, a later
/// Clew's too. A new one is added to the sample.
#[test]
fn the_settings() {
    use crate::app::runtime::*;
    use crate::app::state::CODE_SIZE_KEY;
    use crate::app::voice::{Pref, ReadAloud, VoicePrefs};
    use crate::i18n::{self, Lang, LangPref};
    use crate::keymap::{Action, Chord, Keymap};
    use crate::theme::{self, ThemePref};
    use clew_core::globalconfig;
    use clew_core::linerpc::Launch;
    use clew_core::llm::{self, Provider};
    use clew_core::mcp::config::{Approve, ServerConfig, Transport};
    use clew_core::{acp, mcp};

    let data = DataDir::new("format-config");
    let at = data.join("config.toml");
    let sample = include_str!("formats/config.toml");
    std::fs::write(&at, sample).unwrap();
    usage::forget_own_prices();
    let pairs = |name: &str, value: &str| vec![(name.to_string(), value.to_string())];
    let words = |words: &[&str]| words.iter().map(|w| w.to_string()).collect::<Vec<_>>();

    let chat = llm::Config::current_or_default();
    assert_eq!(chat.provider, Provider::Custom);
    let chat = [chat.api_key, chat.model, chat.base_url];
    assert_eq!(chat, ["k-1", "house-model", "http://localhost:1234/v1"]);
    let vectors = embed::Config::service_or_default();
    let vectors = [vectors.api_key, vectors.model, vectors.base_url];
    assert_eq!(
        vectors,
        ["k-2", "house-vectors", "http://localhost:5678/v1"]
    );
    assert!(embed::Config::stored_here());
    let price = usage::Price {
        input: 1.5,
        cached: 0.25,
        output: 6.0,
    };
    assert_eq!(usage::own_price("house-model"), Some(price));

    let launch = |args: &[&str], env, cwd: Option<&str>| Launch {
        program: "npx".into(),
        args: words(args),
        env,
        cwd: cwd.map(PathBuf::from),
    };
    let docs = ServerConfig {
        name: "docs".into(),
        transport: Transport::Http {
            url: "https://mcp.example.com/v1".into(),
            headers: pairs("X-Team", "tea"),
        },
        enabled: false,
        approve: Approve::ReadOnly,
        allow: words(&["search"]),
        timeout: std::time::Duration::from_secs(300),
    };
    let files = ServerConfig {
        name: "files".into(),
        transport: Transport::Stdio(launch(
            &["-y", "server-files"],
            pairs("ROOT", "/p"),
            Some("/p/shop"),
        )),
        enabled: true,
        approve: Approve::Ask,
        allow: Vec::new(),
        timeout: mcp::config::DEFAULT_TIMEOUT,
    };
    // The sample's `cwd` is `/p/shop`: an absolute path on the system it was
    // left on, and on Windows a rooted path with no drive, which names no
    // place there — refused, as a relative one is, rather than run in
    // whatever folder the drive happens to be at.
    #[cfg(windows)]
    assert_eq!(
        mcp::config::load(),
        (
            vec![docs],
            vec![
                "MCP server `files`: `cwd` must be an absolute path (or start with `~/`)"
                    .to_string()
            ]
        )
    );
    #[cfg(not(windows))]
    assert_eq!(mcp::config::load(), (vec![docs, files], Vec::new()));
    #[cfg(windows)]
    let _ = files;
    let client = mcp::config::oauth_client("docs").unwrap();
    assert_eq!(client.client_id, "clew");
    assert_eq!(client.client_secret.as_deref(), Some("s-1"));
    let claude = acp::config::AgentConfig {
        name: "claude".into(),
        launch: launch(&["-y", "claude-agent"], pairs("REGION", "here"), None),
        share_mcp: true,
    };
    assert_eq!(acp::config::load(), (vec![claude], Vec::new()));
    let ask = crate::app::integrations::stored_ask_agent();
    assert_eq!(ask.as_deref(), Some("claude"));

    let voice = VoicePrefs {
        model: "base.en".into(),
        language: Some("fr".into()),
        wake: true,
        read_aloud: ReadAloud::Always,
        speed: 1.25,
        voices: BTreeMap::from([("supertonic-3".into(), 5)]),
    };
    assert_eq!(VoicePrefs::load(), voice);
    let keys = Keymap::load();
    let kept = globalconfig::section("keymap").unwrap();
    let kept = |name: &str| Chord::parse(kept[name].as_str().unwrap());
    for action in Action::ALL {
        assert_eq!(Some(keys.chord(action)), kept(action.id()));
        assert!(keys.is_overridden(action), "{}", action.id());
    }
    let opens = keys.plugin_key("made-up/open");
    assert_eq!(opens, kept("plugin:made-up/open"));
    assert!(opens.is_some());

    assert_eq!(i18n::saved(), LangPref::Chosen(Lang::Fr));
    theme::apply_saved();
    assert_eq!(theme::current_pref(), ThemePref::Dark);
    let themes = [theme::current_light().id, theme::current_dark().id];
    assert_eq!(themes, ["one-light", "one-dark"]);
    assert_eq!(crate::updater::auto_check_preference(), Some(true));
    // These are not read under test: held to their names.
    for switch in [
        VIEW_INLAY_HINTS,
        VIEW_SYNC_PDF,
        VIEW_LEAN_MATH,
        VIEW_MINIMAP,
        VIEW_BLAME,
        VIEW_INDENT_GUIDES,
        VIEW_PEEK_ON_REST,
        KEEP_EXPLANATIONS_FRESH,
        SUGGEST_QUESTIONS,
    ] {
        assert!(
            globalconfig::get(switch).is_some_and(|on| on.is_bool()),
            "{switch}"
        );
    }
    let size = globalconfig::get(CODE_SIZE_KEY);
    assert_eq!(size.and_then(|size| size.as_float()), Some(15.5));

    // What a later Clew added, in every table of the file.
    let read = || -> Value { toml::from_str(&std::fs::read_to_string(&at).unwrap()).unwrap() };
    let mut now = read();
    let mut tables = Vec::new();
    objects(&now, String::new(), &mut tables);
    assert_eq!(tables.len(), 18, "{tables:?}");
    for table in &tables {
        now.pointer_mut(table).unwrap()["later"] = format!("later <{table}>").into();
    }
    std::fs::write(&at, toml::to_string(&now).unwrap()).unwrap();

    let was = llm::Config::current_or_default();
    let mut chat = was.clone();
    chat.model = "other".into();
    assert_eq!(chat.save_from(&was), Ok(Vec::new()));
    let was = embed::Config::service_or_default();
    let mut vectors = was.clone();
    vectors.model = "other".into();
    assert_eq!(vectors.save_from(&was), Ok(Vec::new()));
    assert_eq!(embed::Config::save_source_from(false, true), Ok(Vec::new()));
    let dearer = usage::Price {
        output: 7.0,
        ..price
    };
    usage::save_own_price("house-model", Some(dearer)).unwrap();
    mcp::config::set_enabled("docs", true).unwrap();
    mcp::config::set_approve("docs", Approve::Always).unwrap();
    mcp::config::allow_tool("docs", "read").unwrap();
    acp::config::set_share_mcp("claude", false).unwrap();
    let mut voice = VoicePrefs::load();
    voice.speed = 1.5;
    voice.voices.insert("supertonic-3".into(), 2);
    voice.save(Pref::Speed).unwrap();
    voice.save(Pref::Voice("supertonic-3")).unwrap();
    let mut keys = Keymap::load();
    keys.rebind(Action::GotoLine, Chord::cmd_shift('z'));
    keys.save().unwrap();
    theme::save(ThemePref::Light).unwrap();
    crate::updater::set_auto_check(false).unwrap();

    for (at, value) in [
        ("/llm/model", json!("other")),
        ("/embedding/model", json!("other")),
        ("/embedding/source", json!("service")),
        ("/prices/house-model/output", json!(7.0)),
        ("/mcp/servers/docs/approve", json!("always")),
        ("/mcp/servers/docs/allow", json!(["search", "read"])),
        ("/voice/speed", json!(1.5)),
        ("/voice/voices/supertonic-3", json!(2)),
        ("/keymap/goto_line", json!("cmd+shift+z")),
        ("/theme", json!("light")),
        ("/auto_update", json!(false)),
    ] {
        *now.pointer_mut(at).unwrap() = value;
    }
    // Its own default, so no longer written.
    for (entry, key) in [
        ("/mcp/servers/docs", "enabled"),
        ("/acp/agents/claude", "share_mcp"),
    ] {
        let entry = now.pointer_mut(entry).unwrap().as_object_mut().unwrap();
        assert!(entry.remove(key).is_some());
    }
    assert_eq!(read(), now);
    usage::forget_own_prices();
}

/// What each AI call used is a line of its own, and no line is ever written
/// again: one Clew cannot read is passed over, and stays.
#[test]
fn the_usage_ledger() {
    let _data = DataDir::new("format-usage");
    let call = usage::Entry {
        at: 1_766_188_800,
        purpose: "ask".into(),
        model: "house-model".into(),
        input: 1200,
        cached: 800,
        written: 100,
        output: 340,
    };
    usage::append(&call).unwrap();
    let at = usage::ledger_path().unwrap();
    let sample = include_str!("formats/usage.1.jsonl");
    assert_eq!(std::fs::read_to_string(&at).unwrap(), sample);
    let later = "{\"at\": 5, \"purpose\": \"later\", \"model\": \"m\", \"input\": 1, \
                 \"output\": 2, \"minutes\": 3}\n{\"from\": 5, \"calls\": []}\n";
    std::fs::write(&at, format!("{sample}{later}")).unwrap();
    usage::append(&call).unwrap();
    let now = std::fs::read_to_string(&at).unwrap();
    assert_eq!(now, format!("{sample}{later}{sample}"));
    let read = usage::load();
    assert_eq!(read.len(), 3);
    assert_eq!((&read[0], read[1].output, &read[2]), (&call, 2, &call));
}

/// Of Clew's own files, those it cannot use are said as the window opens:
/// with a folder on its way, beside the folder's own.
#[test]
fn what_a_window_starts_without_is_said() {
    use crate::app::state::Unused;

    let data = DataDir::new("format-at-start");
    assert_eq!(Unused::at_start().said(), None, "nothing there");
    let later = [
        ("recent.json", "{\"format\": 2}"),
        ("connections.toml", "format = 2"),
        ("trust.toml", "format = 2"),
        ("languages.toml", "format = 2"),
        ("mcp-oauth.json", "{\"format\": 2}"),
        ("plugins.toml", "format = 2"),
        ("plugins/tokens.json", "{\"format\": 2}"),
    ];
    std::fs::create_dir(data.join("plugins")).unwrap();
    for (file, text) in later {
        std::fs::write(data.join(file), text).unwrap();
    }
    let newer = "Some saved state is from a newer Clew and was left as is \
                 (recent.json, connections.toml, trust.toml, languages.toml, \
                 mcp-oauth.json, plugins.toml, tokens.json). Update Clew to use it.";
    let mut app = super::blank_app();
    app.say_unused_at_start(Unused::at_start());
    assert_eq!(app.status, newer);

    std::fs::write(data.join("config.toml"), "theme = \"dark\"\nkey = ").unwrap();
    let said = Unused::at_start().said().unwrap();
    let settings = data.join("config.toml");
    let unread = format!("({} is not valid TOML: ", settings.display());
    assert!(said.starts_with(newer) && said.contains(&unread), "{said}");
    assert!(
        said.contains(" at line 2). Fix or remove the file"),
        "{said}"
    );

    let root = TempDir::new("format-at-start-project");
    std::fs::create_dir(root.join(".clew")).unwrap();
    std::fs::write(root.join(".clew/notes.json"), "[").unwrap();
    let mut app = super::blank_app();
    app.status = "Scanning".into();
    app.say_unused_at_start(Unused::at_start());
    assert_eq!(app.status, "Scanning");
    let state = crate::LoadedProjectState::read(&root, None, true);
    drop(app.on_project_state_loaded(state));
    assert!(app.status.starts_with(newer), "{}", app.status);
    assert!(
        app.status.contains("notes.json cannot be parsed"),
        "{}",
        app.status
    );

    // One sentence in every language, not the file and then why.
    crate::i18n::with_lang(crate::i18n::Lang::Fr, || {
        let mut unused = Unused::default();
        let why = clew_core::statefile::StoreError::Unparseable("EOF".into());
        unused.add(Path::new("notes.json"), &why);
        let said = unused.said().unwrap();
        assert!(
            said.contains("(impossible d’analyser notes.json\u{a0}: EOF)"),
            "{said}"
        );
    });
}

/// Every store with a format is held here: a new one has its sample from the
/// first Clew that keeps it.
#[test]
fn every_store_with_a_format_is_here() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut folders = vec![here.join("src"), here.join("crates")];
    let mut found = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|e| e == "rs")
                && std::fs::read_to_string(&path)
                    .unwrap()
                    .contains("Format::numbered_in(\"")
            {
                found.push(path.file_stem().unwrap().to_string_lossy().into_owned());
            }
        }
    }
    found.sort();
    assert_eq!(
        found,
        [
            "archhow",
            "ask_sessions",
            "breakpoints_store",
            "choices",
            "connect",
            "embed",
            "explain",
            // The rule itself, and its own tests.
            "kept",
            "oauth",
            "overview",
            "recent",
            "roadplan",
            "runchoice",
            "store",
            "tokens",
            "trust",
            "walkthrough",
        ],
        "a store with a format needs a test and a sample here"
    );
}
