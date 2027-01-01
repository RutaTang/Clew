//! Voice: talking to the window instead of typing to it.
//!
//! The voice key (⇧⌘S, rebindable) or the microphone button turns the
//! microphone on, and it listens until either is pressed again: a pause once
//! something has been said ends that utterance, which is worked out out of
//! sight while the microphone listens on for the next. It waits only while
//! Clew reads an answer aloud — it would hear Clew. What was heard is
//! transcribed on this machine, by whisper.cpp on a model the user
//! downloaded once ([`clew_voice::models`]): nothing that is said leaves the
//! computer.
//!
//! The words are then read as one of the window's commands when they
//! plainly name one ("open the call graph", "hide the minimap" —
//! [`clew_voice::intent`]), which runs as if picked from the command
//! palette; a command that costs something (a paid pass, starting the
//! program) asks first. Anything else is a question, and goes to Ask.
//!
//! Its messages, [`VoiceMsg`], arrive through `App::update_voice`.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use clew_voice::capture::{Recorder, Recording};
use clew_voice::models::{self, Model, Store};
use clew_voice::whisper::{Options, Whisper};

use crate::app::prelude::*;
use crate::*;

/// Most of one utterance kept: a minute.
pub(crate) const MAX_SECONDS: u32 = 60;
/// The pause after speech that ends listening on its own.
pub(crate) const END_SILENCE: f32 = 1.2;
/// How long the microphone keeps the quiet before it lets it go and
/// listens afresh: what it keeps is for what is said.
pub(crate) const NO_SPEECH_TIMEOUT: f32 = 8.0;
/// A second press of the voice key sooner than this after the last one is
/// the key repeating while held — or bouncing — not a press: ignored.
pub(crate) const TOGGLE_DEBOUNCE: Duration = Duration::from_millis(400);
/// How often the level meter and the pause are read while listening.
pub(crate) const LISTEN_TICK: Duration = Duration::from_millis(60);
/// Kept of what was heard before speech said over Clew began, in seconds:
/// a soft first sound, before the run that was taken for speech.
const OVER_LEAD: f32 = 0.5;

/// The microphone while it listens: the system's ([`Recorder`]), or a
/// test's.
pub(crate) trait Listening: Send {
    /// How loud the latest moment was, 0 to 1.
    fn level(&self) -> f32;
    /// Seconds of quiet since the speaker last spoke; `None` before any
    /// speech.
    fn silence_after_speech(&self) -> Option<f32>;
    /// Where speech said over Clew began, in seconds from the start: a
    /// stricter test than [`Listening::silence_after_speech`]'s, which what
    /// is left of Clew's own voice may pass ([`Recorder::speech_over`]).
    fn speech_over(&self) -> Option<f32>;
    /// The last `seconds` heard, and the rate they are at: what Smart Turn
    /// judges a pause by ([`crate::app::turn`]).
    fn recent(&self, seconds: f32) -> (Vec<f32>, u32);
    /// Whether it has heard all it may keep.
    fn full(&self) -> bool;
    /// A failure since it started (the device went away).
    fn error(&self) -> Option<String>;
    /// Hand over what was heard so far, and listen on afresh, as opened.
    fn take(&mut self) -> Recording;
    /// Stop, handing over what was heard.
    fn stop(self: Box<Self>) -> Recording;
}

impl Listening for Recorder {
    fn level(&self) -> f32 {
        Recorder::level(self)
    }
    fn silence_after_speech(&self) -> Option<f32> {
        Recorder::silence_after_speech(self)
    }
    fn speech_over(&self) -> Option<f32> {
        Recorder::speech_over(self)
    }
    fn recent(&self, seconds: f32) -> (Vec<f32>, u32) {
        Recorder::recent(self, seconds)
    }
    fn full(&self) -> bool {
        Recorder::full(self)
    }
    fn error(&self) -> Option<String> {
        Recorder::error(self)
    }
    fn take(&mut self) -> Recording {
        Recorder::take(self)
    }
    fn stop(self: Box<Self>) -> Recording {
        Recorder::stop(*self)
    }
}

/// Opens the microphone, keeping at most so many seconds, and taking out
/// of what it hears what Clew says when asked: the system's, or a test's.
pub(crate) type OpenMic = fn(u32, bool) -> Result<Box<dyn Listening>, String>;

fn open_system_mic(max_seconds: u32, cancel_echo: bool) -> Result<Box<dyn Listening>, String> {
    Recorder::start(max_seconds, cancel_echo).map(|r| Box::new(r) as Box<dyn Listening>)
}

/// Speech to text: whisper on a model file, or a test's.
pub(crate) trait Transcriber: Send + Sync {
    /// The words in `audio` (16 kHz, one channel), heard by the model at
    /// `model`; an error that is `"cancelled"` once `cancel` is set.
    fn transcribe(
        &self,
        model: &Path,
        audio: &[f32],
        options: &Options,
        cancel: &AtomicBool,
    ) -> Result<String, String>;
}

/// whisper, with the model last used kept loaded — one for the whole
/// process, however many windows listen: a large model is a gigabyte.
struct Engine {
    loaded: Mutex<Option<Whisper>>,
}

impl Transcriber for Engine {
    fn transcribe(
        &self,
        model: &Path,
        audio: &[f32],
        options: &Options,
        cancel: &AtomicBool,
    ) -> Result<String, String> {
        let mut loaded = self.loaded.lock().unwrap_or_else(|e| e.into_inner());
        // The process is ending, the model let go of: not loaded again.
        if clew_voice::whisper::stopped() {
            return Err("cancelled".into());
        }
        if loaded.as_ref().map(Whisper::path) != Some(model) {
            // The old one goes first: two large models need not fit at once.
            *loaded = None;
            *loaded = Some(Whisper::load(model)?);
            let_go_at_exit();
        }
        match loaded.as_ref() {
            Some(whisper) => whisper.transcribe(audio, options, cancel),
            None => Err(tr!("the speech model did not load").into()),
        }
    }
}

static ENGINE: LazyLock<Arc<Engine>> = LazyLock::new(|| {
    Arc::new(Engine {
        loaded: Mutex::new(None),
    })
});

/// The model is let go of as the process exits, from the first one loaded
/// on. It is kept loaded for as long as Clew runs, and whisper's Metal
/// backend, torn down at exit, aborts the process when a model's buffers
/// are still there: every quit after something was said ended in "Clew
/// quit unexpectedly".
///
/// Asked for once a model has loaded, not before: what is to run at exit
/// runs last asked for first, and the backend asks for its own teardown as
/// the first model loads — so this runs before it, whoever ends the
/// process: `main` returning, AppKit, an exit anywhere.
fn let_go_at_exit() {
    static ASKED: std::sync::Once = std::sync::Once::new();
    ASKED.call_once(|| {
        // SAFETY: `let_go` is a plain function that does not unwind, as
        // `atexit` wants of what it is given.
        unsafe {
            libc::atexit(let_go);
        }
    });
}

/// How long the end of the process waits for a run under way to stop and
/// give the model up, before it goes on without.
const LET_GO_WITHIN: Duration = Duration::from_secs(3);

/// Let go of the model loaded: every run stopped first — one under way
/// holds it, and stops at its next step.
extern "C" fn let_go() {
    clew_voice::whisper::stop_all();
    let until = Instant::now() + LET_GO_WITHIN;
    loop {
        match ENGINE.loaded.try_lock() {
            Ok(mut loaded) => break *loaded = None,
            Err(std::sync::TryLockError::Poisoned(held)) => break *held.into_inner() = None,
            Err(std::sync::TryLockError::WouldBlock) if Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(std::sync::TryLockError::WouldBlock) => break,
        }
    }
}

/// What the model at `model` hears in `audio`, through the engine the app
/// listens with: for a test of the process's own end.
#[cfg(test)]
pub(crate) fn whisper_hears(model: &Path, audio: &[f32]) -> Result<String, String> {
    ENGINE.transcribe(model, audio, &Options::default(), &AtomicBool::new(false))
}

/// Fetches `url` into `sink` within `max_bytes`, reporting `(done, total)`
/// as it goes; stops once `cancel` is set. Clew's own transport, or a
/// test's.
pub(crate) type Fetch = fn(
    url: &str,
    max_bytes: u64,
    cancel: &AtomicBool,
    sink: &mut dyn std::io::Write,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<u64, String>;

fn fetch_over_net(
    url: &str,
    max_bytes: u64,
    cancel: &AtomicBool,
    sink: &mut dyn std::io::Write,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<u64, String> {
    if !url.starts_with("https://") {
        return Err(tr!("a non-HTTPS model download was blocked").into());
    }
    // A gigabyte over a link that drops now and then: it picks up where it
    // stopped rather than start again.
    clew_core::net::download_resuming(
        url,
        &[],
        clew_core::net::Limits {
            max_bytes,
            // Slow links are fine (every read has its own stall timeout);
            // this only ends a transfer that trickles forever.
            deadline: Duration::from_secs(3 * 60 * 60),
        },
        cancel,
        &mut WriteRef(sink),
        progress,
    )
}

/// What a test's window downloads with, unless the test gives it its own:
/// nothing — a model fetched unasked ([`App::fetch_turn_model`]) is never
/// fetched from the network by a test that only turns the microphone on.
fn fetch_nothing(
    _url: &str,
    _max_bytes: u64,
    _cancel: &AtomicBool,
    _sink: &mut dyn std::io::Write,
    _progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<u64, String> {
    Err("a test downloads nothing".into())
}

/// A `&mut dyn Write` as an `impl Write`.
struct WriteRef<'a>(&'a mut dyn std::io::Write);

impl std::io::Write for WriteRef<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

/// Whether the microphone is open.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum VoicePhase {
    Idle,
    /// The microphone is open.
    Listening {
        since: Instant,
        /// The meter's latest reading, 0 to 1.
        level: f32,
    },
}

/// The latest utterance, and what came of it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Heard {
    /// The words, as whisper wrote them.
    pub text: String,
    pub outcome: HeardOutcome,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum HeardOutcome {
    /// The command of this title ran.
    Ran(String),
    /// The command of this title waits for a yes ([`VoiceState::confirm`]).
    Confirm(String),
    /// The words went to Ask.
    Asked,
    /// The question these words asked was answered, the answer not heard
    /// and the card put away ([`App::unheard_answer_came`]).
    Answered,
    /// It failed, saying why.
    Failed(String),
}

/// What is left of things asked one after another — "go to architecture
/// and go inside src" — said or typed.
#[derive(Debug, Clone)]
pub(crate) struct Chain {
    /// The ones still to do, in order.
    parts: VecDeque<String>,
    /// Typed into Ask, not said: done as [`App::typed_one`] does them.
    typed: bool,
    /// When they were asked: what waits on a file that never lands is let
    /// go ([`CHAIN_KEPT`]), not done under whatever is read later.
    since: Instant,
    /// The one before them asks before it runs, and waits for its yes:
    /// they wait with it — done once it is said ([`App::run_waiting`]), let
    /// go with it when it is not.
    asked: bool,
}

/// What was said so far, worked out ahead of the pause that may end it
/// ([`App::hear_ahead`]).
pub(crate) struct Ahead {
    /// The run working it out.
    token: u64,
    /// The pause it was begun in, of which listening
    /// ([`crate::app::turn::Pause`]), and how long it had lasted: speech
    /// come back makes what was worked out less than what was said.
    pause: (u64, u64),
    quiet: f32,
    /// Set, the run stops: nothing waits for it.
    cancel: Arc<AtomicBool>,
    /// What was heard, once worked out.
    result: Option<Result<String, String>>,
}

/// How long the rest of things asked one after another waits for the file
/// the one before it opens.
const CHAIN_KEPT: Duration = Duration::from_secs(10);

/// What was heard and waits for a yes before it is done.
#[derive(Debug, Clone)]
pub(crate) enum Waiting {
    /// A palette command, by its title.
    Command(String),
    /// Something on screen ([`crate::ui::heard`]): as it is shown, and
    /// what its press sends.
    Press {
        shown: String,
        message: Box<Message>,
    },
}

impl Waiting {
    /// What it is called, in the reader's language — less a menu title's
    /// "…", which said in a sentence read "Didn't run Go to Line…".
    pub(crate) fn said(&self) -> &str {
        match self {
            Waiting::Command(title) => crate::i18n::lookup(title).trim_end_matches('…'),
            Waiting::Press { shown, .. } => shown,
        }
    }

    /// What the pill says was done, once it is: a command's title, which
    /// the pill shows translated, or what was pressed as it was shown.
    fn done(&self) -> String {
        match self {
            Waiting::Command(title) => title.trim_end_matches('…').to_string(),
            Waiting::Press { shown, .. } => shown.clone(),
        }
    }
}

impl App {
    /// Do what waited for a yes.
    fn run_waiting(&mut self, waiting: Waiting) -> Task<Message> {
        // What was asked for after it ("… then explain all, then show the
        // call graph") waited with it, and is done now it is: taken while
        // it runs — an update of its own finds no question waiting, and
        // would let the rest go.
        let then = self.voice.then.take().filter(|chain| chain.asked);
        let task = match waiting {
            Waiting::Command(title) => self.run_palette(&title),
            Waiting::Press { message, .. } => self.press(*message),
        };
        let Some(mut chain) = then else {
            return task;
        };
        chain.asked = false;
        chain.since = Instant::now();
        self.voice.then = Some(chain);
        let rest = self.said_next().unwrap_or_else(Task::none);
        Task::batch([task, rest])
    }
}

/// A model being downloaded.
pub(crate) struct ModelDownload {
    pub done: u64,
    pub total: Option<u64>,
    pub(crate) cancel: Arc<AtomicBool>,
    /// The model's files, claimed for as long as the download is wanted:
    /// let go when it is cancelled, not when its transfer has wound down —
    /// a Download straight after a Cancel was refused as "downloading in
    /// another window". The transfer still stopping writes a partial file
    /// of its own, and puts nothing in place once cancelled.
    pub(crate) _claim: Claim,
    /// Aborts the transfer when dropped — when the window closes with it
    /// running.
    pub(crate) _task: iced::task::Handle,
}

/// One of the voice settings: what is written when it changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pref {
    Model,
    Language,
    /// Start listening when called ([`VoicePrefs::wake`]).
    Wake,
    Speak,
    Speed,
    /// The voice picked for this speech model.
    Voice(&'static str),
}

/// The user's voice settings, kept in config.toml's `[voice]`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct VoicePrefs {
    /// The model listened with ([`models::Model::id`]).
    pub model: String,
    /// The language spoken, as whisper's code; `None` to let a multilingual
    /// model tell.
    pub language: Option<String>,
    /// Wait for "Hey, Clew" whenever the microphone is not listening, and
    /// listen once it is said ([`crate::app::wake`]).
    pub wake: bool,
    /// Which answers are read aloud ([`crate::app::speech`]).
    pub read_aloud: ReadAloud,
    /// How fast Clew speaks: 1 is the voice's own pace.
    pub speed: f32,
    /// The voice picked for each speech model, by the model's id.
    pub voices: std::collections::BTreeMap<String, i32>,
}

