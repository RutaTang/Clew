//! The pictures of the people whose commits a project's history lists: each
//! their own from the project's host, and their initial on a grey disc
//! until it comes and where there is none.
//!
//! What is asked, and of whom: the host the checkout's `origin` names — a
//! repository on GitHub — for who made its commits, and then for each
//! one's picture. With no name and no key: a repository that is not
//! everyone's to read answers "not found", once, and is not asked again
//! that run. Nothing is asked for a project read on another machine, or for
//! one whose origin is anywhere else: a commit says who made it by a name
//! and an address, and no one but its own host is told either.
//!
//! A picture is kept on disk for a week, so a history read again is drawn
//! with its people at once; an older copy is drawn while a new one is
//! asked for, and stays where none comes. That the host knows no one for a
//! name is kept as well, as a file of nothing.

use std::collections::VecDeque;
use std::time::{Duration, Instant, SystemTime};

use iced::widget::image::Handle;

use crate::app::prelude::*;
use crate::app::rpc::GitSource;
use crate::*;

/// A project's repository on GitHub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Home {
    pub owner: String,
    pub repo: String,
}

/// Whether the project's [`Home`] was read from its checkout.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum HomeRead {
    #[default]
    No,
    Reading,
    /// Read: `None` for a checkout with no origin on GitHub.
    Read(Option<Home>),
}

/// What is known of an author's picture.
#[derive(Debug, Clone)]
pub enum Face {
    /// Not kept, and not asked for: asked when the host may be.
    Wanted,
    /// The host is being asked, or the picture is on its way.
    Asked,
    Picture(Handle),
    /// The host knows no one for the name, or showed no picture.
    Nobody,
}

/// What the lists that name authors hold, as far as it says whether they
/// changed: the authors are gathered again only when it does. A number
/// made of every commit listed, in its order ([`fold_in`]). How many
/// there are, with when the list was asked for, said the same of a page
/// read anew from its top — another search's hundred, the hundred after a
/// pull — as of the page it took the place of, and its authors were never
/// met: their initials stood where their pictures should.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Listed {
    /// Whether any commit is listed.
    any: bool,
    commits: u64,
}

/// The commits `shas` names, a list of them, folded into `listed` in their
/// order: another number when any of them is another, or in another place.
fn fold_in<'a>(listed: &mut Listed, shas: impl Iterator<Item = &'a str>) {
    // (Between two lists: a commit gone from one to the next tells.)
    let mut n = listed.commits.rotate_left(17) ^ 0x9e37_79b9_7f4a_7c15;
    for sha in shas {
        for letters in sha.as_bytes().chunks(8) {
            let mut part = [0u8; 8];
            part[..letters.len()].copy_from_slice(letters);
            n = (n.rotate_left(5) ^ u64::from_le_bytes(part)).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
        listed.any = true;
    }
    listed.commits = n;
}

/// The commit the History view's search names by its id, read: listed over
/// what the words find, where it is not among them.
fn found_by_id(log: &crate::app::history::HistoryView) -> Option<&clew_protocol::CommitDetail> {
    match &log.by_id {
        Some((_, Ok(Some(found)))) => Some(found),
        _ => None,
    }
}

/// The pictures of a project's authors, by the name their commits give.
#[derive(Debug, Clone, Default)]
pub struct Faces {
    home: HomeRead,
    known: HashMap<String, Face>,
    /// A commit of each author's, the newest listed: what the host is asked
    /// about ("who made this?"). It answers with that commit and the
    /// hundred before it — the ones a list shows under it, so one question
    /// answers for most of a page.
    commit_of: HashMap<String, String>,
    /// The oldest commit of each author's listed, and the authors it is
    /// asked about in the place of their newest: the host did not have
    /// that one — a commit not pushed — and an older one of theirs it
    /// may. One's own picture was no one's on a branch with work not
    /// pushed.
    older_of: HashMap<String, String>,
    by_older: HashSet<String>,
    /// The authors to ask the host about, in the order they were met.
    to_ask: VecDeque<String>,
    /// Authors whose kept picture is old: it is drawn, and asked for again
    /// once.
    renewing: HashSet<String>,
    /// The host is being asked: one question at a time.
    looking: bool,
    /// The repository's newest commits were asked for, this run.
    newest_asked: bool,
    /// The host showed no such repository: it is not asked again this run.
    closed: bool,
    /// The host refused, or was not reached: not asked before this.
    quiet_until: Option<Instant>,
    /// When the hour being counted began, and the questions put in it
    /// ([`QUESTIONS_AN_HOUR`]).
    hour_began: Option<Instant>,
    asked_this_hour: usize,
    /// Pictures to download, `(author, address)`, and how many are on
    /// their way.
    waiting: VecDeque<(String, String)>,
    flying: usize,
    seen: Listed,
}

impl Faces {
    /// The picture of `author`, once it has come.
    pub fn picture(&self, author: &str) -> Option<&Handle> {
        match self.known.get(author) {
            Some(Face::Picture(handle)) => Some(handle),
            _ => None,
        }
    }

    /// What is known of `author`'s picture.
    #[cfg(test)]
    pub fn of(&self, author: &str) -> Option<&Face> {
        self.known.get(author)
    }

    /// `author` drawn with `picture`, as though it had come: for a test's
    /// drawing.
    #[cfg(test)]
    pub fn show(&mut self, author: &str, picture: Handle) {
        self.known
            .insert(author.to_string(), Face::Picture(picture));
    }

    /// The pictures on their way, and the ones waiting for their turn.
    #[cfg(test)]
    pub fn coming(&self) -> (usize, usize) {
        (self.flying, self.waiting.len())
    }

    /// Whether the host may be asked now.
    fn may_ask(&self, now: Instant) -> bool {
        !self.closed && self.quiet_until.is_none_or(|until| now >= until)
    }
}

/// How many authors one question to the host is about, how many questions
/// one asking makes beyond the first, and how many pictures are downloaded
/// at a time.
const ASKED_AT_ONCE: usize = 40;
const QUESTIONS: usize = 3;
const FLYING: usize = 4;
/// How long the host is left alone after it refused or was not reached.
const QUIET_FOR: Duration = Duration::from_secs(10 * 60);
/// The most questions put to the host in an hour. It answers sixty an
/// hour to one address with no key, a question about a repository that
/// has moved is two ([`ask_where_moved`]), and Clew's own look for a new
/// version asks the same host: a history of many authors, each asked
/// about by a commit of their own, used all sixty, and was refused with
/// everything else from this address until the hour was over.
const QUESTIONS_AN_HOUR: usize = 24;
const HOUR: Duration = Duration::from_secs(60 * 60);
/// How long a kept picture is drawn before it is asked for again, and how
/// long one no history asked for is kept.
const FRESH_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const KEPT_FOR: Duration = Duration::from_secs(60 * 24 * 60 * 60);
/// The largest answer read, and picture downloaded; how long either may
/// take.
const MAX_ANSWER: u64 = 4 * 1024 * 1024;
const MAX_PICTURE: u64 = 1024 * 1024;
const DEADLINE: Duration = Duration::from_secs(20);
/// The side a picture is asked for at, and kept in memory at, in pixels: a
/// disc of 18 points on a screen of three pixels to the point. And the
/// largest side read: a host that ignores the size asked sends a few
/// hundred, and nothing larger is unpacked.
const PIXELS: u32 = 64;
const MAX_SIDE: usize = 2048;

/// What the host said of the authors it was asked about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Looked {
    pub answers: Vec<(String, Answer)>,
    pub verdict: Verdict,
    /// The repository's newest commits were asked for.
    pub newest_asked: bool,
}

