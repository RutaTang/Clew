//! Speech: Clew's answers read aloud, on this computer.
//!
//! An answer to a question that was said rather than typed
//! ([`AskTurn::spoken`](crate::app::model::AskTurn)) is read aloud as it
//! streams in, a sentence at a time ([`clew_voice::say::Reader`]), by a
//! voice model the user downloaded once ([`clew_voice::speech`]) running in
//! `clew-speak` — a program beside Clew's own — and played on the default
//! output ([`clew_voice::playback`]). Nothing said or heard leaves the
//! computer.
//!
//! Which answers are read is the reader's to say
//! ([`ReadAloud`]): those to questions said
//! aloud, every one, or none.
//!
//! It stops at Esc, at the voice key — which then listens, so the reader
//! can speak over Clew as over a person — at a new question, and at Stop,
//! Clear or closing Ask. With the microphone on, the reader can also just
//! talk over Clew ([`VoicePrefs::talk_over`]): the microphone stays open
//! while Clew speaks, Clew's own voice taken out of what it hears
//! ([`clew_voice::echo`]); Clew pauses at the first words said over it, and
//! stops once they are heard to be words — not its own, heard back — or
//! goes on where it paused when they were not. With that off, the
//! microphone waits while Clew reads an answer aloud, and opens again once
//! all is said.
//!
//! [`VoicePrefs::talk_over`]: crate::app::voice::VoicePrefs::talk_over
//!
//! Its messages are [`VoiceMsg`]'s, handled here through
//! [`App::update_speech`].

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use clew_voice::playback::Player;
use clew_voice::say::{Reader, Sentence};
use clew_voice::speaker::{SayError, Speakers};
use clew_voice::speech::{self, VoiceModel};

use crate::app::prelude::*;
use crate::app::voice::{Claim, ClaimedFor, ModelDownload, ReadAloud, StopOnDrop};
use crate::*;

/// How often the output is looked at while Clew speaks: as often as the
/// microphone is while it listens, for the same meter.
pub(crate) const SPEAK_TICK: Duration = crate::app::voice::LISTEN_TICK;
/// How long the output stays open once all is played: the device's own
/// buffer still holds the last of it.
const TAIL: Duration = Duration::from_millis(350);
/// How long the output stays open waiting for more of an answer still
/// coming, before it is closed (to be opened again for what comes).
const WAIT_FOR_MORE: Duration = Duration::from_secs(5);
/// How far ahead of what is heard sentences are made: enough that the next
/// is always ready, not so much that a long answer is all made at once.
const AHEAD_SECONDS: f32 = 20.0;
/// How long a voice model stays loaded with nothing said: it holds a few
/// hundred megabytes.
const UNLOAD_AFTER: Duration = Duration::from_secs(5 * 60);

/// How long an output that reported a failure may play nothing with
/// something to play before it is taken for stopped: a device reports a
/// hiccup it then plays through, as ALSA does through PulseAudio.
const STALLED_AFTER_ERROR: Duration = Duration::from_secs(2);
/// How long an output may play nothing with something to play, failure or
/// not, before it is taken for stopped.
const STALLED: Duration = Duration::from_secs(10);

/// The speeds offered: 1 is the voice's own pace.
pub(crate) const SPEEDS: &[f32] = &[0.8, 0.9, 1.0, 1.1, 1.25, 1.5];

/// The output while Clew speaks: the system's ([`Player`]), or a test's.
pub(crate) trait Playing: Send {
    /// Play `samples` (one channel, at `rate` Hz) after what is queued.
    fn play(&self, samples: &[f32], rate: u32);
    /// The device's rate, in Hz: what is played is made at it beforehand.
    fn rate(&self) -> u32;
    /// Seconds still to play.
    fn queued_seconds(&self) -> f32;
    /// Samples played since it opened: whether it is playing at all.
    fn played(&self) -> u64;
    /// What is still to be played, taken from it, and its rate.
    fn take_rest(&self) -> (Vec<f32>, u32);
    /// Whether nothing is left to play.
    fn idle(&self) -> bool;
    /// How loud what is playing is, 0 to 1.
    fn level(&self) -> f32;
    /// A failure since it opened (the device went away).
    fn error(&self) -> Option<String>;
    /// Hold what is playing, to go on from there ([`Playing::resume`]).
    fn pause(&self);
    /// Go on playing what was held.
    fn resume(&self);
}

impl Playing for Player {
    fn play(&self, samples: &[f32], rate: u32) {
        Player::play(self, samples, rate);
    }
    fn rate(&self) -> u32 {
        Player::rate(self)
    }
    fn queued_seconds(&self) -> f32 {
        Player::queued_seconds(self)
    }
    fn played(&self) -> u64 {
        Player::played(self)
    }
    fn take_rest(&self) -> (Vec<f32>, u32) {
        Player::take_rest(self)
    }
    fn idle(&self) -> bool {
        Player::idle(self)
    }
    fn level(&self) -> f32 {
        Player::level(self)
    }
    fn error(&self) -> Option<String> {
        Player::error(self)
    }
    fn pause(&self) {
        Player::pause(self);
    }
    fn resume(&self) {
        Player::resume(self);
    }
}

/// Opens the output: the system's, or a test's. Called off the UI thread:
/// a device can take a while to open.
pub(crate) type OpenOutput = Arc<dyn Fn() -> Result<Box<dyn Playing>, String> + Send + Sync>;

fn open_system_output() -> Result<Box<dyn Playing>, String> {
    Player::start().map(|p| Box::new(p) as Box<dyn Playing>)
}

/// Close `output` off the UI thread: a device can take a while to close.
fn close_later(output: Box<dyn Playing>) {
    let _ = std::thread::Builder::new()
        .name("clew-speaker-close".into())
        .spawn(move || drop(output));
}

/// An output opened, or why it could not be.
type Opening = Result<Box<dyn Playing>, String>;

/// The output a sentence's task opened, handed over in its message — taken
/// once.
#[derive(Clone)]
pub struct Opened(Arc<std::sync::Mutex<Option<Opening>>>);

impl Opened {
    fn new(opened: Opening) -> Self {
        Opened(Arc::new(std::sync::Mutex::new(Some(opened))))
    }

    fn take(&self) -> Option<Opening> {
        self.0.lock().ok()?.take()
    }
}

impl std::fmt::Debug for Opened {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Opened")
    }
}

/// Text made speech: `clew-speak`, or a test's.
pub(crate) trait Synthesizer: Send + Sync {
    /// `text` said in `lang` by `model` (its files in `dir`), in voice
    /// `voice` at `speed`, given to `part` as it is made — whole, or a part
    /// at a time from a voice that streams: samples, one channel, and their
    /// rate.
    #[allow(clippy::too_many_arguments)]
    fn say(
        &self,
        model: &'static VoiceModel,
        dir: &Path,
        text: &str,
        lang: &str,
        voice: i32,
        speed: f32,
        part: &mut dyn FnMut(Vec<f32>, u32) -> bool,
    ) -> Result<(), SayError>;
    /// Let `model` go, if it is loaded, and do `work` — remove its files —
    /// with nothing said meanwhile: what would be is said once `work` is
    /// done.
    fn stop_while(&self, model: &'static VoiceModel, work: &mut dyn FnMut());
    /// Have `model` (its files in `dir`) loaded, nothing said: an answer to
    /// be read aloud has begun. Blocking; what fails is said when a
    /// sentence is.
    fn warm(&self, _model: &'static VoiceModel, _dir: &Path) {}
}

/// `clew-speak`, found beside Clew — or not there.
struct System {
    speakers: Option<Speakers>,
}

impl Synthesizer for System {
    fn say(
        &self,
        model: &'static VoiceModel,
        dir: &Path,
        text: &str,
        lang: &str,
        voice: i32,
        speed: f32,
        part: &mut dyn FnMut(Vec<f32>, u32) -> bool,
    ) -> Result<(), SayError> {
        match &self.speakers {
            Some(speakers) => speakers.say(model, dir, text, lang, voice, speed, part),
            None => Err(SayError::Voice(
                tr!("clew-speak, which reads answers aloud, is not installed next to Clew").into(),
            )),
        }
    }
    fn stop_while(&self, model: &'static VoiceModel, work: &mut dyn FnMut()) {
        match &self.speakers {
            Some(speakers) => speakers.stop_while(model, work),
            None => work(),
        }
    }
    fn warm(&self, model: &'static VoiceModel, dir: &Path) {
        if let Some(speakers) = &self.speakers {
            let _ = speakers.warm(model, dir);
        }
    }
}

/// The one `clew-speak` of the process, however many windows speak: a
/// model is loaded once. It is let go after [`UNLOAD_AFTER`] of quiet.
static SYSTEM: LazyLock<Arc<System>> = LazyLock::new(|| {
    let system = Arc::new(System {
        speakers: speak_bin_path().map(Speakers::new),
    });
    if system.speakers.is_some() {
        let idle = system.clone();
        let _ = std::thread::Builder::new()
            .name("clew-speak-idle".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_secs(30));
                    if let Some(speakers) = &idle.speakers {
                        speakers.stop_if_idle(UNLOAD_AFTER);
                    }
                }
            });
    }
    system
});