impl Default for VoicePrefs {
    fn default() -> Self {
        Self {
            model: models::DEFAULT_MODEL.to_string(),
            language: None,
            wake: false,
            read_aloud: ReadAloud::Spoken,
            speed: 1.0,
            voices: std::collections::BTreeMap::new(),
        }
    }
}

/// Which of Clew's answers it reads aloud.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadAloud {
    Never,
    /// The answers to questions said aloud.
    Spoken,
    /// Every answer, to questions typed too.
    Always,
}

impl ReadAloud {
    pub(crate) const ALL: [ReadAloud; 3] = [ReadAloud::Never, ReadAloud::Spoken, ReadAloud::Always];

    /// Whether the answer to a question said aloud (`spoken`), or typed,
    /// is read aloud.
    pub(crate) fn reads(self, spoken: bool) -> bool {
        match self {
            ReadAloud::Never => false,
            ReadAloud::Spoken => spoken,
            ReadAloud::Always => true,
        }
    }

    /// Its name, in English — translated where it is shown.
    pub(crate) fn name(self) -> &'static str {
        match self {
            ReadAloud::Never => tr_noop!("Never"),
            ReadAloud::Spoken => tr_noop!("For Spoken Questions"),
            ReadAloud::Always => tr_noop!("Always"),
        }
    }

    /// As config.toml keeps it.
    fn key(self) -> &'static str {
        match self {
            ReadAloud::Never => "never",
            ReadAloud::Spoken => "spoken",
            ReadAloud::Always => "always",
        }
    }

    /// As config.toml keeps it — or as it kept it, a switch: on read the
    /// answers to questions said aloud.
    fn from_value(value: &toml::Value) -> Option<Self> {
        match value {
            toml::Value::Boolean(true) => Some(ReadAloud::Spoken),
            toml::Value::Boolean(false) => Some(ReadAloud::Never),
            toml::Value::String(key) => Self::ALL.into_iter().find(|r| r.key() == key),
            _ => None,
        }
    }
}

impl std::fmt::Display for ReadAloud {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(crate::i18n::lookup(self.name()))
    }
}

/// The languages offered for a multilingual model, as whisper's codes and
/// their names — in English, shown through `crate::i18n::lookup`; `None`
/// lets the model tell.
pub(crate) const LANGUAGES: &[(Option<&str>, &str)] = &[
    (None, tr_noop!("Detect Automatically")),
    (Some("en"), tr_noop!("English")),
    (Some("zh"), tr_noop!("Chinese")),
    (Some("es"), tr_noop!("Spanish")),
    (Some("fr"), tr_noop!("French")),
    (Some("de"), tr_noop!("German")),
    (Some("ja"), tr_noop!("Japanese")),
    (Some("ko"), tr_noop!("Korean")),
    (Some("pt"), tr_noop!("Portuguese")),
    (Some("ru"), tr_noop!("Russian")),
    (Some("it"), tr_noop!("Italian")),
    (Some("hi"), tr_noop!("Hindi")),
];

impl VoicePrefs {
    pub(crate) fn load() -> Self {
        let mut prefs = Self::default();
        let Some(section) = clew_core::globalconfig::section("voice") else {
            return prefs;
        };
        if let Some(model) = section
            .get("model")
            .and_then(|v| v.as_str())
            .filter(|id| models::find(id).is_some())
        {
            prefs.model = model.to_string();
        }
        prefs.language = section
            .get("language")
            .and_then(|v| v.as_str())
            .filter(|l| LANGUAGES.iter().any(|(code, _)| *code == Some(*l)))
            .map(str::to_string);
        if let Some(on) = section.get("wake").and_then(|v| v.as_bool()) {
            prefs.wake = on;
        }
        if let Some(read_aloud) = section.get("speak").and_then(ReadAloud::from_value) {
            prefs.read_aloud = read_aloud;
        }
        if let Some(speed) = section
            .get("speed")
            .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
            .map(|v| v as f32)
            .filter(|v| (0.5..=2.0).contains(v))
        {
            prefs.speed = speed;
        }
        if let Some(voices) = section.get("voices").and_then(|v| v.as_table()) {
            for (id, voice) in voices {
                let Some(model) = clew_voice::speech::find(id) else {
                    continue;
                };
                if let Some(voice) = voice
                    .as_integer()
                    .and_then(|v| i32::try_from(v).ok())
                    .filter(|v| model.voices.iter().any(|known| known.id == *v))
                {
                    prefs.voices.insert(id.clone(), voice);
                }
            }
        }
        prefs
    }

    /// Write `pref` as it is now — that setting alone, into `[voice]` as
    /// it stands on disk: another window's settings, changed since this one
    /// read them, are kept.
    pub(super) fn save(&self, pref: Pref) -> Result<(), String> {
        clew_core::globalconfig::edit(|root| {
            if !root.get("voice").is_some_and(|v| v.is_table()) {
                root.insert("voice".into(), toml::Table::new().into());
            }
            let Some(section) = root.get_mut("voice").and_then(|v| v.as_table_mut()) else {
                return;
            };
            match pref {
                Pref::Model => {
                    section.insert("model".into(), self.model.clone().into());
                }
                Pref::Language => match &self.language {
                    Some(language) => {
                        section.insert("language".into(), language.clone().into());
                    }
                    None => {
                        section.remove("language");
                    }
                },
                Pref::Wake => {
                    section.insert("wake".into(), self.wake.into());
                }
                Pref::Speak => {
                    section.insert("speak".into(), self.read_aloud.key().into());
                }
                Pref::Speed => {
                    section.insert("speed".into(), f64::from(self.speed).into());
                }
                Pref::Voice(model) => {
                    if !section.get("voices").is_some_and(|v| v.is_table()) {
                        section.insert("voices".into(), toml::Table::new().into());
                    }
                    if let (Some(voices), Some(voice)) = (
                        section.get_mut("voices").and_then(|v| v.as_table_mut()),
                        self.voices.get(model),
                    ) {
                        voices.insert(model.into(), i64::from(*voice).into());
                    }
                }
            }
        })
    }

    /// The voice `model` speaks in: the one picked, else its own default.
    pub(crate) fn voice_for(&self, model: &clew_voice::speech::VoiceModel) -> i32 {
        self.voices
            .get(model.id)
            .copied()
            .filter(|v| model.voices.iter().any(|known| known.id == *v))
            .unwrap_or(model.default_voice)
    }

    /// The model chosen, from the catalog.
    pub(crate) fn model(&self) -> &'static Model {
        models::find(&self.model)
            .or_else(|| models::find(models::DEFAULT_MODEL))
            .unwrap_or(&models::MODELS[0])
    }
}