/// The host's word on one author.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// Their picture's address.
    At(String),
    /// It knows no one for the name: kept, for a week.
    Nobody,
    /// It does not have the commit asked about: no one, this run.
    Unknown,
    /// Not asked, or not answered.
    Unanswered,
}

/// How an asking of the host ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Answered,
    /// It shows no such repository.
    Closed,
    /// It refused, or was not reached.
    Refused,
}

/// What the host said to one question: its answer's status, and its body.
pub(crate) type Said = (u16, Vec<u8>);

/// Why a question to the host had no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    Status(u16),
    Unreached,
}

impl App {
    /// The pictures of the authors the history lists — the History view's
    /// commits, the margin's, Time Travel's — as far as each is kept, and
    /// the host asked about the rest. `None` when there is nothing to ask.
    pub(crate) fn sync_faces(&mut self) -> Option<Task<Message>> {
        let listed = self.authors_listed();
        if listed == Listed::default() || !self.local_project_state() {
            return None;
        }
        // Nothing new listed and no one to ask about, most times.
        let faces = &self.proj.faces;
        let home = match &faces.home {
            HomeRead::No => {
                let Some(GitSource::Local(root)) = self.git_source() else {
                    return None;
                };
                self.proj.faces.home = HomeRead::Reading;
                let stamp = self.stamp();
                return Some(Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || read_home(&root))
                            .await
                            .unwrap_or(None)
                    },
                    move |home| Message::History(HistoryMsg::FacesHome { stamp, home }),
                ));
            }
            HomeRead::Reading | HomeRead::Read(None) => return None,
            HomeRead::Read(Some(_))
                if listed == faces.seen && (faces.looking || faces.to_ask.is_empty()) =>
            {
                return None;
            }
            HomeRead::Read(Some(home)) => home.clone(),
        };
        if listed != self.proj.faces.seen {
            self.proj.faces.seen = listed;
            self.meet_authors(&home);
        }
        let faces = &mut self.proj.faces;
        let now = Instant::now();
        if faces.looking || faces.to_ask.is_empty() || !faces.may_ask(now) {
            return None;
        }
        // As many questions as this asking may put, counted before it
        // does: past the hour's, the rest wait for the next.
        if faces
            .hour_began
            .is_none_or(|began| now.duration_since(began) >= HOUR)
        {
            faces.hour_began = Some(now);
            faces.asked_this_hour = 0;
        }
        let questions = QUESTIONS + usize::from(!faces.newest_asked);
        if faces.asked_this_hour + questions > QUESTIONS_AN_HOUR {
            return None;
        }
        let mut about = Vec::new();
        while about.len() < ASKED_AT_ONCE
            && let Some(author) = faces.to_ask.pop_front()
        {
            let of = match faces.by_older.contains(&author) {
                true => &faces.older_of,
                false => &faces.commit_of,
            };
            let Some(commit) = of.get(&author).cloned() else {
                continue;
            };
            if let Some(face @ Face::Wanted) = faces.known.get_mut(&author) {
                *face = Face::Asked;
            }
            about.push((author, commit));
        }
        if about.is_empty() {
            return None;
        }
        faces.looking = true;
        faces.asked_this_hour += questions;
        let newest = !faces.newest_asked;
        let stamp = self.stamp();
        Some(Task::perform(
            async move {
                let unanswered = unanswered(&about);
                tokio::task::spawn_blocking(move || look(&home, &about, newest))
                    .await
                    .unwrap_or(unanswered)
            },
            move |looked| Message::History(HistoryMsg::FacesLooked { stamp, looked }),
        ))
    }

    /// What the lists that name authors hold now ([`Listed`]).
    fn authors_listed(&self) -> Listed {
        let log = &self.proj.git_log;
        let margin = match &self.proj.margin_history {
            Some((_, Some(Ok(commits)))) => commits.as_slice(),
            _ => &[],
        };
        let travel = self
            .proj
            .time_travel
            .as_ref()
            .map_or(&[][..], |travel| travel.commits.as_slice());
        let mut listed = Listed::default();
        fold_in(&mut listed, log.commits.iter().map(|c| c.sha.as_str()));
        fold_in(
            &mut listed,
            found_by_id(log).into_iter().map(|c| c.sha.as_str()),
        );
        fold_in(&mut listed, margin.iter().map(|c| c.sha.as_str()));
        fold_in(&mut listed, travel.iter().map(|c| c.sha.as_str()));
        // (Nothing listed is nothing, whatever the lists fold to.)
        match listed.any {
            true => listed,
            false => Listed::default(),
        }
    }

    /// Each author the lists name, met: drawn from the copy kept of their
    /// picture, or put down to be asked about. The commit the host is asked
    /// about is the newest of theirs listed.
    fn meet_authors(&mut self, home: &Home) {
        let proj = &mut self.proj;
        let margin = match &proj.margin_history {
            Some((_, Some(Ok(commits)))) => commits.as_slice(),
            _ => &[],
        };
        let travel = proj
            .time_travel
            .as_ref()
            .map_or(&[][..], |travel| travel.commits.as_slice());
        // (With the commit a search found by its id: its row is drawn as
        // the others are, and its author had an initial alone.)
        let found = found_by_id(&proj.git_log);
        let named = proj
            .git_log
            .commits
            .iter()
            .map(|c| (c.author.as_str(), c.sha.as_str(), c.time))
            .chain(
                found
                    .into_iter()
                    .map(|c| (c.author.as_str(), c.sha.as_str(), c.time)),
            )
            .chain(
                margin
                    .iter()
                    .chain(travel)
                    .map(|c| (c.author.as_str(), c.sha.as_str(), c.time)),
            );
        let faces = &mut proj.faces;
        let mut newest: HashMap<&str, i64> = HashMap::new();
        let mut oldest: HashMap<&str, i64> = HashMap::new();
        for (author, sha, time) in named {
            if author.is_empty() || !clew_core::git::is_hex_sha(sha) {
                continue;
            }
            let newer = newest.get(author).is_none_or(|&known| time > known);
            if newer {
                newest.insert(author, time);
                faces.commit_of.insert(author.to_string(), sha.to_string());
            }
            let older = oldest.get(author).is_none_or(|&known| time < known);
            if older {
                oldest.insert(author, time);
                faces.older_of.insert(author.to_string(), sha.to_string());
            }
            if faces.known.contains_key(author) {
                continue;
            }
            let face = match kept(home, author) {
                Some((Some(picture), fresh)) => {
                    if !fresh {
                        faces.renewing.insert(author.to_string());
                        faces.to_ask.push_back(author.to_string());
                    }
                    Face::Picture(picture)
                }
                Some((None, true)) => Face::Nobody,
                Some((None, false)) | None => {
                    faces.to_ask.push_back(author.to_string());
                    Face::Wanted
                }
            };
            faces.known.insert(author.to_string(), face);
        }
    }

    /// The project's repository on its host, read.
    pub(crate) fn on_faces_home(&mut self, home: Option<Home>) {
        self.proj.faces.home = HomeRead::Read(home);
        // The authors are met now that their pictures' place is known.
        self.proj.faces.seen = Listed::default();
    }

    /// What the host said: pictures to download, names it knows no one
    /// for, and whether it is asked again.
    pub(crate) fn on_faces_looked(&mut self, looked: Looked) -> Task<Message> {
        let faces = &mut self.proj.faces;
        faces.looking = false;
        faces.newest_asked |= looked.newest_asked;
        match looked.verdict {
            Verdict::Answered => {}
            Verdict::Closed => faces.closed = true,
            Verdict::Refused => faces.quiet_until = Some(Instant::now() + QUIET_FOR),
        }
        for (author, answer) in looked.answers {
            let renewing = faces.renewing.remove(&author);
            match answer {
                Answer::At(address) => faces.waiting.push_back((author, address)),
                Answer::Nobody => {
                    faces.known.insert(author, Face::Nobody);
                }
                // The host does not have the commit asked about — one not
                // pushed: an older one of theirs is asked about, once,
                // where the lists have one. Past that they are no one's
                // this run — but an old picture stays as it is: it went
                // for an initial, and was old again the next run.
                Answer::Unknown => {
                    let older = faces.older_of.get(&author);
                    let another = older.is_some() && older != faces.commit_of.get(&author);
                    if another && faces.by_older.insert(author.clone()) {
                        if renewing {
                            faces.renewing.insert(author.clone());
                        } else {
                            faces.known.insert(author.clone(), Face::Wanted);
                        }
                        faces.to_ask.push_back(author);
                    } else if !renewing {
                        faces.known.insert(author, Face::Nobody);
                    }
                }
                // An old picture stays as it is; one never had is asked
                // for again when the host may be, and is no one's where
                // the host shows no such repository.
                Answer::Unanswered if renewing => {}
                Answer::Unanswered if faces.closed => {
                    faces.known.insert(author, Face::Nobody);
                }
                Answer::Unanswered => {
                    faces.known.insert(author.clone(), Face::Wanted);
                    faces.to_ask.push_back(author);
                }
            }
        }
        if faces.closed {
            for author in std::mem::take(&mut faces.to_ask) {
                if let Some(face @ Face::Wanted) = faces.known.get_mut(&author) {
                    *face = Face::Nobody;
                }
            }
        }
        self.download_faces()
    }

    /// An author's picture, downloaded or not.
    pub(crate) fn on_face_came(
        &mut self,
        author: String,
        picture: Option<Handle>,
    ) -> Task<Message> {
        let faces = &mut self.proj.faces;
        faces.flying = faces.flying.saturating_sub(1);
        match picture {
            Some(picture) => {
                faces.known.insert(author, Face::Picture(picture));
            }
            // An old picture stays where no new one came.
            None => {
                if let Some(face @ Face::Asked) = faces.known.get_mut(&author) {
                    *face = Face::Nobody;
                }
            }
        }
        self.download_faces()
    }

    /// The pictures waiting, downloaded a few at a time.
    fn download_faces(&mut self) -> Task<Message> {
        let home = match &self.proj.faces.home {
            HomeRead::Read(Some(home)) => home.clone(),
            _ => return Task::none(),
        };
        let mut tasks = Vec::new();
        while self.proj.faces.flying < FLYING
            && let Some((author, address)) = self.proj.faces.waiting.pop_front()
        {
            self.proj.faces.flying += 1;
            let stamp = self.stamp();
            let (home, whose) = (home.clone(), author.clone());
            tasks.push(Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || fetch(&home, &whose, &address))
                        .await
                        .unwrap_or(None)
                },
                move |picture| {
                    Message::History(HistoryMsg::FaceCame {
                        stamp,
                        author,
                        picture,
                    })
                },
            ));
        }
        Task::batch(tasks)
    }
}

