//! Ask's sessions: each conversation with Clew about a project, kept so the
//! reader can start a new one and go back to an earlier one — with its
//! answers as the context of what is asked next.
//!
//! They are kept in clew's own data for the project (the derived-artifact
//! directory, `clew_core::derived::dir`), never in the repository: what the
//! reader asked about a codebase is theirs, not the codebase's. A remote
//! project's are kept on this machine, keyed by its host, as its other
//! derived files are.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use clew_core::kept::{self, Format, Kept};
use clew_core::statefile::StoreError;
use iced::Task;
use serde::{Deserialize, Serialize};

use crate::app::model::AskTurn;
use crate::{App, Message};
use crate::{tr, tr_noop};

/// The most sessions kept: the oldest go past it.
pub(crate) const MAX_SESSIONS: usize = 50;
/// The longest a session's name grows, in characters.
const TITLE_CHARS: usize = 48;
/// The name of a session whose first question has no words: kept in
/// English, as the session is, and shown in the reader's language
/// ([`shown_title`]).
const UNTITLED: &str = tr_noop!("Untitled");

/// One question of a session and its answer, as kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedTurn {
    pub question: String,
    /// Said rather than typed.
    #[serde(default)]
    pub spoken: bool,
    /// The answer, as the markdown it was written in.
    pub answer: String,
}

/// A conversation with Clew about the project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AskSession {
    pub id: u64,
    /// Its name: its first question, cut short.
    pub title: String,
    /// When it was last asked in, in seconds since the epoch.
    pub updated: i64,
    pub turns: Vec<SavedTurn>,
}

/// The file the sessions are kept in, in the project's derived directory.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct SessionsFile {
    sessions: Vec<AskSession>,
}

impl Kept for SessionsFile {
    const FILE: &'static str = "ask-sessions.json";
    const FORMAT: Format = Format {
        told_by: &["id"],
        ..Format::numbered_in("version")
    };
}

/// A session's name for its first question: its first line, cut short.
pub(crate) fn title_of(question: &str) -> String {
    let line = question.lines().map(str::trim).find(|l| !l.is_empty());
    let line = line.unwrap_or(UNTITLED);
    if line.chars().count() <= TITLE_CHARS {
        return line.to_string();
    }
    let cut: String = line.chars().take(TITLE_CHARS - 1).collect();
    format!("{}…", cut.trim_end())
}

/// A session's name as the menu and the card show it: as kept, but for
/// [`UNTITLED`], said in the reader's language — and its code marks as the
/// reader's quotation marks ("What calls “cents”?"), not backticks.
pub(crate) fn shown_title(title: &str) -> std::borrow::Cow<'_, str> {
    if title == UNTITLED {
        std::borrow::Cow::Borrowed(crate::i18n::lookup(UNTITLED))
    } else {
        crate::i18n::quoted(title)
    }
}

/// Now, in seconds since the epoch.
pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// When a session was last asked in, as a reader says it: "just now", "5
/// min ago", "3 h ago" today, else its day ("Nov 3").
pub(crate) fn when(updated: i64, now: i64) -> String {
    let ago = (now - updated).max(0);
    match ago {
        0..60 => tr!("just now").to_string(),
        60..3_600 => tr!("{n} min ago", n = ago / 60),
        3_600..86_400 => tr!("{n} h ago", n = ago / 3_600),
        _ => crate::ui::short_date(updated, now),
    }
}

/// How a session answers a search: found, and — when what was looked for
/// is in its questions or answers rather than its name — the passage it is
/// in.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Found {
    pub passage: Option<String>,
}

/// How much of a question or answer is shown around a word found in it.
const PASSAGE_CHARS: usize = 64;

/// Whether `session` has every word of `query` in it — its name, its
/// questions or its answers, in any case — and where. An empty query finds
/// every session, no passage shown.
pub(crate) fn search(session: &AskSession, query: &str) -> Option<Found> {
    let words: Vec<String> = query.split_whitespace().map(fold).collect();
    if words.is_empty() {
        return Some(Found { passage: None });
    }
    let title = fold(&session.title);
    let texts: Vec<&str> = session
        .turns
        .iter()
        .flat_map(|t| [t.question.as_str(), t.answer.as_str()])
        .collect();
    let lowered: Vec<String> = texts.iter().map(|t| fold(t)).collect();
    let everywhere =
        |word: &String| title.contains(word) || lowered.iter().any(|t| t.contains(word));
    if !words.iter().all(everywhere) {
        return None;
    }
    if words.iter().all(|w| title.contains(w)) {
        return Some(Found { passage: None });
    }
    // The first passage holding a word the name does not.
    let word = words.iter().find(|w| !title.contains(w.as_str()))?;
    let passage = texts.iter().zip(&lowered).find_map(|(text, low)| {
        low.find(word.as_str())
            .map(|at| passage_around(text, low, at))
    });
    Some(Found { passage })
}