/// `clew-speak`: beside Clew's own program (as the app bundle and the
/// archives ship it, and as Cargo builds it), else on `PATH` — by absolute
/// path only, never a relative entry.
fn speak_bin_path() -> Option<PathBuf> {
    const NAME: &str = "clew-speak";
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let candidate = dir.join(format!("{NAME}{}", std::env::consts::EXE_SUFFIX));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    clew_core::lsp::store::find_on_path(NAME)
}

/// A sentence said, or a part of it: its samples (one channel) and their
/// rate. Shown in a message's debug form by its length alone.
#[derive(Clone)]
pub struct Audio {
    pub samples: Arc<Vec<f32>>,
    pub rate: u32,
}

impl std::fmt::Debug for Audio {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Audio({} samples at {} Hz)",
            self.samples.len(),
            self.rate
        )
    }
}

/// Why answers are not being heard, said where they are asked — the Ask
/// card's voice line — until it is put right or put away: the status line
/// alone was missed, and a reader who had heard answers before heard
/// nothing, and saw no reason why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Blocked {
    /// No voice here speaks `lang`, which the answer on `stream` is in, or
    /// part of it: `model` would read it.
    Missing {
        model: &'static str,
        lang: &'static str,
        stream: u64,
    },
    /// The voice could not go on reading the answer on `stream`, saying
    /// why.
    Failed { why: String, stream: u64 },
}

impl Blocked {
    /// The answer it keeps from being heard: it is said while that answer
    /// is the last, and one read aloud ([`App::blocked_now`]).
    pub(crate) fn stream(&self) -> u64 {
        match self {
            Self::Missing { stream, .. } | Self::Failed { stream, .. } => *stream,
        }
    }
}

/// Whether `model` can be said with: downloaded, and neither being
/// downloaded nor removed — in any window: as good as not here.
fn usable(store: &clew_voice::models::Store, model: &VoiceModel) -> bool {
    speech::installed(store, model) && !crate::app::voice::downloading(&speech::dir(store, model))
}

/// Speech's state in a window.
pub(crate) struct Speech {
    /// The answer being read, by its stream, and how far.
    reading: Option<(u64, Reader)>,
    /// An answer the reader stopped: not read again as more of it comes.
    hushed: HashSet<u64>,
    /// Sentences waiting to be made into speech, in order.
    queue: VecDeque<Sentence>,
    /// The sentences of the answer on its stream that no voice here could
    /// say, in order: what is read of it once one can
    /// ([`App::read_now_heard`]) — not what was heard of it already.
    unsaid: Option<(u64, Vec<Sentence>)>,
    /// The answer on this stream whose missing voice came while Clew could
    /// not begin to say what went unsaid of it — someone being heard, or
    /// Settings' Try speaking: said once it may ([`App::read_put_off`]).
    put_off: Option<u64>,
    /// A sentence is being made.
    making: bool,
    /// Bumped by every stop: what was being made before it is dropped when
    /// it comes.
    round: u64,
    /// [`Self::round`], as the sentence being made off the UI thread reads
    /// it: a sentence made for a round gone stops at its next part, and the
    /// voice with it — what was asked next waited for it to be made whole.
    current: Arc<std::sync::atomic::AtomicU64>,
    /// The output, while Clew speaks.
    output: Option<Box<dyn Playing>>,
    /// Since when nothing has been left to play, nor to make.
    quiet_since: Option<Instant>,
    /// How loud what is said is, 0 to 1, for the meter.
    pub level: f32,
    /// The output's last count of samples played, and when it last moved.
    progress: Option<(u64, Instant)>,
    /// The output was opened again after it stopped: once, until it plays.
    reopened: bool,
    /// How long a stalled output is given ([`STALLED_AFTER_ERROR`],
    /// [`STALLED`]) — shorter in tests.
    pub(crate) stall: (Duration, Duration),
    /// The models already said to be missing: said once a window.
    told: HashSet<&'static str>,
    /// The models whose absence the Ask card was told to stop saying
    /// ([`VoiceMsg::DismissBlocked`]): not said again in this window — a
    /// reader who does not want them is not asked at every answer.
    put_away: HashSet<&'static str>,
    /// The answer to a question said that will not be heard — not read
    /// aloud, no voice here to read it, or its voice failing
    /// ([`App::answer_goes_unheard`]): the pill says it was answered once
    /// it is ([`App::unheard_answer_came`]).
    not_heard: Option<u64>,
    /// The models what is being said was made with.
    made_with: HashSet<&'static str>,
    /// Voice models downloading, by id.
    pub downloads: HashMap<&'static str, ModelDownload>,
    /// The last download's failure, by model id.
    pub download_errors: HashMap<&'static str, String>,
    pub(crate) open_output: OpenOutput,
    pub(crate) synthesizer: Arc<dyn Synthesizer>,
    /// Since when Clew is held while the reader is heard — talking over it,
    /// or calling it — until what they said is heard: told from Clew's own
    /// voice ([`said_over`](crate::app::voice::said_over)), or found to
    /// call it or not ([`App::prove_call`]).
    barged: Option<Instant>,
    /// When Clew was last heard ([`Speech::heard_within`]): playing, as
    /// last looked at, held, or stopped — not while it makes what it says
    /// next, nor waits for more of an answer, its speaker open and silent.
    last_heard: Option<Instant>,
    /// The last sentences made to be said: what the microphone may still
    /// hear of Clew's own voice, its echo not all taken out — all still to
    /// be played, however many [`AHEAD_SECONDS`] holds, and those played
    /// lately ([`Speech::forget_said`]).
    said_lately: VecDeque<SaidLately>,
    /// Why an answer was not heard: said on the Ask card while it is so of
    /// the answer there ([`App::blocked_now`]).
    pub(crate) blocked: Option<Blocked>,
    /// What is being said is Settings' Try, not an answer, until it is all
    /// said: its failing is said there, not on the Ask card.
    trying: bool,
}

/// How many of the sentences last made [`Speech::said_lately`] keeps at
/// least.
const SAID_LATELY: usize = 6;

/// What the output counts as still to play may be a little apart from
/// what was counted as made of it — another rate, sums rounded otherwise:
/// less than this of a sentence is none of it.
const SLACK: f32 = 0.05;

/// A sentence made to be said, kept for its words to be told from the
/// reader's when the microphone hears them back.
struct SaidLately {
    text: String,
    /// The seconds of it made so far — each counted as it is queued to
    /// play.
    seconds: f32,
    /// When Clew was last heard saying it: none while it was still all to
    /// play.
    heard: Option<Instant>,
}

/// Clew heard `at`, `queued` seconds still to play: the sentence playing —
/// some of it played, some still to play — marked heard then, and any
/// played to their end since they were last looked at; those played to
/// their end before keep when they were, though nothing of what is queued
/// after them has played yet. Returns `at`.
fn heard_saying(said: &mut VecDeque<SaidLately>, queued: f32, at: Instant) -> Instant {
    let mut to_play = queued;
    for sentence in said.iter_mut().rev() {
        let playing = to_play > SLACK;
        let played = sentence.seconds > to_play + SLACK;
        to_play = (to_play - sentence.seconds).max(0.0);
        if !played {
            continue;
        }
        if !playing && sentence.heard.is_some() {
            break;
        }
        sentence.heard = Some(at);
    }
    at
}

/// How long after a sentence was played it may still be heard back: what
/// the microphone heard is told from Clew's own voice once it is worked
/// out, seconds later.
const HEARD_BACK_SECONDS: f32 = 10.0;

/// How long Clew is held for the reader at most, before it goes on: what
/// was said is heard by then.
const HELD_AT_MOST: Duration = Duration::from_secs(12);

