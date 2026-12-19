//! Weak spots: the project's functions, and its documents' passages, that
//! ask for attention first (see
//! [`clew_core::weakspots`]) — measured here for a local project, on the
//! files read from its host for a remote one — ranked with how often each
//! file changes, and shown as a page over the code: each spot a way to its
//! code, and a question to Ask about it.
//!
//! Its messages, [`WeakMsg`], arrive through `App::update_weak`.

use std::path::Path;
use std::sync::Arc;

use clew_core::weakspots::{self, Spot};

use crate::app::prelude::*;
use crate::*;

/// The most spots the page lists.
pub(crate) const SHOWN: usize = 150;
/// The most source files one pass measures.
const MAX_FILES: usize = 6_000;
/// A file larger than this is not measured: generated code, a vendored
/// bundle.
pub(super) const MAX_FILE_BYTES: u64 = 512 * 1024;

/// The weak spots page.
#[derive(Debug, Default)]
pub struct WeakSpots {
    /// The page covers the code.
    pub(crate) showing: bool,
    /// The spots, ranked, once measured.
    pub(crate) spots: Option<Arc<Vec<Spot>>>,
    /// How many files they were measured in.
    pub(crate) files: usize,
    /// More spots were found than the [`SHOWN`] the page lists.
    pub(crate) more: bool,
    /// A pass is running.
    pub(crate) building: bool,
    /// Why the last pass brought nothing.
    pub(crate) failed: Option<String>,
    /// The file registry's revision the spots were measured at: a pass is
    /// run again once it moves.
    pub(crate) rev: u64,
}

/// The largest SQL file read: a large application's schema dump.
const MAX_SQL_BYTES: u64 = 16 << 20;
/// The largest file of a document read: the works a group cites.
const MAX_DOCUMENT_BYTES: u64 = 8 << 20;

/// The files of `files` worth measuring: code, not tests, not data, not a
/// vendored dependency — each with its language — the first [`MAX_FILES`]
/// of them; and the project's SQL, whose schema and migrations have weak
/// spots of their own. Its documents, all of them: what one refers to may
/// be any other's.
pub(super) fn code_files(
    files: &[clew_core::fs_scan::FileEntry],
) -> Vec<(String, std::path::PathBuf, &'static str)> {
    files
        .iter()
        .filter_map(|f| {
            let lang = highlight::detect(Path::new(&f.rel))?;
            let measured = match lang {
                "markdown" | "json" | "toml" | "yaml" | "css" | "html" | "text" | "xml" => false,
                lang if is_document(lang) => true,
                _ => !weakspots::is_test_path(&f.rel) && !weakspots::is_vendored_path(&f.rel),
            };
            measured.then(|| (f.rel.clone(), f.abs.clone(), lang))
        })
        .take(MAX_FILES)
        .collect()
}

fn is_document(lang: &str) -> bool {
    highlight::Lang::from_key(lang).is_some_and(|lang| lang.is_document())
}

/// How many of a project's files are of its documents; `None` where not all
/// of its files are known.
pub(super) fn documents_of(project: &Project) -> Option<usize> {
    let files = project.files.iter();
    let documents = files.filter(|f| highlight::is_document(&f.abs)).count();
    (!project.truncated).then_some(documents)
}

/// `bytes` of a file of `lang` as text. A document that is not in UTF-8 (an
/// old paper's accents) is read for its names, which are.
pub(super) fn text_of(bytes: Vec<u8>, lang: &str) -> Option<String> {
    match is_document(lang) {
        true => Some(String::from_utf8_lossy(&bytes).into_owned()),
        false => String::from_utf8(bytes).ok(),
    }
}

/// Whether a file feeds the schema's weak spots: SQL, and Rails' `db/`.
fn schema_file(rel: &str, lang: &str) -> bool {
    lang == "sql" || rel.ends_with("db/schema.rb") || rel.contains("db/migrate/")
}