/// `text` in lowercase, a character for a character: what a search
/// compares. `str::to_lowercase` makes "İ" two ("i̇", an i and a combining
/// dot); here it is "i", so "istemci" is found in "İSTEMCİ", and the two
/// have as many characters, each where the other's is.
fn fold(text: &str) -> String {
    text.chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect()
}

/// The line of `text` around byte `at` of its [`fold`] `low`, cut to
/// [`PASSAGE_CHARS`], with an ellipsis where it was cut.
fn passage_around(text: &str, low: &str, at: usize) -> String {
    // Folded, the text keeps its characters: the one at `at` is the same
    // character of `text`.
    let char_at = low[..at].chars().count();
    let chars: Vec<char> = text.chars().collect();
    let char_at = char_at.min(chars.len());
    let line_start = chars[..char_at]
        .iter()
        .rposition(|&c| c == '\n')
        .map_or(0, |i| i + 1);
    let line_end = chars[char_at..]
        .iter()
        .position(|&c| c == '\n')
        .map_or(chars.len(), |i| char_at + i);
    // A line that fits is shown whole; a longer one, around the word.
    let (mut start, mut end) = if line_end - line_start <= PASSAGE_CHARS {
        (line_start, line_end)
    } else {
        let start = char_at.saturating_sub(PASSAGE_CHARS / 3).max(line_start);
        (start, (start + PASSAGE_CHARS).min(line_end))
    };
    // Cut between words, never through one: forward to the next word's
    // start, back to the last word's end (but never past the word found).
    if start > line_start
        && let Some(gap) = chars[start..char_at].iter().position(|c| c.is_whitespace())
    {
        start += gap + 1;
    }
    if end < line_end
        && let Some(gap) = chars[char_at..end].iter().rposition(|c| c.is_whitespace())
    {
        end = char_at + gap;
    }
    let body: String = chars[start..end].iter().collect();
    let body = body.trim();
    format!(
        "{}{body}{}",
        if start > line_start { "…" } else { "" },
        if end < line_end { "…" } else { "" }
    )
}

fn newest_first(sessions: &mut [AskSession]) {
    sessions.sort_by_key(|s| std::cmp::Reverse(s.updated));
}

/// The sessions kept in `dir`, newest first: none where there are none yet,
/// and why not where there is a file this clew must leave alone.
pub(crate) fn load(dir: &Path) -> Result<Vec<AskSession>, StoreError> {
    let mut sessions = kept::load::<SessionsFile>(dir)?
        .unwrap_or_default()
        .sessions;
    newest_first(&mut sessions);
    Ok(sessions)
}

/// Apply one change to the sessions kept in `dir` as they are now, newest
/// first, and keep the result: the sessions the caller adopts
/// ([`kept::edit`]). `mine` are its own, changed for this run alone where
/// they cannot be kept, and the `Err` says why.
pub(crate) fn edit(
    dir: &Path,
    mine: &[AskSession],
    change: impl FnOnce(&mut Vec<AskSession>),
) -> (Vec<AskSession>, std::io::Result<()>) {
    let mine = SessionsFile {
        sessions: mine.to_vec(),
    };
    let (file, saved) = kept::edit(dir, mine, |file| {
        newest_first(&mut file.sessions);
        change(&mut file.sessions);
    });
    (file.sessions, saved)
}

/// `sessions`, and no other, kept in `dir`.
#[cfg(test)]
pub(crate) fn save(dir: &Path, sessions: &[AskSession]) -> std::io::Result<()> {
    edit(dir, &[], |kept| *kept = sessions.to_vec()).1
}

impl App {
    /// The sessions kept for the project just opened, the card on a new one.
    /// A file that cannot be used is said with the project's others
    /// (`on_project_state_loaded`).
    pub(crate) fn restore_ask_sessions(&mut self) {
        self.proj.ask_session = None;
        let Some(dir) = &self.proj.derived_dir else {
            self.proj.ask_sessions.clear();
            return;
        };
        self.proj.ask_sessions = load(dir).unwrap_or_else(|e| {
            let file = dir.join(SessionsFile::FILE);
            self.proj.inflight.unused.add(&file, &e);
            Vec::new()
        });
    }