/// The repository on GitHub the checkout at `root` has for its origin.
fn read_home(root: &Path) -> Option<Home> {
    home_of(&clew_core::git::origin_url(root).ok()??)
}

/// The repository on GitHub that `origin` names, in any of the ways git
/// writes one: `https://github.com/o/r.git`, `git@github.com:o/r.git`,
/// `ssh://git@github.com/o/r`. `None` for any other host, and for what
/// names no repository.
pub(crate) fn home_of(origin: &str) -> Option<Home> {
    let origin = origin.trim();
    // "scheme://[name[:password]@]host[:port]/path", or "[name@]host:path".
    let (host, path) = match origin.split_once("://") {
        Some((_, rest)) => {
            let (authority, path) = rest.split_once('/')?;
            let host = authority
                .rsplit_once('@')
                .map_or(authority, |(_, host)| host);
            (host.split_once(':').map_or(host, |(host, _)| host), path)
        }
        None => {
            let (before, path) = origin.split_once(':')?;
            (
                before.rsplit_once('@').map_or(before, |(_, host)| host),
                path,
            )
        }
    };
    let on_github = ["github.com", "www.github.com", "ssh.github.com"]
        .iter()
        .any(|name| host.eq_ignore_ascii_case(name));
    if !on_github {
        return None;
    }
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, repo) = path.split_once('/')?;
    let named = |part: &str| {
        !part.is_empty()
            && part != "."
            && part != ".."
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    (named(owner) && named(repo)).then(|| Home {
        owner: owner.to_string(),
        repo: repo.to_string(),
    })
}