/// Measure each `(rel, text, lang)` on a few threads: code by its
/// functions, the project's databases by their schemas and migrations, its
/// documents together — with `documents`, how many it has ([`documents_of`]).
pub(super) fn measure_all(
    files: Vec<(String, String, &'static str)>,
    documents: Option<usize>,
) -> Vec<Spot> {
    let schema: Vec<(String, String)> = files
        .iter()
        .filter(|(rel, _, lang)| schema_file(rel, lang))
        .map(|(rel, text, _)| (rel.clone(), text.clone()))
        .collect();
    let (texts, code): (Vec<_>, Vec<_>) = files
        .into_iter()
        .filter(|(_, _, lang)| *lang != "sql")
        .partition(|(_, _, lang)| is_document(lang));
    let mut spots = measure_code(code);
    if !texts.is_empty() {
        let whole = documents == Some(texts.len());
        spots.extend(weakspots::document_spots(&texts, whole));
    }
    if !schema.is_empty() {
        spots.extend(weakspots::schema_spots(&schema));
    }
    spots
}

/// Measure each file of code's functions on a few threads.
fn measure_code(files: Vec<(String, String, &'static str)>) -> Vec<Spot> {
    let threads = std::thread::available_parallelism()
        .map_or(2, |n| n.get())
        .clamp(1, 8);
    let chunk = files.len().div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let handles: Vec<_> = files
            .chunks(chunk)
            .map(|part| {
                scope.spawn(move || {
                    part.iter()
                        .flat_map(|(rel, text, lang)| weakspots::scan_file(rel, text, lang))
                        .collect::<Vec<Spot>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    })
}

impl App {
    /// Show the page, measuring the project when it has not been measured
    /// since its files changed.
    fn on_weak_show(&mut self) -> Task<Message> {
        self.proj.weak.showing = true;
        self.proj.arch.showing = false;
        self.proj.road.showing = false;
        self.proj.overview.showing = false;
        self.proj.stats.showing = false;
        self.proj.glossary.showing = false;
        self.proj.docs.page = None;
        self.proj.plugin_page = None;
        let fresh =
            self.proj.weak.spots.is_some() && self.proj.weak.rev == self.proj.registry.revision();
        if fresh {
            return Task::none();
        }
        self.start_weak()
    }

    /// Measure the project's files, as its page is opened.
    pub(crate) fn start_weak(&mut self) -> Task<Message> {
        self.measure_weak(false)
    }

    /// Measure the project's files: read here, or from the host of a
    /// remote project; then rank them with each file's churn. `unasked`:
    /// again, under the page open over a change — nothing is said of it.
    pub(crate) fn measure_weak(&mut self, unasked: bool) -> Task<Message> {
        if self.proj.weak.building {
            return Task::none();
        }
        let Some(project) = self.proj.project.as_ref() else {
            return Task::none();
        };
        let root = project.root.clone();
        let files = code_files(&project.files);
        let documents = documents_of(project);
        let rev = self.proj.registry.revision();
        self.proj.weak.building = true;
        self.proj.weak.failed = None;
        self.proj.weak.rev = rev;
        if !unasked {
            self.status = tr!("Looking for weak spots…").into();
        }
        let churn: Vec<(String, u32)> = self
            .proj
            .churn
            .as_ref()
            .map(|c| {
                c.by_file
                    .iter()
                    .filter_map(|(abs, (commits, _))| {
                        Some((
                            clew_core::rel_string(abs.strip_prefix(&root).ok()?),
                            *commits,
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let rank = move |spots: Vec<Spot>| {
            let churn: std::collections::HashMap<String, u32> = churn.into_iter().collect();
            // One more than the page lists, for it to tell a list cut
            // short from one that ends there.
            weakspots::rank(spots, |rel| churn.get(rel).copied(), SHOWN + 1)
        };
        let stamp = self.stamp();
        let count = files.len();
        let done = move |result| {
            Message::Weak(WeakMsg::Built {
                stamp: stamp.clone(),
                rev,
                files: count,
                result,
            })
        };
        if !self.local_project_state() {
            let ai = self.ai_client();
            let rels: Vec<String> = files.iter().map(|(rel, ..)| rel.clone()).collect();
            let langs: std::collections::HashMap<String, &'static str> = files
                .into_iter()
                .map(|(rel, _, lang)| (rel, lang))
                .collect();
            return Task::perform(
                async move {
                    let ai = &ai;
                    let ask = move |rels| ai.request(clew_protocol::Request::ReadSources { rels });
                    let host = crate::sources::read(rels, ask).await;
                    if let (Some((rel, why)), true) = (host.unread.first(), host.files.is_empty()) {
                        return Err(match why {
                            Some(why) => tr!(
                                "could not read {file} from the remote host: {reason}",
                                file = rel,
                                reason = why
                            ),
                            None => tr!("could not read {file} from the remote host", file = rel),
                        });
                    }
                    let texts: Vec<(String, String, &'static str)> = host
                        .files
                        .into_iter()
                        .filter_map(|(rel, text)| {
                            let lang = *langs.get(&rel)?;
                            Some((rel, text, lang))
                        })
                        .collect();
                    tokio::task::spawn_blocking(move || rank(measure_all(texts, documents)))
                        .await
                        .map_err(|_| tr!("the weak spots pass failed unexpectedly").to_string())
                },
                done,
            );
        }
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let texts: Vec<(String, String, &'static str)> = files
                        .into_iter()
                        .filter_map(|(rel, abs, lang)| {
                            let cap = match lang {
                                "sql" => MAX_SQL_BYTES,
                                lang if is_document(lang) => MAX_DOCUMENT_BYTES,
                                _ => MAX_FILE_BYTES,
                            };
                            let bytes =
                                clew_core::fs_scan::read_confined_bytes_capped(&root, &abs, cap)?;
                            Some((rel, text_of(bytes, lang)?, lang))
                        })
                        .collect();
                    rank(measure_all(texts, documents))
                })
                .await
                .map_err(|_| tr!("the weak spots pass failed unexpectedly").to_string())
            },
            done,
        )
    }

    /// A pass's spots, for the registry revision `rev` it measured.
    fn on_weak_built(
        &mut self,
        rev: u64,
        files: usize,
        result: Result<Vec<Spot>, String>,
    ) -> Task<Message> {
        if rev != self.proj.weak.rev {
            // Measured with a history read anew since (`on_churn_loaded`):
            // not the answer, and the pass is over — left as under way, the
            // page showed work that no pass would end.
            self.proj.weak.building = false;
            return Task::none();
        }
        self.proj.weak.building = false;
        // Said on the status line only when its page is not there to say
        // it: said beside the page, it stood on after the page was put
        // away for another ("No weak spots" over the glossary).
        let say = !self.proj.weak.showing;
        if !say {
            self.settle_status(&[tr!("Looking for weak spots…")]);
        }
        match result {
            Ok(mut spots) => {
                self.proj.weak.more = spots.len() > SHOWN;
                spots.truncate(SHOWN);
                // "0 weak spots found" read as a count of nothing.
                if say {
                    self.status = if spots.is_empty() {
                        tr!("No weak spots").into()
                    } else {
                        trn!("1 weak spot found", "{n} weak spots found", spots.len())
                    };
                }
                self.proj.weak.files = files;
                self.proj.weak.spots = Some(Arc::new(spots));
            }
            Err(why) => {
                if say {
                    self.status = tr!("No weak spots: {why}", why = why.clone());
                }
                self.proj.weak.failed = Some(why);
            }
        }
        Task::none()
    }

    /// The `i`th spot.
    fn weak_spot(&self, i: usize) -> Option<Spot> {
        self.proj.weak.spots.as_ref()?.get(i).cloned()
    }

    /// Handle a [`WeakMsg`].
    pub(crate) fn update_weak(&mut self, message: WeakMsg) -> Task<Message> {
        match message {
            WeakMsg::Show => self.on_weak_show(),
            WeakMsg::Built {
                rev, files, result, ..
            } => self.on_weak_built(rev, files, result),
            WeakMsg::Open(i) => {
                let Some(spot) = self.weak_spot(i) else {
                    return Task::none();
                };
                let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone()) else {
                    return Task::none();
                };
                // Opening the file puts the page away, as it does every page.
                self.open_file(root.join(&spot.rel), Some(spot.line), true)
            }
            WeakMsg::AskWhy(i) => {
                let Some(spot) = self.weak_spot(i) else {
                    return Task::none();
                };
                let place = format!("{}:{}", spot.rel, spot.line);
                let reasons: Vec<String> =
                    spot.reasons.iter().map(crate::ui::reason_words).collect();
                let question = if spot.name.is_empty() && crate::ui::only_notes(&spot) {
                    tr!(
                        "Review the notes left in {place} ({reasons}). What do they say is wrong, and does the code bear it out?",
                        place = place,
                        reasons = reasons.join(", ")
                    )
                } else if crate::ui::of_a_document(&spot) && spot.kind != "function" {
                    tr!(
                        "Review “{name}” at {place} ({reasons}). What is wrong there, and how could it be put right?",
                        name = crate::ui::spot_name(&spot),
                        place = place,
                        reasons = reasons.join(", ")
                    )
                } else {
                    tr!(
                        "Review {name} at {place} ({reasons}). Is it risky, what could go wrong, and how could it be made safer or simpler?",
                        name = crate::ui::spot_name(&spot),
                        place = place,
                        reasons = reasons.join(", ")
                    )
                };
                self.reveal_ask();
                // Asked apart from what the reader is writing in Ask, which
                // it replaced; and as a question pressed, not one said —
                // it took the field's word for that, and after a question
                // said aloud its answer was read aloud.
                self.ask_typed(question.to_string())
            }
            WeakMsg::Close => {
                self.proj.weak.showing = false;
                Task::none()
            }
        }
    }
}

#[cfg(test)]
mod schema_tests {
    use super::*;

    /// A project's SQL is measured beside its code: the schema's and the
    /// migrations' weak spots among the functions'.
    #[test]
    fn a_projects_sql_has_weak_spots_beside_its_code() {
        let files = vec![
            (
                "db/migrations/0001.sql".to_string(),
                "CREATE TABLE users (id uuid PRIMARY KEY, email text, at timestamptz);\nCREATE TABLE events (name text);\n".to_string(),
                "sql",
            ),
            (
                "db/migrations/0002.sql".to_string(),
                "ALTER TABLE users DROP COLUMN email;\n".to_string(),
                "sql",
            ),
            (
                "src/lib.rs".to_string(),
                "fn load() -> u32 {\n    let x: Option<u32> = None;\n    x.unwrap()\n}\n".to_string(),
                "rust",
            ),
        ];
        let spots = measure_all(files, Some(0));
        let named: Vec<(&str, &str)> = spots
            .iter()
            .map(|s| (s.rel.as_str(), s.name.as_str()))
            .collect();
        assert!(
            named.contains(&("db/migrations/0001.sql", "events")),
            "no primary key: {named:?}"
        );
        assert!(
            named.contains(&("db/migrations/0002.sql", "users")),
            "drops data: {named:?}"
        );
        assert!(
            named.contains(&("src/lib.rs", "load")),
            "the code's own: {named:?}"
        );
        assert!(
            schema_file("db/migrate/20240101_x.rb", "ruby")
                && !schema_file("app/models/user.rb", "ruby")
        );
    }
}