/// Voice's state in a window.
pub(crate) struct VoiceState {
    pub phase: VoicePhase,
    /// The microphone, while listening, and the model what it hears is
    /// for: the one found on this computer when listening began, whatever
    /// another window picks meanwhile.
    listening: Option<(Box<dyn Listening>, &'static Model)>,
    /// The microphone is on: it listens, one utterance after another, until
    /// its button or the voice key is pressed again. Closed meanwhile only
    /// while Clew reads an answer aloud ([`App::resume_listening`]).
    pub mic_on: bool,
    /// What was said, waiting to be worked out after what was said before
    /// it — one at a time, in the order it was said — with the model it is
    /// worked out with.
    unheard: VecDeque<(Recording, &'static Model, Said)>,
    /// What the utterance being worked out holds of Clew being called.
    run_said: Said,
    /// How many listenings have begun — one begun again for a call given up
    /// on is the same listening ([`App::listen_again`]): what was said in
    /// one that has ended since is not taken to end the one now
    /// ([`App::said_bye`]).
    listenings: u64,
    /// Where, in what the microphone is hearing, speech said over Clew
    /// began, in seconds: what is heard before it — what was left of Clew's
    /// voice — is not worked out with it. And whether Clew was heard as it
    /// was found, or the moment kept from before it ([`OVER_LEAD`]): Clew's
    /// own words may be heard back in what is worked out.
    over_from: Option<(f32, bool)>,
    /// Clew spoke, not held, as the microphone last heard: what it heard
    /// that was no unbroken run of speech was what was left of Clew's own
    /// voice ([`App::on_voice_tick`]).
    clew_heard: bool,
    /// The run working out what was said, by its token.
    transcribing: Option<u64>,
    /// What is being said, worked out ahead while its pause is waited out.
    ahead: Option<Ahead>,
    /// The last run started.
    token: u64,
    /// When the voice key last started or stopped listening.
    last_toggle: Option<Instant>,
    /// What was last heard, and what came of it.
    pub heard: Option<Heard>,
    /// When it was heard: the pill in the corner says it for a moment
    /// ([`HEARD_SHOWN`]).
    pub heard_at: Option<Instant>,
    /// A command heard that asks before it runs.
    pub confirm: Option<Waiting>,
    /// Things asked one after another, the ones still to do
    /// ([`App::said_next`]).
    pub(crate) then: Option<Chain>,
    /// Models downloading, by id.
    pub downloads: HashMap<&'static str, ModelDownload>,
    /// The last download's failure, by model id.
    pub download_errors: HashMap<&'static str, String>,
    /// When each model — to hear with, or to speak with — last finished
    /// downloading: for a moment its row says so where its Cancel was,
    /// not Remove (`embedding::JUST_DOWNLOADED`).
    pub downloaded_at: HashMap<&'static str, Instant>,
    pub prefs: VoicePrefs,
    /// Where models are kept: under the data directory.
    pub store: Option<Store>,
    pub(crate) open_mic: OpenMic,
    pub(crate) transcriber: Arc<dyn Transcriber>,
    pub(crate) fetch: Fetch,
    /// Clew's answers, read aloud.
    pub speech: crate::app::speech::Speech,
    /// Smart Turn: when the speaker has finished.
    pub(crate) turn: crate::app::turn::TurnState,
    /// Waiting for "Hey, Clew".
    pub(crate) wake: crate::app::wake::WakeState,
}

/// How long the pill in the corner says what was last heard.
pub(crate) const HEARD_SHOWN: Duration = Duration::from_secs(4);

impl VoiceState {
    /// Record what was heard, and when: the pill says it for a moment.
    pub(crate) fn hear(&mut self, heard: Heard) {
        self.heard = Some(heard);
        self.heard_at = Some(Instant::now());
    }

    /// Whether what was last heard is still said on the pill.
    pub(crate) fn heard_fresh(&self) -> bool {
        self.heard.is_some() && self.heard_at.is_some_and(|at| at.elapsed() < HEARD_SHOWN)
    }

    pub(crate) fn new() -> Self {
        let fetch: Fetch = if cfg!(test) {
            fetch_nothing
        } else {
            fetch_over_net
        };
        Self {
            phase: VoicePhase::Idle,
            listening: None,
            mic_on: false,
            unheard: VecDeque::new(),
            run_said: Said::default(),
            listenings: 0,
            over_from: None,
            clew_heard: false,
            transcribing: None,
            ahead: None,
            token: 0,
            last_toggle: None,
            heard: None,
            heard_at: None,
            confirm: None,
            then: None,
            downloads: HashMap::new(),
            downloaded_at: HashMap::new(),
            download_errors: HashMap::new(),
            prefs: VoicePrefs::load(),
            store: voice_store(),
            open_mic: open_system_mic,
            transcriber: ENGINE.clone(),
            fetch,
            speech: crate::app::speech::Speech::new(),
            turn: crate::app::turn::TurnState::new(),
            wake: crate::app::wake::WakeState::new(),
        }
    }

    /// Whether Esc is voice's: a command waits for a yes, or Clew speaks.
    /// Not the microphone: on, it stays on until its button, the voice key
    /// or "Bye, Clew" turns it off.
    pub(crate) fn takes_esc(&self) -> bool {
        self.confirm.is_some() || self.speech.is_speaking()
    }

    pub(crate) fn is_listening(&self) -> bool {
        matches!(self.phase, VoicePhase::Listening { .. })
    }

    /// The microphone, while it listens.
    pub(crate) fn listening_now(&self) -> Option<&dyn Listening> {
        self.listening.as_ref().map(|(l, _)| l.as_ref())
    }

    /// Back to idle, as before anything was said — the key's last press
    /// forgotten too, so a test's next press is not taken for a repeat. A
    /// command waiting for a yes still waits, as it does for a real press.
    #[cfg(test)]
    pub(crate) fn reset_for_test(&mut self) {
        self.phase = VoicePhase::Idle;
        self.listening = None;
        self.mic_on = false;
        self.heard = None;
        self.last_toggle = None;
    }

    /// The voice key's last press forgotten, so a test's next press is not
    /// taken for a repeat.
    #[cfg(test)]
    pub(crate) fn forget_last_press(&mut self) {
        self.last_toggle = None;
    }

    /// Whether what was said is still being worked out, or waits to be.
    #[cfg(test)]
    pub(crate) fn transcribing(&self) -> bool {
        self.transcribing.is_some() || !self.unheard.is_empty()
    }

    /// How much of what was said waits to be worked out.
    #[cfg(test)]
    pub(crate) fn queued(&self) -> usize {
        self.unheard.len()
    }

    /// Whether `model` is downloaded.
    pub(crate) fn installed(&self, model: &Model) -> bool {
        self.store.as_ref().is_some_and(|s| s.installed(model))
    }

    /// `call` proven: what was heard after it, still to be worked out, is
    /// taken as said to Clew — no longer to prove it.
    pub(crate) fn prove(&mut self, call: u64) {
        for (_, _, said) in &mut self.unheard {
            if said.call == Some(call) {
                said.call = None;
            }
        }
    }
}

/// What an utterance holds of Clew being called by its name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Said {
    /// It begins with what was heard as Clew was called: what was said
    /// before the name in it was not said to Clew.
    lead: bool,
    /// Heard after this call, Clew's name not heard since
    /// ([`WakeState::unproven`](crate::app::wake::WakeState::unproven)):
    /// its words prove the call, or none of it is done
    /// ([`App::prove_call`]).
    call: Option<u64>,
    /// Said over Clew, which it held — the hold, by
    /// [`Speech::held_since`](crate::app::speech::Speech::held_since):
    /// found to be no call, it was not said to Clew, and Clew goes on.
    over: Option<Instant>,
    /// Whether Clew was heard as it was said over Clew, or as the call it
    /// proves was made: Clew's own words may be heard back in it.
    echo: bool,
    /// How many times Clew called itself in what it played as the call it
    /// proves may have been said: none, and the call was not Clew's own
    /// voice ([`App::prove_call`]).
    named: usize,
    /// The listening it was heard in ([`VoiceState::listenings`]).
    listening: u64,
}

/// Voice's messages.
#[derive(Debug, Clone)]
pub enum VoiceMsg {
    /// The voice key or the microphone button: turn the microphone on, or
    /// off — or, while Clew speaks, talk over it.
    Toggle,
    /// What is being said has ended: work it out, and listen on.
    Stop,
    /// Esc, or the Cancel of a command waiting for a yes: say no to it — or
    /// stop Clew speaking.
    Cancel,
    /// While listening: read the level and look for the pause that ends it.
    Tick,
    /// What Smart Turn said of pause `pause` of listening `listen`: how
    /// likely it is that the speaker has finished, or why it could not say.
    Judged {
        listen: u64,
        pause: u64,
        result: Result<f32, String>,
    },
    /// Smart Turn's download ([`App::fetch_turn_model`]) ended.
    TurnDownloaded(Result<(), String>),
    /// Wait for "Hey, Clew" whenever the microphone is not listening
    /// ([`VoicePrefs::wake`]).
    SetWake(bool),
    /// "Hey, Clew", heard by this waiting ([`crate::app::wake`]).
    Called(u64),
    /// This waiting failed, saying why.
    WaitFailed {
        wait: u64,
        error: String,
    },
    /// The microphone this waiting listened on is gone, saying why.
    WaitLost {
        wait: u64,
        error: String,
    },
    /// The keyword spotter's download ([`App::fetch_wake_model`]), as it
    /// comes.
    WakeDownloadProgress {
        done: u64,
        total: Option<u64>,
    },
    WakeDownloaded(Result<(), String>),
    /// What a run heard: its words, or why there are none.
    Transcribed {
        token: u64,
        result: Result<String, String>,
    },
    /// Yes to the command waiting for one.
    Confirm,
    /// Download a model (the user's go-ahead: the button that says its size).
    Download(&'static str),
    /// Stop downloading one.
    CancelDownload(&'static str),
    DownloadProgress {
        id: &'static str,
        done: u64,
        total: Option<u64>,
    },
    Downloaded {
        id: &'static str,
        result: Result<PathBuf, String>,
    },
    /// Delete a downloaded model.
    RemoveModel(&'static str),
    /// Listen with this model.
    PickModel(&'static str),
    /// The language a multilingual model hears; `None` to let it tell.
    SetLanguage(Option<&'static str>),
    /// A sentence made into speech, or a part of it, for the stop round it
    /// was made in — or why it could not be.
    Spoken {
        round: u64,
        result: Result<crate::app::speech::Audio, clew_voice::speaker::SayError>,
        /// The output, opened meanwhile when none was open.
        opened: Option<crate::app::speech::Opened>,
        /// All of the sentence is made: this is its end (a failure always
        /// is).
        last: bool,
    },
    /// While Clew speaks: the meter, and whether all is said.
    SpeakTick,
    /// Stop speaking.
    StopSpeaking,
    /// Put away what the Ask card says keeps answers from being heard —
    /// this, the notice its ✕ was on: one said since is not put away
    /// unseen.
    DismissBlocked(crate::app::speech::Blocked),
    /// Which answers are read aloud.
    SetSpeak(ReadAloud),
    /// How fast Clew speaks.
    SetSpeed(f32),
    /// Speak with this voice of this speech model.
    PickSpeechVoice {
        model: &'static str,
        voice: i32,
    },
    /// Say a sample with this speech model.
    TrySpeech(&'static str),
    /// Download a speech model (the button that says its size).
    DownloadSpeech(&'static str),
    CancelSpeechDownload(&'static str),
    SpeechDownloadProgress {
        id: &'static str,
        done: u64,
        total: Option<u64>,
    },
    SpeechDownloaded {
        id: &'static str,
        result: Result<(), String>,
    },
    /// Delete a downloaded speech model.
    RemoveSpeech(&'static str),
    /// A speech model deleted, or why it could not be.
    SpeechRemoved {
        id: &'static str,
        result: Result<(), String>,
    },
}

impl VoiceMsg {
    /// None of voice's messages is tied to the project open when it was
    /// sent: words heard are meant for the window as it is, and a model is
    /// the machine's. Runs are ordered by their own token.
    pub fn origin(&self) -> Option<Origin<'_>> {
        None
    }
}

/// The index in `shown` of the command `said` names in `lang`, when it is
/// one of the titles as the palette shows them — said with or without its
/// category ("View:") or its aside in parentheses, and with the words that
/// only say "do it" or "please" (open, show, go to; 打开, 请; を開いて,
/// 열어 줘) left out on both sides. Spaces and punctuation aside, what is
/// left must be the title exactly, and only one title: an extra word is a
/// request for Ask, not a command. Words that put something away (close,
/// hide) are never dropped, so "close the minimap" never shows it. English
/// is `clew_voice::intent::command`'s, which reads it word by word.
pub(crate) fn said_as_shown(lang: crate::i18n::Lang, said: &str, shown: &[&str]) -> Option<usize> {
    use crate::i18n::Lang;
    // Each list is compacted as the text is, so "s'il vous plaît" is
    // "silvousplaît".
    let (leading, trailing): (&[&str], &[&str]) = match lang {
        Lang::En => return None,
        Lang::Fr => (
            &[
                "silvousplaît",
                "silteplaît",
                "pouvezvous",
                "peuxtu",
                "ouvrir",
                "ouvre",
                "ouvrez",
                "afficher",
                "affiche",
                "affichez",
                "montrer",
                "montre",
                "aller",
                "allez",
                "va",
                "à",
                "au",
                "aux",
                "les",
                "le",
                "la",
                "l",
                "un",
                "une",
                "des",
            ],
            &["silvousplaît", "silteplaît", "merci"],
        ),
        Lang::Zh => (
            &[
                "麻烦",
                "帮我",
                "给我",
                "我想",
                "我要",
                "请",
                "打开",
                "显示",
                "转到",
                "跳转到",
                "切换到",
                "去",
            ],
            &["一下", "吧", "谢谢"],
        ),
        // The same words in Traditional characters, as Taiwan says them:
        // 開啟 where Simplified says 打开.
        Lang::ZhTw => (
            &[
                "麻煩",
                "幫我",
                "給我",
                "我想",
                "我要",
                "請",
                "開啟",
                "打開",
                "顯示",
                "前往",
                "跳轉到",
                "切換到",
                "去",
            ],
            &["一下", "吧", "謝謝"],
        ),
        Lang::Ko => (
            &[],
            &[
                "열어주세요",
                "열어줘",
                "열어",
                "보여주세요",
                "보여줘",
                "표시해주세요",
                "표시해줘",
                "해주세요",
                "해줘",
                "주세요",
                "열기",
                "표시",
                "을",
                "를",
            ],
        ),
        Lang::Ja => (
            &[],
            &[
                "してください",
                "ください",
                "を開いて",
                "開いて",
                "を開く",
                "開く",
                "を表示して",
                "表示して",
                "を表示",
                "して",
                "を",
                "に",
            ],
        ),
    };
    fn compact(text: &str) -> String {
        text.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    }
    // Each time the longest word that fits, whatever the lists' order:
    // "ouvrez" is not "ouvre" and a "z", nor "aux" "au" and an "x".
    let bare = |text: &str| -> String {
        let mut text = compact(text);
        loop {
            let before = text.len();
            if let Some(word) = leading
                .iter()
                .filter(|word| text.starts_with(**word) && text.len() > word.len())
                .max_by_key(|word| word.len())
            {
                text = text[word.len()..].to_string();
            }
            if let Some(word) = trailing
                .iter()
                .filter(|word| text.ends_with(**word) && text.len() > word.len())
                .max_by_key(|word| word.len())
            {
                text = text[..text.len() - word.len()].to_string();
            }
            if text.len() == before {
                return text;
            }
        }
    };
    let said = bare(said);
    if said.is_empty() {
        return None;
    }
    // The title as it is written is a better fit than the title without its
    // aside, and that than the title without its category: "Raccourcis
    // clavier" is "Raccourcis clavier…", not "Réglages : Raccourcis
    // clavier"; "X" is Clew's own "X", not a plugin's "X (acme)". Two
    // equally good: neither.
    let mut found: Option<(usize, usize)> = None;
    let mut tied = false;
    for (index, title) in shown.iter().enumerate() {
        // The title, without its category, without its aside, both.
        let main = title
            .split_once([':', '：'])
            .map_or(*title, |(_, rest)| rest);
        let plain = |t: &str| -> String {
            match t.split_once(['(', '（']) {
                Some((before, _)) => before.to_string(),
                None => t.to_string(),
            }
        };
        let Some(fit) = [*title, &plain(title), main, &plain(main)]
            .iter()
            .position(|form| bare(form) == said)
        else {
            continue;
        };
        match found {
            Some((best, _)) if best < fit => {}
            Some((best, _)) if best == fit => tied = true,
            _ => {
                found = Some((fit, index));
                tied = false;
            }
        }
    }
    if tied { None } else { found.map(|(_, i)| i) }
}

/// Whether `heard`, said while Clew spoke, is the reader's own words —
/// not Clew's (`said`, its last sentences) heard back, which the echo
/// canceller can leave a little of. A few words, nearly all of them Clew's,
/// are its echo; anything short is the reader's ("stop", "wait"), whatever
/// Clew said.
pub(crate) fn said_over(heard: &str, said: &[String]) -> bool {
    let words = word_tokens(heard);
    if words.is_empty() {
        return false;
    }
    if words.len() < ECHO_WORDS {
        return true;
    }
    let clews: std::collections::HashSet<String> =
        said.iter().flat_map(|s| word_tokens(s)).collect();
    let echoed = words.iter().filter(|w| clews.contains(*w)).count();
    echoed * 10 < words.len() * 7
}

/// What was heard with a call, from the sentence that calls Clew — or
/// says "Bye, Clew" — after Clew's own last words (`said`), heard back:
/// what the microphone kept from before the call — "Just say “Hey, Clew,
/// open settings”." — is not what the reader said. Whole sentences only,
/// the run since the last one left out judged on its own, and only before a
/// call: the reader's own words are kept. What is done is decided by this;
/// whether Clew's own voice made the call, by all that was heard
/// ([`clews_own`]).
pub(crate) fn past_clews_words<'a>(heard: &'a str, said: &[String]) -> &'a str {
    if said.is_empty() {
        return heard;
    }
    let mut from = 0;
    for (i, c) in heard.char_indices() {
        if !crate::app::spoken::sentence_end(c) {
            continue;
        }
        // The sentence ends past the quotes that close it — a space or the
        // end after them, not the dot of "cart.py" — or at once, a mark of
        // Chinese or Japanese, written unspaced.
        let rest = heard[i + c.len_utf8()..]
            .trim_start_matches(['"', '\'', '”', '’', ')', ']', '」', '』']);
        if c.is_ascii() && !rest.chars().next().is_none_or(char::is_whitespace) {
            continue;
        }
        let at = heard.len() - rest.len();
        let after = &heard[at..];
        let to_clew = crate::app::spoken::named_in(after).is_some()
            || crate::app::spoken::says_bye(after, true);
        if to_clew && !said_over(&heard[from..at], said) {
            from = at;
        }
    }
    heard[from..].trim_start()
}

/// Where heard words go, once [`App::on_words`] has read every fact it
/// routes on off the words and the app: `clew_rules::voice`, whose source is
/// translated to Lean and proved to be the model the theorems in
/// `verification/Clew/VoiceRoute.lean` are about — a word that stops Clew is
/// never sent to Ask, nor taken for a yes; what is said to a question waiting
/// is never asked; "Bye, Clew" is always heard first.
pub(crate) use clew_rules::voice::{QuestionWord, RouteFacts, Step, route};

/// Whether a call is Clew's own voice, heard back (`said`, its last
/// sentences): only if Clew called itself (`named` times) in what it
/// played as the phrase may have been said ("…just say “Hey, Clew”") —
/// else the phrase the spotter woke on was not Clew's to say, whatever was
/// left of Clew's voice is heard with it, and whatever it taught before —
/// and no more often than what was heard calls it: a call more is the
/// reader's, said after Clew taught it. And what was heard is mostly its
/// words.
pub(crate) fn clews_own(heard: &str, said: &[String], named: usize) -> bool {
    named > 0 && calls_in(heard) <= named && !said_over(heard, said)
}

/// How many times `text` calls Clew ([`named_in`](crate::app::spoken::named_in)).
pub(crate) fn calls_in(text: &str) -> usize {
    let mut calls = 0;
    let mut rest = text;
    while let Some(after) = crate::app::spoken::named_in(rest) {
        calls += 1;
        rest = after;
    }
    calls
}

/// Fewest words an echo of Clew is taken to be: anything shorter said over
/// it is the reader's.
const ECHO_WORDS: usize = 3;

/// The words of `text`, lower-cased: runs of letters and digits — and each
/// character of Chinese, Japanese and Korean, written without spaces.
fn word_tokens(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    for c in text.chars() {
        if crate::app::spoken::cjk(c) {
            if !word.is_empty() {
                words.push(std::mem::take(&mut word));
            }
            words.push(c.to_string());
        } else if c.is_alphanumeric() {
            word.extend(c.to_lowercase());
        } else if !word.is_empty() {
            words.push(std::mem::take(&mut word));
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

impl App {
    /// Handle a [`VoiceMsg`].
    pub(crate) fn update_voice(&mut self, message: VoiceMsg) -> Task<Message> {
        match message {
            message @ (VoiceMsg::Spoken { .. }
            | VoiceMsg::SpeakTick
            | VoiceMsg::StopSpeaking
            | VoiceMsg::DismissBlocked(_)
            | VoiceMsg::SetSpeak(_)
            | VoiceMsg::SetSpeed(_)
            | VoiceMsg::PickSpeechVoice { .. }
            | VoiceMsg::TrySpeech(_)
            | VoiceMsg::DownloadSpeech(_)
            | VoiceMsg::CancelSpeechDownload(_)
            | VoiceMsg::SpeechDownloadProgress { .. }
            | VoiceMsg::SpeechDownloaded { .. }
            | VoiceMsg::RemoveSpeech(_)
            | VoiceMsg::SpeechRemoved { .. }) => self.update_speech(message),
            VoiceMsg::Toggle => self.on_voice_toggle(),
            VoiceMsg::Stop => self.end_utterance(),
            VoiceMsg::Cancel => {
                self.on_voice_escape();
                Task::none()
            }
            VoiceMsg::Tick => {
                let task = self.on_voice_tick();
                // What waited for someone to be heard out.
                Task::batch([task, self.read_put_off()])
            }
            VoiceMsg::Judged {
                listen,
                pause,
                result,
            } => self.on_judged(listen, pause, result),
            VoiceMsg::TurnDownloaded(result) => {
                self.on_turn_fetched(result);
                Task::none()
            }
            message @ (VoiceMsg::SetWake(_)
            | VoiceMsg::Called(_)
            | VoiceMsg::WaitFailed { .. }
            | VoiceMsg::WaitLost { .. }
            | VoiceMsg::WakeDownloadProgress { .. }
            | VoiceMsg::WakeDownloaded(_)) => self.on_wake(message),
            VoiceMsg::Transcribed { token, result } => {
                // Worked out ahead of its pause's end: kept for it.
                if let Some(ahead) = self.voice.ahead.as_mut().filter(|a| a.token == token) {
                    ahead.result = Some(result);
                    return Task::none();
                }
                self.on_transcribed(token, result)
            }
            VoiceMsg::Confirm => match self.voice.confirm.take() {
                Some(waiting) => {
                    self.voice.heard = self.voice.heard.take().map(|h| Heard {
                        outcome: HeardOutcome::Ran(waiting.done()),
                        ..h
                    });
                    self.run_waiting(waiting)
                }
                None => Task::none(),
            },
            // With a model to listen with comes Smart Turn, which listening
            // is better with: there by the time anything is said.
            VoiceMsg::Download(id) => {
                Task::batch([self.start_model_download(id), self.fetch_turn_model()])
            }
            VoiceMsg::CancelDownload(id) => {
                if let Some(d) = self.voice.downloads.remove(id) {
                    d.cancel.store(true, Ordering::Relaxed);
                }
                Task::none()
            }
            VoiceMsg::DownloadProgress { id, done, total } => {
                if let Some(d) = self.voice.downloads.get_mut(id) {
                    d.done = done;
                    d.total = total;
                }
                Task::none()
            }
            VoiceMsg::Downloaded { id, result } => {
                // Cancelled meanwhile: what it says is nobody's.
                if self.voice.downloads.remove(id).is_none() {
                    return Task::none();
                }
                let name = crate::i18n::lookup(models::find(id).map_or(id, |m| m.name));
                match result {
                    Ok(_) => {
                        self.voice.download_errors.remove(id);
                        self.voice.downloaded_at.insert(id, Instant::now());
                        // The model just downloaded is the one the voice
                        // key hears with when the one chosen is not on this
                        // computer (the first one chosen, Small, is not):
                        // kept to it, the key sent the reader back to
                        // Settings for it. One chosen and here stays chosen
                        // — one picked while this downloaded included.
                        let chosen = self.voice.prefs.model();
                        // Nor one chosen and still on its way, in any window.
                        let coming = self
                            .voice
                            .store
                            .as_ref()
                            .is_some_and(|store| downloading(&store.path(chosen)));
                        let switch = chosen.id != id && !self.voice.installed(chosen) && !coming;
                        self.status = if switch || chosen.id == id {
                            tr!("{model} is ready", model = name)
                        } else {
                            tr!("{model} is downloaded", model = name)
                        };
                        if switch {
                            self.voice.prefs.model = id.to_string();
                            self.save_voice_pref(Pref::Model);
                        }
                    }
                    Err(e) => {
                        self.status = tr!(
                            "Could not download {model}: {error}",
                            model = name,
                            error = e
                        );
                        self.voice.download_errors.insert(id, e);
                    }
                }
                crate::app::embedding::redraw_once_just_downloaded()
            }
            VoiceMsg::RemoveModel(id) => {
                let mut rechosen = false;
                if let (Some(model), Some(store)) = (models::find(id), self.voice.store.as_ref()) {
                    let name = crate::i18n::lookup(model.name);
                    self.status = match store.remove(model) {
                        Ok(()) => {
                            // The model the voice key hears with, removed
                            // while another is still on this computer: that
                            // one is used now, rather than the key asking to
                            // download again the one just removed.
                            if self.voice.prefs.model == model.id
                                && let Some(other) =
                                    models::MODELS.iter().find(|m| store.installed(m))
                            {
                                self.voice.prefs.model = other.id.to_string();
                                rechosen = true;
                            }
                            tr!("Removed {model}", model = name)
                        }
                        Err(e) => tr!("Could not remove {model}: {error}", model = name, error = e),
                    };
                }
                if rechosen {
                    self.save_voice_pref(Pref::Model);
                }
                Task::none()
            }
            VoiceMsg::PickModel(id) => {
                if models::find(id).is_some() {
                    self.voice.prefs.model = id.to_string();
                    self.save_voice_pref(Pref::Model);
                }
                Task::none()
            }
            VoiceMsg::SetLanguage(language) => {
                self.voice.prefs.language = language.map(str::to_string);
                self.save_voice_pref(Pref::Language);
                Task::none()
            }
        }
    }

    pub(crate) fn save_voice_pref(&mut self, pref: Pref) {
        if let Err(e) = self.voice.prefs.save(pref) {
            self.status = tr!("Could not save the voice settings: {error}", error = e);
        }
    }

    /// The voice key or the microphone button: the microphone on, or off.
    /// Pressed while Clew speaks, it is said over Clew, as over a person:
    /// Clew stops, and listens.
    fn on_voice_toggle(&mut self) -> Task<Message> {
        let now = Instant::now();
        // A held key repeats (as the menu's key equivalent, too): every
        // repeat is as close to the last as a repeat is, and is ignored.
        if self
            .voice
            .last_toggle
            .is_some_and(|t| now.duration_since(t) < TOGGLE_DEBOUNCE)
        {
            self.voice.last_toggle = Some(now);
            return Task::none();
        }
        self.voice.last_toggle = Some(now);
        if self.voice.speech.is_speaking() {
            // Pressed as a call that held Clew is heard out, the listening
            // is the reader's.
            let task = self.call_taken_over();
            // With the microphone on, it opens as Clew stops.
            self.stop_for_the_reader();
            if self.voice.mic_on {
                return task;
            }
            return Task::batch([task, self.start_listening()]);
        }
        if self.voice.mic_on {
            return self.mic_off();
        }
        // An answer still coming that would be read aloud is talked over:
        // it is not read, and the microphone does not wait for it.
        if self.answer_read_aloud_coming() {
            self.stop_speaking();
        }
        self.start_listening()
    }

    /// "Bye, Clew": listening ends — and what was said after it in that
    /// listening, being heard or waiting to be worked out, said to someone
    /// else in the room, is let go of, not done; Clew, held for any of it,
    /// goes on.
    fn said_bye(&mut self) -> Task<Message> {
        self.voice.mic_on = false;
        self.status = tr!("Stopped listening").into();
        self.drop_said_in(self.voice.listenings);
        self.call_unheard();
        if self.voice.speech.held() {
            self.voice.speech.go_on();
        }
        self.wait_again();
        self.voice.wake.listening_ended();
        if self.resume_waiting() {
            self.status = tr!("Stopped listening. Say “Hey, Clew” to start again").into();
        }
        Task::none()
    }

    /// What was said in `listening`, waiting to be worked out — after a
    /// "Bye, Clew" said in it — let go of: Clew, held for any of it, goes
    /// on, unless a call holds it too ([`App::words_let_go`]).
    fn drop_said_in(&mut self, listening: u64) {
        let held = self.voice.speech.held_since();
        let mut freed = false;
        self.voice.unheard.retain(|(_, _, said)| {
            let dropped = said.listening == listening;
            freed |= dropped && said.over.is_some() && said.over == held;
            !dropped
        });
        if freed {
            self.words_let_go();
        }
    }

    /// Clew, held for words said over it that do not stop it: goes on —
    /// unless a call heard since holds it too, the same hold
    /// ([`CallHold`](crate::app::wake::CallHold)), whose words decide.
    pub(crate) fn words_let_go(&mut self) {
        if let Some(since) = self.voice.speech.held_since()
            && self.voice.wake.call_holds(since)
        {
            return;
        }
        self.voice.speech.go_on();
    }

    /// Whether words said over Clew, holding it `since`, are still to be
    /// worked out: what they turn out to be decides whether it goes on,
    /// not a call that holds it too. Words still being heard never share a
    /// hold with a call: a call is heard only while the microphone waits,
    /// nothing being heard, and words said once it holds Clew hold nothing.
    pub(crate) fn words_hold(&self, since: Instant) -> bool {
        self.voice.run_said.over == Some(since)
            || self
                .voice
                .unheard
                .iter()
                .any(|(_, _, said)| said.over == Some(since))
    }

    /// The microphone turned off. What it is hearing someone say is kept —
    /// the press ends it, as a pause would — and what was said before is
    /// still worked out and acted on; a listen that has heard nothing yet
    /// is put away.
    ///
    /// Called by its name ([`VoicePrefs::wake`]), it waits for it again —
    /// with the microphone that listened, if it is still open.
    fn mic_off(&mut self) -> Task<Message> {
        self.voice.mic_on = false;
        self.status = tr!("Stopped listening").into();
        let hearing = self
            .voice
            .listening_now()
            .is_some_and(|l| l.silence_after_speech().is_some());
        // What is being heard is cut first — still the call's, to prove it
        // or not, Clew's hold for it let go of with it — and only then is
        // the call over.
        let task = if hearing {
            self.end_utterance_now()
        } else {
            self.wait_again();
            Task::none()
        };
        self.voice.wake.listening_ended();
        if self.resume_waiting() {
            self.status = tr!("Stopped listening. Say “Hey, Clew” to start again").into();
        }
        task
    }

    /// Listening ends, nothing kept of what the microphone is hearing:
    /// the one that listened waits for "Hey, Clew" again, if it may — its
    /// echo canceller kept. Whether it waits.
    pub(crate) fn wait_again(&mut self) -> bool {
        let mic = self.voice.listening.take().map(|(mic, _)| mic);
        self.close_mic();
        self.wait_with(mic)
    }

    /// The voice settings another window changed, taken as this one's: what
    /// the Ask card says of answers not heard follows which are read
    /// ([`Speech::answers_read`](crate::app::speech::Speech::answers_read)),
    /// and waiting follows them — stopped once it is switched off. Begun
    /// only where the shell has it begin: in the window in front.
    pub(crate) fn adopt_voice_prefs(&mut self, prefs: VoicePrefs) {
        self.voice.prefs = prefs;
        self.voice.speech.answers_read(self.voice.prefs.read_aloud);
        if !self.voice.prefs.wake {
            self.stop_waiting();
        }
    }

    /// Close the microphone, keeping nothing of what it heard — nor what
    /// was heard as it was called, which then proves nothing.
    fn close_mic(&mut self) {
        if let Some((listening, _)) = self.voice.listening.take() {
            drop(listening.stop());
        }
        self.drop_ahead();
        // Words said over Clew, let go of with what the microphone heard,
        // will not be heard out: Clew, held for them, goes on — unless a
        // call holds it too.
        if self.voice.over_from.take().is_some() && self.voice.speech.held() {
            self.words_let_go();
        }
        if self.voice.wake.lead.take().is_some() {
            self.call_unheard();
        }
        self.voice.phase = VoicePhase::Idle;
    }

    /// With the microphone on, once nothing keeps it closed, it opens for
    /// what is said next — at once after what was said last, which is
    /// worked out meanwhile, and while Clew speaks too: the reader talks
    /// over it as over a person, Clew's own voice taken out of what the
    /// microphone hears ([`clew_voice::echo`]). Only with a model to hear
    /// with: this never sends the reader to Settings for one.
    pub(crate) fn resume_listening(&mut self) {
        if !self.voice.mic_on || self.voice.phase != VoicePhase::Idle {
            return;
        }
        if !self.voice.installed(self.voice.prefs.model()) {
            // Removed meanwhile: the microphone is off, as it is.
            self.voice.mic_on = false;
            return;
        }
        self.open_mic();
    }

    /// Turn the microphone on — once there is a model to hear it with. It
    /// listens until it is turned off.
    fn start_listening(&mut self) -> Task<Message> {
        self.listen_now(None)
    }

    /// [`App::start_listening`] — or after `call`, Clew called by its name,
    /// "Hey, Clew": the moment the microphone heard as it was called kept,
    /// as the lead of what is said next, and what is said proving the call
    /// ([`App::prove_call`]).
    pub(crate) fn listen_now(&mut self, call: Option<u64>) -> Task<Message> {
        self.listen(call, false)
    }

    /// Listening begun again for a call given up on, named after all
    /// ([`App::prove_call`]): the listening the call had, none begun since
    /// — a call is given up on only until one begins
    /// ([`WakeState::listening_began`](crate::app::wake::WakeState::listening_began)).
    /// What was said in it, still to be worked out, is of this one.
    pub(crate) fn listen_again(&mut self) -> Task<Message> {
        self.listen(None, true)
    }

    /// Listening begins: a new listening, or — `again` — the last one.
    fn listen(&mut self, call: Option<u64>, again: bool) -> Task<Message> {
        let model = self.voice.prefs.model();
        if !self.voice.installed(model) {
            // Another one here: it is not that there is none.
            let another = models::MODELS.iter().any(|m| self.voice.installed(m));
            self.status = if another {
                tr!(
                    "{model} isn't downloaded. Download it ({size} MB) in Settings → Voice, or choose one that is",
                    model = crate::i18n::lookup(model.name),
                    size = model.size_mb
                )
            } else {
                tr!(
                    "Voice needs a speech model on this computer. Download {model} ({size} MB) in Settings → Voice",
                    model = crate::i18n::lookup(model.name),
                    size = model.size_mb
                )
            };
            return self.update(Message::Settings(SettingsMsg::OpenAt(SettingsPage::Voice)));
        }
        // What listening works better with, fetched unasked where it is
        // missing: Smart Turn, and what hears "Hey, Clew" where that is on.
        let fetched = Task::batch([self.fetch_turn_model(), self.fetch_wake_model()]);
        // Not called: what was heard before the key is not the lead of
        // what is said now.
        let waiting = self.voice.wake.is_waiting();
        self.voice.mic_on = true;
        if !again {
            self.voice.listenings += 1;
        }
        self.voice.wake.listening_began(call);
        self.voice.heard = None;
        self.open_mic();
        if waiting && call.is_none() {
            self.voice.wake.lead = None;
            // Nor is what the microphone still holds: it is handed to what
            // hears "Hey, Clew" in pieces, and one is as long as that took
            // over the piece before — seconds, while it loads. Heard before
            // the key, it was worked out as said after it.
            if let Some((listening, _)) = self.voice.listening.as_mut() {
                drop(listening.take());
            }
        }
        if self.voice.mic_on {
            self.say_listening();
        }
        fetched
    }

    /// The status line, as listening begins.
    pub(crate) fn say_listening(&mut self) {
        // A command waiting for a yes keeps waiting: what is said next can
        // be the yes (or the no).
        self.status = match &self.voice.confirm {
            Some(waiting) => tr!(
                "Listening… say yes to run {command}, or no",
                command = waiting.said()
            ),
            None => tr!("Listening… say a command or a question, or “Bye, Clew” to stop").into(),
        };
    }

    /// Open the microphone for what is said next — the one waiting for
    /// "Hey, Clew", if one is: its echo canceller has learned the room. One
    /// that cannot be opened turns it off, saying why.
    pub(crate) fn open_mic(&mut self) {
        let model = self.voice.prefs.model();
        let opened = match self.take_waiting_mic() {
            Some(mic) => Ok(mic),
            // Clew's own voice is taken out of what it hears: the reader
            // talks over Clew.
            None => (self.voice.open_mic)(MAX_SECONDS, true),
        };
        match opened {
            Ok(listening) => {
                self.voice.listening = Some((listening, model));
                self.voice.over_from = None;
                self.voice.phase = VoicePhase::Listening {
                    since: Instant::now(),
                    level: 0.0,
                };
                self.voice.wake.last_said = Instant::now();
                self.turn_listening_began();
            }
            Err(e) => {
                self.voice.mic_on = false;
                self.status = tr!("Can't listen: {error}", error = e);
                self.voice.hear(Heard {
                    text: String::new(),
                    outcome: HeardOutcome::Failed(e),
                });
            }
        }
    }

    /// While listening: the meter, and whether what is being said has
    /// ended.
    fn on_voice_tick(&mut self) -> Task<Message> {
        let VoicePhase::Listening { since, .. } = self.voice.phase else {
            return Task::none();
        };
        let Some((listening, _)) = self.voice.listening.as_ref() else {
            return Task::none();
        };
        if let Some(e) = listening.error() {
            self.voice.mic_on = false;
            self.close_mic();
            // It waits for "Hey, Clew" again, on a microphone opened anew —
            // one failing now says so, as waiting does; waiting failed
            // before, listening stopping is what is said.
            self.voice.wake.listening_ended();
            let failed_before = self.voice.wake.failed.is_some();
            if self.resume_waiting() {
                self.status = tr!(
                    "Stopped listening ({error}). Say “Hey, Clew” to start again",
                    error = e
                );
            } else if failed_before || self.voice.wake.failed.is_none() {
                self.status = tr!("Stopped listening: {error}", error = e);
            }
            return Task::none();
        }
        let level = listening.level();
        self.voice.phase = VoicePhase::Listening { since, level };
        let full = listening.full();
        let mut quiet = listening.silence_after_speech();
        let over = listening.speech_over();
        // Clew speaks, or an answer it reads aloud is on its way — the
        // question was just sent: the microphone waits until all is said —
        // unless the reader may talk over Clew, who is then held at the
        // first words said over it, while they are heard out.
        let speaking = self.voice.speech.is_speaking() || self.answer_read_aloud_coming();
        // Called by its name, and nothing said for a while — Clew quiet,
        // nothing being worked out or waiting for a yes: it waits for its
        // name again. Turned on by the voice key, it listens until turned
        // off.
        if self.voice.prefs.wake && self.voice.wake.called {
            // A command waiting for its yes does not keep it listening: the
            // yes never said, the microphone stayed open for good. It waits
            // as long as anything said last does, and is then not run.
            let busy = speaking
                || quiet.is_some()
                || self.voice.transcribing.is_some()
                || self.ask_stream_active();
            if busy {
                self.voice.wake.last_said = Instant::now();
            } else if self.voice.wake.last_said.elapsed() >= crate::app::wake::IDLE {
                self.voice.confirm = None;
                return self.mic_off();
            }
        }
        // Said over Clew: only an unbroken run of speech holds it. Short of
        // one, what is heard is what is left of Clew's own voice, and ends
        // nothing.
        if self.voice.speech.is_speaking() && !self.voice.speech.held() {
            match over {
                Some(from) => {
                    let echo = self
                        .voice
                        .speech
                        .heard_within(Duration::from_secs_f32(OVER_LEAD) + LISTEN_TICK);
                    self.voice.speech.hold();
                    self.voice.over_from = Some((from, echo));
                    self.status =
                        tr!("Listening… say a command or a question, or “Bye, Clew” to stop")
                            .into();
                }
                None => {
                    quiet = None;
                    self.voice.clew_heard = true;
                }
            }
        } else if std::mem::take(&mut self.voice.clew_heard)
            && !self.voice.speech.is_speaking()
            && over.is_none()
            && quiet.is_some()
            && self.voice.over_from.is_none()
            && self.voice.wake.lead.is_none()
        {
            // Clew has fallen quiet, and nothing was said over it: what
            // sounded like speech as it spoke — let through while its echo
            // was still being learned — was its own voice. Let go, as quiet
            // kept too long is: the pause after it ended something no one
            // said, and Clew's last words were worked out as the reader's.
            if self.listen_on_afresh().is_none() {
                self.close_mic();
                self.open_mic();
            }
            return Task::none();
        }
        // The pause ends what is being said — sooner when Smart Turn hears
        // a turn finished, later when it hears one that is not, after
        // [`END_SILENCE`] without it ([`crate::app::turn::wait_for`]).
        let (paused, judge) = self.pause_ends(quiet);
        if full || paused {
            return self.end_utterance();
        }
        if let Some(quiet) = quiet {
            return Task::batch([judge, self.hear_ahead(quiet)]);
        }
        self.drop_ahead();
        let quiet_for = since.elapsed().as_secs_f32();
        // Nothing said for a moment after a call: what was heard as Clew
        // was called is worked out on its own — its words prove the call,
        // or it was none — and the microphone listens on as it is: what is
        // just beginning to be said is heard whole, after it.
        if quiet_for >= crate::app::wake::CALL_QUIET
            && let Some(model) = self.voice.listening.as_ref().map(|(_, model)| *model)
            && let Some(lead) = self.voice.wake.lead.take()
        {
            let named = self.call_echo();
            let said = Said {
                lead: true,
                call: self.voice.wake.unproven,
                over: None,
                echo: named.is_some(),
                named: named.unwrap_or(0),
                listening: self.voice.listenings,
            };
            self.voice.unheard.push_back((lead, model, said));
            return self.transcribe_next();
        }
        if quiet_for >= NO_SPEECH_TIMEOUT {
            // Nothing said for a while: the quiet is let go, and the
            // microphone listens afresh for what is said next.
            if self.listen_on_afresh().is_none() {
                self.close_mic();
                self.open_mic();
            }
        }
        Task::none()
    }

    /// The call waiting to be proven, made with Clew heard — what is heard
    /// with it may hold Clew's own words ([`Said::echo`]): how many times
    /// Clew called itself as it was ([`Said::named`]).
    fn call_echo(&self) -> Option<usize> {
        let call = self.voice.wake.unproven?;
        self.voice
            .wake
            .echo
            .filter(|(echoed, _)| *echoed == call)
            .map(|(_, named)| named)
    }

    /// Of what was heard, what was said over Clew: from where it began, a
    /// little before — not what was heard of Clew's own voice before it.
    /// And what was heard as Clew was called, before it: what was said in
    /// one breath with "Hey, Clew" is heard whole. What it holds of the
    /// call: whether it begins with it, and the call it proves, if one is
    /// waiting to be.
    fn said_from(&mut self, recording: &mut Recording) -> Said {
        let mut over = None;
        let named = self.call_echo();
        let mut echo = named.is_some();
        if let Some((from, over_echo)) = self.voice.over_from.take() {
            let cut = ((from - OVER_LEAD).max(0.0) * recording.rate as f32) as usize;
            recording.samples.drain(..cut.min(recording.samples.len()));
            over = self.voice.speech.held_since();
            echo |= over_echo;
        }
        let lead = match self.voice.wake.lead.take() {
            Some(lead) if lead.rate == recording.rate => {
                recording.samples.splice(0..0, lead.samples);
                true
            }
            _ => false,
        };
        Said {
            lead,
            call: self.voice.wake.unproven,
            over,
            echo,
            named: named.unwrap_or(0),
            listening: self.voice.listenings,
        }
    }

    /// What was said so far worked out ahead, off the UI thread, the pause
    /// after it [`AHEAD_AFTER`](crate::app::turn::AHEAD_AFTER) long and
    /// still being waited out: the wait is then not what acting on it
    /// costs — it is ready, or nearly, when the pause ends
    /// ([`App::transcribe_said`]). The microphone listens on meanwhile, and
    /// the speaker going on drops it: all of it is worked out when they
    /// have finished. One at a time, with nothing said before still being
    /// worked out; and not what will be cut before it is
    /// ([`App::said_from`]).
    fn hear_ahead(&mut self, quiet: f32) -> Task<Message> {
        let pause = &self.voice.turn.pause;
        let now = (pause.listen, pause.number);
        if self.voice.ahead.as_ref().is_some_and(|a| a.pause != now) {
            self.drop_ahead();
        }
        if self.voice.ahead.is_some()
            || quiet < crate::app::turn::AHEAD_AFTER
            || self.voice.transcribing.is_some()
            || !self.voice.unheard.is_empty()
            || self.voice.over_from.is_some()
            || self.voice.wake.lead.is_some()
        {
            return Task::none();
        }
        let Some((listening, model)) = self.voice.listening.as_ref() else {
            return Task::none();
        };
        let Some(path) = self.voice.store.as_ref().map(|s| s.path(model)) else {
            return Task::none();
        };
        let (samples, rate) = listening.recent(MAX_SECONDS as f32);
        self.voice.token += 1;
        let token = self.voice.token;
        let cancel = Arc::new(AtomicBool::new(false));
        self.voice.ahead = Some(Ahead {
            token,
            pause: now,
            quiet,
            cancel: cancel.clone(),
            result: None,
        });
        let options = Options {
            language: self.voice.prefs.language.clone(),
            hint: self.whisper_hint(),
            threads: 0,
        };
        let transcriber = self.voice.transcriber.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    match clew_voice::audio::prepare(&samples, rate) {
                        None => Ok(String::new()),
                        Some(audio) => {
                            transcriber.transcribe(&path, audio.as_slice(), &options, &cancel)
                        }
                    }
                })
                .await
                .map_err(|_| tr!("transcribing failed unexpectedly").to_string())?
            },
            move |result| Message::Voice(VoiceMsg::Transcribed { token, result }),
        )
    }

    /// What was worked out ahead let go of, its run stopped: the speaker
    /// went on, or the microphone hears afresh.
    pub(crate) fn drop_ahead(&mut self) {
        if let Some(ahead) = self.voice.ahead.take() {
            ahead.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// What was worked out ahead, if it is of all that was said: begun in
    /// the pause that is ending, nothing said since. Else it is let go.
    fn ahead_of_what_was_said(&mut self) -> Option<Ahead> {
        let pause = &self.voice.turn.pause;
        let now = (pause.listen, pause.number);
        let quiet = self
            .voice
            .listening_now()
            .and_then(|l| l.silence_after_speech());
        let whole = self
            .voice
            .ahead
            .as_ref()
            .is_some_and(|a| a.pause == now && quiet.is_some_and(|quiet| quiet >= a.quiet));
        if !whole {
            self.drop_ahead();
        }
        self.voice.ahead.take()
    }

    /// Work out what was just said — the last of what waits to be: worked
    /// out `ahead`, as it was heard ([`App::hear_ahead`]), it is not worked
    /// out again; what that run heard is what was said, now if it has
    /// ended, as it ends if not.
    fn transcribe_said(&mut self, ahead: Option<Ahead>) -> Task<Message> {
        let Some(ahead) = ahead else {
            return self.transcribe_next();
        };
        // Only what was said, alone and as it was heard: not cut to where
        // words said over Clew began, nor with what was heard before a
        // call — and nothing said before it still to be worked out.
        let as_heard = self.voice.transcribing.is_none()
            && self.voice.unheard.len() == 1
            && self
                .voice
                .unheard
                .front()
                .is_some_and(|(_, _, said)| !said.lead && said.over.is_none());
        if !as_heard {
            ahead.cancel.store(true, Ordering::Relaxed);
            return self.transcribe_next();
        }
        let Some((_, _, said)) = self.voice.unheard.pop_front() else {
            return Task::none();
        };
        self.voice.run_said = said;
        self.voice.transcribing = Some(ahead.token);
        match ahead.result {
            Some(result) => self.on_transcribed(ahead.token, result),
            None => Task::none(),
        }
    }

    /// What the microphone heard so far, handed over, and it listening on
    /// afresh — the same one, kept open: opened anew, its echo canceller
    /// would learn the room again, and let Clew's voice through meanwhile.
    /// `None`, nothing taken, when it may not listen on as it is: turned
    /// off, or opened for another model.
    fn listen_on_afresh(&mut self) -> Option<(Recording, Said)> {
        let model = self.voice.prefs.model();
        if !self.voice.mic_on || !self.voice.installed(model) {
            return None;
        }
        let (listening, opened_for) = self.voice.listening.as_mut()?;
        if !std::ptr::eq(*opened_for, model) {
            return None;
        }
        let mut recording = listening.take();
        let said = self.said_from(&mut recording);
        self.voice.phase = VoicePhase::Listening {
            since: Instant::now(),
            level: 0.0,
        };
        self.turn_listening_began();
        Some((recording, said))
    }

    /// What is being said has ended — a pause, Smart Turn, the most that
    /// is kept: it is worked out out of sight, after what was said before
    /// it, while the microphone listens on for what is said next.
    pub(crate) fn end_utterance(&mut self) -> Task<Message> {
        let model = self.voice.listening.as_ref().map(|(_, model)| *model);
        let ahead = self.ahead_of_what_was_said();
        if let (Some((recording, said)), Some(model)) = (self.listen_on_afresh(), model) {
            self.voice.unheard.push_back((recording, model, said));
            return self.transcribe_said(ahead);
        }
        // Put back for the microphone's closing to take.
        self.voice.ahead = ahead;
        let task = self.end_utterance_now();
        self.resume_listening();
        task
    }

    /// What the microphone heard, taken to be worked out; the microphone
    /// closed.
    fn end_utterance_now(&mut self) -> Task<Message> {
        let ahead = self.ahead_of_what_was_said();
        let Some((listening, model)) = self.voice.listening.take() else {
            return Task::none();
        };
        self.voice.phase = VoicePhase::Idle;
        let mut recording = listening.stop();
        let said = self.said_from(&mut recording);
        self.voice.unheard.push_back((recording, model, said));
        self.transcribe_said(ahead)
    }

    /// Work out the next of what was said, off the UI thread — once what
    /// was said before it is: one at a time, in the order said, each read
    /// with the window as the one before left it.
    fn transcribe_next(&mut self) -> Task<Message> {
        if self.voice.transcribing.is_some() {
            return Task::none();
        }
        let Some((recording, model, said)) = self.voice.unheard.pop_front() else {
            return Task::none();
        };
        self.voice.run_said = said;
        self.voice.token += 1;
        let token = self.voice.token;
        self.voice.transcribing = Some(token);
        let Some(path) = self.voice.store.as_ref().map(|s| s.path(model)) else {
            return self.on_transcribed(token, Err(tr!("no data directory for the model").into()));
        };
        let hint = self.whisper_hint();
        let options = Options {
            language: self.voice.prefs.language.clone(),
            hint,
            threads: 0,
        };
        let transcriber = self.voice.transcriber.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    match clew_voice::audio::prepare(&recording.samples, recording.rate) {
                        // Nothing that sounded like speech: whisper is not
                        // asked to make words of the room.
                        None => Ok(String::new()),
                        Some(audio) => transcriber.transcribe(
                            &path,
                            audio.as_slice(),
                            &options,
                            &AtomicBool::new(false),
                        ),
                    }
                })
                .await
                .map_err(|_| tr!("transcribing failed unexpectedly").to_string())?
            },
            move |result| Message::Voice(VoiceMsg::Transcribed { token, result }),
        )
    }

    /// What whisper is told to expect, as it works out what was said in
    /// this window.
    pub(crate) fn whisper_hint(&self) -> String {
        // The window's command names, so whisper spells them as they are
        // spelled here — and only those: the longer the hint, the likelier
        // whisper is to hear it in what was not clearly said. The phrases
        // said with a value ("go to line 30") use the titles' words.
        //
        // Not the settings' choices ("Voice language: Portuguese", "Speed:
        // 1.25×", the only commands shown in parts, `shown_as`): listed
        // last, four times the length of the rest, they were all whisper
        // kept of the hint (`whisper::hint` keeps its end), and "open the
        // call graph" was heard as "open the call draft". Their values are
        // everyday words whisper spells unaided. And the rest backwards:
        // the palette lists the window's own commands first — the graphs,
        // Explain, Time Travel — and those are the ones to keep.
        let mut seen = std::collections::HashSet::new();
        let words: Vec<String> = self
            .palette_commands()
            .iter()
            .rev()
            .filter(|c| c.shown_as.is_none())
            // Not the voice key's own "Talk": it is never what is said
            // ([`heard_command`]), and whisper would hear it for "start".
            .filter(|c| !c.is_the_voice_key())
            .map(|c| hint_case(c.shown().trim_end_matches('…')))
            // Clew's own name, as it is called by — not "clue".
            .chain(["Clew".to_string()])
            .filter(|w| seen.insert(w.clone()))
            .collect();
        // Ended as a sentence is: what is said after it starts as one.
        format!("{}.", words.join(", "))
    }

    /// Esc, or the Cancel of a command waiting for a yes: no to that
    /// command — else Clew stops speaking. The microphone is left as it
    /// is.
    fn on_voice_escape(&mut self) {
        if let Some(waiting) = self.voice.confirm.take() {
            self.status = tr!("Didn't run {command}", command = waiting.said());
            self.voice.heard = None;
            return;
        }
        if self.stop_speaking() {
            self.status = tr!("Stopped speaking").into();
        }
    }

    /// What a run heard, then the next of what was said.
    fn on_transcribed(&mut self, token: u64, result: Result<String, String>) -> Task<Message> {
        if self.voice.transcribing != Some(token) {
            return Task::none();
        }
        self.voice.transcribing = None;
        let said = std::mem::take(&mut self.voice.run_said);
        // Said over Clew: begun as it spoke, or with a call that held it as
        // it spoke — as the window shows it, and Esc stops it — known before
        // proving the call lets go of its hold.
        let over_clew = said.over.is_some()
            || said
                .call
                .is_some_and(|call| self.voice.wake.spoken_over(call));
        // Heard after a call not yet proven: its words prove it, or none
        // of it is done.
        if let Some(call) = said.call
            && !self.prove_call(call, said.named, &result)
        {
            // Said over Clew, which it held, and no call: not said to Clew
            // either — Clew goes on, unless a call holds it too.
            if said.over.is_some() && said.over == self.voice.speech.held_since() {
                self.words_let_go();
            }
            return self.transcribe_next();
        }
        // What proved a call — the call itself, or said after it: what was
        // said before the name is not what was asked.
        let call = said.lead || said.call.is_some();
        // Said over Clew: Clew's own words, heard back, are dropped — and
        // Clew, if those words still hold it, goes on where it was, unless
        // a call holds it too ([`App::words_let_go`]); so is nothing heard
        // in it. Words to Clew stop it, if they hold it, and are read as
        // any are — but "Bye, Clew", which ends listening, not what Clew
        // says. Only the words that hold it decide: Clew held since by
        // other words, or gone on, is theirs. Clew not heard as they were
        // said — making what it says next, or waiting for more — none of
        // them is its own.
        if said.over.is_some() {
            let holds = said.over == self.voice.speech.held_since();
            let lately = if said.echo {
                self.voice.speech.said_lately()
            } else {
                Vec::new()
            };
            let (to_clew, bye) = result.as_ref().map_or((false, false), |text| {
                (
                    said_over(text, &lately),
                    crate::app::spoken::leaves_clew_speaking(text, call),
                )
            });
            if !to_clew {
                if holds {
                    self.words_let_go();
                }
                if result.is_ok() {
                    return self.transcribe_next();
                }
            } else if holds {
                if bye {
                    self.words_let_go();
                } else {
                    self.stop_for_the_reader();
                }
            }
        }
        // A call proven — on all that was heard with it — what was kept with
        // it from before, Clew's own last words heard back, is not what the
        // reader said: what is done starts at the sentence that calls Clew
        // ([`past_clews_words`]).
        let result = if call {
            let lately = self.voice.speech.said_lately();
            result.map(|text| past_clews_words(&text, &lately).to_string())
        } else {
            result
        };
        // "Bye, Clew" said in a listening that has ended since — turned
        // off, and begun again, or called anew — ends nothing of this one;
        // what was said after it in its own is let go of all the same.
        if said.listening != self.voice.listenings
            && result
                .as_ref()
                .is_ok_and(|text| crate::app::spoken::says_bye(text, call))
        {
            self.drop_said_in(said.listening);
            return self.transcribe_next();
        }
        // A word that puts away, or one that stops Clew, said over it
        // ("cancel", "Hey, Clew, stop"), stops it, and declines a command
        // waiting for a yes — and nothing more: said to stop Clew reading,
        // it declined the agent's tool call too, or put Ask away. One that
        // stops Clew stops an answer still being written too
        // ([`App::stop_answer_written`]) — never asked of Ask, whose answer
        // Clew would read.
        let said = result
            .as_ref()
            .ok()
            .map(|text| crate::app::spoken::what_is_said(text.trim(), call));
        let hush = said.is_some_and(crate::app::onscreen::hushes);
        if over_clew && (hush || said.is_some_and(crate::app::onscreen::dismisses)) {
            self.stop_for_the_reader();
            let stop = if hush {
                self.show_agent_question();
                self.stop_answer_written()
            } else {
                Task::none()
            };
            // Said once all is stopped: stopping an answer says so too.
            self.status = match self.voice.confirm.take() {
                Some(waiting) => tr!("Didn't run {command}", command = waiting.said()),
                None => tr!("Stopped speaking").into(),
            };
            self.voice.heard = None;
            return Task::batch([stop, self.transcribe_next()]);
        }
        let task = self.on_words(result, call);
        Task::batch([task, self.transcribe_next()])
    }

    /// The words heard: a command, run (or asked about); else a question
    /// for Ask. The microphone listens on.
    /// Words that `call` Clew by its name — the call, or what proved it —
    /// are what follows the name: what was said before it is not what was
    /// asked.
    fn on_words(&mut self, result: Result<String, String>, call: bool) -> Task<Message> {
        let text = match result {
            Ok(text) => text.trim().to_string(),
            Err(e) => {
                self.status = tr!("Could not transcribe: {error}", error = e);
                self.voice.hear(Heard {
                    text: String::new(),
                    outcome: HeardOutcome::Failed(e),
                });
                return Task::none();
            }
        };
        // Clew called by its name before what is said to it: what is said
        // is what follows ("Hey, Clew, open Settings").
        let named = crate::app::spoken::what_is_said(&text, call);
        // Everything where the words go turns on, read before anything is
        // done; `route` decides from it alone.
        let bye = crate::app::spoken::says_bye(&text, call);
        let stop_listening_said = crate::app::spoken::says_stop_listening(named);
        // What a yes to a command waiting goes on to ask for, when it asks
        // for more. Joined to the yes — "Yes, and then show the call
        // graph" — it is done after the command (`then_too`). Not joined —
        // "Okay, show the overview instead" — it is what was said, and no
        // yes: the "okay" only says the question was heard, and the command
        // waiting is put away, as by anything else said. Either way the
        // command ran, for the yes the sentence opened with, and nothing
        // more was done.
        let yes_or_no = crate::app::spoken::yes_or_no(named);
        let (mut then_too, mut instead) = (None, None);
        if self.voice.confirm.is_some()
            && yes_or_no == Some(true)
            && let Some(more) = crate::app::spoken::after_yes(named)
        {
            let joined = crate::app::spoken::joined_on(&more);
            let rest = joined.as_deref().unwrap_or(&more);
            let parts = self
                .commands_joined(rest)
                .or_else(|| self.reads_as_command(rest).then(|| vec![rest.to_string()]));
            match parts {
                Some(parts) if joined.is_some() => then_too = Some(parts),
                Some(_) => instead = Some(more),
                None => {}
            }
        }
        let named = instead.as_deref().unwrap_or(named);
        let to = if bye || stop_listening_said || named.is_empty() {
            None
        } else {
            self.said_to_question(named)
        };
        let facts = RouteFacts {
            bye,
            stop_listening_said,
            empty: named.is_empty(),
            confirm_waiting: self.voice.confirm.is_some(),
            hush: crate::app::onscreen::hushes(named),
            yes_or_no: if instead.is_some() { None } else { yes_or_no },
            to_question: to.as_ref().map(|to| match to {
                crate::app::onscreen::ToQuestion::YesOrNo => QuestionWord::YesOrNo,
                crate::app::onscreen::ToQuestion::Answer(_) => QuestionWord::Answer,
            }),
            answer_being_written: self.ask_stream_active(),
            // Always: what is said is done where it names something to do.
            run_commands: true,
        };
        let plan = route(&facts);
        // A command waiting for a yes is put away by anything said — "Bye,
        // Clew" and the microphone's label too — but nothing.
        let mut waiting = if plan.first() == Some(&Step::Nothing) {
            None
        } else {
            self.voice.confirm.take()
        };
        let mut to = to;
        let said = named.to_string();
        for step in plan {
            match step {
                // "Bye, Clew" — after the name or not: the microphone turned
                // off — or, called by its name, waiting for it again.
                Step::Bye => {
                    self.voice.hear(Heard {
                        text,
                        outcome: HeardOutcome::Ran(tr_noop!("Stop Listening").into()),
                    });
                    return self.said_bye();
                }
                // The microphone's label said instead: not a question for
                // Ask — what stops listening is said.
                Step::SayHowToStop => {
                    let say = tr_noop!("Say “Bye, Clew” to stop listening");
                    self.status = crate::i18n::lookup(say).into();
                    self.voice.hear(Heard {
                        text,
                        outcome: HeardOutcome::Failed(say.into()),
                    });
                    return Task::none();
                }
                Step::Nothing => return Task::none(),
                // The answer to a command waiting for a yes.
                Step::RunWaiting => {
                    let Some(waiting) = waiting.take() else {
                        return Task::none();
                    };
                    self.status = tr!(
                        "“{text}” → {command}",
                        text = said,
                        command = waiting.said()
                    );
                    self.voice.hear(Heard {
                        text: said,
                        outcome: HeardOutcome::Ran(waiting.done()),
                    });
                    // What was asked for after the yes waits on the
                    // command, as what is asked for after a command does.
                    if let Some(parts) = then_too.take() {
                        self.voice.then = Some(Chain {
                            parts: parts.into(),
                            typed: false,
                            since: Instant::now(),
                            asked: true,
                        });
                    }
                    return self.run_waiting(waiting);
                }
                // A no — "stop", "okay, stop" too, though it opens with a yes.
                Step::DeclineWaiting => {
                    if let Some(waiting) = waiting.take() {
                        self.status = tr!("Didn't run {command}", command = waiting.said());
                    }
                    self.voice.heard = None;
                    return Task::none();
                }
                // A word that stops Clew: not a question for Ask, nor a yes
                // to one waiting.
                Step::Hush => return self.hush_for_the_reader(),
                Step::TryCommand => {
                    if let Some(task) = self.heard_command(&said) {
                        return task;
                    }
                }
                // The rule's step for spoken commands turned off, which
                // they never are.
                Step::TryCommandsBackOn => {}
                // What opens with a yes or a no, or an answer's words, with
                // a question waiting: held (`App::hold_for_question`), never
                // sent to Ask, where the agent asking would read a yes as
                // consent and a no would wait on the question.
                Step::Hold => {
                    if let Some(to) = to.take() {
                        return self.hold_for_question(said, to);
                    }
                    return Task::none();
                }
                Step::Ask => break,
            }
        }
        let text = said;
        // Said to no one for an answer ("never mind", "okay, thanks"), with
        // no conversation it could be a reply in: not a question to send a
        // model.
        if self.proj.ask_turns.is_empty() && crate::app::spoken::nothing_asked(&text) {
            self.voice.heard = None;
            return Task::none();
        }
        self.ask_what_was_said(text)
    }

    /// What was said and is no command, asked of Ask, where Clew's AI
    /// reads it for what is meant — something to do in the window, done
    /// there (`app::windowtools`), or a question, answered. The card is
    /// not opened over the code for it, nor for its answer: the pill says
    /// it is being answered, and the answer is read aloud, or the pill says
    /// it was answered.
    fn ask_what_was_said(&mut self, text: String) -> Task<Message> {
        self.voice.hear(Heard {
            text: text.clone(),
            outcome: HeardOutcome::Asked,
        });
        // Asked alone. What the reader is writing in Ask is theirs, and
        // stays there: it was sent with what was said, as one question
        // said aloud, and gone from the field. And what was said before
        // and could not be asked — no key — which still waits there, is
        // said anew by this: it was asked twice over, joined.
        let draft = std::mem::replace(&mut self.proj.ask_input, text.clone());
        let typed = !draft.trim().is_empty() && !self.proj.ask_spoken;
        self.proj.ask_spoken = true;
        // While one is answered, it is queued, and asked next.
        self.status = tr!("Asking “{text}”", text = text);
        let task = self.update(Message::Ask(AskMsg::Submit));
        if typed {
            self.proj.ask_input = draft;
            self.proj.ask_spoken = false;
        }
        task
    }

    /// A word that stops Clew said, not over it, nothing on screen named by
    /// it: what Clew says, or is about to, stops — and an answer still
    /// being written ([`App::stop_answer_written`]). With neither, the
    /// status line says Clew is not speaking.
    fn hush_for_the_reader(&mut self) -> Task<Message> {
        self.voice.heard = None;
        let speaking = self.voice.speech.is_speaking() || self.answer_read_aloud_coming();
        if !speaking && !self.answer_written_stops() {
            // The agent asks something: its question in view, its answers
            // — a decline among them — on its card.
            self.status = if self.agent_asks() {
                self.reveal_ask();
                tr!("The agent is waiting for your answer in the Ask panel").into()
            } else {
                tr!("Clew isn't speaking").into()
            };
            return Task::none();
        }
        self.stop_for_the_reader();
        let stop = self.stop_answer_written();
        if speaking {
            self.status = tr!("Stopped speaking").into();
        }
        self.show_agent_question();
        stop
    }

    /// Whether the agent writing an answer asks the reader something
    /// ([`App::first_approval`]).
    fn agent_asks(&self) -> bool {
        self.first_approval().is_some()
    }

    /// The question the agent asks, brought into view once Clew is quiet:
    /// an Ask put away comes back for it.
    fn show_agent_question(&mut self) {
        if self.agent_asks() {
            self.reveal_ask();
        }
    }

    /// Whether a word that stops Clew stops an answer being written too:
    /// one is, and the agent writing it asks nothing — its question is
    /// the reader's to answer, not to lose to a word said to quiet Clew.
    fn answer_written_stops(&self) -> bool {
        self.ask_stream_active() && !self.agent_asks()
    }

    /// The answer being written stopped by a word that stops Clew
    /// ([`App::answer_written_stops`]) — only it: what the reader asked
    /// after it is asked in turn, as when an answer ends.
    fn stop_answer_written(&mut self) -> Task<Message> {
        if self.answer_written_stops() {
            self.stop_ask_streams()
        } else {
            Task::none()
        }
    }

    /// Do the command `text` names ([`Self::heard_one`]) — or the
    /// commands, where it joins more than one and names none as a whole
    /// ("go to architecture and go inside src"): each in its turn, as the
    /// window stands once the one before it is done. `None` leaves it to
    /// Ask.
    fn heard_command(&mut self, text: &str) -> Option<Task<Message>> {
        if !self.joins_any_words(text)
            && let Some(task) = self.heard_one(text)
        {
            return Some(task);
        }
        let mut parts: VecDeque<String> = self.commands_joined(text)?.into();
        let first = parts.pop_front()?;
        let task = self.heard_one(&first)?;
        self.voice.then = Some(Chain {
            parts,
            typed: false,
            since: Instant::now(),
            asked: false,
        });
        let rest = self.said_next().unwrap_or_else(Task::none);
        Some(Task::batch([task, rest]))
    }

    /// The things `text` asks for one after another, when it joins more
    /// than one ([`crate::app::spoken::parts_said`]) and each reads as a
    /// command: it names one as the window stands, or is a phrase with a
    /// value, or opens as a command does — the ones after the first may be
    /// of what the first brings up, and cannot be looked for yet. "Find
    /// where a and b are added" is one question.
    fn commands_joined(&self, text: &str) -> Option<Vec<String>> {
        let parts = crate::app::spoken::parts_said(text);
        if parts.is_empty() {
            return None;
        }
        let commands = self.palette_commands();
        parts
            .iter()
            .all(|part| self.reads_among(part, &commands))
            .then_some(parts)
    }

    /// Whether `part` reads as a command: it names one as the window
    /// stands, or is a phrase with a value, or opens as a command does.
    fn reads_as_command(&self, part: &str) -> bool {
        self.reads_among(part, &self.palette_commands())
    }

    /// [`Self::reads_as_command`], among `commands`.
    fn reads_among(&self, part: &str, commands: &[crate::app::palette::PaletteCommand]) -> bool {
        let shown: Vec<&str> = commands.iter().map(|c| c.shown()).collect();
        !matches!(
            crate::app::palette::command_named(part, commands),
            crate::app::palette::Named::Nothing
        ) || said_as_shown(crate::i18n::current(), part, &shown).is_some()
            || crate::app::spoken::reads_as_phrase(part)
            || crate::app::spoken::opens_as_command(part)
    }

    /// Whether `text` joins several things asked, the first a phrase that
    /// takes any words ("search for discount and open the first result",
    /// "watch total, then step over"): done each in its turn, never read
    /// whole — whole, it reads as that phrase with the rest of the sentence
    /// for its words, and searched for "discount and open the first
    /// result". Only where what is joined to it is a few words of its own:
    /// one word may be the last of what to look for ("search for open and
    /// close").
    fn joins_any_words(&self, text: &str) -> bool {
        self.commands_joined(text).is_some_and(|parts| {
            crate::app::spoken::takes_any_words(&parts[0])
                && parts[1..]
                    .iter()
                    .all(|part| crate::app::spoken::words(part) > 1)
        })
    }

    /// Do the next of the things asked one after another ([`Chain`]), and
    /// the ones after it: after every update, so that one waiting on the
    /// file the last opened is done once it lands — "open cart.py and go
    /// to line 30" went to line 30 of the file open before. One that is no
    /// command — a question joined to one, "open cart.py and show me where
    /// the discount is applied" — is asked of Ask with what follows it,
    /// said or typed: said, it was only said not to be doable, and never
    /// asked. Typed, so is a command that costs something, the agent's to
    /// ask about.
    pub(crate) fn said_next(&mut self) -> Option<Task<Message>> {
        // Taken while it is done: what it does runs updates of its own,
        // each ending here.
        let mut chain = self.voice.then.take()?;
        // The one before them waits for its yes, and they with it; the
        // question put away — a no, Esc, something else said — they go
        // with it.
        if chain.asked {
            if self.voice.confirm.is_some() {
                self.voice.then = Some(chain);
            }
            return None;
        }
        let mut tasks: Vec<Task<Message>> = Vec::new();
        loop {
            if chain.parts.is_empty() || chain.since.elapsed() > CHAIN_KEPT {
                break;
            }
            // A command waiting for its yes is what was asked last: the
            // rest is not done over it, but once it is said yes to. They
            // were dropped, and nothing said of it.
            if self.voice.confirm.is_some() {
                chain.asked = true;
                self.voice.then = Some(chain);
                break;
            }
            // A file on its way to the pane: the next is of that file. And
            // a search of the project still running: the next may be of
            // what it finds.
            if self.proj.link.pane_pending[self.proj.active].is_some() || self.proj.search.running {
                self.voice.then = Some(chain);
                break;
            }
            let Some(part) = chain.parts.pop_front() else {
                break;
            };
            let done = if chain.typed {
                self.typed_one(&part)
            } else {
                self.heard_one(&part)
            };
            match done {
                Some(task) => tasks.push(task),
                None if chain.typed => {
                    let rest: Vec<String> =
                        std::iter::once(part).chain(chain.parts.drain(..)).collect();
                    self.proj.ask_input = rest.join(", ");
                    tasks.push(self.ask_what_is_typed());
                    break;
                }
                None => {
                    let rest: Vec<String> =
                        std::iter::once(part).chain(chain.parts.drain(..)).collect();
                    tasks.push(self.ask_what_was_said(rest.join(", ")));
                    break;
                }
            }
        }
        (!tasks.is_empty()).then(|| Task::batch(tasks))
    }

    /// What is typed into Ask and is plainly a thing to do in the window —
    /// a command by its name ("go to overview"), a phrase with a value
    /// ("go to line 30", "go inside src"), or several joined — done at
    /// once, as the command bar would do it: asked of the model, it cost a
    /// call to open a page, and with no agent to act it was answered in
    /// words. `None` for anything else, which is a question.
    pub(crate) fn typed_command(&mut self, text: &str) -> Option<Task<Message>> {
        if !self.joins_any_words(text)
            && let Some(task) = self.typed_one(text)
        {
            return Some(task);
        }
        let mut parts: VecDeque<String> = self.commands_joined(text)?.into();
        let first = parts.pop_front()?;
        let task = self.typed_one(&first)?;
        self.voice.then = Some(Chain {
            parts,
            typed: true,
            since: Instant::now(),
            asked: false,
        });
        let rest = self.said_next().unwrap_or_else(Task::none);
        Some(Task::batch([task, rest]))
    }

    /// One thing typed into Ask done ([`Self::typed_command`]): never what
    /// spends on a model or costs something (the conversation's, where the
    /// agent asks first), the microphone's key, or Ask's own commands —
    /// typed into Ask, "ask" and "new session" are a question's words.
    fn typed_one(&mut self, text: &str) -> Option<Task<Message>> {
        use crate::app::palette::{Named, PaletteAction};
        // The page over the code, put away by its name.
        if self.put_away_page_named(text) {
            self.status = tr!(
                "“{text}” → {command}",
                text = text,
                command = tr!("Closed").to_string()
            );
            return Some(Task::none());
        }
        let commands = self.palette_commands();
        let found = match crate::app::palette::command_named(text, &commands) {
            Named::One(i) => Some(i),
            Named::Alike(_) => None,
            Named::Nothing => {
                let shown: Vec<&str> = commands.iter().map(|c| c.shown()).collect();
                said_as_shown(crate::i18n::current(), text, &shown)
            }
        };
        if let Some(i) = found {
            let command = &commands[i];
            let asks = matches!(
                &command.action,
                PaletteAction::Send(Message::Ask(_))
                    | PaletteAction::AtCaret(Message::Ask(_))
                    | PaletteAction::Send(Message::Editor(EditorMsg::RunAction(
                        crate::keymap::Action::ToggleAsk
                    )))
            );
            if asks || command.costly() || command.spends_ai() || command.is_the_voice_key() {
                return None;
            }
            let (title, shown) = (command.title.clone(), command.shown().to_string());
            let task = self.run_palette(&title);
            self.status = tr!("“{text}” → {command}", text = text, command = shown);
            return Some(task);
        }
        let (done, task) = self.spoken_as(text, false)?;
        self.status = match done {
            crate::app::spoken::Done::Did(done) => {
                tr!("“{text}” → {command}", text = text, command = done)
            }
            crate::app::spoken::Done::Cannot(why) => why,
        };
        Some(task)
    }

    /// Do the command `text` names, if it names one: the question on
    /// screen answered, a dialog's button, what is on top put away; a
    /// palette command; a setting's choice; a button, a choice or a list's
    /// row on screen; a phrase with a value. `None` leaves it to Ask.
    fn heard_one(&mut self, text: &str) -> Option<Task<Message>> {
        // Not the voice key's own "Talk", wherever it is offered — the
        // command bar lists it: the microphone is let go of by "Bye, Clew"
        // alone.
        let commands = self.palette_commands();
        let turns_the_microphone = |message: &Message| match message {
            Message::Voice(VoiceMsg::Toggle) => true,
            Message::Nav(NavMsg::PaletteRun(title)) => commands
                .iter()
                .any(|c| c.is_the_voice_key() && c.title == *title),
            _ => false,
        };
        // What is on screen, as it is drawn now.
        let mut targets = crate::ui::heard::gather_heard(self);
        targets.retain(|t| !turns_the_microphone(&t.message));
        // A word that stops Clew is not Ask's own Stop, which holds what
        // was asked after it and drops the agent's question: what it
        // stops is decided alike, the card open or not
        // ([`App::hush_for_the_reader`]).
        if crate::app::onscreen::hushes(text) {
            targets.retain(|t| !matches!(t.message, Message::Ask(AskMsg::Stop)));
        }
        // A dialog takes the voice before anything, as it takes the pointer.
        if let Some(task) = self.heard_on_screen(text, &targets, true) {
            return Some(task);
        }
        // An answer the question waiting offers, said by its name
        // ("Stop", "Continue"): that answer, before any command of its name
        // (the debugger's) — pressed if it is in view, else held for it,
        // brought into view ([`App::hold_for_question`]).
        if let Some((answer, drawn)) = self.answer_named(text, &targets, |_| true) {
            return drawn.then(|| self.press_heard(text, answer));
        }
        // Said in English, or as the palette shows it in the reader's
        // language.
        // Commands named alike, the words naming more than one: none run
        // on a guess, and nothing else taken for them (a search, Ask) —
        // the one saying them is told which to say.
        //
        // Named among all of them, "Talk" too, so that words naming it name
        // nothing here, not a command named like it in its place (a
        // plugin's "Talk"): it is not run by voice, nor what it is taken
        // for as well as another.
        use crate::app::palette::Named;
        let talk = |i: usize| commands[i].is_the_voice_key();
        let named = match crate::app::palette::command_named(text, &commands) {
            Named::One(i) if talk(i) => Named::Nothing,
            Named::Alike(alike) if alike.iter().any(|&i| talk(i)) => {
                let others: Vec<usize> = alike.into_iter().filter(|&i| !talk(i)).collect();
                if others.len() > 1 {
                    Named::Alike(others)
                } else {
                    Named::Nothing
                }
            }
            named => named,
        };
        // A pass under way is not started again, and is not offered: said
        // so, not asked of the model as a question.
        if self.proj.explain.running
            && named == Named::Nothing
            && clew_voice::intent::command(text, &["Explain All"]).is_some()
        {
            let why = tr!("Explain All is already running").to_string();
            self.status = why.clone();
            self.voice.hear(Heard {
                text: text.to_string(),
                outcome: HeardOutcome::Failed(why),
            });
            return Some(Task::none());
        }
        if let Named::Alike(alike) = &named {
            let names: Vec<String> = alike
                .iter()
                .map(|&i| {
                    tr!(
                        "“{command}”",
                        command = commands[i].shown().trim_end_matches('…')
                    )
                })
                .collect();
            let which = tr!(
                "More than one command has that name. Say which: {commands}",
                commands = crate::app::palette::or_list(&names)
            );
            self.status = which.clone();
            self.voice.hear(Heard {
                text: text.to_string(),
                outcome: HeardOutcome::Failed(which),
            });
            return Some(Task::none());
        }
        let found = match named {
            Named::One(i) => Some(i),
            _ => {
                let shown: Vec<&str> = commands.iter().map(|c| c.shown()).collect();
                said_as_shown(crate::i18n::current(), text, &shown).filter(|&i| !talk(i))
            }
        };
        if let Some(i) = found {
            let command = &commands[i];
            let title = command.title.clone();
            // What the pill says it ran: the title the reader sees, made of
            // parts where the catalogs translate it so.
            let said = if command.shown_as.is_some() {
                command.shown().to_string()
            } else {
                title.clone()
            };
            if command.asks_when_said() {
                self.status = tr!(
                    "{command}? Say yes or no (heard “{text}”)",
                    text = text,
                    command = crate::i18n::lookup(&said).trim_end_matches('…')
                );
                self.voice.confirm = Some(Waiting::Command(title));
                self.voice.hear(Heard {
                    text: text.to_string(),
                    outcome: HeardOutcome::Confirm(said),
                });
                return Some(Task::none());
            }
            self.status = tr!(
                "“{text}” → {command}",
                text = text,
                command = crate::i18n::lookup(&said)
            );
            self.voice.hear(Heard {
                text: text.to_string(),
                outcome: HeardOutcome::Ran(said),
            });
            return Some(self.run_palette(&title));
        }
        // A setting's choice, said as anyone says it: "change the app's
        // language to French".
        if let Some(task) = self.heard_choice(text, |_| true) {
            return Some(task);
        }
        // What is on screen, by its name or its place in a list.
        if let Some(task) = self.heard_on_screen(text, &targets, false) {
            return Some(task);
        }
        // A line, a file, a symbol, words to look for: said with what no
        // title names.
        if let Some((done, task)) = self.spoken(text) {
            return Some(self.did_as_said(text.to_string(), done, task));
        }
        None
    }

    /// Make the setting's choice `text` asks for ([`crate::app::choices::
    /// chosen`]), if `wanted` takes it.
    fn heard_choice(
        &mut self,
        text: &str,
        wanted: impl Fn(&Message) -> bool,
    ) -> Option<Task<Message>> {
        let settings = self.settings_choices();
        let (s, c) = crate::app::choices::chosen(text, &settings)?;
        let choice = settings[s].choices[c].clone();
        if !wanted(&choice.message) {
            return None;
        }
        self.status = tr!("“{text}” → {command}", text = text, command = choice.shown);
        self.voice.hear(Heard {
            text: text.to_string(),
            outcome: HeardOutcome::Ran(choice.shown),
        });
        Some(self.press(choice.message))
    }

    /// `text` came to `done` ([`App::spoken`]): said on the status
    /// line and the pill, as a command run is — or, when it could not be
    /// done, as a failure is.
    fn did_as_said(
        &mut self,
        text: String,
        done: crate::app::spoken::Done,
        task: Task<Message>,
    ) -> Task<Message> {
        use crate::app::spoken::Done;
        match done {
            Done::Did(done) => {
                self.status = tr!("“{text}” → {command}", text = text, command = done);
                self.voice.hear(Heard {
                    text,
                    outcome: HeardOutcome::Ran(done),
                });
            }
            Done::Cannot(why) => {
                self.status = why.clone();
                self.voice.hear(Heard {
                    text,
                    outcome: HeardOutcome::Failed(why),
                });
            }
        }
        task
    }

    /// Download model `id` into the store, verified as it lands.
    fn start_model_download(&mut self, id: &'static str) -> Task<Message> {
        let Some(model) = models::find(id) else {
            return Task::none();
        };
        if self.voice.downloads.contains_key(id) {
            return Task::none();
        }
        let Some(store) = self.voice.store.clone() else {
            self.status = tr!("There's no data directory to store the model in").into();
            return Task::none();
        };
        let claim = match Claim::take(store.path(model), ClaimedFor::Download) {
            Ok(claim) => claim,
            Err(held) => {
                self.status = held.busy(crate::i18n::lookup(model.name));
                return Task::none();
            }
        };
        self.voice.download_errors.remove(id);
        let cancel = Arc::new(AtomicBool::new(false));
        let fetch = self.voice.fetch;
        let stream = iced::stream::channel(64, {
            let cancel = cancel.clone();
            move |mut output: iced::futures::channel::mpsc::Sender<Message>| async move {
                use iced::futures::SinkExt;
                // Raised when nobody listens any more — the window closed
                // with the download running — so the transfer stops too.
                let _stop = StopOnDrop(cancel.clone());
                let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Message>();
                let worker_cancel = cancel.clone();
                tokio::task::spawn_blocking(move || {
                    let result = (|| {
                        let mut install = store
                            .begin(model)
                            .map_err(|e| tr!("could not save the model: {error}", error = e))?;
                        let mut last = Instant::now();
                        let mut progress = |done: u64, total: Option<u64>| {
                            if last.elapsed() >= Duration::from_millis(150) {
                                last = Instant::now();
                                let _ = tx.send(Message::Voice(VoiceMsg::DownloadProgress {
                                    id,
                                    done,
                                    total,
                                }));
                            }
                        };
                        match fetch(
                            &model.url(),
                            model.max_bytes(),
                            &worker_cancel,
                            &mut install,
                            &mut progress,
                        ) {
                            // Cancelled as it ended: not put in place — the
                            // model may be being removed by now.
                            Ok(_) if worker_cancel.load(Ordering::Relaxed) => {
                                Err(clew_core::llm::CANCELLED.to_string())
                            }
                            Ok(_) => install.finish(),
                            Err(e) => Err(download_failure(&e, install.written(), model)),
                        }
                    })();
                    let _ = tx.send(Message::Voice(VoiceMsg::Downloaded { id, result }));
                });
                while let Some(message) = rx.recv().await {
                    let done = matches!(message, Message::Voice(VoiceMsg::Downloaded { .. }));
                    if output.send(message).await.is_err() || done {
                        break;
                    }
                }
            }
        });
        let (task, handle) = Task::run(stream, |m| m).abortable();
        self.voice.downloads.insert(
            id,
            ModelDownload {
                done: 0,
                total: None,
                cancel,
                _claim: claim,
                _task: handle.abort_on_drop(),
            },
        );
        self.status = tr!(
            "Downloading {model} ({size} MB)…",
            model = crate::i18n::lookup(model.name),
            size = model.size_mb
        );
        task
    }
}

/// What a failed download of `model` says, under the model in Settings: why,
/// in the reader's language, with the address it failed at cut to its host
/// (a CDN's signed one is a paragraph), and how far it got if it got
/// anywhere.
pub(crate) fn download_failure(error: &str, written: u64, model: &models::Model) -> String {
    download_failure_sized(error, written, model.size_mb)
}

/// [`download_failure`], for a download of `size_mb` MB.
pub(crate) fn download_failure_sized(error: &str, written: u64, size_mb: u32) -> String {
    let why = if clew_core::net::was_cut_short(error) {
        tr!("the connection closed").to_string()
    } else {
        crate::i18n::message(&with_host_only(error))
    };
    if written == 0 {
        return why;
    }
    tr!(
        "Stopped at {done} of {total} MB: {why}",
        done = written / 1_000_000,
        total = size_mb,
        why = why
    )
}

/// A transfer's `error` with the address it starts with cut to its host
/// (and port, when it names one). Every error a transfer returns names the hop that failed first — `{url}:
/// why`, or `{url} (through the proxy {spec}): why` — and the catalogs say
/// it whole, address and all; what follows the address is left as it is,
/// for them to know it.
fn with_host_only(error: &str) -> String {
    let Some(rest) = ["https://", "http://"]
        .iter()
        .find_map(|scheme| error.strip_prefix(scheme))
    else {
        return error.to_string();
    };
    // An address holds no spaces: it is all up to the first one, less the
    // colon a reason follows it with.
    let (address, after) = rest.split_at(rest.find(' ').unwrap_or(rest.len()));
    let (address, colon) = match address.strip_suffix(':') {
        Some(address) => (address, ":"),
        None => (address, ""),
    };
    let authority = address.split(['/', '?', '#']).next().unwrap_or_default();
    // Never a user's name or password, should the address hold one.
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    if host.is_empty() {
        return error.to_string();
    }
    format!("{host}{colon}{after}")
}

/// The models being downloaded in this process, by the file each becomes:
/// two windows downloading one model wrote one partial file between them,
/// and the first to finish moved the other's half-written bytes into place.
static DOWNLOADING: LazyLock<Mutex<HashMap<PathBuf, ClaimedFor>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// What a model's files are claimed for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ClaimedFor {
    Download,
    Removal,
}

impl ClaimedFor {
    /// Why `model` cannot be downloaded or removed now: its files are
    /// claimed for this.
    pub(crate) fn busy(self, model: &str) -> String {
        match self {
            ClaimedFor::Download => tr!(
                "{model} is already downloading in another window",
                model = model
            ),
            ClaimedFor::Removal => tr!("{model} is being removed", model = model),
        }
    }
}

/// A model's files, claimed for the transfer that writes them or the
/// removal that deletes them — held until it ends, finished, failed or
/// stopped.
pub(crate) struct Claim(PathBuf);

impl Claim {
    /// Claim the files that go to `dest`, for `purpose`; while another
    /// holds them, what for.
    pub(crate) fn take(dest: PathBuf, purpose: ClaimedFor) -> Result<Claim, ClaimedFor> {
        {
            let mut claimed = DOWNLOADING.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(held) = claimed.get(&dest) {
                return Err(*held);
            }
            claimed.insert(dest.clone(), purpose);
        }
        // Made only when taken, and after the lock is let go: a claim
        // dropped under it locked it again, and gave up another's.
        Ok(Claim(dest))
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        DOWNLOADING
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.0);
    }
}

/// Whether the model that goes to `dest` is being downloaded — or removed
/// — in any window.
pub(crate) fn downloading(dest: &Path) -> bool {
    DOWNLOADING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains_key(dest)
}

/// Sets its flag when dropped.
pub(crate) struct StopOnDrop(pub(crate) Arc<AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Where voices and models are kept, in Clew's data folder. The first time
/// a process asks, what a voice Clew no longer offers left there is
/// removed, off the UI thread ([`clew_voice::speech::remove_retired`]).
fn voice_store() -> Option<Store> {
    static RETIRED: std::sync::Once = std::sync::Once::new();
    let store = clew_core::lsp::store::data_root().map(|d| Store::new(d.join("voice")))?;
    RETIRED.call_once(|| {
        let store = store.clone();
        let _ = std::thread::Builder::new()
            .name("clew-voice-retired".into())
            .spawn(move || clew_voice::speech::remove_retired(&store));
    });
    Some(store)
}

/// A command's name as whisper's hint gives it: in lower case, but for a
/// word in capitals ("HEAD", "API"). Whisper writes what it hears in the
/// style of the text before it, and a list of names in Title Case had it
/// write "What does the Total Function do?".
pub(crate) fn hint_case(title: &str) -> String {
    title
        .split(' ')
        .map(|word| {
            if word.chars().filter(|c| c.is_uppercase()).count() > 1 {
                word.to_string()
            } else {
                word.to_lowercase()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