/// The answer to an asking that never ran: no one answered.
fn unanswered(about: &[(String, String)]) -> Looked {
    Looked {
        answers: about
            .iter()
            .map(|(author, _)| (author.clone(), Answer::Unanswered))
            .collect(),
        verdict: Verdict::Refused,
        newest_asked: false,
    }
}

/// Ask the host who made the commits of `about` (`(author, commit)`), its
/// newest commits first when `newest`; what it knows no one for is kept.
fn look(home: &Home, about: &[(String, String)], newest: bool) -> Looked {
    let looked = look_with(home, about, newest, &mut ask_host);
    for (author, answer) in &looked.answers {
        if *answer == Answer::Nobody
            && let Some(path) = kept_path(home, author)
        {
            keep(&path, &[]);
        }
    }
    looked
}

/// [`look`], with what asks the host given: the address asked, and the
/// answer's body or why there was none.
pub(crate) fn look_with(
    home: &Home,
    about: &[(String, String)],
    newest: bool,
    ask: &mut dyn FnMut(&str) -> Result<Vec<u8>, Refusal>,
) -> Looked {
    let commits = format!(
        "https://api.github.com/repos/{}/{}/commits?per_page=100",
        home.owner, home.repo
    );
    // Who the host says made what: an author's picture by their name, and
    // by each commit it listed.
    let mut by_name: Pictures = HashMap::new();
    let mut by_commit: Pictures = HashMap::new();
    let mut verdict = Verdict::Answered;
    let mut newest_asked = false;
    if newest {
        match ask(&commits) {
            Ok(body) => {
                newest_asked = true;
                learn(&body, &mut by_name, &mut by_commit);
            }
            // A repository with no commit on its host answers 409.
            Err(Refusal::Status(409)) => newest_asked = true,
            Err(Refusal::Status(404 | 451)) => verdict = Verdict::Closed,
            Err(_) => verdict = Verdict::Refused,
        }
    }
    // Then, of whoever its newest commits did not name — a checkout behind
    // its host, a page further down — a commit of theirs: it answers with
    // who made that one and the hundred before it.
    let mut unknown: HashSet<&str> = HashSet::new();
    let mut questions = 0;
    for (author, commit) in about {
        if verdict != Verdict::Answered || questions == QUESTIONS {
            break;
        }
        if by_name.contains_key(author) || by_commit.contains_key(commit) {
            continue;
        }
        questions += 1;
        match ask(&format!("{commits}&sha={commit}")) {
            Ok(body) => {
                learn(&body, &mut by_name, &mut by_commit);
                // Its answer begins at the commit asked about: where it
                // names no one, no one is known for it.
                if !by_name.contains_key(author) && !by_commit.contains_key(commit) {
                    unknown.insert(author);
                }
            }
            // A commit not pushed, or one its host no longer has.
            Err(Refusal::Status(404 | 409 | 422)) => {
                unknown.insert(author);
            }
            Err(_) => verdict = Verdict::Refused,
        }
    }
    let answers = about
        .iter()
        .map(|(author, commit)| {
            let known = by_name.get(author).or_else(|| by_commit.get(commit));
            let answer = match known {
                Some(Some(address)) => Answer::At(address.clone()),
                Some(None) => Answer::Nobody,
                None if unknown.contains(author.as_str()) => Answer::Unknown,
                None => Answer::Unanswered,
            };
            (author.clone(), answer)
        })
        .collect();
    Looked {
        answers,
        verdict,
        newest_asked,
    }
}