impl Speech {
    pub(crate) fn new() -> Self {
        Self {
            reading: None,
            hushed: HashSet::new(),
            queue: VecDeque::new(),
            unsaid: None,
            put_off: None,
            making: false,
            round: 0,
            current: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            output: None,
            quiet_since: None,
            level: 0.0,
            progress: None,
            reopened: false,
            stall: (STALLED_AFTER_ERROR, STALLED),
            told: HashSet::new(),
            put_away: HashSet::new(),
            not_heard: None,
            made_with: HashSet::new(),
            downloads: HashMap::new(),
            download_errors: HashMap::new(),
            open_output: Arc::new(open_system_output),
            synthesizer: SYSTEM.clone(),
            barged: None,
            last_heard: None,
            said_lately: VecDeque::new(),
            blocked: None,
            trying: false,
        }
    }

    /// Whether Clew is held while the reader is heard.
    pub(crate) fn held(&self) -> bool {
        self.barged.is_some()
    }

    /// Since when Clew is held: which hold it is.
    pub(crate) fn held_since(&self) -> Option<Instant> {
        self.barged
    }

    /// Whether something of what Clew says is playing now: not held, and
    /// its speaker has more to play.
    fn playing(&self) -> bool {
        self.barged.is_none() && self.output.as_ref().is_some_and(|o| !o.idle())
    }

    /// Whether Clew was heard within `lag` — playing, or played that long
    /// ago, the device's own tail ([`TAIL`]) aside: what the microphone
    /// heard over that time may hold its voice, heard back. Not so for a
    /// silence, though Clew is speaking as the window shows it: its first
    /// sentence, or the next, still being made, or an answer waited on for
    /// more.
    pub(crate) fn heard_within(&self, lag: Duration) -> bool {
        self.playing() || self.last_heard.is_some_and(|at| at.elapsed() < TAIL + lag)
    }

    /// What is being said, by its number: another once Clew is stopped.
    pub(crate) fn round(&self) -> u64 {
        self.round
    }

    /// The reader talks over Clew, or calls it: what is being said is held
    /// — faded out, kept to go on from — while what they say is heard. Held
    /// before anything plays — the first sentence still being made, or the
    /// answer still coming — what comes waits too: the output opens held.
    pub(crate) fn hold(&mut self) {
        if self.barged.is_none() {
            if self.playing() {
                self.heard_now();
            }
            if let Some(output) = &self.output {
                output.pause();
            }
            self.barged = Some(Instant::now());
        }
    }

    /// `output`, opened to speak with — held, if Clew is.
    fn opened(&mut self, output: Box<dyn Playing>) {
        if self.barged.is_some() {
            output.pause();
        }
        self.output = Some(output);
    }

    /// Whether Settings' Try is being said.
    #[cfg(test)]
    pub(crate) fn trying(&self) -> bool {
        self.trying
    }

    /// Go on with what was held, where it was.
    pub(crate) fn go_on(&mut self) {
        if self.barged.take().is_some()
            && let Some(output) = &self.output
        {
            output.resume();
            // The pause was the reader's, not the output's: a stall is
            // counted from now.
            self.progress = None;
        }
    }

    /// Held longer than what the reader says takes to be heard.
    pub(crate) fn held_too_long(&self) -> bool {
        self.barged
            .is_some_and(|since| since.elapsed() >= HELD_AT_MOST)
    }

    /// Last heard `ago`.
    #[cfg(test)]
    pub(crate) fn last_heard_for_test(&mut self, ago: Duration) {
        let queued = self.output.as_ref().map_or(0.0, |o| o.queued_seconds());
        self.last_heard = Instant::now()
            .checked_sub(ago)
            .map(|at| heard_saying(&mut self.said_lately, queued, at));
    }

    /// Held as if since `ago`.
    #[cfg(test)]
    pub(crate) fn hold_since_for_test(&mut self, ago: Duration) {
        if self.barged.is_some() {
            self.barged = Instant::now().checked_sub(ago);
        }
    }

    /// The sentences last made to be said that may have been heard: not
    /// those still wholly to play — what the microphone heard cannot hold
    /// their words, which would only make the reader's own words look like
    /// Clew's.
    pub(crate) fn said_lately(&self) -> Vec<String> {
        let mut to_play = self.output.as_ref().map_or(0.0, |o| o.queued_seconds());
        let mut said: Vec<String> = Vec::new();
        for sentence in self.said_lately.iter().rev() {
            if said.is_empty() && sentence.seconds <= to_play + SLACK {
                to_play -= sentence.seconds;
                continue;
            }
            said.push(sentence.text.clone());
        }
        said.reverse();
        said
    }

    /// The sentences Clew was heard saying within `lag`, as
    /// [`Speech::heard_within`] tells it, the device's own tail ([`TAIL`])
    /// aside — newest last: what of its voice the microphone may have heard
    /// over that time. Not those heard only before it, however little was
    /// played since — the last answer's, a pause ago — nor those still
    /// wholly to play.
    pub(crate) fn said_within(&self, lag: Duration) -> Vec<String> {
        let from = Instant::now().checked_sub(TAIL + lag);
        let mut to_play = self.output.as_ref().map_or(0.0, |o| o.queued_seconds());
        let mut said = Vec::new();
        for sentence in self.said_lately.iter().rev() {
            let played = sentence.seconds > to_play + SLACK;
            to_play = (to_play - sentence.seconds).max(0.0);
            if !played {
                continue;
            }
            // Heard before that time: so were those before it. Not yet
            // marked heard, it is playing now.
            if sentence
                .heard
                .is_some_and(|at| from.is_some_and(|from| at < from))
            {
                break;
            }
            said.push(sentence.text.clone());
        }
        said.reverse();
        said
    }

    /// Clew heard as it is now — playing, or the moment it is held or
    /// stopped: when it was last heard, and the sentences it was heard
    /// saying ([`heard_saying`]).
    fn heard_now(&mut self) {
        let queued = self.output.as_ref().map_or(0.0, |o| o.queued_seconds());
        self.last_heard = Some(heard_saying(&mut self.said_lately, queued, Instant::now()));
    }

    /// Clew stopped with `unplayed` seconds still to play: the sentences
    /// they were of were never heard, and their words are not Clew's to be
    /// heard back — nor what was not played of the one cut off.
    fn never_heard(&mut self, mut unplayed: f32) {
        while unplayed > 0.0
            && let Some(last) = self.said_lately.back_mut()
        {
            if last.seconds <= unplayed {
                unplayed -= last.seconds;
                self.said_lately.pop_back();
            } else {
                last.seconds -= unplayed;
                unplayed = 0.0;
            }
        }
    }

    /// `sentence` is being made to be said: its words may be heard back.
    fn making_said(&mut self, sentence: &str) {
        self.said_lately.push_back(SaidLately {
            text: sentence.to_string(),
            seconds: 0.0,
            heard: None,
        });
        self.forget_said();
    }

    /// `seconds` more of the sentence being made were made.
    fn made_said(&mut self, seconds: f32) {
        if let Some(sentence) = self.said_lately.back_mut() {
            sentence.seconds += seconds;
        }
        self.forget_said();
    }

    /// The first of the sentences kept, forgotten while more than
    /// [`SAID_LATELY`] are and it was all played over
    /// [`HEARD_BACK_SECONDS`] ago: what was made after it, but for what is
    /// still to play, is longer than that. Sentences made ahead, up to
    /// [`AHEAD_SECONDS`] of them, are many: the one being played is never
    /// among those forgotten.
    fn forget_said(&mut self) {
        let queued = self.output.as_ref().map_or(0.0, |o| o.queued_seconds());
        while self.said_lately.len() > SAID_LATELY {
            let after: f32 = self.said_lately.iter().skip(1).map(|s| s.seconds).sum();
            if after - queued <= HEARD_BACK_SECONDS {
                break;
            }
            self.said_lately.pop_front();
        }
    }

    /// What went unsaid of an answer, waiting for Clew to be free to say it
    /// ([`App::read_put_off`]), let go of: the reader has taken the floor.
    pub(crate) fn let_go_of_put_off(&mut self) {
        if let Some(stream) = self.put_off.take() {
            self.hushed.insert(stream);
            if self.unsaid.as_ref().is_some_and(|(s, _)| *s == stream) {
                self.unsaid = None;
            }
        }
    }

    /// What went unsaid of an answer, its voice not here, let go of: the
    /// reader put its card away, and it is not read out of nowhere once the
    /// voice comes ([`App::read_now_heard`]).
    pub(crate) fn let_go_of_unsaid(&mut self) {
        self.unsaid = None;
        self.put_off = None;
    }