    /// Keep the conversation on screen as its session, newest first, and
    /// write the sessions out. A conversation with nothing answered yet is
    /// no session — and what the window did for the asking
    /// (`App::end_turn_in_window`) is no part of one: nothing was answered.
    pub(crate) fn keep_ask_session(&mut self) {
        let turns: Vec<SavedTurn> = self
            .proj
            .ask_turns
            .iter()
            .filter(|t| !t.streaming && !t.extras.window_did)
            .map(|t| SavedTurn {
                question: t.question.clone(),
                spoken: t.spoken,
                answer: t.answer_md.clone(),
            })
            .collect();
        let Some(first) = turns.first() else {
            return;
        };
        // Only looked at, not asked in: it keeps its place, and the file is
        // left as it is.
        if let Some(id) = self.proj.ask_session
            && self
                .proj
                .ask_sessions
                .iter()
                .any(|s| s.id == id && s.turns == turns)
        {
            return;
        }
        let title = self
            .proj
            .ask_session
            .and_then(|id| self.proj.ask_sessions.iter().find(|s| s.id == id))
            .map_or_else(|| title_of(&first.question), |s| s.title.clone());
        // A new session's id is past every one kept: in the file, where
        // another window may have kept one since, and in this window's list.
        let past = self.proj.ask_sessions.iter().map(|s| s.id).max();
        let mut kept = self.proj.ask_session;
        self.edit_ask_sessions(|sessions| {
            let id = *kept.get_or_insert_with(|| {
                sessions.iter().map(|s| s.id).chain(past).max().unwrap_or(0) + 1
            });
            // Never fewer than there are: a later clew may keep more.
            let most = sessions.len().max(MAX_SESSIONS);
            sessions.retain(|s| s.id != id);
            sessions.insert(
                0,
                AskSession {
                    id,
                    title,
                    updated: now(),
                    turns,
                },
            );
            sessions.truncate(most);
        });
        self.proj.ask_session = kept;
    }

    /// Apply `change` to the sessions as they are kept ([`edit`]), with
    /// what other windows on the project kept since this one read them,
    /// and take the result as this window's. With no data directory, to
    /// this window's own: they are kept for this run only.
    fn edit_ask_sessions(&mut self, change: impl FnOnce(&mut Vec<AskSession>)) {
        let Some(dir) = self.proj.derived_dir.clone() else {
            change(&mut self.proj.ask_sessions);
            return;
        };
        let (sessions, saved) = edit(&dir, &self.proj.ask_sessions, change);
        self.proj.ask_sessions = sessions;
        if let Err(e) = saved {
            self.status = tr!(
                "Could not save Ask sessions: {error}",
                error = crate::i18n::message(&e.to_string())
            );
        }
    }

    /// The conversation on screen let go — its streams stopped, its pinned
    /// code and the ACP agent's session with it — for another to take its
    /// place.
    fn leave_ask_session(&mut self) -> Task<Message> {
        // What is said of the conversation left ends with it — what was
        // written of an answer can still be being said.
        self.stop_speaking();
        let mut stop = self.stop_ask_streams();
        // An answer clew's agent or the server writes is stopped there, and
        // its turn left open for the server's closing notification, which
        // finds no turn once the card is cleared. Closed here, as a stream
        // on this machine is, the question and what was written of its
        // answer are kept with the session.
        let open: Vec<u64> = self
            .proj
            .ask_turns
            .iter()
            .filter(|t| t.streaming)
            .map(|t| t.stream)
            .collect();
        for stream in open {
            let closed = self.on_ask_stream_ended(stream, clew_protocol::StreamOutcome::Stopped);
            stop = Task::batch([stop, closed]);
        }
        self.keep_ask_session();
        self.proj.ask_turns.clear();
        // A failure standing on the status bar was of that conversation:
        // its Try again named a turn of it.
        self.forget_failure_of(crate::app::state::FailureOf::Ask);
        // What was queued was for that conversation.
        self.proj.ask_queue.clear();
        self.proj.ask_queue_held = false;
        self.proj.ask_pins.clear();
        self.proj.asking = false;
        if let Some(link) = self.proj.acp.as_mut() {
            link.session = None;
            link.options.clear();
        }
        self.ask_sessions_menu = false;
        self.ask_sessions_query.clear();
        stop
    }

    /// Start a new session: an empty card, the last one kept in the menu.
    pub(crate) fn new_ask_session(&mut self) -> Task<Message> {
        let stop = self.leave_ask_session();
        self.proj.ask_session = None;
        self.reveal_ask();
        // A new session: questions to try written afresh.
        let suggest = self.ask_for_suggestions(true);
        Task::batch([stop, self.on_open_ask(), suggest])
    }