/// Pictures' addresses by a name or a commit's id: `None` where the host
/// knows no one.
type Pictures = HashMap<String, Option<String>>;

/// What the host's answer `body` says of who made its commits, added to
/// what is known by name and by commit.
fn learn(body: &[u8], by_name: &mut Pictures, by_commit: &mut Pictures) {
    for made in commits_made(body) {
        let picture = made.picture.and_then(|address| sized(&address));
        // A name the host knows by one address and not by another is drawn
        // with the picture it has.
        if !matches!(by_name.get(&made.author), Some(Some(_))) {
            by_name.insert(made.author, picture.clone());
        }
        by_commit.insert(made.sha, picture);
    }
}

/// A commit as the host lists it: its id, the name it gives for who made
/// it, and that one's picture where the host knows them.
struct Made {
    sha: String,
    author: String,
    picture: Option<String>,
}

/// The commits the host's answer `body` lists.
fn commits_made(body: &[u8]) -> Vec<Made> {
    let Ok(serde_json::Value::Array(items)) = serde_json::from_slice(body) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            Some(Made {
                sha: item.get("sha")?.as_str()?.to_string(),
                author: item
                    .get("commit")?
                    .get("author")?
                    .get("name")?
                    .as_str()?
                    .to_string(),
                picture: item
                    .get("author")
                    .and_then(|who| who.get("avatar_url"))
                    .and_then(|address| address.as_str())
                    .map(str::to_string),
            })
        })
        .collect()
}

/// The picture at `address` at the size it is drawn at — and `None` for an
/// address that is not one of GitHub's pictures: the answer that named it
/// is the host's, and nothing is downloaded from wherever it says.
fn sized(address: &str) -> Option<String> {
    let (host, _) = clew_core::net::https_host_path(address)?;
    if host != "githubusercontent.com" && !host.ends_with(".githubusercontent.com") {
        return None;
    }
    let joined = if address.contains('?') { '&' } else { '?' };
    Some(format!("{address}{joined}s={PIXELS}"))
}

#[cfg(not(test))]
fn ask_host(address: &str) -> Result<Vec<u8>, Refusal> {
    ask_github(address)
}

/// Ask GitHub at `address`, with no name and no key: its answer's body, or
/// why there was none.
pub(crate) fn ask_github(address: &str) -> Result<Vec<u8>, Refusal> {
    ask_where_moved(address, &mut ask_once)
}

/// Ask through `once` (an address: its answer's status and body), and once
/// more where the answer is that the repository has moved. A repository
/// renamed, or given to another owner, is still fetched by the name its
/// checkout has for it; GitHub's API answers that name with where the
/// repository is now, and follows nothing itself. Taken for a refusal, it
/// was asked again every ten minutes and no picture ever came.
pub(crate) fn ask_where_moved(
    address: &str,
    once: &mut dyn FnMut(&str) -> Result<Said, Refusal>,
) -> Result<Vec<u8>, Refusal> {
    let (status, body) = once(address)?;
    let moved = match status {
        200 => return Ok(body),
        301 | 302 | 307 | 308 => moved_to(&body),
        _ => None,
    };
    let Some(moved) = moved else {
        return Err(Refusal::Status(status));
    };
    match once(&moved)? {
        (200, body) => Ok(body),
        (status, _) => Err(Refusal::Status(status)),
    }
}

/// Where GitHub's answer `body` says the repository asked about is now —
/// and `None` for anywhere that is not a repository on its own API: the
/// answer is the host's, and no question goes wherever it says.
fn moved_to(body: &[u8]) -> Option<String> {
    let said: serde_json::Value = serde_json::from_slice(body).ok()?;
    let address = said.get("url")?.as_str()?;
    let (host, path) = clew_core::net::https_host_path(address)?;
    (host == "api.github.com" && path.starts_with("/repositories/")).then(|| address.to_string())
}

/// One question to GitHub at `address`: its answer's status and body.
fn ask_once(address: &str) -> Result<Said, Refusal> {
    let reply = clew_core::net::ask(
        address,
        &[
            ("Accept", "application/vnd.github+json"),
            ("X-GitHub-Api-Version", "2022-11-28"),
        ],
        None,
        clew_core::net::Limits {
            max_bytes: MAX_ANSWER,
            deadline: DEADLINE,
        },
        &|| false,
    )
    .map_err(|_| Refusal::Unreached)?;
    Ok((reply.status, reply.body))
}

/// No host is asked while testing, but by a test run by hand
/// ([`ask_github`]).
#[cfg(test)]
fn ask_host(_address: &str) -> Result<Vec<u8>, Refusal> {
    Err(Refusal::Unreached)
}

#[cfg(not(test))]
fn download(address: &str) -> Result<Vec<u8>, String> {
    get_picture(address)
}

/// The picture at `address`, downloaded.
pub(crate) fn get_picture(address: &str) -> Result<Vec<u8>, String> {
    clew_core::net::get(
        address,
        &[("Accept", "image/*")],
        clew_core::net::Limits {
            max_bytes: MAX_PICTURE,
            deadline: DEADLINE,
        },
    )
}

/// Nothing is downloaded while testing, but by a test run by hand
/// ([`get_picture`]).
#[cfg(test)]
fn download(_address: &str) -> Result<Vec<u8>, String> {
    Err("no downloads in tests".into())
}