    /// Settings' Try being said, and what went unsaid of the answer on
    /// `stream` waiting for it to end.
    #[cfg(test)]
    pub(crate) fn put_off_for_test(&mut self, stream: u64) {
        self.trying = true;
        self.put_off = Some(stream);
    }

    /// Whether what went unsaid of an answer waits for Clew to be free to
    /// say it ([`App::read_put_off`]).
    pub(crate) fn has_put_off(&self) -> bool {
        self.put_off.is_some()
    }

    /// Whether Clew is speaking: something is being said, made, or waits to
    /// be — the output open, between sentences too.
    pub(crate) fn is_speaking(&self) -> bool {
        self.making || !self.queue.is_empty() || self.output.is_some()
    }

    /// Whether what is to be said is being made with nothing yet to hear —
    /// the first sentence of an answer, or the next one after a pause.
    pub(crate) fn preparing(&self) -> bool {
        self.making && self.output.as_ref().is_none_or(|o| o.idle())
    }

    /// A sentence Clew said a moment ago, for its words to be heard back.
    #[cfg(test)]
    pub(crate) fn said_for_test(&mut self, sentence: &str) {
        // Played in part: longer than what is still to play.
        let to_play = self.output.as_ref().map_or(0.0, |o| o.queued_seconds());
        self.said_lasting_for_test(sentence, to_play + 1.0);
    }

    /// `sentence` made to be said, `seconds` long.
    #[cfg(test)]
    pub(crate) fn said_lasting_for_test(&mut self, sentence: &str, seconds: f32) {
        self.making_said(sentence);
        self.made_said(seconds);
    }

    /// Speaking, onto `output`, as loud as `level`: as when a sentence has
    /// just been played.
    #[cfg(test)]
    pub(crate) fn speak_for_test(&mut self, output: Box<dyn Playing>, level: f32) {
        self.output = Some(output);
        self.level = level;
    }

    /// Stop: nothing more is said of what was being said.
    fn hush(&mut self) {
        if self.playing() {
            self.heard_now();
        }
        if let Some((stream, _)) = self.reading.take() {
            self.hushed.insert(stream);
        }
        self.queue.clear();
        self.making = false;
        self.round += 1;
        self.current
            .store(self.round, std::sync::atomic::Ordering::Relaxed);
        if let Some(output) = self.output.take() {
            self.never_heard(output.queued_seconds());
            close_later(output);
        }
        self.quiet_since = None;
        self.level = 0.0;
        self.progress = None;
        self.reopened = false;
        self.made_with.clear();
        self.barged = None;
        self.trying = false;
    }

    /// Which answers are read aloud is now `read_aloud`: with none read,
    /// nothing keeps one from being heard.
    pub(crate) fn answers_read(&mut self, read_aloud: ReadAloud) {
        if read_aloud == ReadAloud::Never {
            self.blocked = None;
        }
    }
}

/// What Settings' Try says with `model`: a sentence in the interface's
/// language when the model speaks it, else in English when it speaks that,
/// else in the language it does speak — Kokoro Chinese's, Chinese.
fn sample(model: &VoiceModel) -> Sentence {
    const SAMPLE: &str = "This is how Clew sounds when it reads an answer aloud.";
    let ui = crate::i18n::current().code();
    if model.speaks(ui) {
        return Sentence {
            text: tr!("This is how Clew sounds when it reads an answer aloud.").to_string(),
            lang: clew_voice::say::known_language(ui).unwrap_or("en"),
        };
    }
    let lang = match model.languages {
        langs if langs.contains(&"en") => "en",
        [first, ..] => first,
        [] => "en",
    };
    let text = crate::i18n::Lang::parse(lang).map_or(SAMPLE, |l| crate::i18n::lookup_in(l, SAMPLE));
    Sentence {
        text: text.to_string(),
        lang,
    }
}