    /// Go back to session `id`: its questions and answers on the card, the
    /// context of what is asked next.
    pub(crate) fn switch_ask_session(&mut self, id: u64) -> Task<Message> {
        if self.proj.ask_session == Some(id) {
            self.ask_sessions_menu = false;
            self.ask_sessions_query.clear();
            return Task::none();
        }
        let Some(session) = self.proj.ask_sessions.iter().find(|s| s.id == id).cloned() else {
            return Task::none();
        };
        let stop = self.leave_ask_session();
        // The conversation left, kept, can put the oldest session past
        // MAX_SESSIONS — this one, when it is that oldest. It is the one
        // shown: it stays, and the oldest of the others goes in its place.
        if !self.proj.ask_sessions.iter().any(|s| s.id == id) {
            let shown = session.clone();
            self.edit_ask_sessions(|sessions| {
                if !sessions.iter().any(|s| s.id == id) {
                    sessions.push(shown);
                    sessions.sort_by_key(|s| std::cmp::Reverse(s.updated));
                }
                if sessions.len() > MAX_SESSIONS
                    && let Some(oldest) = sessions.iter().rposition(|s| s.id != id)
                {
                    sessions.remove(oldest);
                }
            });
        }
        self.proj.ask_session = Some(id);
        let mut tasks = vec![stop];
        for turn in session.turns {
            let stream = self
                .next_req_id
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let (answer, task) = self.prepare_segments(&turn.answer);
            tasks.push(task);
            self.proj.ask_turns.push(AskTurn {
                stream,
                question: turn.question,
                spoken: turn.spoken,
                answer_md: turn.answer,
                answer,
                ..AskTurn::default()
            });
        }
        self.reveal_ask();
        Task::batch(tasks)
    }

    /// Forget session `id`; the one on screen, forgotten, leaves an empty
    /// card in its place.
    pub(crate) fn delete_ask_session(&mut self, id: u64) -> Task<Message> {
        let stop = if self.proj.ask_session == Some(id) {
            // What is said of it goes with it.
            self.stop_speaking();
            let stop = self.stop_ask_streams();
            self.proj.ask_turns.clear();
            self.forget_failure_of(crate::app::state::FailureOf::Ask);
            self.proj.ask_queue.clear();
            self.proj.ask_queue_held = false;
            self.proj.ask_pins.clear();
            self.proj.asking = false;
            self.proj.ask_session = None;
            stop
        } else {
            Task::none()
        };
        self.edit_ask_sessions(|sessions| sessions.retain(|s| s.id != id));
        stop
    }

    /// The sessions the menu's search finds, newest first, each with how it
    /// was found.
    pub(crate) fn found_ask_sessions(&self) -> Vec<(&AskSession, Found)> {
        self.proj
            .ask_sessions
            .iter()
            .filter_map(|s| search(s, &self.ask_sessions_query).map(|found| (s, found)))
            .collect()
    }