/// `author`'s picture, downloaded from `address` and kept.
fn fetch(home: &Home, author: &str, address: &str) -> Option<Handle> {
    let bytes = download(address).ok()?;
    let picture = picture_of(&bytes)?;
    if let Some(path) = kept_path(home, author) {
        keep(&path, &bytes);
    }
    Some(picture)
}

/// `bytes` as a round picture, [`PIXELS`] across: cut to a square about
/// its middle, and what is outside the disc let through, its edge soft
/// over a pixel. `None` for what is no picture, or one too large to be a
/// face. Made round here and not by the renderer: the software renderer
/// draws a picture square whatever radius it is given.
pub(crate) fn picture_of(bytes: &[u8]) -> Option<Handle> {
    let size = imagesize::blob_size(bytes).ok()?;
    let sides = 1..=MAX_SIDE;
    if !sides.contains(&size.width) || !sides.contains(&size.height) {
        return None;
    }
    let picture = image::load_from_memory(bytes).ok()?;
    let mut pixels = picture
        .resize_to_fill(PIXELS, PIXELS, image::imageops::FilterType::Triangle)
        .into_rgba8();
    let middle = PIXELS as f32 / 2.0;
    for (x, y, pixel) in pixels.enumerate_pixels_mut() {
        let (dx, dy) = (x as f32 + 0.5 - middle, y as f32 + 0.5 - middle);
        let inside = (middle - dx.hypot(dy)).clamp(0.0, 1.0);
        pixel.0[3] = (f32::from(pixel.0[3]) * inside).round() as u8;
    }
    Some(Handle::from_rgba(PIXELS, PIXELS, pixels.into_raw()))
}

/// What is kept of `author`'s picture, and whether it is fresh: the
/// picture, or `None` where the host knew no one for the name. `None` with
/// nothing kept.
fn kept(home: &Home, author: &str) -> Option<(Option<Handle>, bool)> {
    let path = kept_path(home, author)?;
    let age = std::fs::metadata(&path)
        .ok()?
        .modified()
        .ok()
        .and_then(|at| SystemTime::now().duration_since(at).ok());
    let fresh = age.is_some_and(|age| age < FRESH_FOR);
    let bytes = std::fs::read(&path).ok()?;
    if bytes.is_empty() {
        return Some((None, fresh));
    }
    Some((Some(picture_of(&bytes)?), fresh))
}

/// Where `author`'s picture is kept: by the repository and the name, for
/// one name is two people in two projects.
fn kept_path(home: &Home, author: &str) -> Option<PathBuf> {
    let dir = clew_core::lsp::store::data_root()?.join("faces");
    let whose = format!(
        "github.com/{}/{}\n{author}",
        home.owner.to_ascii_lowercase(),
        home.repo.to_ascii_lowercase()
    );
    Some(dir.join(format!(
        "{:016x}",
        clew_core::incremental::content_hash(whose.as_bytes())
    )))
}

/// `bytes` kept as `author`'s picture, as a download keeps one: for a test
/// of a later run.
#[cfg(test)]
pub(crate) fn keep_as(home: &Home, author: &str, bytes: &[u8]) {
    keep(&kept_path(home, author).unwrap(), bytes);
}

/// Keep `bytes` at `path`, whole or not at all; copies no history has asked
/// for in two months go, once a run.
fn keep(path: &Path, bytes: &[u8]) {
    let Some(dir) = path.parent() else {
        return;
    };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    static SWEPT: std::sync::Once = std::sync::Once::new();
    SWEPT.call_once(|| {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let old = entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|at| at.elapsed().ok())
                .is_some_and(|age| age > KEPT_FOR);
            if old {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    });
    let part = path.with_extension("part");
    if std::fs::write(&part, bytes).is_ok() && std::fs::rename(&part, path).is_err() {
        let _ = std::fs::remove_file(&part);
    }
}