impl App {
    /// Handle one of speech's [`VoiceMsg`]s.
    pub(crate) fn update_speech(&mut self, message: VoiceMsg) -> Task<Message> {
        match message {
            VoiceMsg::Spoken {
                round,
                result,
                opened,
                last,
            } => self.on_spoken(round, result, opened, last),
            VoiceMsg::SpeakTick => self.on_speak_tick(),
            VoiceMsg::DismissBlocked(said) => {
                let speech = &mut self.voice.speech;
                if speech.blocked.as_ref() == Some(&said) {
                    speech.blocked = None;
                    if let Blocked::Missing { model, .. } = said {
                        speech.put_away.insert(model);
                    }
                }
                Task::none()
            }
            VoiceMsg::StopSpeaking => {
                if self.stop_speaking() {
                    self.status = tr!("Stopped speaking").into();
                }
                Task::none()
            }
            VoiceMsg::SetSpeak(read_aloud) => {
                self.voice.prefs.read_aloud = read_aloud;
                self.voice.speech.answers_read(read_aloud);
                // What is being read stops when such answers are read no
                // more; with Always, what was not read is not begun midway.
                let reads = self
                    .proj
                    .ask_turns
                    .last()
                    .is_some_and(|t| read_aloud.reads(t.spoken));
                if !reads {
                    self.stop_speaking();
                }
                self.save_voice_pref(crate::app::voice::Pref::Speak);
                Task::none()
            }
            VoiceMsg::SetSpeed(speed) => {
                if (0.5..=2.0).contains(&speed) {
                    self.voice.prefs.speed = speed;
                    self.save_voice_pref(crate::app::voice::Pref::Speed);
                }
                Task::none()
            }
            VoiceMsg::PickSpeechVoice { model, voice } => {
                let Some(found) = speech::find(model) else {
                    return Task::none();
                };
                if !found.voices.iter().any(|v| v.id == voice) {
                    return Task::none();
                }
                self.voice.prefs.voices.insert(model.to_string(), voice);
                self.save_voice_pref(crate::app::voice::Pref::Voice(found.id));
                // Heard as it is picked.
                self.try_speech(found)
            }
            VoiceMsg::TrySpeech(model) => match speech::find(model) {
                Some(model) => self.try_speech(model),
                None => Task::none(),
            },
            VoiceMsg::DownloadSpeech(id) => self.start_speech_download(id),
            VoiceMsg::CancelSpeechDownload(id) => {
                if let Some(d) = self.voice.speech.downloads.remove(id) {
                    d.cancel.store(true, Ordering::Relaxed);
                }
                Task::none()
            }
            VoiceMsg::SpeechDownloadProgress { id, done, total } => {
                if let Some(d) = self.voice.speech.downloads.get_mut(id) {
                    d.done = done;
                    d.total = total;
                }
                Task::none()
            }
            VoiceMsg::SpeechDownloaded { id, result } => {
                if self.voice.speech.downloads.remove(id).is_none() {
                    return Task::none();
                }
                let found = speech::find(id);
                let name = crate::i18n::lookup(found.map_or(id, |m| m.name));
                match result {
                    Ok(()) => {
                        self.voice.speech.download_errors.remove(id);
                        // What it reads is heard from now on — and the
                        // answer said to need it, read now.
                        let mut unheard = None;
                        if let Some(Blocked::Missing { lang, stream, .. }) =
                            self.voice.speech.blocked
                            && found.is_some_and(|m| m.speaks(lang))
                        {
                            self.voice.speech.blocked = None;
                            unheard = Some(stream);
                        }
                        self.voice
                            .downloaded_at
                            .insert(id, std::time::Instant::now());
                        self.voice.speech.told.remove(id);
                        self.voice.speech.put_away.remove(id);
                        // Which answers it reads, as Read answers aloud says
                        // — not answers in the language spoken, if it does
                        // not speak it: Supertonic 3 and Chinese.
                        let usual = self
                            .voice
                            .prefs
                            .language
                            .clone()
                            .unwrap_or_else(|| crate::i18n::current().code().to_string());
                        self.status = match self.voice.prefs.read_aloud {
                            _ if !found.is_some_and(|m| m.speaks(&usual)) => {
                                tr!("{model} is ready", model = name)
                            }
                            ReadAloud::Spoken => tr!(
                                "{model} is ready. Answers to questions you ask by voice are read aloud.",
                                model = name
                            ),
                            ReadAloud::Always => {
                                tr!("{model} is ready. Answers are read aloud.", model = name)
                            }
                            ReadAloud::Never => tr!("{model} is ready", model = name),
                        };
                        if let Some(stream) = unheard {
                            return Task::batch([
                                self.read_now_heard(stream),
                                crate::app::embedding::redraw_once_just_downloaded(),
                            ]);
                        }
                    }
                    Err(e) => {
                        self.status = tr!(
                            "Could not download {model}: {error}",
                            model = name,
                            error = e
                        );
                        self.voice.speech.download_errors.insert(id, e);
                    }
                }
                crate::app::embedding::redraw_once_just_downloaded()
            }
            VoiceMsg::RemoveSpeech(id) => {
                let (Some(model), Some(store)) = (speech::find(id), self.voice.store.clone())
                else {
                    return Task::none();
                };
                // Claimed as a download is, in every window, for as long as
                // its files go: nothing downloads into the folder, and
                // nothing is said with it — sentences waiting for it are
                // passed over.
                let claim = match Claim::take(speech::dir(&store, model), ClaimedFor::Removal) {
                    Ok(claim) => claim,
                    Err(held) => {
                        self.status = held.busy(crate::i18n::lookup(model.name));
                        return Task::none();
                    }
                };
                // What is being said with it ends — what another model says
                // goes on — and so does the hold on its files, off the UI
                // thread: a sentence being made is waited for, and none is
                // made until the files are gone.
                if self.voice.speech.made_with.contains(model.id) {
                    self.stop_speaking();
                }
                let synthesizer = self.voice.speech.synthesizer.clone();
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let _claim = claim;
                            let mut removed = Ok(());
                            synthesizer.stop_while(model, &mut || {
                                removed = speech::remove(&store, model);
                            });
                            removed.map_err(|e| e.to_string())
                        })
                        .await
                        .unwrap_or_else(|_| Err(tr!("removing failed unexpectedly").into()))
                    },
                    move |result| Message::Voice(VoiceMsg::SpeechRemoved { id, result }),
                )
            }
            VoiceMsg::SpeechRemoved { id, result } => {
                let name = crate::i18n::lookup(speech::find(id).map_or(id, |m| m.name));
                self.status = match result {
                    Ok(()) => tr!("Removed {model}", model = name),
                    Err(e) => tr!(
                        "Could not remove {model}: {error}",
                        model = name,
                        error = crate::i18n::message(&e)
                    ),
                };
                Task::none()
            }
            _ => Task::none(),
        }
    }

    /// What keeps answers from being heard, as the Ask card says it now,
    /// and whether some voice is here at all. Said of the last answer,
    /// while it is one read aloud — not once another is asked, which may
    /// be heard: said of it only once it is not; nor in a new session. A
    /// voice missing is not said once a voice here reads its language, nor
    /// while the one that would is got in another window or let go of:
    /// there is no Download to offer.
    pub(crate) fn blocked_now(&self) -> Option<(&Blocked, bool)> {
        let blocked = self.voice.speech.blocked.as_ref()?;
        let last = self.proj.ask_turns.last()?;
        if blocked.stream() != last.stream || !self.voice.prefs.read_aloud.reads(last.spoken) {
            return None;
        }
        // Each voice's files looked at once: this is asked at every frame
        // the card is drawn. Here as the reader finds a voice to read with.
        let here: Vec<&VoiceModel> = speech::VOICE_MODELS
            .iter()
            .filter(|m| self.voice.store.as_ref().is_some_and(|s| usable(s, m)))
            .collect();
        let Blocked::Missing { model, lang, .. } = blocked else {
            return Some((blocked, !here.is_empty()));
        };
        if here.iter().any(|m| m.speaks(lang)) {
            return None;
        }
        let model = speech::find(model)?;
        let elsewhere =
            !self.voice.speech.downloads.contains_key(model.id)
                && self.voice.store.as_ref().is_some_and(|store| {
                    crate::app::voice::downloading(&speech::dir(store, model))
                });
        (!elsewhere).then_some((blocked, !here.is_empty()))
    }

    /// What of the answer on `stream` the Ask card said a voice was needed
    /// to read, read now that the voice is here — what its Download was
    /// pressed for: the sentences no voice could say, not those heard
    /// already — while it is still the last answer, not let go of with its
    /// card ([`Speech::let_go_of_unsaid`]: an answer does not open the card,
    /// so one asked by voice is read with it away), and not stopped. Still being read — more of it coming, or its last sentences
    /// being said — they are said next, after the sentence being said; else
    /// at once — or, someone heard saying something or Try speaking, once
    /// Clew may ([`App::read_put_off`]).
    fn read_now_heard(&mut self, stream: u64) -> Task<Message> {
        self.voice.speech.put_off = None;
        let read_aloud = self.voice.prefs.read_aloud;
        if !self
            .proj
            .ask_turns
            .last()
            .is_some_and(|t| t.stream == stream && read_aloud.reads(t.spoken))
        {
            return Task::none();
        }
        let hearing = self
            .voice
            .listening_now()
            .is_some_and(|l| l.silence_after_speech().is_some());
        let speech = &mut self.voice.speech;
        if speech.hushed.contains(&stream) {
            return Task::none();
        }
        // Settings' Try speaking, or someone heard saying something with
        // Clew silent: it does not begin to — not yet.
        if speech.trying || (hearing && !speech.is_speaking()) {
            speech.put_off = Some(stream);
            return Task::none();
        }
        let unsaid = match speech.unsaid.take() {
            Some((s, unsaid)) if s == stream => unsaid,
            other => {
                speech.unsaid = other;
                return Task::none();
            }
        };
        // Next, in their place: each came before all still to be said of
        // the answer.
        let speaking = speech.is_speaking();
        for sentence in unsaid.into_iter().rev() {
            speech.queue.push_front(sentence);
        }
        if speaking {
            return Task::none();
        }
        self.hold_mic_for_clew();
        self.speak_next()
    }

    /// What went unsaid of an answer whose voice came while Clew could not
    /// begin to say it ([`Speech::put_off`]): said now, if Clew may. Tried
    /// at every voice tick — the window ticks while there is one
    /// ([`Speech::has_put_off`]) — and as Try ends.
    pub(crate) fn read_put_off(&mut self) -> Task<Message> {
        match self.voice.speech.put_off {
            Some(stream) => self.read_now_heard(stream),
            None => Task::none(),
        }
    }

    /// Whether `model` is downloaded.
    pub(crate) fn speech_installed(&self, model: &VoiceModel) -> bool {
        self.voice
            .store
            .as_ref()
            .is_some_and(|s| speech::installed(s, model))
    }

    /// The voice answers in the reader's language `usual` are said in, here,
    /// and its folder: the one a reading about to begin loads.
    fn voice_for_answers(&self, usual: &str) -> Option<(&'static VoiceModel, PathBuf)> {
        let store = self.voice.store.as_ref()?;
        let model = clew_voice::say::known_language(usual)
            .and_then(|lang| speech::for_language_among(lang, |m: &VoiceModel| usable(store, m)))?;
        Some((model, speech::dir(store, model)))
    }

    /// A question was asked (`spoken`, or typed) whose answer will be read
    /// aloud: its voice starts loading now, while the model thinks — loaded
    /// on the answer's first sentence, it held that sentence for the
    /// seconds a voice takes to load.
    pub(crate) fn warm_voice_for_question(&self, spoken: bool) {
        if !self.voice.prefs.read_aloud.reads(spoken) {
            return;
        }
        let usual = self
            .voice
            .prefs
            .language
            .clone()
            .unwrap_or_else(|| crate::i18n::current().code().to_string());
        if let Some((model, dir)) = self.voice_for_answers(&usual) {
            let synthesizer = self.voice.speech.synthesizer.clone();
            let _ = std::thread::Builder::new()
                .name("clew-voice-warm".into())
                .spawn(move || synthesizer.warm(model, &dir));
        }
    }

    /// The answer on stream `stream` grew — or, `done`, is over: what of it
    /// is ready to be said is said, when such answers are read aloud
    /// ([`ReadAloud`]).
    pub(crate) fn read_answer(&mut self, stream: u64, done: bool) -> Task<Message> {
        if self.voice.speech.hushed.contains(&stream) {
            return Task::none();
        }
        let read_aloud = self.voice.prefs.read_aloud;
        // The newest answer only: one an earlier question gets late — its
        // close arriving after the next was asked — is not said over it.
        let Some(spoken) = self
            .proj
            .ask_turns
            .last()
            .filter(|t| t.stream == stream)
            .map(|t| t.spoken)
        else {
            return Task::none();
        };
        if !read_aloud.reads(spoken) {
            if spoken {
                self.answer_goes_unheard(stream);
            }
            return Task::none();
        }
        let Some(turn) = self.proj.ask_turns.last() else {
            return Task::none();
        };
        let usual = self
            .voice
            .prefs
            .language
            .clone()
            .unwrap_or_else(|| crate::i18n::current().code().to_string());
        let warm = self.voice_for_answers(&usual);
        let speech = &mut self.voice.speech;
        if speech.reading.as_ref().is_none_or(|(s, _)| *s != stream) {
            // Another answer: what was being said of the last one — or a
            // voice tried in Settings — ends. What waits to be said is only
            // ever of the answer being read: a sentence no voice can say is
            // kept for that answer ([`Speech::unsaid`]).
            if speech.reading.is_some() || speech.trying || speech.is_speaking() {
                speech.hush();
            }
            speech.reading = Some((stream, Reader::new(Some(&usual))));
            // The voice its first sentence will likely be said in loads
            // now, while that sentence is still being written: loaded on
            // it, a first answer (or the first after a quiet spell) was
            // silent for the seconds a model takes to load.
            if let Some((model, dir)) = warm {
                let synthesizer = speech.synthesizer.clone();
                let _ = std::thread::Builder::new()
                    .name("clew-voice-warm".into())
                    .spawn(move || synthesizer.warm(model, &dir));
            }
            if speech.unsaid.as_ref().is_some_and(|(s, _)| *s != stream) {
                speech.unsaid = None;
            }
            // What kept an earlier answer from being heard is not said of
            // this one: only if it keeps this one too.
            if speech
                .blocked
                .as_ref()
                .is_some_and(|b| b.stream() != stream)
            {
                speech.blocked = None;
            }
        }
        let Some((_, reader)) = speech.reading.as_mut() else {
            return Task::none();
        };
        let fresh = reader.next(&turn.answer_md, done);
        speech.queue.extend(fresh);
        if done {
            speech.reading = None;
        }
        // Read aloud: the microphone, on, waits for it.
        self.hold_mic_for_clew();
        self.speak_next()
    }

    /// The answer on `stream`, being read, cut back to its first `from`
    /// bytes — a step's remark before its tool calls taken back out
    /// (`AskMsg::DraftEnd`): what was ready of the remark is said through,
    /// as a person finishes what they were saying, and reading goes on from
    /// where the answer now ends. A step asked `again` writes the same text
    /// anew: reading keeps its place, and goes on in the new text from the
    /// sentence the first try had come to — it was said through, then said
    /// again from its start.
    pub(crate) fn answer_cut_back(
        &mut self,
        stream: u64,
        from: usize,
        again: bool,
    ) -> Task<Message> {
        if again {
            return Task::none();
        }
        let Some(turn) = self.proj.ask_turns.iter().find(|t| t.stream == stream) else {
            return Task::none();
        };
        let kept = turn.answer_md.get(..from).unwrap_or_default();
        let speech = &mut self.voice.speech;
        let Some((_, reader)) = speech.reading.as_mut().filter(|(s, _)| *s == stream) else {
            return Task::none();
        };
        let rest = reader.next(&turn.answer_md, true);
        reader.cut_back(kept);
        speech.queue.extend(rest);
        self.speak_next()
    }

    /// The answer on `stream` will not be heard — not read aloud, no voice
    /// here to read it, or its voice failing. The card is not opened for
    /// it: put away, it stays away — it opened over the code at every
    /// answer, to be put away by hand each time. Ask's mark carries its dot
    /// as for any answer that came with the card away, and the pill says it
    /// was answered ([`Self::unheard_answer_came`]).
    fn answer_goes_unheard(&mut self, stream: u64) {
        self.voice.speech.not_heard = Some(stream);
    }

    /// The answer on `stream` is whole. One to a question said that went
    /// unheard ([`Self::answer_goes_unheard`]), the card put away: the pill
    /// says it was answered, for a moment, as it says what came of anything
    /// else said — a press on it opens the card on the answer. Said of
    /// nothing else: an answer heard needs no telling, and one in an open
    /// card is seen.
    pub(crate) fn unheard_answer_came(&mut self, stream: u64) {
        if self.voice.speech.not_heard != Some(stream) || self.ask_view.is_open() {
            return;
        }
        let Some(turn) = self.proj.ask_turns.iter().find(|t| t.stream == stream) else {
            return;
        };
        let text = turn.question.clone();
        self.voice.hear(crate::app::voice::Heard {
            text,
            outcome: crate::app::voice::HeardOutcome::Answered,
        });
    }

    /// Stop speaking — what is said, made, or waits to be — and stop reading
    /// the answer being read, or about to be: the one still coming. With
    /// the microphone on, it opens. Whether anything was being said.
    pub(crate) fn stop_speaking(&mut self) -> bool {
        let read_aloud = self.voice.prefs.read_aloud;
        let coming = self
            .proj
            .ask_turns
            .last()
            .filter(|t| t.streaming && read_aloud.reads(t.spoken))
            .map(|t| t.stream);
        let speech = &mut self.voice.speech;
        let was = speech.is_speaking();
        // An answer being said — not Settings' Try.
        let answer = was && !speech.trying;
        speech.hush();
        if let Some(stream) = coming {
            speech.hushed.insert(stream);
        }
        // What went unsaid of what was stopped — being said, or coming —
        // is not said once its voice comes either. Nothing of it being
        // said, it stays: Settings' Try, a question typed, stop nothing of
        // it.
        if (answer || coming.is_some())
            && let Some((stream, _)) = speech.unsaid.take()
        {
            speech.hushed.insert(stream);
        }
        self.resume_listening();
        was
    }

    /// Clew stopped for the reader, who takes the floor — by the voice
    /// key, a call, or words said over it to Clew: what is said is stopped
    /// as [`App::stop_speaking`] stops it, and what went unsaid of an
    /// answer, waiting for Settings' Try to end, waits no more.
    pub(crate) fn stop_for_the_reader(&mut self) -> bool {
        let was = self.stop_speaking();
        self.voice.speech.let_go_of_put_off();
        was
    }

    /// Whether an answer Clew will read aloud is still coming in: the
    /// microphone waits for it, as it does while Clew speaks.
    pub(crate) fn answer_read_aloud_coming(&self) -> bool {
        let read_aloud = self.voice.prefs.read_aloud;
        self.proj.ask_turns.last().is_some_and(|t| {
            t.streaming
                && read_aloud.reads(t.spoken)
                && !self.voice.speech.hushed.contains(&t.stream)
        })
    }

    /// The answer on `stream` was stopped: what is said of it — and only of
    /// it — stops, and no more of it is said. Another answer being said
    /// goes on: a stopped one can be closed after the next was asked.
    pub(crate) fn hush_answer(&mut self, stream: u64) {
        let speech = &mut self.voice.speech;
        if speech.reading.as_ref().is_some_and(|(s, _)| *s == stream) {
            speech.hush();
        }
        speech.hushed.insert(stream);
    }

    /// Clew could not go on speaking, saying `why` on the status line — and
    /// on the Ask card, of the answer it was reading: with the microphone
    /// on, it opens as it would have once all was said.
    fn give_up_speaking(&mut self, why: String) -> Task<Message> {
        // An answer's voice failing is said on the Ask card too, where the
        // answer is: the rest of it will not be heard, and the status line
        // is soon said over. The card is not opened for it. Try's is said
        // where Try was pressed. The answer said is the last: none is read
        // but the newest.
        let answer = self.proj.ask_turns.last().map(|t| t.stream);
        if !self.voice.speech.trying
            && let Some(stream) = answer
        {
            self.voice.speech.blocked = Some(Blocked::Failed {
                why: why.clone(),
                stream,
            });
            self.answer_goes_unheard(stream);
        }
        self.voice.speech.hush();
        self.status = why;
        self.resume_listening();
        Task::none()
    }

    /// Say `model`'s sample, as Settings' Try does: whatever was being said
    /// stops.
    fn try_speech(&mut self, model: &'static VoiceModel) -> Task<Message> {
        self.stop_speaking();
        // As the reader finds a voice: one being got or let go of in any
        // window is not tried — it would say nothing, and leave Try said.
        if !self.voice.store.as_ref().is_some_and(|s| usable(s, model)) {
            return Task::none();
        }
        self.hold_mic_for_clew();
        let sentence = sample(model);
        let speech = &mut self.voice.speech;
        speech.trying = true;
        speech.queue.push_back(sentence);
        self.speak_next_with(Some(model))
    }

    /// Make the next sentence into speech, if none is being made and not too
    /// much is waiting to be heard.
    fn speak_next(&mut self) -> Task<Message> {
        self.speak_next_with(None)
    }

    fn speak_next_with(&mut self, only: Option<&'static VoiceModel>) -> Task<Message> {
        let ahead = self
            .voice
            .speech
            .output
            .as_ref()
            .map_or(0.0, |o| o.queued_seconds());
        if self.voice.speech.making || ahead > AHEAD_SECONDS {
            return Task::none();
        }
        let Some(store) = self.voice.store.clone() else {
            if self.voice.speech.queue.is_empty() {
                return Task::none();
            }
            return self
                .give_up_speaking(tr!("There is no data directory to store the voice in").into());
        };
        // An answer's sentence no voice here can say: the answer goes
        // unheard. Not a sample of a voice in Settings — that is not an
        // answer.
        let unheard = |app: &mut Self| {
            if only.is_none()
                && let Some(stream) = app.proj.ask_turns.last().map(|t| t.stream)
            {
                app.answer_goes_unheard(stream);
            }
        };
        let here = |model: &VoiceModel| usable(&store, model);
        // The answer being read: the last — none is read but the newest.
        let answer = only
            .is_none()
            .then(|| self.proj.ask_turns.last().map(|t| t.stream))
            .flatten();
        while let Some(sentence) = self.voice.speech.queue.pop_front() {
            // The voice here that speaks the sentence's language: Kokoro
            // Chinese for Chinese, Supertonic 3 for the rest.
            let model = match only {
                Some(model) => here(model).then_some(model),
                None => speech::for_language_among(sentence.lang, here),
            };
            let Some(model) = model else {
                unheard(self);
                if let Some(stream) = answer {
                    let speech = &mut self.voice.speech;
                    match &mut speech.unsaid {
                        Some((s, unsaid)) if *s == stream => unsaid.push(sentence.clone()),
                        _ => speech.unsaid = Some((stream, vec![sentence.clone()])),
                    }
                }
                // An answer's: the voice that would read it is said — once a
                // window on the status line, which is not a nag, and on the
                // Ask card's voice line, with its download or how far that
                // has come, until it is put away.
                if let Some(stream) = answer
                    && let Some(wanted) = speech::for_language(sentence.lang)
                    // Downloaded here, the card says how far; downloaded in
                    // another window or being removed, nothing is said of
                    // getting it.
                    && (self.voice.speech.downloads.contains_key(wanted.id)
                        || !crate::app::voice::downloading(&speech::dir(&store, wanted)))
                {
                    let speech = &mut self.voice.speech;
                    if !speech.put_away.contains(wanted.id) {
                        speech.blocked = Some(Blocked::Missing {
                            model: wanted.id,
                            lang: sentence.lang,
                            stream,
                        });
                    }
                    if !speech.downloads.contains_key(wanted.id) && speech.told.insert(wanted.id) {
                        let name = crate::i18n::lookup(wanted.name);
                        // With a voice here, answers are heard but for this
                        // language: said of this answer, as the card says it.
                        let voice_here = speech::VOICE_MODELS.iter().any(&here);
                        self.status = if voice_here {
                            tr!("{model} is needed to read this answer aloud", model = name)
                        } else {
                            tr!(
                                "To hear answers read aloud, download {model} ({size} MB) in \
                                 Settings → Voice",
                                model = name,
                                size = wanted.size_mb()
                            )
                        };
                    }
                }
                continue;
            };
            let dir = speech::dir(&store, model);
            self.voice.speech.making_said(&sentence.text);
            let voice = self.voice.prefs.voice_for(model);
            let speed = self.voice.prefs.speed;
            let synthesizer = self.voice.speech.synthesizer.clone();
            // No output yet: it opens while the sentence is made. Either way
            // the sentence is made at the device's rate here, off the UI
            // thread, and only queued there.
            let open = self
                .voice
                .speech
                .output
                .is_none()
                .then(|| self.voice.speech.open_output.clone());
            let device_rate = self.voice.speech.output.as_ref().map(|o| o.rate());
            self.voice.speech.making = true;
            self.voice.speech.made_with.insert(model.id);
            self.voice.speech.quiet_since = None;
            let round = self.voice.speech.round;
            let current = self.voice.speech.current.clone();
            // Made off the UI thread, each part sent as it comes: a voice
            // that streams is heard while the rest is still being made.
            let stream = iced::stream::channel(
                16,
                move |mut output: iced::futures::channel::mpsc::Sender<Message>| async move {
                    use iced::futures::SinkExt;
                    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Message>();
                    tokio::task::spawn_blocking(move || {
                        let mut opening = open.map(|open| std::thread::spawn(move || open()));
                        let mut device_rate = device_rate;
                        // The output opened, taken with the first part, its rate
                        // what the parts are made at.
                        let mut take_opened = |device_rate: &mut Option<u32>| -> Option<Opened> {
                            let opened: Opening = opening.take()?.join().unwrap_or_else(|_| {
                                Err(tr!("speaking failed unexpectedly").into())
                            });
                            if let Ok(output) = &opened {
                                device_rate.get_or_insert(output.rate());
                            }
                            Some(Opened::new(opened))
                        };
                        let mut resampler: Option<(u32, clew_voice::audio::Resampler)> = None;
                        let said = synthesizer.say(
                            model,
                            &dir,
                            &sentence.text,
                            sentence.lang,
                            voice,
                            speed,
                            &mut |samples, rate| {
                                // Stopped since it began: no more of it.
                                if current.load(std::sync::atomic::Ordering::Relaxed) != round {
                                    return false;
                                }
                                let opened = take_opened(&mut device_rate);
                                let to = device_rate.unwrap_or(rate);
                                // One resampler for all the parts: they join as
                                // if made whole.
                                let (_, resampler) = resampler.get_or_insert_with(|| {
                                    (to, clew_voice::audio::Resampler::new(rate, to))
                                });
                                let audio = Audio {
                                    samples: Arc::new(resampler.push(&samples)),
                                    rate: to,
                                };
                                let _ = tx.send(Message::Voice(VoiceMsg::Spoken {
                                    round,
                                    result: Ok(audio),
                                    opened,
                                    last: false,
                                }));
                                true
                            },
                        );
                        let opened = take_opened(&mut device_rate);
                        let rest = match resampler.as_mut() {
                            Some((to, resampler)) => Audio {
                                samples: Arc::new(resampler.finish()),
                                rate: *to,
                            },
                            None => Audio {
                                samples: Arc::new(Vec::new()),
                                rate: device_rate.unwrap_or(1),
                            },
                        };
                        let _ = tx.send(Message::Voice(VoiceMsg::Spoken {
                            round,
                            result: said.map(|()| rest),
                            opened,
                            last: true,
                        }));
                    });
                    while let Some(message) = rx.recv().await {
                        let last =
                            matches!(message, Message::Voice(VoiceMsg::Spoken { last: true, .. }));
                        if output.send(message).await.is_err() || last {
                            break;
                        }
                    }
                },
            );
            return Task::run(stream, |message| message);
        }
        Task::none()
    }

    /// A sentence made, or a part of it (all but its `last`): played after
    /// what is playing — and, once all of it is made, the next one made
    /// meanwhile.
    fn on_spoken(
        &mut self,
        round: u64,
        result: Result<Audio, SayError>,
        opened: Option<Opened>,
        last: bool,
    ) -> Task<Message> {
        let opened = opened.and_then(|o| o.take());
        if round != self.voice.speech.round {
            if let Some(Ok(output)) = opened {
                close_later(output);
            }
            return Task::none();
        }
        if last {
            self.voice.speech.making = false;
        }
        match opened {
            Some(Ok(output)) => match self.voice.speech.output {
                Some(_) => close_later(output),
                None => self.voice.speech.opened(output),
            },
            Some(Err(e)) => {
                return self.give_up_speaking(tr!(
                    "Can't speak: {error}",
                    error = crate::i18n::message(&e)
                ));
            }
            None => {}
        }
        match result {
            Ok(audio) => {
                // Opened with the first sentence; one closed since (none is
                // while a sentence is made) is opened again here — not for
                // a sentence's end with nothing left in it.
                if self.voice.speech.output.is_none() && !audio.samples.is_empty() {
                    match (self.voice.speech.open_output)() {
                        Ok(output) => self.voice.speech.opened(output),
                        Err(e) => {
                            return self.give_up_speaking(tr!(
                                "Can't speak: {error}",
                                error = crate::i18n::message(&e)
                            ));
                        }
                    }
                }
                // An answer heard: whatever stopped the voice before is over —
                // not Try's, which may be another voice.
                if !audio.samples.is_empty()
                    && !self.voice.speech.trying
                    && matches!(self.voice.speech.blocked, Some(Blocked::Failed { .. }))
                {
                    self.voice.speech.blocked = None;
                }
                if let Some(output) = &self.voice.speech.output {
                    // Given this after playing all it had, how long it plays
                    // nothing is counted from now: the wait for this
                    // sentence was not the output's. Given it with some
                    // still to play, the count goes on — an output that
                    // stopped is found out however many sentences come.
                    if !audio.samples.is_empty() {
                        if output.idle() {
                            self.voice.speech.progress = None;
                        }
                        output.play(&audio.samples, audio.rate);
                    }
                }
                // Counted once it is queued to play.
                if !audio.samples.is_empty() && audio.rate > 0 {
                    let seconds = audio.samples.len() as f32 / audio.rate as f32;
                    self.voice.speech.made_said(seconds);
                }
                self.voice.speech.quiet_since = None;
                if last {
                    self.speak_next()
                } else {
                    Task::none()
                }
            }
            // This sentence could not be said; the next can.
            Err(SayError::Sentence(_)) => self.speak_next(),
            Err(SayError::Voice(e)) => self.give_up_speaking(tr!(
                "Could not speak: {error}",
                error = crate::i18n::message(&e)
            )),
        }
    }

    /// While Clew speaks: the meter; the output closed once all is said;
    /// then, with the microphone on, it opens.
    fn on_speak_tick(&mut self) -> Task<Message> {
        let speech = &mut self.voice.speech;
        let Some(output) = speech.output.as_ref() else {
            return Task::none();
        };
        // Whether it plays what it has: a failure it reports is taken for a
        // stop only once it plays nothing more — a device's hiccup is played
        // through.
        let played = output.played();
        // Held while the reader is heard: it plays nothing on purpose. Held
        // too long — what was said was not heard — it goes on.
        if speech.barged.is_some() {
            if speech.held_too_long() {
                speech.go_on();
            }
            speech.level = 0.0;
            return Task::none();
        }
        if !output.idle() {
            speech.last_heard = Some(heard_saying(
                &mut speech.said_lately,
                output.queued_seconds(),
                Instant::now(),
            ));
        }
        match speech.progress {
            // Nothing played since, though there was something to play.
            Some((before, _)) if before == played && !output.idle() => {}
            Some((before, _)) if before != played => {
                speech.progress = Some((played, Instant::now()));
                // Playing again: it may be opened again should it stop.
                speech.reopened = false;
            }
            // Idle — nothing to play is no stall — or just given something.
            _ => speech.progress = Some((played, Instant::now())),
        }
        let stalled = match speech.progress {
            Some((_, since)) if !output.idle() => since.elapsed(),
            _ => Duration::ZERO,
        };
        let error = output.error();
        let (after_error, at_all) = speech.stall;
        if (error.is_some() && stalled >= after_error) || stalled >= at_all {
            return self.on_output_stopped(error);
        }
        speech.level = output.level();
        let quiet = output.idle() && !speech.making && speech.queue.is_empty();
        if !quiet {
            speech.quiet_since = None;
            return self.speak_next();
        }
        let since = *speech.quiet_since.get_or_insert_with(Instant::now);
        let wait = if speech.reading.is_some() {
            WAIT_FOR_MORE
        } else {
            TAIL
        };
        if since.elapsed() < wait {
            return Task::none();
        }
        // All said.
        if let Some(output) = speech.output.take() {
            close_later(output);
        }
        speech.trying = false;
        speech.made_with.clear();
        speech.quiet_since = None;
        speech.level = 0.0;
        // What waited for Try to end — before the microphone opens again,
        // as it would only to close for it.
        let put_off = self.read_put_off();
        self.resume_listening();
        put_off
    }

    /// The output stopped playing, saying why (`error`) or not: opened
    /// again — the default output may be another device now — with what was
    /// left to play, once; if that one stops too, Clew stops speaking and
    /// says why.
    fn on_output_stopped(&mut self, error: Option<String>) -> Task<Message> {
        let speech = &mut self.voice.speech;
        let why = error.unwrap_or_else(|| tr!("the speaker stopped playing").to_string());
        if !speech.reopened
            && let Some(stopped) = speech.output.take()
        {
            speech.reopened = true;
            speech.progress = None;
            let (rest, rate) = stopped.take_rest();
            close_later(stopped);
            if let Ok(output) = (speech.open_output)() {
                output.play(&rest, rate);
                speech.opened(output);
                return self.speak_next();
            }
            // Not opened again: what was left to play was never heard.
            if rate > 0 {
                speech.never_heard(rest.len() as f32 / rate as f32);
            }
        }
        self.give_up_speaking(tr!(
            "Stopped speaking: {error}",
            error = crate::i18n::message(&why)
        ))
    }

    /// Download voice model `id`, file by file, each verified as it lands.
    fn start_speech_download(&mut self, id: &'static str) -> Task<Message> {
        let Some(model) = speech::find(id) else {
            return Task::none();
        };
        if self.voice.speech.downloads.contains_key(id) {
            return Task::none();
        }
        let Some(store) = self.voice.store.clone() else {
            self.status = tr!("There's no data directory to store the model in").into();
            return Task::none();
        };
        let claim = match Claim::take(speech::dir(&store, model), ClaimedFor::Download) {
            Ok(claim) => claim,
            Err(held) => {
                self.status = held.busy(crate::i18n::lookup(model.name));
                return Task::none();
            }
        };
        self.voice.speech.download_errors.remove(id);
        let present = speech::present_bytes(&store, model);
        let cancel = Arc::new(AtomicBool::new(false));
        let fetch = self.voice.fetch;
        let stream = iced::stream::channel(64, {
            let cancel = cancel.clone();
            move |mut output: iced::futures::channel::mpsc::Sender<Message>| async move {
                use iced::futures::SinkExt;
                let _stop = StopOnDrop(cancel.clone());
                let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Message>();
                let worker_cancel = cancel.clone();
                tokio::task::spawn_blocking(move || {
                    let total = model.bytes();
                    let result = (|| {
                        let mut before = present;
                        let mut last = Instant::now();
                        for file in speech::missing(&store, model) {
                            let mut install = speech::begin(&store, model, file).map_err(|e| {
                                tr!("could not save the model: {error}", error = e).to_string()
                            })?;
                            let mut progress = |done: u64, _: Option<u64>| {
                                if last.elapsed() >= Duration::from_millis(150) {
                                    last = Instant::now();
                                    let _ =
                                        tx.send(Message::Voice(VoiceMsg::SpeechDownloadProgress {
                                            id,
                                            done: before + done,
                                            total: Some(total),
                                        }));
                                }
                            };
                            match fetch(
                                &model.url(file),
                                file.bytes,
                                &worker_cancel,
                                &mut install,
                                &mut progress,
                            ) {
                                // Cancelled as it ended: not put in place —
                                // the model may be being removed by now.
                                Ok(_) if worker_cancel.load(Ordering::Relaxed) => {
                                    return Err(clew_core::llm::CANCELLED.into());
                                }
                                Ok(_) => {
                                    install.finish()?;
                                }
                                Err(e) => {
                                    return Err(crate::app::voice::download_failure_sized(
                                        &e,
                                        before + install.written(),
                                        model.size_mb(),
                                    ));
                                }
                            }
                            before += file.bytes;
                        }
                        Ok(())
                    })();
                    let _ = tx.send(Message::Voice(VoiceMsg::SpeechDownloaded { id, result }));
                });
                while let Some(message) = rx.recv().await {
                    let done = matches!(message, Message::Voice(VoiceMsg::SpeechDownloaded { .. }));
                    if output.send(message).await.is_err() || done {
                        break;
                    }
                }
            }
        });
        let (task, handle) = Task::run(stream, |m| m).abortable();
        self.voice.speech.downloads.insert(
            id,
            ModelDownload {
                done: present,
                total: Some(model.bytes()),
                cancel,
                _claim: claim,
                _task: handle.abort_on_drop(),
            },
        );
        self.status = tr!(
            "Downloading {model} ({size} MB)…",
            model = crate::i18n::lookup(model.name),
            size = model.size_mb()
        );
        task
    }
}