    /// The name of the session on screen, as the card shows it: "New
    /// session" until something has been asked in it.
    pub(crate) fn ask_session_title(&self) -> String {
        self.proj
            .ask_session
            .and_then(|id| self.proj.ask_sessions.iter().find(|s| s.id == id))
            .map(|s| s.title.clone())
            .or_else(|| self.proj.ask_turns.first().map(|t| title_of(&t.question)))
            .map(|title| shown_title(&title).to_string())
            .unwrap_or_else(|| tr!("New Session").to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A session is named for its first question's first line, cut short.
    #[test]
    fn a_session_is_named_for_its_first_question() {
        assert_eq!(title_of("Where is auth done?"), "Where is auth done?");
        assert_eq!(title_of("\n  Why this?\nand more"), "Why this?");
        let long = "Where does the server turn the files that changed into rels it sends?";
        let title = title_of(long);
        assert!(
            title.ends_with('…') && title.chars().count() <= TITLE_CHARS,
            "{title}"
        );
        assert_eq!(title_of("   "), "Untitled");
    }

    /// When a session was last asked in, as a reader says it.
    #[test]
    fn when_reads_as_a_reader_says_it() {
        let now = 1_793_000_000;
        assert_eq!(when(now - 5, now), "just now");
        assert_eq!(when(now - 300, now), "5 min ago");
        assert_eq!(when(now - 3 * 3_600, now), "3 h ago");
        assert_eq!(
            when(now - 3 * 86_400, now),
            crate::ui::short_date(now - 3 * 86_400, now)
        );
    }

    /// A search finds a session with every word of it in its name, its
    /// questions or its answers, in any case; found past its name, it says
    /// the passage, cut short around the word.
    #[test]
    fn a_search_finds_sessions_by_what_was_asked_and_answered() {
        let session = AskSession {
            id: 1,
            title: "Where is the origin?".into(),
            updated: 0,
            turns: vec![
                SavedTurn {
                    question: "Where is the origin?".into(),
                    spoken: false,
                    answer: "It is set in `origin.rs`, by `set_origin`.\nThe server reads it \
                             when a project opens, then keeps it for the whole session it \
                             serves, so a later change waits for a reopen."
                        .into(),
                },
                SavedTurn {
                    question: "And the WATCHER?".into(),
                    spoken: true,
                    answer: "The watcher batches changes.".into(),
                },
            ],
        };
        assert_eq!(search(&session, ""), Some(Found { passage: None }));
        assert_eq!(
            search(&session, "ORIGIN"),
            Some(Found { passage: None }),
            "its name"
        );
        let found = search(&session, "origin set_origin").expect("both words");
        assert_eq!(
            found.passage.as_deref(),
            Some("It is set in `origin.rs`, by `set_origin`.")
        );
        let found = search(&session, "reopen").expect("in an answer");
        let passage = found.passage.unwrap();
        assert!(
            passage.starts_with('…') && passage.contains("reopen"),
            "{passage}"
        );
        assert!(
            passage.starts_with("…when")
                || passage.starts_with("…then")
                || passage[3..].starts_with(char::is_alphabetic),
            "starts on a word: {passage}"
        );
        assert!(
            !passage.contains(" a…") && !passage.ends_with(" …"),
            "{passage}"
        );
        assert!(passage.chars().count() <= PASSAGE_CHARS + 2, "{passage}");
        assert_eq!(
            search(&session, "watcher").and_then(|f| f.passage),
            Some("And the WATCHER?".into()),
            "in any case, the first passage holding it"
        );
        assert_eq!(search(&session, "origin nowhere"), None, "every word");
    }

    /// A search folds case a character for a character: "İ" is "i", so a
    /// query typed in lowercase finds Turkish capitals, and the passage
    /// shown holds what was found however many "İ" come before it.
    #[test]
    fn a_search_finds_what_follows_turkish_capitals() {
        let answer = format!(
            "{}config değeri burada ayarlanır ve sunucu açıldığında okunur, sonra tüm \
             oturum boyunca tutulur",
            "İSTEMCİ İÇİN İLK İSTEK ".repeat(4)
        );
        let session = AskSession {
            id: 1,
            title: "Sunucu".into(),
            updated: 0,
            turns: vec![SavedTurn {
                question: "Nerede?".into(),
                spoken: false,
                answer,
            }],
        };
        let passage = search(&session, "config")
            .and_then(|found| found.passage)
            .expect("in the answer");
        assert!(passage.contains("config"), "{passage}");
        let passage = search(&session, "istemci")
            .and_then(|found| found.passage)
            .expect("as typed, in lowercase");
        assert!(passage.contains("İSTEMCİ"), "{passage}");
        assert!(search(&session, "İçin").is_some());
    }

    fn session(id: u64, updated: i64) -> AskSession {
        AskSession {
            id,
            title: format!("s{id}"),
            updated,
            turns: vec![SavedTurn {
                question: "q".into(),
                spoken: id == 2,
                answer: "a".into(),
            }],
        }
    }

    /// Kept and read back, newest first.
    #[test]
    fn sessions_are_kept_and_read_back() {
        let dir = clew_core::testutil::TempDir::new("ask-sessions-file");
        assert_eq!(load(&dir).unwrap(), []);
        save(&dir, &[session(1, 10), session(2, 30)]).unwrap();
        assert_eq!(load(&dir).unwrap(), [session(2, 30), session(1, 10)]);
    }

    /// A file a later clew wrote, and one that is damaged, are not read as
    /// no sessions: so read, the next answer was written over every
    /// conversation in them. They are left as they are, and the session is
    /// kept for the run.
    #[test]
    fn sessions_that_cannot_be_read_are_not_written_over() {
        let dir = clew_core::testutil::TempDir::new("ask-sessions-unread");
        let file = dir.join(SessionsFile::FILE);
        for theirs in [
            r#"{"version":2,"threads":[{"id":1}]}"#,
            r#"{"version":1,"sessions":[{"id":1,"title":"Whe"#,
        ] {
            std::fs::write(&file, theirs).unwrap();
            assert!(load(&dir).is_err(), "{theirs}");
            let mine = [session(4, 40)];
            let (now, saved) = edit(&dir, &mine, |kept| kept.insert(0, session(5, 50)));
            assert!(clew_core::statefile::is_refusal(&saved.unwrap_err()));
            assert_eq!(now, [session(5, 50), session(4, 40)], "for the run");
            assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs);
        }
    }
}