/// The letter that stands for `author` where no picture does: their name's
/// first, as a capital.
pub(crate) fn initial(author: &str) -> String {
    author
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_default()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn home() -> Home {
        Home {
            owner: "ada".into(),
            repo: "engine".into(),
        }
    }

    /// A repository on GitHub is read from each way git writes its origin,
    /// a name and a password in it left behind; any other host is none.
    #[test]
    fn a_repository_on_github_is_read_from_its_origin() {
        for origin in [
            "https://github.com/ada/engine.git",
            "https://github.com/ada/engine",
            "https://github.com/ada/engine/",
            "https://ada:secret@github.com/ada/engine.git",
            "http://GitHub.com/ada/engine.git",
            "git://github.com/ada/engine.git",
            "git@github.com:ada/engine.git",
            "github.com:ada/engine",
            "ssh://git@github.com/ada/engine.git",
            "ssh://git@ssh.github.com:443/ada/engine.git",
            "  git@github.com:ada/engine.git\n",
        ] {
            assert_eq!(home_of(origin), Some(home()), "{origin}");
        }
        for origin in [
            "https://gitlab.com/ada/engine.git",
            "git@example.com:ada/engine.git",
            "https://github.com.example.com/ada/engine.git",
            "https://example.com/github.com/ada/engine.git",
            "https://github.com/ada",
            "https://github.com/ada/engine/tree/main",
            "git@github.com:ada/../engine",
            "/Users/ada/engine.git",
            "C:\\code\\engine",
            "../engine",
            "",
        ] {
            assert_eq!(home_of(origin), None, "{origin}");
        }
    }

    /// A commit as the host lists one, by `name` with picture `picture`.
    fn listed(sha: &str, name: &str, picture: Option<&str>) -> serde_json::Value {
        serde_json::json!({
            "sha": sha,
            "commit": { "author": { "name": name, "email": "a@example.com" } },
            "author": picture.map(|address| serde_json::json!({
                "login": "someone",
                "avatar_url": address,
            })),
        })
    }

    const ADA: &str = "https://avatars.githubusercontent.com/u/1?v=4";
    const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const SHA_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const SHA_C: &str = "cccccccccccccccccccccccccccccccccccccccc";

    fn about(authors: &[(&str, &str)]) -> Vec<(String, String)> {
        authors
            .iter()
            .map(|(author, sha)| (author.to_string(), sha.to_string()))
            .collect()
    }

    /// The newest commits name most authors in one answer: a picture's
    /// address at the size drawn, no one for a name the host does not know,
    /// and a question of its own only for whoever they did not name.
    #[test]
    fn the_newest_commits_answer_for_most_authors() {
        let mut asked = Vec::new();
        let looked = look_with(
            &home(),
            &about(&[("Ada", SHA_A), ("Bob", SHA_B), ("Cy", SHA_C)]),
            true,
            &mut |address| {
                asked.push(address.to_string());
                let body = if address.ends_with(SHA_C) {
                    serde_json::json!([listed(SHA_C, "Cy", Some(ADA))])
                } else {
                    serde_json::json!([
                        listed("1111", "Ada", Some(ADA)),
                        listed("2222", "Bob", None),
                        // Not a commit: left out, the rest read.
                        { "sha": 3 },
                    ])
                };
                Ok(body.to_string().into_bytes())
            },
        );
        let commits = "https://api.github.com/repos/ada/engine/commits?per_page=100";
        assert_eq!(
            asked,
            [commits.to_string(), format!("{commits}&sha={SHA_C}")]
        );
        let sized = format!("{ADA}&s=64");
        assert_eq!(
            looked,
            Looked {
                answers: vec![
                    ("Ada".into(), Answer::At(sized.clone())),
                    ("Bob".into(), Answer::Nobody),
                    ("Cy".into(), Answer::At(sized)),
                ],
                verdict: Verdict::Answered,
                newest_asked: true,
            }
        );
    }

    /// The commit asked about answers for its author whatever name the
    /// host gives them; one the host does not have is no one's this run,
    /// and the questions of one asking are few.
    #[test]
    fn a_commit_answers_for_its_author() {
        let mut asked = 0;
        let authors = about(&[
            ("Ada L.", SHA_A),
            ("Bob", SHA_B),
            ("Cy", SHA_C),
            ("Di", "dddddddddddddddddddddddddddddddddddddddd"),
        ]);
        let looked = look_with(&home(), &authors, false, &mut |address| {
            asked += 1;
            if address.ends_with(SHA_A) {
                // The host has the name as the commit wrote it.
                Ok(
                    serde_json::json!([listed(SHA_A, "Ada Lovelace", Some(ADA))])
                        .to_string()
                        .into_bytes(),
                )
            } else if address.ends_with(SHA_B) {
                Err(Refusal::Status(422))
            } else {
                Ok(b"[]".to_vec())
            }
        });
        assert_eq!(asked, QUESTIONS);
        assert_eq!(
            looked.answers,
            [
                ("Ada L.".to_string(), Answer::At(format!("{ADA}&s=64"))),
                ("Bob".to_string(), Answer::Unknown),
                ("Cy".to_string(), Answer::Unknown),
                ("Di".to_string(), Answer::Unanswered),
            ]
        );
        assert_eq!(
            (looked.verdict, looked.newest_asked),
            (Verdict::Answered, false)
        );
    }

    /// A repository the host shows to no one is closed, and one question
    /// said so; a host that refuses or is not reached is left alone, with
    /// no further question.
    #[test]
    fn a_host_that_does_not_answer_is_asked_no_more() {
        for (refusal, verdict) in [
            (Refusal::Status(404), Verdict::Closed),
            (Refusal::Status(403), Verdict::Refused),
            (Refusal::Status(429), Verdict::Refused),
            (Refusal::Status(500), Verdict::Refused),
            (Refusal::Unreached, Verdict::Refused),
        ] {
            let mut asked = 0;
            let looked = look_with(
                &home(),
                &about(&[("Ada", SHA_A), ("Bob", SHA_B)]),
                true,
                &mut |_| {
                    asked += 1;
                    Err(refusal)
                },
            );
            assert_eq!(asked, 1, "{refusal:?}");
            assert_eq!(looked.verdict, verdict, "{refusal:?}");
            assert!(!looked.newest_asked);
            assert!(
                looked
                    .answers
                    .iter()
                    .all(|(_, answer)| *answer == Answer::Unanswered),
                "{refusal:?}"
            );
        }
        // Refused at a later question: what was learnt before it stands.
        let looked = look_with(
            &home(),
            &about(&[("Ada", SHA_A), ("Bob", SHA_B)]),
            true,
            &mut |address| match address.ends_with(SHA_B) {
                true => Err(Refusal::Status(403)),
                false => Ok(serde_json::json!([listed("1111", "Ada", None)])
                    .to_string()
                    .into_bytes()),
            },
        );
        assert_eq!(
            looked,
            Looked {
                answers: vec![
                    ("Ada".into(), Answer::Nobody),
                    ("Bob".into(), Answer::Unanswered),
                ],
                verdict: Verdict::Refused,
                newest_asked: true,
            }
        );
    }

    /// A repository that has moved is asked about where GitHub says it is
    /// now, once, and nowhere else: a second move is a refusal, and so is
    /// an answer that names another host or no repository.
    #[test]
    fn a_repository_that_has_moved_is_asked_about_where_it_is() {
        let old = "https://api.github.com/repos/ada/engine/commits?per_page=100";
        let now = "https://api.github.com/repositories/42/commits?per_page=100";
        let moved = |to: &str| {
            serde_json::json!({ "message": "Moved Permanently", "url": to })
                .to_string()
                .into_bytes()
        };
        let mut asked = Vec::new();
        let answer = ask_where_moved(old, &mut |address| {
            asked.push(address.to_string());
            Ok(match address == old {
                true => (301, moved(now)),
                false => (200, b"[]".to_vec()),
            })
        });
        assert_eq!(answer, Ok(b"[]".to_vec()));
        assert_eq!(asked, [old, now]);

        // Moved again where it was said to be: not followed further.
        let mut asked = 0;
        let answer = ask_where_moved(old, &mut |_| {
            asked += 1;
            Ok((301, moved(now)))
        });
        assert_eq!((answer, asked), (Err(Refusal::Status(301)), 2));

        // Anywhere else, and what names no repository: not asked at all.
        for to in [
            "https://example.com/repositories/42/commits",
            "http://api.github.com/repositories/42/commits",
            "https://api.github.com.example.com/repositories/42/commits",
            "https://api.github.com/user",
            "",
        ] {
            let mut asked = 0;
            let answer = ask_where_moved(old, &mut |_| {
                asked += 1;
                Ok((301, moved(to)))
            });
            assert_eq!((answer, asked), (Err(Refusal::Status(301)), 1), "{to}");
        }
        // Any other answer is what it was; a host not reached is that.
        let answer = ask_where_moved(old, &mut |_| Ok((403, Vec::new())));
        assert_eq!(answer, Err(Refusal::Status(403)));
        let answer = ask_where_moved(old, &mut |_| Err(Refusal::Unreached));
        assert_eq!(answer, Err(Refusal::Unreached));
    }

    /// A picture is downloaded only from GitHub's own pictures, over
    /// HTTPS: the answer naming it is not trusted to send Clew anywhere.
    #[test]
    fn a_picture_is_downloaded_only_from_githubs_own() {
        assert_eq!(sized(ADA).as_deref(), Some(format!("{ADA}&s=64").as_str()));
        assert_eq!(
            sized("https://avatars.githubusercontent.com/in/29110").as_deref(),
            Some("https://avatars.githubusercontent.com/in/29110?s=64")
        );
        for refused in [
            "http://avatars.githubusercontent.com/u/1",
            "https://example.com/u/1.png",
            "https://githubusercontent.com.example.com/u/1",
            "https://127.0.0.1/u/1",
            "file:///etc/passwd",
            "",
        ] {
            assert_eq!(sized(refused), None, "{refused}");
        }
    }

    /// A PNG, `width` by `height`, all of one colour.
    pub(crate) fn png(width: u32, height: u32) -> Vec<u8> {
        let mut out = Vec::new();
        image::RgbaImage::from_pixel(width, height, image::Rgba([200, 120, 40, 255]))
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    /// A picture is made round, at one size whatever its own: its corners
    /// let through, its middle whole. What is no picture is none, nor is
    /// one whose head claims a size no face has.
    #[test]
    fn a_picture_is_made_round() {
        for (width, height) in [(64, 64), (30, 90), (460, 460)] {
            let Some(Handle::Rgba {
                width: w,
                height: h,
                pixels,
                ..
            }) = picture_of(&png(width, height))
            else {
                panic!("{width}x{height} is no picture");
            };
            assert_eq!((w, h), (PIXELS, PIXELS));
            let alpha = |x: u32, y: u32| pixels[((y * PIXELS + x) * 4 + 3) as usize];
            assert_eq!(alpha(0, 0), 0, "a corner");
            assert_eq!(alpha(PIXELS - 1, PIXELS - 1), 0, "a corner");
            assert_eq!(alpha(PIXELS / 2, PIXELS / 2), 255, "the middle");
            assert_eq!(alpha(PIXELS / 2, 1), 255, "inside the edge");
        }
        assert!(picture_of(b"<html>Not found</html>").is_none());
        assert!(picture_of(&[]).is_none());
        // A head that says 60,000 pixels a side: not unpacked.
        let mut huge = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        huge.extend_from_slice(&60_000u32.to_be_bytes());
        huge.extend_from_slice(&60_000u32.to_be_bytes());
        huge.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
        assert!(picture_of(&huge).is_none());
    }

    /// What is kept is drawn again: a picture, or that there is none; each
    /// by its repository, and what is no picture is not kept as one.
    #[test]
    fn a_kept_picture_is_drawn_again() {
        let dir = crate::app::tests::test_dir("faces-kept");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let _data = crate::app::tests::data_dir_override(&dir);
        let home = home();
        assert!(kept(&home, "Ada").is_none());
        keep(&kept_path(&home, "Ada").unwrap(), &png(64, 64));
        keep(&kept_path(&home, "Bob").unwrap(), &[]);
        keep(&kept_path(&home, "Cy").unwrap(), b"<html>Not found</html>");
        assert!(matches!(kept(&home, "Ada"), Some((Some(_), true))));
        assert!(matches!(kept(&home, "Bob"), Some((None, true))));
        assert!(kept(&home, "Cy").is_none());
        // The same name in another repository is someone else; the
        // repository's own name is one whatever its capitals.
        let other = Home {
            owner: "ada".into(),
            repo: "other".into(),
        };
        assert!(kept(&other, "Ada").is_none());
        let shouted = Home {
            owner: "ADA".into(),
            repo: "Engine".into(),
        };
        assert!(matches!(kept(&shouted, "Ada"), Some((Some(_), true))));
    }

    /// An author's initial: their name's first letter or digit, a capital.
    #[test]
    fn an_author_is_stood_for_by_their_initial() {
        for (author, letter) in [
            ("Ruta Tang", "R"),
            ("ada", "A"),
            ("  élodie", "É"),
            ("[bot] renovate", "B"),
            ("唐", "唐"),
            ("42", "4"),
            ("", ""),
            ("…", ""),
        ] {
            assert_eq!(initial(author), letter, "{author:?}");
        }
    }
}
